Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-entity-component-property-group-name-length-bound
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-entity-component-property-group-name-length-bound iottwinmaker-scene-metadata-entry-count iottwinmaker-update-entity-parent-id-length-bound iottwinmaker-update-entity-property-configuration-key-pattern
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|CreateEntity|2xx->2xx|$.creationDateTime
Issue-Key: iottwinmaker|GetScene|2xx->2xx|$.creationDateTime
Issue-Key: iottwinmaker|GetScene|2xx->2xx|$.updateDateTime
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.creationDateTime
Issue-Key: iottwinmaker|GetEntity|2xx->2xx|$.updateDateTime
Issue-Key: iottwinmaker|UpdateEntity|2xx->2xx|$.updateDateTime
Issue-Key: iottwinmaker|ListEntities|2xx->2xx|$.entitySummaries[*].creationDateTime
Issue-Key: iottwinmaker|ListEntities|2xx->2xx|$.entitySummaries[*].updateDateTime
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iottwinmaker response timestamps are serialized at sub-millisecond precision

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEntity

## Description
Five net-new causes, all one shared fault: every `creationDateTime` / `updateDateTime` the iottwinmaker emulator serializes fails the recorded wire SHAPE for an iottwinmaker Timestamp. The replay harness does NOT assert the clock value of these members (it reports them as `<shaped-not-asserted>`), so this is not a per-run clock difference -- it is the rendering of the number that diverges. No open iottwinmaker issue touches response timestamp serialization (the open ones are the CloudFormation resource-type registration issue, the service-quotas row issue, and 20261229T142237Z-iottwinmaker-5-net-new-causes-batchputpropertyvalues-refuses-an.md, which is entirely about ValidationException message text and BatchPutPropertyValues).

AWS: Smithy: com.amazonaws.iottwinmaker#Timestamp is a `timestamp` whose documentation reads "supports epoch seconds value" and which carries NO @timestampFormat trait, so the restJson1 default (epoch-seconds, rendered as a JSON number) applies. It is the target of CreateComponentType.creationDateTime, CreateEntity.creationDateTime, GetEntity.creationDateTime/updateDateTime, UpdateEntity.updateDateTime, GetScene.creationDateTime/updateDateTime, GetComponentType.creationDateTime/updateDateTime and EntitySummary.creationDateTime/updateDateTime -- all @required. Recorded behavior only: the recording renders epoch seconds at millisecond resolution, i.e. a JSON number with at most three fractional digits; the harness accepted that shape and rejected the emulator's.
Emulator: emits the backing clock float at full precision -- seven fractional digits, e.g. `1798579653.4346073`, `1798579897.904477`, `1798579688.5183754`, `1798579688.548415` -- so the value carries sub-microsecond resolution the service never reports. Status 200 and every other member of the response match; only the timestamp rendering diverges.
Why: a client that round-trips these values (storing them, re-sending them in a filter, comparing a cached copy, or formatting them for display) sees a resolution AWS never emits; strict SDK/fixture comparisons and anything that hashes or string-compares the serialized body diverge on every single create/get/update/list call in the service.
Fix: the iottwinmaker crate's response serializer for the Timestamp shape (the shared epoch-seconds encoder used by every handler), not any one operation -- truncate/round the epoch-seconds number to millisecond resolution before emitting it.

Cause 1 of 5: CreateEntity response `creationDateTime`. Fixture iottwinmaker-entity-component-property-group-name-length-bound step task#7, 200 vs 200, got 1798579653.4346073.
Cause 2 of 5: GetScene response `creationDateTime` and `updateDateTime`. Fixture iottwinmaker-scene-metadata-entry-count step task#9, got 1798579897.904477 for both.
Cause 3 of 5: GetEntity response `creationDateTime` and `updateDateTime`. Fixture iottwinmaker-update-entity-parent-id-length-bound step task#10 (cluster also covers that fixture's step task#12), got 1798579688.5183754.
Cause 4 of 5: UpdateEntity response `updateDateTime`. Fixture iottwinmaker-update-entity-parent-id-length-bound step task#11 (cluster also covers iottwinmaker-update-entity-property-configuration-key-pattern step task#11), got 1798579688.548415.
Cause 5 of 5: ListEntities response `entitySummaries[0].creationDateTime` / `entitySummaries[0].updateDateTime` -- the same defect inside the list element projection. Fixture iottwinmaker-update-entity-parent-id-length-bound step task#13, got 1798579688.5183754 and 1798579688.548415.

Traces: the five fixture#step bindings above. Note that several OTHER clusters in this sweep (the component-type ARN issue, the GetEntity isInherited issue) additionally report these same timestamp members; those issues cover their own faults and this one covers the timestamp rendering, so all of them must be fixed before those clusters go green.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator: 298 steps, 250 passed, 48 mismatched, score 83.9%. All five clusters are status-matching (200 -> 200) mismatches whose ONLY diverging keys are timestamp members.

Cause 1 -- iottwinmaker-entity-component-property-group-name-length-bound#task#7 (CreateEntity):
  $.creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798579653.4346073)

Cause 2 -- iottwinmaker-scene-metadata-entry-count#task#9 (GetScene):
  $.creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798579897.904477)
  $.updateDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798579897.904477)

Cause 3 -- iottwinmaker-update-entity-parent-id-length-bound#task#10 (GetEntity; cluster also contains #task#12):
  $.creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798579688.5183754)
  $.updateDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798579688.5183754)

Cause 4 -- iottwinmaker-update-entity-parent-id-length-bound#task#11 (UpdateEntity; cluster also contains iottwinmaker-update-entity-property-configuration-key-pattern#task#11):
  $.updateDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798579688.548415)

Cause 5 -- iottwinmaker-update-entity-parent-id-length-bound#task#13 (ListEntities):
  $.entitySummaries[0].creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798579688.5183754)
  $.entitySummaries[0].updateDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1798579688.548415)

Expected per the recording: an epoch-seconds JSON number at millisecond resolution (<= 3 fractional digits). Actual: 7 fractional digits in every case. The harness asserts the shape of these members and not their value, so the divergence is the precision, not the clock reading.

## Steps to Reproduce
1. CreateWorkspace, then CreateComponentType with a property definition and wait for ACTIVE.
2. CreateEntity in that workspace with a component of that type. Read `creationDateTime` from the 200 response -- the emulator returns a float with 7 fractional digits (e.g. 1798579653.4346073); AWS returns epoch seconds at millisecond resolution.
3. GetEntity on that entity and inspect `creationDateTime`/`updateDateTime`; UpdateEntity and inspect `updateDateTime`; ListEntities and inspect `entitySummaries[0].creationDateTime`/`updateDateTime`.
4. CreateScene plus GetScene in the same workspace and inspect `creationDateTime`/`updateDateTime`.
5. In every case compare the number of fractional digits in the serialized JSON number against the recording.
Replay fixtures iottwinmaker-entity-component-property-group-name-length-bound (task#7), iottwinmaker-scene-metadata-entry-count (task#9) and iottwinmaker-update-entity-parent-id-length-bound (task#10, task#11, task#13) to confirm.
