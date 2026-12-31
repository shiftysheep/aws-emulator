Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-mapper-segments-listed-after-mapping
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-mapper-segments-listed-after-mapping mgn-network-migration-mapper-segment-review
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*].logicalID
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*].outputS3Configuration.s3Key
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 613fad62cc3f76c4c75b9296efdd193b9cbac929

# mgn ListNetworkMigrationMapperSegments reports a logicalID the recorded segment does not carry, and the artifact key inherits it

## Resolution (the one cause DECLINED: a per-run, server-generated identifier)

Cause 1 of 1 is DECLINED and no response changed. The TEXT of a mapper segment's `logicalID`
is a value the service generates per run, so no rule reproduces it and fitting one recording's
value is not a fix:

* For the same segment the corpus asserts `name` and `description` literally — both derived
  from the mapped construct — while `segmentID`, `checksum.hash`, `outputS3Configuration.s3Key`
  and `logicalID` are shape-only. An identifier derived from the construct would be as
  reproducible as the name beside it and would have been asserted with it.
* The "kind stem + place" form this report reads out of the one literally-asserted key
  (`mgn-network-migration-mapper-segment-review#task#12`) is not evidence of the recorded
  text: that expected string carries the emulator's OWN minted definition/execution/job ids,
  and the step passes today while the emulator reports a construct-derived identifier, so the
  identifier slot is substituted there as the ids are.
* That form was implemented and replayed: the verdict was byte-identical, and the same text is
  recorded as failing this identical shape assertion in 20261226T205245Z. Both candidate forms
  fail it.

What the emulator must keep is therefore the identifier's FORM and its invariants, and that is
what this resolution pins instead, in
`services/service-com-amazonaws-mgn-applicationmigrationservice/tests/all/network_migration_mapper_segment_logical_ids.rs`:
a mapping run assigns every segment it translates one identifier of the modelled `LogicalID`
form, distinct within the run, unchanged by later reads, and carried as the object name of the
segment's artifact key — with the object fetched back out of Amazon S3 at the location the
listing reports. The replay of this issue's two units still diverges on both keys, which are
the declined cause (the key diverges only through the identifier it embeds; its LAYOUT is
proven by the literally-asserted `#task#12` step, which passes).

> _Note: this issue was identified against the code base at commit `613fad62cc3f76c4c75b9296efdd193b9cbac929`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkMigrationMapperSegments

## Description
A listing taken after a mapping run completes answers HTTP 200 with the right number of items and the right name/description/segmentType/checksum per item, but the segment's own logical identifier is composed by the emulator rather than being the identifier the recorded service assigns the translated segment - and because the artifact key is composed from that identifier, the reported artifact location diverges with it. 1 cause, surfacing on two members of the same response.

