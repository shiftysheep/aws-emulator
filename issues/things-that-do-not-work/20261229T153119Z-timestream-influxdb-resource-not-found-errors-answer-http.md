Issue-Source: trace-sweep-divergence
Issue-Trace: timestream-influxdb-create-db-backup-tag-key-length-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: timestream-influxdb-create-db-backup-tag-key-length-refused timestream-influxdb-create-db-backup-tag-value-length-bound timestream-influxdb-db-cluster-operations-unknown-cluster timestream-influxdb-unknown-db-cluster-reads-and-update timestream-influxdb-delete-db-instance-identifier-length-bounds timestream-influxdb-delete-db-instance-identifier-pattern timestream-influxdb-get-db-parameter-group-identifier-charset timestream-influxdb-get-db-parameter-group-identifier-length-bounds timestream-influxdb-list-tags-for-resource-arn-length-bounds timestream-influxdb-list-tags-for-resource-arn-resource-type-token timestream-influxdb-restore-from-db-backup-deployment-type-enum
Issue-Shape-Id: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Key: timestream-influxdb|CreateDbBackup|4xx->4xx|$.message
Issue-Key: timestream-influxdb|CreateDbBackup|4xx->4xx|status
Issue-Key: timestream-influxdb|GetDbCluster|4xx->4xx|$.message
Issue-Key: timestream-influxdb|GetDbCluster|4xx->4xx|status
Issue-Key: timestream-influxdb|DeleteDbInstance|4xx->4xx|status
Issue-Key: timestream-influxdb|GetDbParameterGroup|4xx->4xx|status
Issue-Key: timestream-influxdb|ListTagsForResource|4xx->4xx|$.__type
Issue-Key: timestream-influxdb|ListTagsForResource|4xx->4xx|$.message
Issue-Key: timestream-influxdb|ListTagsForResource|4xx->4xx|status
Issue-Key: timestream-influxdb|ListTagsForResource|4xx->4xx|$.resourceArn
Issue-Key: timestream-influxdb|RestoreFromDbBackup|4xx->4xx|$.message
Issue-Key: timestream-influxdb|RestoreFromDbBackup|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Trace-Services: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# timestream-influxdb: resource-not-found errors answer HTTP 404 instead of 400 and diverge in message and body

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDbCluster

## Description
This bundle carries 7 causes. Every one of them is the same root fault seen through a different operation: when a Timestream for InfluxDB request names a resource that does not exist (or an ARN the service rejects as un-resolvable), the emulator replies with HTTP 404 and its own not-found wording, while the recorded AWS wire replies with HTTP 400, AWS's own message text, and — for ListTagsForResource — a body member the emulator omits entirely. Note that the Smithy model pins ResourceNotFoundException to @httpError(404), but the recorded AWS wire for this service consistently serves these errors with status 400; the recording is the wire requirement here. The ResourceNotFoundException shape in the model additionally has `message`, `resourceId` and `resourceType` as REQUIRED members, so the body must always carry the resource identity, not just a sentence.

Cause 1 of 7: CreateDbBackup against an unknown dbResourceId.
AWS: Smithy: CreateDbBackup.dbResourceId is a required DbResourceId (@length 3..64, @pattern ^[a-zA-Z0-9]+$); common error ResourceNotFoundException. Recorded behavior: status 400 with message 'DB Resource with identifier <dbResourceId> does not exist'. Fixed text: 'DB Resource with identifier ' and ' does not exist'; the variable part is the dbResourceId copied verbatim from the request.
Emulator: status 404, message 'DB resource <dbResourceId> not found' — different status and different fixed text ('DB resource ... not found' instead of 'DB Resource with identifier ... does not exist').
Why: a client that branches on HTTP status (4xx-to-retry policies, API-gateway style proxies, anything mapping 404 to 'absent' vs 400 to 'bad request') takes the wrong branch, and any client asserting on AWS's message text fails.
Fix: the CreateDbBackup handler's resource-lookup path and the service's ResourceNotFoundException serializer (status selection and message template).
Traces: timestream-influxdb-create-db-backup-tag-key-length-refused#task#2; also timestream-influxdb-create-db-backup-tag-value-length-bound#task#2.

