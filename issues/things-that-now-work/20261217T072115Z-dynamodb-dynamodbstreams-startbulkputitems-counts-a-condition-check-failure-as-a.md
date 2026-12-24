Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__dynamodbstreams.bulk-put-items-record-failing-its-condition-writes-no-stream-record
Issue-Key: dynamodb__dynamodbstreams.bulk-put-items-record-failing-its-condition-writes-no-stream-record|run#29|AssertionError|assert outcome == ("COMPLETED", 0, 2), (
Issue-Finder-Service: com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# StartBulkPutItems counts a condition-check failure as a failed item, so the run settles COMPLETED_WITH_ERRORS instead of COMPLETED

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBulkOperation

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a bulk-put record whose ConditionExpression is not met is classified as a FAILED item, so the operation settles COMPLETED_WITH_ERRORS with a non-zero FailedItemCount, where AWS settles COMPLETED with FailedItemCount 0.

AWS: Smithy (dynamodb-20120810) states the rule in three places. BulkOperationStatus doc, COMPLETED: "The bulk operation finished without parsing or validation errors. Condition-check failures do not cause the operation to complete with errors." COMPLETED_WITH_ERRORS is reserved for the case where "DynamoDB couldn't process at least one input item because of a parsing or validation error". BulkOperationDescription.FailedItemCount doc: "The number of processed input items that failed because of parsing or validation errors. This count is included in ProcessedItemCount. Condition-check failures do not increase this count." BulkOperationDescription.ProcessedItemCount doc: "The number of input items that DynamoDB has processed. This count includes successful writes, parsing or validation failures, and condition-check failures." So for an input of N well-formed records of which some carry a ConditionExpression that the current item state does not satisfy, the settled description is BulkOperationStatus COMPLETED, FailedItemCount 0, ProcessedItemCount N, and no FailureCode (FailureCode doc: returned "only when BulkOperationStatus is FAILED or CANCELLED"). A skipped record writes nothing: the targeted item is left exactly as it was and no DynamoDB Streams record is emitted for it, while the record beside it in the same run whose condition IS met is written and streamed normally. (CONDITION_CHECK_FAILURE output is how the skipped records are reported, not FailedItemCount.)

Emulator: for a two-record input where one record's attribute_not_exists(pk) condition holds (a new key) and the other's does not (an existing key), DescribeBulkOperation settles with (BulkOperationStatus, FailedItemCount, ProcessedItemCount) = ('COMPLETED_WITH_ERRORS', 2, 2) and FailureCode None. Expected ('COMPLETED', 0, 2). ProcessedItemCount is right; the status and the failed count are not. Note the failed count is 2, i.e. EVERY record of the run is counted as failed even though at most one record's condition was unmet. Hypothesis: the worker both routes condition-check outcomes into the failure tally and attributes the run's failure tally to all records rather than to the records that actually failed — neither the model nor the recording states which, and the check stops at this assertion, so the downstream assertions (exactly three INSERT stream records — the pre-seeded item, the bulk record whose condition held, and a bounding write — with no record for the skipped key, and the skipped key still reading back unchanged) were never exercised and are not claimed either way.

Why: a client judges a bulk load by its terminal status and FailedItemCount. A load in which conditional records were deliberately skipped — the normal insert-only idiom, every record carrying attribute_not_exists on the key — is reported by the emulator as a load that hit parsing/validation errors with every item failed. Ingestion pipelines that branch on COMPLETED vs COMPLETED_WITH_ERRORS raise a false alarm, re-run a load that in fact succeeded (re-skipping and re-billing it), or go looking for an ERROR report describing failures that never happened; reconciliation that trusts FailedItemCount concludes nothing was written when the records that met their condition were written.

Fix: the status/counter accounting in the bulk-operations execution path of the dynamodb service crate — the per-record outcome classification of the StartBulkPutItems worker and the state it feeds to DescribeBulkOperation/ListBulkOperations. A record skipped because its ConditionExpression evaluated false must increment ProcessedItemCount only (and be reported through CONDITION_CHECK_FAILURE output), never FailedItemCount, and must not move the run off COMPLETED; only parsing/validation failures may do either, and a failure must be charged to the record that caused it rather than to the whole run.

Related but not covering this: open issue 20261209T085408Z-dynamodb-4-net-new-causes-bulk-operations-write.md covers the missing S3 output objects, the terminal-state cancel wording, the missing FailureCode on CANCELLED and the resource-policy hold. None of its replay keys is this check and none of its causes is the condition-check/failed-item classification.

