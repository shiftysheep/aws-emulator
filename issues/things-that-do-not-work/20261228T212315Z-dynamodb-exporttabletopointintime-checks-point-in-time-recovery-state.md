Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-export-filter-expression-value-map-key-length
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-export-filter-expression-value-map-key-length dynamodb-export-filter-value-map-key-length-bound
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|ExportTableToPointInTime|4xx->4xx|$.__type
Issue-Key: dynamodb|ExportTableToPointInTime|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8974c22e711ce80c8a17d9b3c05708742c3e3d21

# DynamoDB ExportTableToPointInTime checks point-in-time-recovery state before validating its request

> _Note: this issue was identified against the code base at commit `8974c22e711ce80c8a17d9b3c05708742c3e3d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportTableToPointInTime

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before submitting.

Cause 1 of 1: ExportTableToPointInTime whose FilterSpecification.ExpressionAttributeValues carries an over-long substitution-token key is answered with the table's point-in-time-recovery state instead of the request-validation refusal. Fixture dynamodb/dynamodb-export-filter-expression-value-map-key-length, step task#3 (cluster of 2 steps).

AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): ExportTableToPointInTime.FilterSpecification -> FilterSpecification, whose ExpressionAttributeValues targets ExpressionAttributeValueMap (the substitution-token map keyed by ':name'); PointInTimeRecoveryUnavailableException is a modelled client error (HTTP 400) documented as 'Point in time recovery has not yet been enabled for this source table.' The attribute-name size ceiling and the refusal wording are recorded behavior only. The recorded response is HTTP 400 with __type 'com.amazon.coral.validate#ValidationException' and the message 'Invalid Request: Attribute name is too large, must be less than 65536 bytes'. That message is ENTIRELY fixed text - the offending token is not echoed and the limit 65536 is the service's own constant, not a per-request value. What this pins is a PRECEDENCE rule: AWS validates the export request's shape (here, the length of an expression-attribute-value key) BEFORE it consults whether the source table has continuous backups / PITR enabled, so a malformed export request on a table without PITR is refused as a validation error, not as a PITR-state error.

Emulator: for the same request it answers HTTP 400 with __type 'com.amazonaws.dynamodb.v20120810#PointInTimeRecoveryUnavailableException' and the message "Point in time recovery is not enabled for table '<tableName>'" - i.e. it reaches the PITR state check first and never evaluates the filter specification at all. (In that message the fixed text is "Point in time recovery is not enabled for table '" and the closing apostrophe; the only variable part is the table name taken from the request's TableArn. The recorded value 'sim2real-probe-ddb-expmap-own-0a6dc885' is that run's table name filling the template, not part of the requirement.) Both the error CODE and the message diverge; the HTTP status 400 is already right.

Why: the error class is how a client decides what to do next. A caller that gets PointInTimeRecoveryUnavailableException concludes its request was fine and the table needs PITR turned on; it enables PITR, retries the same malformed export, and is refused again - now with a class it has already handled. Conversely, the ValidationException AWS returns tells it the filter it built is wrong, which is the actionable fact. Any client that branches on __type (SDK error-class dispatch, retry/classification middleware, or a test asserting on the modelled error) takes the wrong branch, and the validation-error message that names the real problem never reaches it.

Fix: the ExportTableToPointInTime handler in the dynamodb service crate - the request-validation stage (FilterSpecification / ExpressionAttributeNames / ExpressionAttributeValues key and expression checks) must run and short-circuit BEFORE the source table's PITR/continuous-backups state is consulted, so a request that fails validation is refused ValidationException regardless of PITR state. The PITR check itself is correct and must stay for well-formed requests.

Traces: dynamodb-export-filter-expression-value-map-key-length#task#3 (representative) and dynamodb-export-filter-value-map-key-length-bound#task#5 - both steps in the same cluster, both on a source table that has no PITR enabled, which is exactly what makes the precedence observable. The cluster carries no stub_path and no owned_by in the replay report; no open issue carries its replay key.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 11606 steps / 11402 passed (98.2%), 202 mismatched, 27 divergence clusters. dynamodb answers, so this is a fidelity defect and not a service that is down.

Cluster service=dynamodb|ExportTableToPointInTime|status=400->400|keys=$.__type,$.message, 2 affected steps, representative dynamodb-export-filter-expression-value-map-key-length#task#3:
  expected_status 400, actual_status 400
  $.__type: value_mismatch (expected 'com.amazon.coral.validate#ValidationException', got 'com.amazonaws.dynamodb.v20120810#PointInTimeRecoveryUnavailableException')
  $.message: value_mismatch (expected 'Invalid Request: Attribute name is too large, must be less than 65536 bytes', got "Point in time recovery is not enabled for table 'sim2real-probe-ddb-expmap-own-0a6dc885'")

Second member of the cluster: dynamodb-export-filter-value-map-key-length-bound#task#5, same expected/actual pair.

The status is already 400 in both; it is the error class and the message that diverge, and the emulator's class is the one it would return for ANY export against that table, which is what identifies this as an ordering defect rather than a wording defect.

Model used: ExportTableToPointInTime input (TableArn @required, S3Bucket @required, FilterSpecification -> FilterSpecification{FilterExpression, ProjectionExpression, KeyConditionExpression, ExpressionAttributeNames -> ExpressionAttributeNameMap, ExpressionAttributeValues -> ExpressionAttributeValueMap}); errors include PointInTimeRecoveryUnavailableException (client, httpError 400, doc 'Point in time recovery has not yet been enabled for this source table.'). The 65536-byte attribute-name ceiling and both message texts are taken from the recorded responses, not the model.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus simparity-wire-aws-v1.
1. CreateTable(TableName=<t>, BillingMode='PAY_PER_REQUEST', KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}]); wait for the table to be usable. Do NOT enable point-in-time recovery on it.
2. Call ExportTableToPointInTime(TableArn=<arn of t>, S3Bucket=<b>, FilterSpecification={'FilterExpression': 'pk = :v', 'ExpressionAttributeValues': {':' + 'a'*70000: {'S': 'x'}}}) - an expression-attribute-value key past the 65536-byte attribute-name ceiling.
3. Assert HTTP 400 (already correct), then assert __type == 'com.amazon.coral.validate#ValidationException' and Error.Message == 'Invalid Request: Attribute name is too large, must be less than 65536 bytes' exactly. The emulator instead answers __type 'com.amazonaws.dynamodb.v20120810#PointInTimeRecoveryUnavailableException' with "Point in time recovery is not enabled for table '<t>'".
4. Regression guard A: repeat step 2 with a WELL-FORMED FilterSpecification against the same PITR-disabled table - it must still be refused PointInTimeRecoveryUnavailableException with "Point in time recovery is not enabled for table '<t>'".
5. Regression guard B: enable PITR (UpdateContinuousBackups) and repeat step 2 with the over-long key - it must still be refused with the same ValidationException and message, confirming validation does not depend on PITR state in either direction.
6. Re-replay dynamodb-export-filter-expression-value-map-key-length#task#3 and dynamodb-export-filter-value-map-key-length-bound#task#5; both must pass before closing.