Cause 2 of 7: GetDbCluster (and the unknown-cluster read/update path) against an unknown dbClusterId.
AWS: Smithy: GetDbCluster.dbClusterId required DbClusterId (@length 3..64, @pattern ^[a-zA-Z0-9]+$); common error ResourceNotFoundException. Recorded behavior: status 400 with message 'The DB cluster with cluster id does not exist'. Fixed text as quoted; the recording shows no interpolated id in this message.
Emulator: status 404, message 'DB cluster <id> not found'.
Why: same status/branching breakage, plus the message shape differs so cluster-absence detection by message fails.
Fix: the GetDbCluster handler's cluster lookup and the shared not-found error construction.
Traces: timestream-influxdb-db-cluster-operations-unknown-cluster#task#1; also timestream-influxdb-unknown-db-cluster-reads-and-update#task#1.

Cause 3 of 7: DeleteDbInstance against an identifier that is syntactically legal but names no instance.
AWS: Smithy: DeleteDbInstance.identifier required DbInstanceIdentifier (@length 3..64, @pattern ^[a-zA-Z0-9]+$); common error ResourceNotFoundException. Recorded behavior: status 400. The message the emulator produced already matches AWS; only the status diverges.
Emulator: status 404 with an otherwise-correct body.
Why: the status alone misroutes status-based error handling even though the payload reads correctly.
Fix: the status assigned to ResourceNotFoundException in the DeleteDbInstance handler / the shared error-to-status mapping.
Traces: timestream-influxdb-delete-db-instance-identifier-length-bounds#task#3, #task#4; timestream-influxdb-delete-db-instance-identifier-pattern#task#2.

Cause 4 of 7: GetDbParameterGroup against an identifier that names no parameter group.
AWS: Smithy: GetDbParameterGroup.identifier required DbParameterGroupIdentifier (@length 3..64, @pattern ^[a-zA-Z0-9]+$); common error ResourceNotFoundException. Recorded behavior: status 400, message as the emulator already renders it.
Emulator: status 404.
Why: as cause 3 — status-based handling diverges.
Fix: the same error-to-status mapping, reached from the GetDbParameterGroup handler.
Traces: timestream-influxdb-get-db-parameter-group-identifier-charset#task#3; timestream-influxdb-get-db-parameter-group-identifier-length-bounds#task#2, #task#3.

Cause 5 of 7: ListTagsForResource with an ARN the service will not resolve is a VALIDATION failure, not a not-found.
AWS: Smithy: ListTagsForResourceRequest.resourceArn required Arn, @length 1..1011, @pattern ^arn:aws[a-z\\-]*:timestream\\-influxdb:[a-z0-9\\-]+:[0-9]{12}:(db\\-instance|db\\-cluster|db\\-parameter\\-group|db\\-backup)/[a-zA-Z0-9]{3,64}$. Recorded behavior: status 400, __type 'com.amazon.coral.validate#ValidationException', message 'The provided resource ARN is invalid.' (entirely fixed text, no interpolated values).
Emulator: status 404, __type 'ResourceNotFoundException', message 'Resource cannot be found.'
Why: the SDK raises the wrong exception class — a caller catching ValidationException to report a malformed ARN instead sees a ResourceNotFound and treats a bad ARN as a deleted resource.
Fix: ListTagsForResource input validation — the ARN check must run and raise ValidationException before any resource lookup.
Traces: timestream-influxdb-list-tags-for-resource-arn-length-bounds#task#2.

Cause 6 of 7: ListTagsForResource not-found body drops the resourceArn member.
AWS: Smithy: ResourceNotFoundException requires message, resourceId and resourceType; the recorded response for a well-formed ARN whose resource-type token does not resolve is status 400 and the body echoes '$.resourceArn' with the ARN taken verbatim from the request.
Emulator: status 404 and no resourceArn member at all (__type and message matched).
Why: a client reading the faulting ARN back out of the error body gets null, so it cannot report or retry against the resource it asked about.
Fix: the ListTagsForResource error serializer (populate the resource identity members) plus the status mapping.
Traces: timestream-influxdb-list-tags-for-resource-arn-resource-type-token#task#3, #task#4.

