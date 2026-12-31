Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.mapping-update-segment-scope-tags-over-forty-rejected
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn.mapping-update-segment-scope-tags-over-forty-rejected|_poll#33|AssertionError|raise AssertionError(f"{what} never settled; last read {value!r}")
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: e835224e49e40bc62c7870b754f1f934d1bc5e83

# mgn StartNetworkMigrationMappingUpdate never applies its segment updates: a SUCCEEDED job leaves the mapper segment's scopeTags absent and updatedAt unchanged

> _Note: this issue was identified against the code base at commit `e835224e49e40bc62c7870b754f1f934d1bc5e83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartNetworkMigrationMappingUpdate

## Description
Cause 1 of 1: a mapping update job that reports SUCCEEDED changes nothing about the segment it names, so the update is unobservable through ListNetworkMigrationMapperSegments.

AWS: Smithy (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): StartNetworkMigrationMappingUpdate (POST /network-migration/StartNetworkMigrationMappingUpdate, success 202, @idempotent) takes `segments` (StartNetworkMigrationMappingUpdateSegments, @length 0..100); each StartNetworkMigrationMappingUpdateSegment names a `segmentID` and an `operation` (SegmentOperation), whose `update` member (SegmentUpdateOperation) carries `name`, `description`, `targetAccount` and `scopeTags` (ScopeTagsMap, @length 0..40, @sensitive) described as "The updated scope tags for the segment". NetworkMigrationMapperSegment — the item shape of ListNetworkMigrationMapperSegments (POST /network-migration/ListNetworkMigrationMapperSegments, 200, paginated on items) — declares the matching `scopeTags` (ScopeTagsMap, @length 0..40) "Scope tags for the segment" plus `updatedAt` "The timestamp when the segment was last updated". The modeled contract is therefore: a mapping update whose job reaches a terminal SUCCEEDED status has applied the stated per-segment update, and a subsequent ListNetworkMigrationMapperSegments reports the segment with those scopeTags and a bumped updatedAt, with every other member (notably `name`) untouched. Recorded behavior confirms the write side is reachable: the same request with 41 scope tags (one past the @length max 40) is refused 400 BadRequestException "Invalid request body" and starts no job — the emulator already matches that refusal — and the 40-tag request is accepted with a jobID that goes on to report status SUCCEEDED in ListNetworkMigrationMappingUpdates.

Emulator: the 40-scope-tag update is accepted (202, well-formed jobID) and its job settles to SUCCEEDED, but the segment it names is never modified. ListNetworkMigrationMapperSegments keeps returning the segment with NO `scopeTags` member at all and with `updatedAt` still equal to `createdAt`, forever (the check polled for 60s). The handler services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/start_network_migration_mapping_update.rs records the job with its `constructs`/`segments` and moves the execution onto the mapping-update activity, but nothing ever folds a completed mapping-update job's segment operations into the mapper-segment projection that ListNetworkMigrationMapperSegments serializes (crate::state::TranslatedMapperSegment::to_shape via network_migration_mapper_segments_of).

Why: the mapping update is write-only. A client that tags segments for scoping and then reads them back — the normal edit/verify loop of the network-migration mapper, and anything that drives deployment or placement off scopeTags — sees a job it was told SUCCEEDED while the data it wrote is silently gone, and `updatedAt` gives it no way to notice. Any workflow that reads segments after an update loops or acts on stale scoping data.

Fix: the mapping-update application path in the mgn service crate — when a NetworkMigrationMappingUpdateJob reaches its terminal (non-running) instant, its per-segment SegmentUpdateOperation must be applied to the stored mapper segment (scopeTags, and likewise name/description/targetAccount when stated) and the segment's updatedAt advanced, so the projection ListNetworkMigrationMapperSegments serializes reflects it; the handler's state layer, not its validation, which already refuses 41 tags correctly.

Traces: behavioral check mgn.mapping-update-segment-scope-tags-over-forty-rejected (the 41-tag refusal and the SUCCEEDED 40-tag job both passed; the failure is the read-back).

No open mgn issue covers this: 20261228T224618Z-mgn-listnetworkmigrationmappersegments-reports-a-logicalid-the-recorded-segment.md concerns the segment's logicalID and artifact key values, not whether a mapping update is applied at all; 20261230T032020Z-mgn-request-validation-rejects-valid-input-and-misreports.md concerns ArchiveApplication/CreateNetworkMigrationDefinition/DeleteReplicationConfigurationTemplate error identity.

## Evidence
Behavioral check mgn.mapping-update-segment-scope-tags-over-forty-rejected, replayed against the emulator built from this checkout.

Steps that PASSED (so the defect is isolated): CreateNetworkMigrationDefinition -> one staged execution -> StartNetworkMigrationMapping (SKIP) ends SUCCEEDED -> exactly one WORKLOAD mapper segment; StartNetworkMigrationMappingUpdate with 41 scope tags on that segment is refused 400 BadRequestException "Invalid request body" and ListNetworkMigrationMappingUpdates stays empty; the same update with 40 scope tags returns a jobID whose ListNetworkMigrationMappingUpdates status reaches SUCCEEDED.

FAILING assertion: ListNetworkMigrationMapperSegments(networkMigrationDefinitionID, networkMigrationExecutionID) for that segmentID never reports scopeTags == {zone01: tier01, ... zone40: tier40}.
  expected item: the same segment with scopeTags = the 40 key/value pairs sent in the update and updatedAt > createdAt
  observed item (last read, after 60s of polling): {'jobID': ..., 'networkMigrationExecutionID': ..., 'networkMigrationDefinitionID': 'nmd-...', 'segmentID': ..., 'segmentType': 'WORKLOAD', 'name': '/dvs-west-10.81.16.16/28', 'description': 'Generated using: /dvs-west', 'logicalID': 'dvs-west1', 'checksum': {...}, 'outputS3Configuration': {...}, 'createdAt': <t>, 'updatedAt': <t>} — no 'scopeTags' member, and updatedAt identical to createdAt.
  harness message: AssertionError: the updated segment's scope tags never settled; last read [...]
(The ids, names, bucket and timestamps above are one run's values; the requirement is the presence of scopeTags equal to those submitted and an advanced updatedAt.)

Code: services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/start_network_migration_mapping_update.rs lines 341-371 insert the job and start the execution stage but apply no segment operation; services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/list_network_migration_mapper_segments.rs lines 248-287 serialize crate::state::TranslatedMapperSegment::to_shape(), which carries no applied update.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Create an S3 bucket, put an RVTools inventory zip (one VM on one port group) at estate/rvtools.zip.
3. mgn.CreateNetworkMigrationDefinition with sourceConfigurations=[{sourceEnvironment: VSPHERE, sourceS3Configuration: that object}], targetS3Configuration on the same bucket, targetNetwork={topology: ISOLATED_VPC, inboundCidr: 10.140.0.0/24}; take networkMigrationDefinitionID.
4. Poll ListNetworkMigrationExecutions for the one staged execution; take networkMigrationExecutionID.
5. StartNetworkMigrationMapping(securityGroupMappingStrategy=SKIP) and poll ListNetworkMigrationMappings until that job is SUCCEEDED; ListNetworkMigrationMapperSegments returns one segment — take its segmentID.
6. StartNetworkMigrationMappingUpdate(segments=[{segmentID, operation: {update: {scopeTags: 41 pairs}}}]) — expect and observe 400 BadRequestException "Invalid request body" and no job (this already matches).
7. StartNetworkMigrationMappingUpdate(segments=[{segmentID, operation: {update: {scopeTags: 40 pairs zone01..zone40}}}]); poll ListNetworkMigrationMappingUpdates(filters={jobIDs:[jobID]}) until SUCCEEDED.
8. Call ListNetworkMigrationMapperSegments for the same definition/execution: expect the segment to carry scopeTags equal to the 40 submitted pairs with updatedAt advanced and name unchanged; observe no scopeTags member and updatedAt == createdAt, indefinitely.