Traces (failing check id): dynamodb__dynamodbstreams.bulk-put-items-record-failing-its-condition-writes-no-stream-record.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 42/47 passed; this failure is listed under the `### dynamodb__dynamodbstreams` heading and carries no owner (it is neither ALREADY FILED nor OWNED by an open issue).

check dynamodb__dynamodbstreams.bulk-put-items-record-failing-its-condition-writes-no-stream-record
  Setup: CreateBucket; CreateTable keyed pk (S), PAY_PER_REQUEST, StreamSpecification {StreamEnabled true, StreamViewType NEW_AND_OLD_IMAGES}; wait ACTIVE; PutItem {pk: "taken", n: 1}. One input object source/batch.json holding two DynamoDB-JSON lines, each with ConditionExpression "attribute_not_exists(pk)": {"Item": {"pk": {"S": "vacant"}, "n": {"N": "4"}}} (condition holds) and {"Item": {"pk": {"S": "taken"}, "n": {"N": "9"}}} (condition does not hold — the item was pre-seeded). StartBulkPutItems with InputS3Configuration {S3KeyPrefix "source/", InputFormat DYNAMODB_JSON} and OutputS3Configuration {S3KeyPrefix "report", OutputType ["ERROR", "CONDITION_CHECK_FAILURE"]}. The ARN shape and the stream ARN shape both passed; every call answered 200.
  Poll DescribeBulkOperation to a terminal status.
    expected (BulkOperationStatus, FailedItemCount, ProcessedItemCount) == ('COMPLETED', 0, 2), FailureCode absent
    actual   ('COMPLETED_WITH_ERRORS', 2, 2), FailureCode None
    AssertionError: (status, failed, processed) was ('COMPLETED_WITH_ERRORS', 2, 2), failure code None; expected ('COMPLETED', 0, 2): a skipped record is processed, not failed
  Not reached (so not claimed either way): the stream read, which expects exactly the three INSERT records ("taken" n=1 from the seed, "vacant" n=4 from the bulk run, "after" n=0 from the bounding write) and NO record for the skipped "taken" write; and the ConsistentRead GetItem of "taken", which expects {pk: "taken", n: 1} unchanged.
  Model citations: BulkOperationStatus doc (COMPLETED — "Condition-check failures do not cause the operation to complete with errors"), BulkOperationDescription.FailedItemCount doc ("Condition-check failures do not increase this count"), BulkOperationDescription.ProcessedItemCount doc ("includes successful writes, parsing or validation failures, and condition-check failures"), BulkOperationStatus enum = [IN_PROGRESS, COMPLETED, COMPLETED_WITH_ERRORS, CANCELLING, CANCELLED, FAILED].
  (The table, bucket, operation id and stream label in this run are generated per-run values and are not part of the requirement.)

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). The check is listed under the `### dynamodb__dynamodbstreams` heading.

1. CreateBucket. CreateTable with KeySchema pk (HASH, type S), BillingMode PAY_PER_REQUEST and StreamSpecification {StreamEnabled: true, StreamViewType: NEW_AND_OLD_IMAGES}; wait for table_exists.
2. PutItem {pk: {S: "taken"}, n: {N: "1"}} so one of the input records will find its key occupied.
3. PutObject an input object under source/ with two DynamoDB-JSON lines, both carrying ConditionExpression "attribute_not_exists(pk)": one for pk "vacant" (condition holds) and one for pk "taken" (condition does not hold).
4. StartBulkPutItems with a fresh ClientToken, InputS3Configuration {S3Bucket, S3KeyPrefix "source/", InputFormat DYNAMODB_JSON} and OutputS3Configuration {S3Bucket, S3KeyPrefix "report", OutputType ["ERROR", "CONDITION_CHECK_FAILURE"]}.
5. Poll DescribeBulkOperation until BulkOperationStatus is terminal. Assert BulkOperationStatus == "COMPLETED", FailedItemCount == 0, ProcessedItemCount == 2, and no FailureCode. The emulator currently answers COMPLETED_WITH_ERRORS with FailedItemCount 2.
6. PutItem {pk: {S: "after"}, n: {N: "0"}} to bound the stream read, then read every shard of the table's stream from TRIM_HORIZON until the "after" record appears. Assert the records are exactly INSERT/taken (new n=1), INSERT/vacant (new n=4) and INSERT/after (new n=0) — i.e. the skipped record emitted NO stream record.
7. GetItem {pk: "taken"} with ConsistentRead. Assert it still reads back {pk: "taken", n: 1}: the skipped record must not have overwritten it with n=9.
8. Regression guard: a run in which a record fails PARSING or VALIDATION (e.g. a key whose type differs from the key schema) must still settle COMPLETED_WITH_ERRORS with FailedItemCount equal to the number of such records only — not the size of the run.
