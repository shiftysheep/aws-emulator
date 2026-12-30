Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__dynamodb.partiql-batch-duplicate-insert-rejected-and-trail-record-redacts-values
Issue-Key: cloudtrail__dynamodb.partiql-batch-duplicate-insert-rejected-and-trail-record-redacts-values|run#37|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__dynamodb: DynamoDB item-level data-event records delivered to the trail bucket cannot be joined to the calls that produced them — no delivered record carries the PutItem or BatchExecuteStatement response's request id

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchExecuteStatement

## Description
Cause 1 of 1: the DynamoDB data-event records a trail writes to its S3 bucket do not key to the originating calls by `requestID`.

AWS: recorded behavior only. With a trail whose AdvancedEventSelectors name eventCategory=Data, resources.type=AWS::DynamoDB::Table and resources.ARN=<the table's ARN>, every item-level call on that table is delivered as a record inside a gzipped log file under AWSLogs/<account>/CloudTrail/<region>/, and each record's `requestID` is the request id the call's own response carried (for DynamoDB a 52-character upper-case alphanumeric id, which is how a consumer joins a log record to a call). The batch record is `eventName: BatchExecuteStatement`, `eventCategory: Data`, with each statement rendered with its non-key values replaced by the fixed token `***(Redacted)` (the statement text itself, the table name and the key literal are kept; only the submitted attribute values are redacted), and the PutItem record names `requestParameters.key` and lists `requestParameters.items` attribute names while carrying none of their values.

Emulator: records are delivered — the run collected 4 record(s) from 4 log file(s) inside the window — but none of them is keyed by the request id of either the PutItem response or the BatchExecuteStatement response, so no attempt ever had both of its records available and the redaction/parameter assertions were never reachable (`AssertionError: no attempt's PutItem and BatchExecuteStatement records were both delivered in 5s; 4 record(s) from 4 file(s) arrived`). Hypothesis: the `requestID` the emulator writes into a delivered data-event record is not the x-amz-request-id/x-amzn-RequestId the corresponding API response returned (alternatively, PutItem and BatchExecuteStatement item-level calls are not among the data events the emulator delivers, while other item calls on the same table are).

Why: every consumer of CloudTrail log files correlates a record with the API call by `requestID` — incident review, data-access audit and the account's own tooling. Against the emulator a delivered record can never be attributed to the call that caused it, and the PartiQL value-redaction guarantee (that submitted attribute values never appear in a log file) cannot be observed at all.

Fix: the trail's data-event delivery path for DynamoDB item-level calls — the record rendering that must carry the call's own request id in `requestID`, and the PartiQL statement redaction that replaces non-key values with `***(Redacted)`.

Traces: cloudtrail__dynamodb.partiql-batch-duplicate-insert-rejected-and-trail-record-redacts-values (the DynamoDB arm of this check held: the batch's UPDATE was accepted, its INSERT on an existing key was refused with DuplicateItem / "Duplicate primary key exists in table", the updated item kept the UPDATE's value and the collided item was untouched; only the trail-record join failed).

## Evidence
Verdict mismatch. Detail: `AssertionError: no attempt's PutItem and BatchExecuteStatement records were both delivered in 5s; 4 record(s) from 4 file(s) arrived`, raised after the check read every .json.gz object under AWSLogs/<account>/CloudTrail/<region>/ and indexed each record by its `requestID`.

Expected: a record whose `requestID` equals the PutItem response's RequestId and a record whose `requestID` equals the BatchExecuteStatement response's RequestId, the latter with eventName `BatchExecuteStatement`, eventCategory `Data` and statements rendered as `UPDATE "<table>" SET memo = ***(Redacted) WHERE pk = '<key>'` and `INSERT INTO "<table>" VALUE {'pk': '<key>', 'memo': ***(Redacted)}`.
Actual: four records arrived from four log files and none of them was keyed by either response's request id.

## Steps to Reproduce
1. Create a DynamoDB table with a single HASH key `pk` and an S3 bucket with the CloudTrail delivery policy.
2. Create a trail on that bucket, PutEventSelectors with one AdvancedEventSelector {eventCategory=Data, resources.type=AWS::DynamoDB::Table, resources.ARN=<table ARN>}, then StartLogging.
3. PutItem an item, PutItem a second item, then BatchExecuteStatement with an UPDATE of the first and an INSERT colliding with the second; keep each response's ResponseMetadata.RequestId.
4. List and read the gzipped log files under AWSLogs/<account>/CloudTrail/<region>/ and index every record by its `requestID`.
5. AWS yields a record for each call keyed by that call's request id; the emulator yields records none of which key to the PutItem or BatchExecuteStatement request ids.
