Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackagev2-create-channel-preferred-input-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackagev2-create-channel-preferred-input-bound
Issue-Shape-Id: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Key: mediapackagev2|CreateChannel|2xx->2xx|$.IngestEndpoints[*].Url
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Trace-Services: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 93e67658b05e5a4ef4e9f3720c7e2d4553be4b85

# CreateChannel publishes both IngestEndpoints on the emulator's own authority with an internal path prefix

> _Note: this issue was identified against the code base at commit `93e67658b05e5a4ef4e9f3720c7e2d4553be4b85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Cause 1 of 1: the ingest URLs CreateChannel publishes for the redundant endpoint pair are not the URLs MediaPackage v2 publishes for them.

AWS: CreateChannel answers 200 with `IngestEndpoints`, a list of `IngestEndpoint{Id,Url}` (Smithy: CreateChannel -> CreateChannelResponse.IngestEndpoints : IngestEndpointList; IngestEndpoint$Url documented as "The ingest domain URL where the source stream should be sent"; CreateChannel http POST /channelGroup/{ChannelGroupName}/channel, code 200). A channel that receives ingest of its own is created with the redundant PAIR (Id "1" and "2"), and each member of the pair is a separate ingest target published on its OWN ingest hostname under the parent channel group's shared ingest DNS — the same DNS the group's `EgressDomain` is announced under, with the egress label replaced by the ingest label and a per-endpoint first label. The URL path beneath that host is the bare ingest path `/in/v1/{channelGroup}/{ordinal}/{channelName}/index` and nothing else. The model states none of this as a member constraint, so beyond the shapes above this is recorded behavior only: the corpus step binds the pair's two URLs as two separate per-endpoint ingest URLs (`{{ingest_url_1}}`, `{{ingest_url_2}}`) and the emulator's own source states the same rule in the doc comment on `crate::state::ingest_endpoints` ("Each endpoint of the pair is a SEPARATE ingest target ... the group's ingest DNS with a first label of its own"). The requirement is the URL's STRUCTURE, not any one host, port or digest: per-endpoint host under the group's ingest DNS, and the ingest path exactly as above. The host, the port and the opaque labels are environment values and are not part of the requirement.

Emulator: the step answers 200 and every other member of the response matches, but both published URLs collapse onto ONE authority — the emulator's own `host:port` — and carry an emulator-private `/_aws/<signingName>/<region>` prefix ahead of the ingest path, so the pair differs only in the ordinal inside the path. Replayed values were `https://<emulator-host:port>/_aws/mediapackagev2/<region>/in/v1/<channelGroupName>/1/<channelName>/index` and the same with `/2/`; the fixed text here is `/_aws/mediapackagev2/` + region + `/in/v1/`, with the group name, ordinal and channel name taken from the request and the host:port from the emulator's own listener. Neither URL is rooted on a per-endpoint ingest hostname derived from the group's announced ingest domain, and neither path is the bare `/in/v1/...` AWS publishes. Hypothesis: `crate::state::ingest_endpoint_domain` short-circuits and returns the group's `data_plane_authority` verbatim whenever `data_plane_of_host` does not recognise it as an AWS-style data-plane host, which drops the per-endpoint label for every group whose data plane is announced on the emulator's own address, and the shared `data_plane_url` helper then injects the `/_aws/<service>/<region>` prefix into the path.

Why: a client that takes `IngestEndpoints[].Url` and hands the two values to two contributing encoders gets two publishers pinned to one and the same host, which is exactly the redundancy MediaPackage's pair exists to provide and which a client that pins or load-balances per ingest endpoint cannot reconstruct. A client that parses the URL to recover the channel group, ordinal and channel name — or that asserts the documented ingest path — finds extra leading segments that are not part of the service's ingest addressing, so URL-derived routing and any recorded-URL comparison fail.

Fix: the ingest-URL derivation in this service's state — `crate::state::ingest_endpoints` and the `ingest_endpoint_domain` / `data_plane_url` helpers it calls — not the CreateChannel handler's validation, which is correct, and not the serializer: the values are computed once at create time and persisted, so a later read reproduces the same wrong bytes and the same fix covers GetChannel/ListChannels projections of the stored endpoints.

Traces: mediapackagev2-create-channel-preferred-input-bound#task#2 (CreateChannel, expected vs actual on $.IngestEndpoints[0].Url and $.IngestEndpoints[1].Url). No open issue covers this; the open mediapackagev2 issues concern UpdateChannelGroup commit-rule duplication and TagResource/UntagResource 204 Content-Length, and a cloudfront issue mentions MediaPackage v2 egress domains only as an origin.

## Evidence
Replay of fixture `mediapackagev2-create-channel-preferred-input-bound`, step `task#2` (CreateChannel), verdict mismatch, expected_status 200 / actual_status 200 — the divergence is in the body, two keys:

  $.IngestEndpoints[0].Url: value_mismatch (expected '{{ingest_url_1}}', got 'https://127.0.0.1:37285/_aws/mediapackagev2/us-west-2/in/v1/sim2real-probe-mpv2-pin-cg-85b455a1/1/sim2real-probe-mpv2-pin-ok-a52eb72f/index')
  $.IngestEndpoints[1].Url: value_mismatch (expected '{{ingest_url_2}}', got 'https://127.0.0.1:37285/_aws/mediapackagev2/us-west-2/in/v1/sim2real-probe-mpv2-pin-cg-85b455a1/2/sim2real-probe-mpv2-pin-ok-a52eb72f/index')

The two recorded expectations are bound as two DISTINCT per-endpoint ingest URLs; the emulator answers two URLs that share one authority and one path prefix and differ only in the `/1/` vs `/2/` ordinal. The host `127.0.0.1:37285`, the port and the generated resource-name suffixes above are this run's environment values and are not the requirement — the diverging structure is (a) no per-endpoint ingest hostname under the parent group's announced ingest domain and (b) the extra `/_aws/mediapackagev2/<region>` segments ahead of `/in/v1/{group}/{ordinal}/{channel}/index`.

Source of the computed value: services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:3023 (`ingest_endpoints`), :3049 (`ingest_endpoint_domain`, which returns `data_plane_authority` unchanged when `data_plane_of_host` is None, skipping the per-endpoint label built at :3072), consumed by services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/ops/create_channel.rs:505 and answered from the stored record at :306.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1); fixture `mediapackagev2-create-channel-preferred-input-bound`, step `task#2` is the failing step.
2. Equivalently, by hand: CreateChannelGroup for some group name, then CreateChannel in that group with an input type that receives ingest of its own (CMAF or HLS) and an InputSwitchConfiguration naming a preferred input.
3. Read `IngestEndpoints` on the 200 response: two entries with Id "1" and "2" whose Urls share the identical authority and the identical `/_aws/mediapackagev2/<region>` path prefix and differ only in the ordinal path segment.
4. Compare with the channel group's announced `EgressDomain` from step 2: neither ingest URL is rooted on a per-endpoint hostname under that group's ingest DNS, and neither path is the bare `/in/v1/{channelGroupName}/{ordinal}/{channelName}/index`.
5. GetChannel on the same channel returns the same stored URLs, confirming the values are persisted at create time.