Cause 1 of 1: items[].logicalID is minted from the source construct's name instead of the segment's recorded logical identifier, and items[].outputS3Configuration.s3Key embeds the wrong value (fixture mgn-mapper-segments-listed-after-mapping, step task#8; the same cluster also at mgn-network-migration-mapper-segment-review#task#7).
AWS: Smithy: ListNetworkMigrationMapperSegments -> 200 on POST /network-migration/ListNetworkMigrationMapperSegments, output items -> NetworkMigrationMapperSegmentsList of com.amazonaws.mgn#NetworkMigrationMapperSegment; logicalID -> LogicalID (@length 1..255, @pattern ^[a-zA-Z][a-zA-Z0-9-]*$), documented as "The logical identifier for the segment in the infrastructure code"; outputS3Configuration -> S3Configuration{s3Bucket, s3BucketOwner, s3Key: S3KeyName @pattern ^[^\x00]{1,1024}$}. The model states no composition rule for either value, so for the composition this is recorded behavior only: the recording asserts the SHAPE of items[0].logicalID and items[0].outputS3Configuration.s3Key (both reported as '<shaped-not-asserted>'), i.e. the identifier and location a real run of this flow produces for that segment, and the emulator's values are not of that shape. The one recorded key this corpus asserts literally (mgn-network-migration-mapper-segment-review#task#12) shows the key layout '<networkMigrationDefinitionID>/<networkMigrationExecutionID>/mapper/<jobID>/<logicalID>.json' - fixed parts the literal 'mapper' component and the '.json' suffix, variable parts the definition id, execution id, mapping job id and the segment's own logicalID - and in that recording the logicalID component is the segment kind's stem joined to the segment's 1-based place by the one separator the LogicalID form admits ('Workload-1'); the particular stem and ordinal are that run's values, the requirement is that the listing reports the identifier the run assigned the segment, in that form, and composes the key from it. Status 200 in the recording, no error code involved.
Emulator: answers 200 but fails the shape assertion on both members: logicalID is 'dvs-edge1' - the words of the SOURCE EXPORT OBJECT's name, lower-cased and hyphen-joined, with the segment's place appended with no separator before it - and outputS3Configuration.s3Key is '<definitionID>/<executionID>/mapper/<jobID>/dvs-edge1.json', i.e. the correct layout carrying that same wrong identifier as its object name. Hypothesis: the identifier is derived from the construct name the run read out of the source export rather than from the logical name the mapping stage assigns the translated grouping, so every value composed from it (the artifact key here, and anything a client keys infrastructure code off) carries a source-side name instead.
Why: logicalID is what a client keys generated infrastructure code off and what it composes the segment artifact's location from; a client that reads the listing to name its generated construct, or to fetch '<definition>/<execution>/mapper/<job>/<logicalID>.json' from the output bucket, gets an identifier AWS never assigned, so generated stacks are named differently from the real service's and any location composed against a real run's convention resolves to no object.
Fix: the mapper-segment state - the segment logicalID assignment made when a mapping run records its translated segments (mapper_segment_logical_id and its use in translated_mapper_segments); the artifact-key composition and the listing handler only read that value, so they need no change beyond inheriting the corrected identifier.
Traces: mgn-mapper-segments-listed-after-mapping#task#8, mgn-network-migration-mapper-segment-review#task#7.

No open issue owns this cause: the replay reported owned_by empty for the cluster, and the two issues that previously named this operation are both RESOLVED - 20261216T170810Z (the unimplemented stub) and 20261226T205245Z (wrong artifact key, truncated checksum hash, dropped scopeTags). That resolved work fixed the key layout, the checksum width and scopeTags (none of them diverge now) and changed logicalID from the stem-and-place form to the construct-name fold reported here, which still fails the same shape assertion; a resolved issue does not cover a failure that still replays. The other open mgn issues concern InitializeService (20261022T132055Z, 20261227T023253Z), the account-initialization gate (20261023T003710Z, 20261219T192130Z, 20261227T021038Z), 204 Content-Length on tag responses (20261104T100723Z), ListImportFileEnrichments (20261228T130403Z) and CloudFormation MGN resource types (20261217T084252Z).

## Evidence
Replay cluster service=mgn|ListNetworkMigrationMapperSegments|status=200->200|keys=$.items[0].logicalID,$.items[0].outputS3Configuration.s3Key (affected_count 2: mgn-mapper-segments-listed-after-mapping#task#8, mgn-network-migration-mapper-segment-review#task#7).
Expected HTTP 200 / actual HTTP 200; body diverges:
  $.items[0].logicalID: value_mismatch (expected '<shaped-not-asserted>', got 'dvs-edge1')
  $.items[0].outputS3Configuration.s3Key: value_mismatch (expected '<shaped-not-asserted>', got 'nmd-4f25bb730eb58e090/2131b4e9-1880-db5d-0000-000000000001/mapper/aa50d15d-8a48-e835-0000-000000000003/dvs-edge1.json')
The definition id, execution id and job id inside that key are per-run values and are not the divergence; the diverging part is the object name 'dvs-edge1' - the segment's logicalID - which is also the diverging value of items[0].logicalID itself. The one literally-asserted recorded key in this corpus (mgn-network-migration-mapper-segment-review#task#12, from the now-resolved 20261226T205245Z) ends '/mapper/<jobID>/Workload-1.json', showing the recorded identifier form: kind stem + '-' + 1-based place; that run's stem and ordinal are its own values, the form and the fact the key is named after the reported logicalID are the requirement.
Source of the behavior (file/line citations, not a patch):
  services/service-com-amazonaws-mgn-applicationmigrationservice/src/state/network_migration_mapper_segments.rs:289-307 mapper_segment_logical_id lower-cases and hyphen-joins the words of the construct name and appends the place with no separator ('dvs' + '-' + 'edge' + '1').
  same file:405-426 source_construct_name takes that construct name from the last path segment of the source export object's S3 key, so the identifier is source-side.
  same file:683 translated_mapper_segments stores that value as the segment's logical_id at translation time.
  same file:442-451 mapper_segment_artifact_key composes '<definition>/<execution>/mapper/<job>/<logicalID>.json' from it, so the reported key inherits the wrong name.

## Steps to Reproduce
1. Replay fixture mgn-mapper-segments-listed-after-mapping against the emulator (trace set simparity-wire-aws-v1) and compare step task#8.
2. Create a network migration definition with source configurations, start the mapping run and let it reach a terminal status, then POST /network-migration/ListNetworkMigrationMapperSegments with that definition id and execution id.
3. In the 200 response inspect items[0].logicalID: it is the source export object's name folded to lower case with the segment's place appended ('dvs-edge1'), not the logical identifier the recorded run assigned the segment.
4. Inspect items[0].outputS3Configuration.s3Key: the layout is right but the object is named after that same wrong identifier ('.../mapper/<jobID>/dvs-edge1.json').
5. The same cluster reproduces at mgn-network-migration-mapper-segment-review#task#7.
