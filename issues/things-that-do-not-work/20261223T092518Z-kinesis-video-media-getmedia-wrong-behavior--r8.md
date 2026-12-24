Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 2d69199d3d4668643cf7796be21fe6d1f02eb13b

# GetMedia's ContentType is the hardcoded "nothing else is known" default even when the crate has just read the stream's MediaType

_Filed: 2026-12-23T09:25:18Z_
_Operation: GetMedia | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2d69199d3d4668643cf7796be21fe6d1f02eb13b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetMediaOutput$ContentType` ("The content type of the requested media", bound to the `Content-Type` response header) is answered from `MediaStream::content_type`, a per-stream field that is only ever assigned the constant `DEFAULT_CONTENT_TYPE` ("video/webm") and is never written again. So every stream this emulator serves answers the same canned content type, including a stream the Kinesis Video Streams control plane holds with an explicit `MediaType`.

That contradicts the crate's own statements in two ways:

1. `DEFAULT_CONTENT_TYPE`'s own doc scopes it to a stream "when nothing else is known about its media" — but the precondition is never tested. On the very same call, `resolve_stream` -> `registered_stream` -> `registered_stream_record` reads the stream's configured `MediaType` off the control-plane registry into `RegisteredStream::media_type`, whose struct doc calls it one of "the two configured values a read plane reports about the stream itself". The modelled read then throws that value away and reports the default anyway.
2. The crate ALREADY propagates that same value to the stream's OTHER read plane: `archive_fragment` writes `stream.media_type = registered.media_type.clone()` / `media_type: registered.media_type.clone()` onto the archived-stream record on every ingest. So one read plane of this crate reports the stream's configured media type and the modelled one does not, from the same read of the same registry record.

A consequence is that `resolve_stream`'s two-branch `map_or_else` over `content_type` is hollow: both branches can only ever produce the same constant, so the per-stream field it reads exists but carries no information.

## Evidence

The canned constant and the precondition it states for itself — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/state.rs:56-59:
```
/// The content type a Kinesis video stream reports when nothing else is known about
/// its media: Kinesis Video Streams stores producer fragments as Matroska, and
/// `GetMedia` answers `Content-Type: video/webm` for such a stream.
pub const DEFAULT_CONTENT_TYPE: &str = "video/webm";
```

The field GetMedia reports, and its ONLY assignment — src/state.rs:103-104 and src/state.rs:658:
```
    /// The content type `GetMedia` reports for this stream's media.
    pub content_type: String,
```
```
                content_type: DEFAULT_CONTENT_TYPE.to_string(),
```
(`grep -n 'content_type'` over the crate shows assignments only at src/state.rs:658 and the test fixture at src/state.rs:1469 — nothing ever mutates it.)

The hollow two-branch read — src/state.rs:959-964 (`resolve_stream`):
```
        let log = self.streams.get(&arn);
        Some(ResolvedStream {
            content_type: log.map_or_else(
                || DEFAULT_CONTENT_TYPE.to_string(),
                |held| held.content_type.clone(),
            ),
```

The value the SAME call already read, and the doc calling it a value "a read plane reports" — src/state.rs:1268-1270, 1279-1280, 1304:
```
/// What the Kinesis Video Streams control plane holds for one stream: its identity, and
/// the two configured values a read plane reports about the stream itself rather than
/// about its media.
```
```
    /// The stream's `MediaType`, empty when the stream was created without one.
    media_type: String,
```
```
        media_type: stream.media_type.clone().unwrap_or_default(),
```

The sibling path in THIS crate that does propagate it — src/state.rs:1352 and src/state.rs:1360 (`archive_fragment`):
```
            stream.media_type = registered.media_type.clone();
```
```
            media_type: registered.media_type.clone(),
```

Where the handler serves it — src/ops/get_media.rs:1472 and src/ops/get_media.rs:1635-1637:
```
                content_type: stream.content_type.clone(),
```
```
        Ok(GetMediaOutput {
            content_type: Some(content_type),
```

Test coverage: the only assertions on this header pin the constant for streams created WITHOUT a `MediaType`, so nothing pins the divergent case. tests/all/control_plane_stream_reads.rs:362-367 asserts `content_type(&response) == "video/webm"` while the harness's `create_stream` (tests/all/control_plane_stream_reads.rs:104-107) sends only `serde_json::json!({ "StreamName": name, "DataRetentionInHours": 1 })` — no `MediaType`; tests/all/media_plane_authorization.rs:564-565 asserts against `media::state::DEFAULT_CONTENT_TYPE` the same way. `grep -n 'MediaType'` finds no occurrence anywhere in this crate's tests or src.

## Steps to Reproduce

1. Call the Kinesis Video Streams control plane `CreateStream` with `{"StreamName":"probe","DataRetentionInHours":1,"MediaType":"video/h264"}`.
2. `GetDataEndpoint(APIName=PUT_MEDIA)` and ingest one Matroska Cluster to `POST /putMedia` for `probe` — the ingest copies the registry's `MediaType` onto the archived-stream record (src/state.rs:1352/1360).
3. `GetDataEndpoint(APIName=GET_MEDIA)` and `POST /getMedia` with `{"StreamName":"probe","StartSelector":{"StartSelectorType":"EARLIEST"}}`.
4. Observe the response's `Content-Type` header: `video/webm` (the `DEFAULT_CONTENT_TYPE` constant), for a stream about which something else IS known about its media and whose `MediaType` the same request already read into `RegisteredStream::media_type`.
5. Repeat with any other `MediaType` — the header never changes, because `MediaStream::content_type` is only ever assigned the constant.
