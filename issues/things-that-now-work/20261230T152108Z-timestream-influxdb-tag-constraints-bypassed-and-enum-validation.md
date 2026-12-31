Issue-Source: trace-sweep-divergence
Issue-Trace: timestream-influxdb-create-db-backup-tag-key-length-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: timestream-influxdb-create-db-backup-tag-key-length-refused timestream-influxdb-create-db-backup-tag-value-length-bound timestream-influxdb-restore-from-db-backup-deployment-type-enum
Issue-Shape-Id: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Key: timestream-influxdb|CreateDbBackup|4xx->4xx|$.message
Issue-Key: timestream-influxdb|RestoreFromDbBackup|4xx->4xx|$.message
Issue-Related: 20261229T153119Z-timestream-influxdb-input-validation-raises-the-wrong-exception.md
Issue-Finder-Service: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Trace-Services: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Commit: 620c4d11b5fe5370f90d79c45cd6d9d52dbf0b0d

# timestream-influxdb: tag constraints bypassed and enum validation message mis-worded on backup operations

> _Note: this issue was identified against the code base at commit `620c4d11b5fe5370f90d79c45cd6d9d52dbf0b0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDbBackup

## Description
This bundle carries 2 causes, both in the emulator's request-validation layer for Timestream for InfluxDB (service AmazonTimestreamInfluxDB, awsJson1_0): tag constraints that are never evaluated because resource resolution runs first, and an enum constraint message whose clause shape and value order do not match AWS's.

NOTE ON OVERLAP: the open issue 20261229T153119Z-timestream-influxdb-input-validation-raises-the-wrong-exception.md describes related validation faults, but the replay reports BOTH causes below as unowned by it — its recorded Issue-Keys do not cover them. Cause 1 in particular has drifted away from what that issue recorded (it recorded HTTP 404 / 'DB resource <id> not found'; the emulator now answers HTTP 400 / 'DB Resource with identifier <id> does not exist'), and that issue carries no Issue-Key for RestoreFromDbBackup at all. Both must be closed on their own replay keys.

Cause 1 of 2: CreateDbBackup resolves dbResourceId before it validates `tags`, so BOTH an over-long tag key and an over-long tag value are reported as a missing resource instead of as a tag constraint violation.
AWS: Smithy: CreateDbBackup.tags targets RequestTagMap (@length 1..200); its key TagKey is @length 1..128 and its value TagValue is @length 0..256. Recorded behavior: status 400, __type 'com.amazon.coral.service#InvalidParameterValueException', message 'Invalid Tag Key' for a key over 128 characters and 'Invalid Tag Value' for a value over 256 characters. Those messages are wholly FIXED text — AWS interpolates neither the offending key/value nor the member name. AWS evaluates tag constraints BEFORE it resolves dbResourceId, so a malformed tag is reported even when the named DB resource does not exist.
Emulator: status 400 with __type 'ResourceNotFoundException' and message 'DB Resource with identifier <dbResourceId> does not exist' — the tag map is never examined. Two separate defects compound here: (a) the tag constraint check is ordered after (or is missing from) resource lookup, and (b) the not-found error itself is serialized with HTTP 400 while the model declares ResourceNotFoundException with @httpError 404, so even the fallback answer has the wrong status. The fixed text of AWS's not-found message and the 404 status are the requirement; '<dbResourceId>' is the variable part taken from the request.
Why: a client that sent an invalid tag is told its resource is missing. It will go create or re-look-up the resource and resend the same invalid tags indefinitely, never learning the tag is at fault; and because the error class is ResourceNotFoundException rather than InvalidParameterValueException, tag-specific error handling and retry policies in the SDK never fire. The 400-on-a-404-error part additionally breaks any client that branches on HTTP status.
Fix: CreateDbBackup's input validation in its handler — evaluate RequestTagMap key/value length constraints before the dbResourceId state lookup, and raise InvalidParameterValueException with AWS's fixed wording; separately, the error serializer must emit ResourceNotFoundException with status 404.
Traces: timestream-influxdb-create-db-backup-tag-key-length-refused#task#1 (representative), timestream-influxdb-create-db-backup-tag-value-length-bound#task#1.

Cause 2 of 2: RestoreFromDbBackup reports an out-of-set enum with the generic constraint framing and in model-declaration order instead of AWS's enum clause and recorded order.
AWS: Smithy: RestoreFromDbBackup.deploymentType targets ResourceDeploymentType, modelled values [SINGLE_AZ, WITH_MULTIAZ_STANDBY, MULTI_NODE_READ_REPLICAS]; error ValidationException (@httpError 400). Recorded behavior: status 400 and message '1 validation error(s) detected: Member deploymentType must satisfy enum value set: [SINGLE_AZ, MULTI_NODE_READ_REPLICAS, WITH_MULTIAZ_STANDBY]'. The FIXED text is the 'N validation error(s) detected: ' prefix and the clause template 'Member <memberName> must satisfy enum value set: [<values>]' — AWS does NOT wrap an enum failure in the "Value at '<member>' failed to satisfy constraint:" framing it uses for length/pattern constraints. The VARIABLE parts are the member name, taken from the request's offending member, and the enum value set, taken from the model. Recorded behavior only for the value ORDER, which the recording emits as SINGLE_AZ, MULTI_NODE_READ_REPLICAS, WITH_MULTIAZ_STANDBY rather than the model's declaration order.
Emulator: status 400 (correct) but message "1 validation error(s) detected: Value at 'deploymentType' failed to satisfy constraint: Member must satisfy enum value set: [SINGLE_AZ, WITH_MULTIAZ_STANDBY, MULTI_NODE_READ_REPLICAS]" — the generic 'Value at ... failed to satisfy constraint' framing, and the values in model-declaration order.
Why: a caller that reads the accepted values out of the error text, or that matches the clause to identify which member failed, sees a differently-worded sentence naming the member in a different position and the value set in a different order. Message-driven remediation, SDK error-parsing helpers and golden-output tests all diverge from AWS.
Fix: the shared validation-message serializer's enum clause (emit 'Member <name> must satisfy enum value set: [...]' and the recorded value order) as reached from RestoreFromDbBackup's input validation.
Traces: timestream-influxdb-restore-from-db-backup-deployment-type-enum#task#1, timestream-influxdb-restore-from-db-backup-deployment-type-enum#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200, data listener accepting). Expected = recorded AWS, actual = emulator.

Cause 1 - CreateDbBackup, fixture timestream-influxdb-create-db-backup-tag-key-length-refused, step task#1 (cluster also covers timestream-influxdb-create-db-backup-tag-value-length-bound#task#1):
  expected: status 400, $.__type = 'com.amazon.coral.service#InvalidParameterValueException', $.message = 'Invalid Tag Key' (and 'Invalid Tag Value' for the tag-value fixture)
  actual:   status 400, $.__type = 'ResourceNotFoundException', $.message = 'DB Resource with identifier <dbResourceId> does not exist'
  Replay detail verbatim: "$.__type: value_mismatch (expected 'com.amazon.coral.service#InvalidParameterValueException', got 'ResourceNotFoundException')" / "$.message: value_mismatch (expected 'Invalid Tag Key', got 'DB Resource with identifier sim2realed95141a5b1327c7 does not exist')". The identifier 'sim2realed95141a5b1327c7' is this run's generated resource id filling the template, not a requirement. The model declares ResourceNotFoundException @httpError 404, so the emulator's 400 on that error is itself wrong.

Cause 2 - RestoreFromDbBackup, fixture timestream-influxdb-restore-from-db-backup-deployment-type-enum, steps task#1 and task#2:
  expected: status 400, $.message = '1 validation error(s) detected: Member deploymentType must satisfy enum value set: [SINGLE_AZ, MULTI_NODE_READ_REPLICAS, WITH_MULTIAZ_STANDBY]'
  actual:   status 400, $.message = "1 validation error(s) detected: Value at 'deploymentType' failed to satisfy constraint: Member must satisfy enum value set: [SINGLE_AZ, WITH_MULTIAZ_STANDBY, MULTI_NODE_READ_REPLICAS]"
  Divergence key: service=timestream-influxdb|RestoreFromDbBackup|status=400->400|keys=$.message.

Neither cluster was reported with a stub_path or an owned_by, so neither is covered by an existing filed issue.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. Call replay_wire_corpus() and read the timestream-influxdb divergences for CreateDbBackup and RestoreFromDbBackup.
3. By hand, awsJson1_0 POSTs against the data listener with X-Amz-Target AmazonTimestreamInfluxDB.<Operation>:
   a. CreateDbBackup with a valid name, any dbResourceId (existing or not) and tags containing a key longer than 128 characters -> expect 400 with __type 'com.amazon.coral.service#InvalidParameterValueException' and message 'Invalid Tag Key'; observe 400 with __type 'ResourceNotFoundException' and 'DB Resource with identifier <id> does not exist'.
   b. Same request with a tag value longer than 256 characters -> expect 400 InvalidParameterValueException 'Invalid Tag Value'; observe the same ResourceNotFoundException.
   c. CreateDbBackup naming a dbResourceId that genuinely does not exist, with valid tags -> confirm the not-found answer carries HTTP 404 per ResourceNotFoundException @httpError, not 400.
   d. RestoreFromDbBackup with a valid dbBackupId and deploymentType set to a value outside [SINGLE_AZ, WITH_MULTIAZ_STANDBY, MULTI_NODE_READ_REPLICAS] -> compare the clause framing ('Member deploymentType must satisfy enum value set:' vs "Value at 'deploymentType' failed to satisfy constraint: Member must satisfy enum value set:") and the value order.
