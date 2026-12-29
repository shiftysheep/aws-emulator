Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-network-migration-mapper-segment-review
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-network-migration-mapper-segment-review mgn-mapper-segments-listed-after-mapping
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*].outputS3Configuration.s3Key
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*].scopeTags
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*].checksum.hash
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*].logicalID
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: e801505e6e0534b140d4f883a4e9641adf99a6d9

# mgn ListNetworkMigrationMapperSegments reports wrong artifact key and drops scopeTags

> _Note: this issue was identified against the code base at commit `e801505e6e0534b140d4f883a4e9641adf99a6d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkMigrationMapperSegments

## Description
ListNetworkMigrationMapperSegments answers HTTP 200 with the right number of items, but the per-segment members it fills in are synthesized by the emulator rather than reported from the segment record the mapping run and the caller's updates established. Two distinct causes, both in the mgn mapper-segment state, both reached through this listing.

Cause 1 of 2 - the segment members a listing after a mapping run reports do not match the recorded segment (fixture mgn-mapper-segments-listed-after-mapping, step task#8; same cluster also at mgn-network-migration-mapper-segment-review#task#7).
AWS: Smithy: ListNetworkMigrationMapperSegments -> NetworkMigrationMapperSegmentsList of NetworkMigrationMapperSegment, whose logicalID is LogicalID (@length 1..255, @pattern ^[a-zA-Z][a-zA-Z0-9-]*$), whose checksum is Checksum{encryptionAlgorithm: EncryptionAlgorithm(SHA256), hash: Hash @length 32 @pattern ^[A-Za-z0-9+/=]{32}$} and whose outputS3Configuration is S3Configuration{s3Bucket, s3BucketOwner, s3Key: S3KeyName @pattern ^[^\x00]{1,1024}$}. The model does not state how those three values are composed, so for their composition this is recorded behavior only: the recording asserts the SHAPE of items[0].logicalID, items[0].checksum.hash and items[0].outputS3Configuration.s3Key (reported as '<shaped-not-asserted>'), i.e. the values a real run of this flow produces for that segment. Response status in the recording is 200 and there is no error code involved.
Emulator: answers 200 but fails all three shape assertions for items[0]: logicalID 'Workload-1' (an ordinal stem minted per run), checksum.hash 'EN+2tkkDZFNwOSt5lcJ3uIXw5EgkcOgI' (a SHA-256 digest TRUNCATED to its leading 24 bytes and base64-encoded, so only the first 24 of 32 digest bytes are ever represented), and outputS3Configuration.s3Key '<definitionID>/<executionID>/<jobID>/segments/<segmentID>.json'. Hypothesis: all three are derived from emulator-minted ordinals/ids and a truncated digest instead of from the translated construct and the artifact actually written, so none of them carries the form a client can correlate back to the segment.
Why: a client that reads the listing to locate and verify a segment's artifact gets a key that resolves to no object and a checksum that cannot be compared against the digest of the bytes it fetched, and a client that keys infrastructure code off logicalID gets a generated ordinal instead of the segment's own logical name.
Fix: the mapper-segment state - the artifact key composition, the segment logicalID assignment and the artifact hash encoding used when a mapping run records its segments; the listing handler itself only reads these.
Traces: mgn-mapper-segments-listed-after-mapping#task#8, mgn-network-migration-mapper-segment-review#task#7.

Cause 2 of 2 - the artifact key omits the mapper stage and is named after the segment id, and scopeTags set on the segment are dropped (fixture mgn-network-migration-mapper-segment-review, step task#12).
AWS: recorded behavior only for the key layout: outputS3Configuration.s3Key is '<networkMigrationDefinitionID>/<networkMigrationExecutionID>/mapper/<jobID>/<logicalID>.json' - the fixed parts are the literal path component 'mapper' and the '.json' suffix, and the variable parts are the definition id, the execution id, the mapping job id and the segment's own logicalID, all taken from the request and the stored run. For scopeTags the model is explicit: Smithy: UpdateNetworkMigrationMapperSegment accepts scopeTags (ScopeTagsMap, @length 0..40, sensitive) for one segmentID and returns a NetworkMigrationMapperSegment, and NetworkMigrationMapperSegment$scopeTags is that same map - so once a caller has set scope tags on a segment, every read of that segment, including this listing, reports them. Status 200, no error code.
Emulator: answers 200 with s3Key '<definitionID>/<executionID>/<jobID>/segments/<segmentID>.json' - the 'mapper' stage component is missing, a 'segments/' component is inserted, and the object is named after the segment UUID instead of the logicalID - and items[0].scopeTags is absent entirely where the recording carries the map the caller set on that segment (two keys in the recording, e.g. a cost-centre and a tier tag; the specific keys/values are that run's, the requirement is that whatever map was set is echoed back).
Why: the documented flow - update a segment's scope tags, then list the segments to confirm them - silently loses the tags, so a client cannot tell a successful update from a no-op; and the reported location points at a key nothing wrote, so artifact retrieval 404s.
Fix: the mapper-segment state - the artifact key composition, plus the segment record and its to_shape projection, which carry no scope-tag field at all and hard-code the member to absent; UpdateNetworkMigrationMapperSegment's handler must persist the map it accepts.
Traces: mgn-network-migration-mapper-segment-review#task#12.

No open issue owns either cause: the replay reported owned_by empty for both clusters and there is no existing issue matching 'mapper'.

## Evidence
Cause 1 (mgn-mapper-segments-listed-after-mapping#task#8, expected 200 / got 200):
  $.items[0].logicalID: value_mismatch (expected '<shaped-not-asserted>', got 'Workload-1')
  $.items[0].checksum.hash: value_mismatch (expected '<shaped-not-asserted>', got 'EN+2tkkDZFNwOSt5lcJ3uIXw5EgkcOgI')
  $.items[0].outputS3Configuration.s3Key: value_mismatch (expected '<shaped-not-asserted>', got 'nmd-123538a386dfe4ab0/17267f74-4335-cc88-0000-000000000001/4767b813-cb9a-d1a3-0000-000000000003/segments/28c4fbfc-fb1e-06a4-0000-000000000002.json')
  cluster also affects mgn-network-migration-mapper-segment-review#task#7

Cause 2 (mgn-network-migration-mapper-segment-review#task#12, expected 200 / got 200):
  $.items[0].outputS3Configuration.s3Key: value_mismatch (expected 'nmd-db58a2a3378466c80/367ed181-9c4f-08e3-0000-000000000001/mapper/12575f41-d0bb-6558-0000-000000000003/Workload-1.json', got 'nmd-db58a2a3378466c80/367ed181-9c4f-08e3-0000-000000000001/12575f41-d0bb-6558-0000-000000000003/segments/9187f67a-b18c-fd93-0000-000000000002.json')
  $.items[0].scopeTags: missing (expected a two-entry scope-tag map set on that segment, got None)

Source of the behavior (file/line citations, not a patch):
  services/service-com-amazonaws-mgn-applicationmigrationservice/src/state/network_migration_mapper_segments.rs:348-355 mapper_segment_artifact_key composes "{definition_id}/{execution_id}/{job_id}/segments/{segment_id}.json" - no 'mapper' component, keyed by segment id rather than logicalID.
  same file:152 TranslatedMapperSegment::to_shape sets scope_tags: None unconditionally, and NetworkMigrationMapperSegmentRecord (lines 52-77) declares no scope-tag field at all.
  same file:525 logical_id is minted as format!("{stem}-{place}") from a per-run ordinal.
  same file:405-412 mapper_segment_artifact_hash base64-encodes only the leading 24 bytes of the SHA-256 digest.
  services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/list_network_migration_mapper_segments.rs:284-287 returns translated.to_shape() verbatim, so the listing inherits all of the above.

## Steps to Reproduce
Cause 1: replay fixture mgn-mapper-segments-listed-after-mapping and compare step task#8 - create a network migration definition with source configurations, start the mapping run, let it complete, then POST /network-migration/ListNetworkMigrationMapperSegments with that definition id and execution id and inspect items[0].logicalID, items[0].checksum.hash and items[0].outputS3Configuration.s3Key.
Cause 2: replay fixture mgn-network-migration-mapper-segment-review and compare step task#12 - after the mapping run completes, call UpdateNetworkMigrationMapperSegment for one segmentID with a scopeTags map, then POST /network-migration/ListNetworkMigrationMapperSegments for the same definition/execution: items[0].scopeTags is absent and items[0].outputS3Configuration.s3Key lacks the 'mapper/<jobID>/<logicalID>.json' tail.
