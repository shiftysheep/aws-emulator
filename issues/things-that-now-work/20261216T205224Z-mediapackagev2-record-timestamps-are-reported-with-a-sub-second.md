Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackagev2-create-channel-preferred-input-bound
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackagev2-create-channel-preferred-input-bound mediapackagev2-create-origin-endpoint-dash-presentation-delay-bound mediapackagev2-create-origin-endpoint-mss-manifest-name-length-bound mediapackagev2-list-channel-groups-max-results-bound
Issue-Shape-Id: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Key: mediapackagev2|CreateChannel|2xx->2xx|$.CreatedAt
Issue-Key: mediapackagev2|CreateChannel|2xx->2xx|$.IngestEndpoints[*].Url
Issue-Key: mediapackagev2|CreateChannel|2xx->2xx|$.ModifiedAt
Issue-Key: mediapackagev2|GetChannel|2xx->2xx|$.CreatedAt
Issue-Key: mediapackagev2|GetChannel|2xx->2xx|$.ModifiedAt
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.CreatedAt
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.DashManifests[*].AudioTimelinePattern
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.DashManifests[*].Compactness
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.DashManifests[*].MinBufferTimeSeconds
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.DashManifests[*].MinUpdatePeriodSeconds
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.DashManifests[*].PeriodTriggers
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.DashManifests[*].SegmentTemplateFormat
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.ModifiedAt
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.CreatedAt
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.DashManifests[*].AudioTimelinePattern
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.DashManifests[*].Compactness
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.DashManifests[*].MinBufferTimeSeconds
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.DashManifests[*].MinUpdatePeriodSeconds
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.DashManifests[*].PeriodTriggers
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.DashManifests[*].SegmentTemplateFormat
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.ModifiedAt
Issue-Key: mediapackagev2|CreateOriginEndpoint|2xx->2xx|$.MssManifests[*].ManifestLayout
Issue-Key: mediapackagev2|GetOriginEndpoint|2xx->2xx|$.MssManifests[*].ManifestLayout
Issue-Key: mediapackagev2|ListChannelGroups|2xx->2xx|$.Items[*].CreatedAt
Issue-Key: mediapackagev2|ListChannelGroups|2xx->2xx|$.Items[*].ModifiedAt
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Trace-Services: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 3c64131a688d48aab3d37526ee6d246f9cf01a72

# Record timestamps are reported with a sub-second fraction the service never emits

> _Note: this issue was identified against the code base at commit `3c64131a688d48aab3d37526ee6d246f9cf01a72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Cause 1 of 1: every `CreatedAt` / `ModifiedAt` this service reports — on a channel, on an origin endpoint, and inside a channel-group list projection — carries a millisecond fraction, which is a timestamp FORM the recorded service never produces. The replay does not assert the instant (it is masked as `<shaped-not-asserted>`, since a clock reading differs on every run); it asserts the SHAPE of the number, and the shape diverges.

AWS: recorded behavior only. The model declares `CreatedAt`/`ModifiedAt` as `@required` members targeting `Timestamp` on `CreateChannelResponse`, `GetChannelResponse`, `CreateOriginEndpointResponse`, `GetOriginEndpointResponse` and `ChannelGroupListConfiguration` (Smithy: `CreateChannel.CreatedAt -> Timestamp`, `CreateOriginEndpoint.ModifiedAt -> Timestamp`); it states no `@timestampFormat`, so restJson1 renders them as epoch seconds. The model says nothing about resolution, and every recorded response in this corpus carries a whole number of epoch seconds for these members — no sub-second component.

Emulator: renders the same members as epoch seconds carrying a millisecond fraction, e.g. `"CreatedAt": 1797453961.155` (the `.155` is the divergence; the integral part is a per-run clock reading and is NOT a requirement). The resolution is deliberate: `crate::state::now()` builds the value as `DateTime::from_secs_f64(millis / 1000.0)`, and the create path persists that value so every later read reproduces the fraction too — which is why the Get and the list projection diverge identically.

Why: a client that round-trips the value through a whole-second representation, matches it against a recorded response, or compares two resources' timestamps for equality sees a value AWS would never return. Anything that re-serializes the resource (a CloudFormation drift read, a fixture recorder, a cache key) produces a payload that differs from AWS's byte for byte even when nothing else changed.

Fix: the service's timestamp factory in the state layer (`crate::state::now`), which is the single source every write path stamps records from — so correcting it there fixes the create response, the read and the list projection together. No handler change is needed.

Not part of this cause: the same CreateChannel step also reports `$.IngestEndpoints[0].Url` / `[1].Url` differing from the recorded value. That is the announced data-plane address (host, port and egress-domain label), which is environment-specific and is not filed as a requirement here.

Traces: mediapackagev2-create-channel-preferred-input-bound#task#2 (CreateChannel), #task#3 (GetChannel); mediapackagev2-create-origin-endpoint-dash-presentation-delay-bound#task#3, #task#4; mediapackagev2-create-origin-endpoint-mss-manifest-name-length-bound#task#3, #task#4; mediapackagev2-list-channel-groups-max-results-bound#task#5 (`$.Items[0].CreatedAt` / `ModifiedAt`). Code: services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:2374-2382.

## Evidence
Replay, mediapackagev2-create-channel-preferred-input-bound#task#2 (CreateChannel, 200 -> 200):
  $.CreatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1797453961.155)
  $.ModifiedAt: value_mismatch (expected '<shaped-not-asserted>', got 1797453961.155)
The same two keys diverge on GetChannel (#task#3), on CreateOriginEndpoint/GetOriginEndpoint in both origin-endpoint fixtures, and as $.Items[0].CreatedAt / $.Items[0].ModifiedAt in the ListChannelGroups page (mediapackagev2-list-channel-groups-max-results-bound#task#5, got 1797453960.252).
Expected: an epoch-seconds number with no sub-second component, as every recorded response for these members carries.
Actual: an epoch-seconds number carrying a millisecond fraction.
Source: state.rs:2374-2382 — `DateTime::from_secs_f64(since_epoch.as_millis() as f64 / 1000.0)`, with the comment that millisecond resolution is intentional.

## Steps to Reproduce
1. CreateChannelGroup, then CreateChannel under it (any name).
2. Read the raw JSON of the CreateChannel response (not an SDK-decoded view) and look at `CreatedAt` / `ModifiedAt`: the number carries a `.<ms>` fraction.
3. GetChannel, and ListChannelGroups: the same persisted values are replayed with the fraction, so the divergence reproduces on every read as well as on the create.
4. Same on CreateOriginEndpoint / GetOriginEndpoint.