Cause 7 of 7: RestoreFromDbBackup against an unknown dbBackupId.
AWS: Smithy: RestoreFromDbBackup.dbBackupId required DbBackupId (@length 3..64, @pattern ^[a-zA-Z0-9]+$); common error ResourceNotFoundException. Recorded behavior: status 400 with message 'DbBackup <dbBackupId> not found for account <accountId>'. Fixed text: 'DbBackup ', ' not found for account '; the variables are the request's dbBackupId and the caller's 12-digit account id.
Emulator: status 404, message 'DB backup <id> not found' — the account clause is missing and the resource noun is spelled differently.
Why: the error omits the account scope AWS reports, so a cross-account restore mistake is indistinguishable from a genuinely deleted backup.
Fix: the RestoreFromDbBackup handler's backup lookup and its not-found message template (must interpolate the request account id from state/credentials).
Traces: timestream-influxdb-restore-from-db-backup-deployment-type-enum#task#3.

None of these are covered by the three open timestream-influxdb issues (the TagResource 501 stub issue, the CloudFormation resource-type issue, and the InfluxDB v2 /api/v2/query 501 issue): all seven operations here are implemented and answering, they answer wrongly.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). Per cause — expected (recorded AWS) vs actual (emulator):
1. CreateDbBackup, timestream-influxdb-create-db-backup-tag-key-length-refused#task#2: expected 400 / 'DB Resource with identifier sim2reale5064049e5d431ee does not exist'; actual 404 / 'DB resource sim2reale5064049e5d431ee not found' (2 steps in cluster).
2. GetDbCluster, timestream-influxdb-db-cluster-operations-unknown-cluster#task#1: expected 400 / 'The DB cluster with cluster id does not exist'; actual 404 / 'DB cluster sim2real841d198731c6 not found' (2 steps).
3. DeleteDbInstance, timestream-influxdb-delete-db-instance-identifier-length-bounds#task#3: expected 400, actual 404 (status only; 3 steps).
4. GetDbParameterGroup, timestream-influxdb-get-db-parameter-group-identifier-charset#task#3: expected 400, actual 404 (status only; 3 steps).
5. ListTagsForResource, timestream-influxdb-list-tags-for-resource-arn-length-bounds#task#2: expected 400 / __type 'com.amazon.coral.validate#ValidationException' / 'The provided resource ARN is invalid.'; actual 404 / 'ResourceNotFoundException' / 'Resource cannot be found.'
6. ListTagsForResource, timestream-influxdb-list-tags-for-resource-arn-resource-type-token#task#3: expected 400 with $.resourceArn = 'arn:aws:timestream-influxdb:us-west-2:000000000000:db-instance/sim2realprobee0245689f1a1'; actual 404 with $.resourceArn absent (2 steps).
7. RestoreFromDbBackup, timestream-influxdb-restore-from-db-backup-deployment-type-enum#task#3: expected 400 / 'DbBackup sim2realprobe981e56f2bd5c not found for account 000000000000'; actual 404 / 'DB backup sim2realprobe981e56f2bd5c not found'.
The identifiers, ARNs and account id above are this recording's values filling the message templates; the requirement is the template, not the literal.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and read the timestream-influxdb divergences.
3. Or by hand against the data listener, signing awsJson1_0 for target AmazonTimestreamInfluxDB:
   a. CreateDbBackup with a dbResourceId that was never created -> observe 404 'DB resource ... not found' instead of 400 'DB Resource with identifier ... does not exist'.
   b. GetDbCluster with an unknown dbClusterId -> 404 instead of 400 'The DB cluster with cluster id does not exist'.
   c. DeleteDbInstance / GetDbParameterGroup with a well-formed but unknown identifier -> 404 instead of 400.
   d. ListTagsForResource with an ARN that fails the Arn pattern -> 404 ResourceNotFoundException 'Resource cannot be found.' instead of 400 ValidationException 'The provided resource ARN is invalid.'
   e. ListTagsForResource with a well-formed ARN whose resource-type token does not resolve -> body omits resourceArn and status is 404 instead of 400.
   f. RestoreFromDbBackup with an unknown dbBackupId -> 404 'DB backup ... not found' instead of 400 'DbBackup ... not found for account <accountId>'.
