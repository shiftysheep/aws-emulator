Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 4d169b72025670fb02ff74057a6df58a2d1da354

# CHANNEL_NOT_FOUND_MESSAGE's census says "the four channel readers", but nine operations word that sentence and only three of them are readers

_Filed: 2026-12-26T18:50:31Z_
_Operation: DescribeSignalingChannel | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4d169b72025670fb02ff74057a6df58a2d1da354`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::CHANNEL_NOT_FOUND_MESSAGE` is the crate's single statement of the `ResourceNotFoundException$Message` for an absent signaling channel, and its doc states the scope it is stated once FOR: "the four channel readers".

That census is wrong in both the count and the kind of caller.

By count: nine of this service's operations answer that sentence. Six handlers name the constant directly (`DescribeSignalingChannel`, `DescribeMediaStorageConfiguration`, `GetSignalingChannelEndpoint`, `UpdateSignalingChannel`, `UpdateMediaStorageConfiguration`, `DeleteSignalingChannel` — nine call sites, since three of them word it twice: once at the resolution and once at the mutable re-borrow), and three more reach it through `crate::state::resource_not_found_message`, whose `_ =>` arm answers `CHANNEL_NOT_FOUND_MESSAGE` for every ARN whose resource segment is not `stream` (`ListTagsForResource`, `TagResource`, `UntagResource`).

By kind: only three of the six direct callers are READERS. `UpdateSignalingChannel`, `UpdateMediaStorageConfiguration` and `DeleteSignalingChannel` are mutations, and each of them words this sentence on the path where its own `CurrentVersion` guard, state gate and media-storage interlock are decided.

The sentence itself and every response byte are right today; the defect is that the one place the crate states who shares this refusal under-counts its own callers by more than half and mis-describes three mutations as readers. The stream-shaped twin twelve lines below does not make this mistake — it says "every stream operation" rather than a number — so the same file states the same kind of rule two different ways, and the copy that is wrong is the one sitting on the constant every channel surface reads. A later change that trusted it (adding a channel refusal, or narrowing the constant to "readers") would silently miss, or break, six operations.

Fix is doc-only: state the scope the way the stream twin does (every operation of the channel surface, plus the ARN-keyed tagging trio through `resource_not_found_message`) instead of "the four channel readers". Every response and every existing test stays unchanged.

## Evidence

The census — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:395-400:
```
/// How this service words a `ResourceNotFoundException` for a signaling channel.
///
/// Stated once so the four channel readers word one failure one way. It is the text
/// the real service uses, which the model does not pin: the REQUIREMENT this failure
/// carries is its code and its HTTP 404, and the message is an example.
pub const CHANNEL_NOT_FOUND_MESSAGE: &str = "The requested channel is not found or not active.";
```

The stream-shaped twin in the same file, which words the same kind of rule WITHOUT a count — src/state.rs:402-408:
```
/// How this service words a `ResourceNotFoundException` for a stream.
///
/// The stream-shaped companion of [`CHANNEL_NOT_FOUND_MESSAGE`], stated once so every
/// stream operation words one failure one way.
```

The nine direct call sites, across SIX operations (three of them mutations, not readers):
- src/ops/describe_signaling_channel.rs:193 — `message: Some(crate::state::CHANNEL_NOT_FOUND_MESSAGE.to_string()),` (reader)
- src/ops/describe_media_storage_configuration.rs:193 (reader)
- src/ops/get_signaling_channel_endpoint.rs:212 (reader)
- src/ops/update_signaling_channel.rs:194 and :277 (MUTATION)
- src/ops/update_media_storage_configuration.rs:186 and :333 (MUTATION)
- src/ops/delete_signaling_channel.rs:184 and :270 (MUTATION)

Three further operations reach the same sentence indirectly — src/state.rs:468-479, whose own doc names them:
```
/// Those operations (`ListTagsForResource`, `TagResource`, `UntagResource`) address
/// whichever of this service's two resource kinds the ARN names, so the resource word in
/// the refusal follows the ARN's own resource segment rather than being fixed per
/// operation: a stream ARN that resolves to no stored stream is reported with
/// [`STREAM_NOT_FOUND_MESSAGE`] and a channel ARN with [`CHANNEL_NOT_FOUND_MESSAGE`].
pub fn resource_not_found_message(resource_arn: &str) -> &'static str {
    match arn_resource_kind(resource_arn) {
        Some(RESOURCE_KIND_STREAM) => STREAM_NOT_FOUND_MESSAGE,
        _ => CHANNEL_NOT_FOUND_MESSAGE,
    }
}
```
(called at src/ops/list_tags_for_resource.rs:195, src/ops/tag_resource.rs:180, src/ops/untag_resource.rs:173).

Test coverage of the sentence, which already drives FOUR surfaces — three of which the census would not include (`ListTagsForResource` is ARN-keyed, `deleteSignalingChannel` is a mutation) — tests/all/signaling_channel_lifecycle.rs:4234-4269:
```
            for (path, request) in [
                ("/describeSignalingChannel", serde_json::json!({ "ChannelARN": foreign })),
                ("/ListTagsForResource", serde_json::json!({ "ResourceARN": foreign })),
                ("/getSignalingChannelEndpoint", ...),
                ("/deleteSignalingChannel", serde_json::json!({ "ChannelARN": foreign })),
            ] {
                ...
                        "ResourceNotFoundException",
                        kvs::state::CHANNEL_NOT_FOUND_MESSAGE
```

## Steps to Reproduce

1. Read services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:395-400 — the doc of `CHANNEL_NOT_FOUND_MESSAGE` asserts it is "Stated once so the four channel readers word one failure one way".
2. Grep the crate for the constant: `rg CHANNEL_NOT_FOUND_MESSAGE services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src` — nine call sites appear in six operation handlers, of which `update_signaling_channel.rs`, `update_media_storage_configuration.rs` and `delete_signaling_channel.rs` are mutations and not readers.
3. Read src/state.rs:475-480 — `resource_not_found_message` answers the same constant for every non-`stream` ARN, so `ListTagsForResource`, `TagResource` and `UntagResource` word it too, bringing the total to nine operations.
4. Compare with src/state.rs:402-408 — the stream-shaped companion states the same kind of rule as "every stream operation" with no count, so the two halves of one rule are worded inconsistently in the same file.
5. Read tests/all/signaling_channel_lifecycle.rs:4234-4269 — the suite already asserts the sentence on four surfaces, two of which the quoted census excludes.
