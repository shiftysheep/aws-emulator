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

## Resolution: the single cause is DECLINED — no answer this emulator can give is read by these six waits

Read, MEASURED and closed without a behaviour change; the six checks still fail, and no change to
`CreateTable` or `DescribeTable` can alter that. What was measured, each time by replaying all six
check ids against this checkout:

1. With the table's transient span cut to 1 ms — so the table and its index are `ACTIVE` at the
   instant `CreateTable` answers — all six fail with the identical assertions, three of them still
   reporting their last `DescribeTable` reading as `None`.
2. With `DescribeTable` answering HTTP 200 `TableStatus=ACTIVE` with an `ACTIVE`
   `GlobalSecondaryIndexes[].IndexStatus` **unconditionally and immediately**, for every request,
   before any state is read: the same six assertions, the same three `None` readings.
3. A control, to prove the probes above reached the replayed emulator at all: making `CreateTable`
   refuse every request moved all six divergences onto `CreateTable` with that refusal's own
   message. So the checks DO propagate what the create answers, and in the runs above the create
   SUCCEEDED.

Together these say the wait never reads an answer: its deadline has already passed when it begins,
which is why three of the six report no reading at all — the same budget arithmetic recorded for the
firehose readiness waits in
`issues/things-that-now-work/20261223T020840Z-firehose-a-just-created-delivery-stream-is-still.md`
(a readiness wait computed as `min(X, time_left - H)`, non-positive before the first poll). What
differs from the recording is the INSTANT an asynchronous transition completes, a clock time AWS
varies per run and fixes nowhere in the model, and a zero span is not available to the emulator: it
would make the transient status and the state errors that go with it unobservable, and advancing a
status because a table was read would be a read that writes.

What the emulator does serve, pinned over the wire by the suite added with this resolution
(`services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/index_bearing_create_settles_in_one_transition.rs`),
over the table shapes these six checks create: the create answers the table `CREATING` with every
declared index `CREATING`; a client's `DescribeTable` poll — and nothing else — then reads the pair
settled in ONE reading, because the index declared with the table settles on the table's own
transition, so no reading ever reports the table `ACTIVE` with one of those indexes still `CREATING`
(the state a waiter would hang on) or the reverse; and from that reading the work behind the index is
served: a batch carrying a put beside a delete reports one `ConsumedCapacity` entry naming the table
and charges the index both entries moved, an update that moves the index key is charged to that index
and the index answers for the item under its new key only, and an index partition-key value one byte
past the documented bound refuses the whole batch and stores neither of its requests.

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
