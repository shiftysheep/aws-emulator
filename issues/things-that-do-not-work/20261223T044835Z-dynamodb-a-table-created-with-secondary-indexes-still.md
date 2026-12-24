Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests|_wait_active#9|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE before the deadline")
Issue-Key: dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary|_wait_active#6|AssertionError|raise AssertionError(f"table {table} not ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Key: dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Key: dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected|_wait_active#6|AssertionError|raise AssertionError(f"table {table} not ACTIVE with its GSI before the deadline: {desc!r}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 3f9268096d7ce99affe2f9b97bb0c7ca7932a35d

# dynamodb: a table created with secondary indexes still never settles ACTIVE with its indexes ACTIVE (6 net-new checks)

> _Note: this issue was identified against the code base at commit `3f9268096d7ce99affe2f9b97bb0c7ca7932a35d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
THIS BUNDLE CONTAINS 1 CAUSE. The cause below must be closed before this issue is submitted; its failing check ids are named with it. None of these ids are carried by any open issue.

Cause 1 of 1: CreateTable on a table that carries a GlobalSecondaryIndex (with or without a LocalSecondaryIndex) never converges to the terminal state a client polls for, so every check that waits for the index before its first write runs out its wait budget and nothing behind the index can be exercised.
Failing check ids: dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests, dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item, dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole, dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary, dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi, dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected.

AWS: Smithy models TableDescription.TableStatus as the enum TableStatus (CREATING, UPDATING, DELETING, ACTIVE, INACCESSIBLE_ENCRYPTION_CREDENTIALS, ARCHIVING, ARCHIVED, REPLICATION_NOT_AUTHORIZED) and GlobalSecondaryIndexDescription.IndexStatus as the enum IndexStatus (CREATING, UPDATING, DELETING, ACTIVE). Recorded behavior only for the settlement itself: after a CreateTable that declares GlobalSecondaryIndexes (PAY_PER_REQUEST, Projection ALL or KEYS_ONLY, optionally alongside LocalSecondaryIndexes), DescribeTable converges within seconds to TableStatus=ACTIVE with every GlobalSecondaryIndexes[].IndexStatus=ACTIVE. That combination is the documented precondition every client — and the table_exists waiter — polls for before issuing its first write.
Emulator: DescribeTable is polled every 2 s and the terminal combination never appears, so the wait aborts with "table <name> did not reach ACTIVE (with its GSI) before the deadline". The generated table names in those messages (sim2real-behav-ddbbw-a-*, sim2real-behav-ddbmix-*, sim2real-behav-ddboverk-*, sim2real-behav-ddbwcu-*, sim2real-behav-ddbgla-*, sim2real-behav-ddbgks-*) are per-run values, not requirements. In three of the six (the update-item checks) the wait aborts with the last DescribeTable reading reported as None, i.e. the check's remaining time budget was already exhausted by the time CreateTable returned and not one poll could be issued. Hypothesis: the index-bearing CreateTable path both blocks for a long time before answering and never flips the index to ACTIVE afterwards; neither the model nor the recording states the internal reason.
Why: nothing that depends on a secondary index is reachable. A client that correctly waits for ACTIVE before writing hangs indefinitely against the emulator; a client that does not wait writes into a table whose index state it can never confirm, so index capacity accounting, index-key validation and index-projection behavior are all unobservable.
Fix: table and index state settlement in the CreateTable control-plane handler and what DescribeTable reports for TableStatus / GlobalSecondaryIndexes[].IndexStatus / LocalSecondaryIndexes. Two open issues report the same symptom for DIFFERENT, disjoint check-id sets and therefore do not close this cause: 20261219T112731Z-dynamodb-2-net-new-causes-an-index-bearing--r2.md (its Cause 1, for dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate and dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change) and 20261217T073802Z-dynamodb-index-bearing-tables-never-settle-capacity-bursts.md (its Cause 1, for a further six ids). None of the six ids above is carried by either, so each of them still reproduces the defect after those are closed.
Traces: the six check ids above; the handler files are services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/create_table.rs and .../src/ops/describe_table.rs.

## Evidence
Behavioral suite replay, service dynamodb: 1766/1824 (97%), 58 failed.

[mismatch] dynamodb.batch-write-item-oversized-gsi-partition-key-value-rejected-whole — AssertionError: "table sim2real-behav-ddboverk-7487e1772969 did not reach ACTIVE with its GSI before the deadline", raised by the check's _wait_active helper, which polls DescribeTable every 2 s for TableStatus == "ACTIVE" and all GlobalSecondaryIndexes[].IndexStatus == "ACTIVE". Setup: CreateTable(KeySchema pk HASH / sk RANGE, AttributeDefinitions pk,sk,gpk, GlobalSecondaryIndexes=[{IndexName: gsi1, KeySchema: gpk HASH, Projection: ALL}], BillingMode=PAY_PER_REQUEST).
[mismatch] dynamodb.batch-write-item-index-capacity-arms-mixed-sparse-lsi-item — "table sim2real-behav-ddbmix-b3390bdcde8f did not reach ACTIVE with its GSI before the deadline".
[mismatch] dynamodb.batch-write-item-capacity-per-table-entries-include-delete-requests — "table sim2real-behav-ddbbw-a-b136bd6b9589 did not reach ACTIVE before the deadline" (same helper, same ACTIVE + IndexStatus ACTIVE condition).
[mismatch] dynamodb.update-item-gsi-partition-key-value-over-2048-bytes-rejected — "table sim2real-behav-ddbgks-c607bc17f80a not ACTIVE with its GSI before the deadline: None".
[mismatch] dynamodb.update-item-creates-and-grows-items-across-the-1kb-write-capacity-boundary — "table sim2real-behav-ddbwcu-8b38c915033c not ACTIVE with its GSI before the deadline: None" (CreateTable with pk HASH and GSI gsi1 on gpk, Projection KEYS_ONLY, PAY_PER_REQUEST).
[mismatch] dynamodb.update-item-gsi-key-move-recharges-an-all-projected-lsi — "table sim2real-behav-ddbgla-cb808ffd9bfa did not reach ACTIVE with its GSI before the deadline: None".

Expected in every case: DescribeTable reports TableStatus=ACTIVE with every GlobalSecondaryIndexes[].IndexStatus=ACTIVE within seconds of CreateTable, after which BatchWriteItem/UpdateItem against the table and its index are served. Actual: the condition is never observed, and in the three checks that quote their last reading the poll loop never got to run at all because the time budget was already gone when CreateTable returned.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateTable(TableName=<t>, BillingMode=PAY_PER_REQUEST, KeySchema=[{pk, HASH}], AttributeDefinitions=[{pk,S},{gpk,S}], GlobalSecondaryIndexes=[{IndexName: gsi1, KeySchema: [{gpk, HASH}], Projection: {ProjectionType: KEYS_ONLY}}]). Note how long the call takes to answer.
3. Poll DescribeTable(TableName=<t>) every 2 s and require TableStatus == "ACTIVE" and every GlobalSecondaryIndexes[].IndexStatus == "ACTIVE". Observe the combination is never reported.
4. Repeat with the GSI declared alongside a LocalSecondaryIndex and with Projection ALL — same result.
5. Or replay the six check ids in trace_ids.
