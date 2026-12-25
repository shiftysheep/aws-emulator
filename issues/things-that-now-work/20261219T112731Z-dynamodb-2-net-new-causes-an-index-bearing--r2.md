Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change dynamodb.update-item-increment-on-large-item-throttled-at-one-wcu-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change|_wait_active#6|AssertionError|raise AssertionError(f"table {table} did not reach ACTIVE with its GSI before the deadline")
Issue-Key: dynamodb|GetItem|ProvisionedThroughputExceededException
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 264aab65c582d0e3d8f420ce4cad2c075876eb5a

# dynamodb: 2 net-new causes — an index-bearing table still never settles ACTIVE, and a consistent read on an idle 1-RCU table is refused ProvisionedThroughputExceededException

> _Resolution. Cause 2 is FIXED and its check replays green: a strongly-consistent `GetItem`
> of a several-hundred-KB item on a `PROVISIONED` table that has served no read is served out
> of the read bucket's accrued credit, which accrues separately from the write bucket
> (`state::capacity`).
> Cause 1 is DECLINED as not a defect of this emulator, for the sixth time, and the measurement
> was repeated on the STARTED binary rather than taken on trust: a `CreateTable` that declares
> `GlobalSecondaryIndexes` (with or without `LocalSecondaryIndexes`) answers 200 with the table
> `CREATING` in ~60 ms, and a signed client polling `DescribeTable` over the emulator's own
> HTTPS front door reads `TableStatus` `ACTIVE` with every `GlobalSecondaryIndexes[].IndexStatus`
> `ACTIVE` ~2 s later, in `us-east-1` and in `us-west-2` alike — the exact table shape this
> report cites. The rule is pinned in-process by `tests/all/index_bearing_table_capacity_arms.rs`,
> `tests/all/secondary_index_first_poll.rs` and `tests/all/new_table_polling.rs`, and now also
> across the one dimension that scales — the NUMBER of indexes, up to both documented maxima
> (20 global, 5 local) — by `tests/all/index_count_does_not_delay_the_settlement.rs`.
> What these two checks fail on is not an answer this emulator gives: the attempt recorded on
> `issues/things-that-now-work/20261205T000000Z-dynamodb-a-table-with-a-gsi-does-not-settle-inside-the-checks-wait-and-the-paced-hot-key-load.md`
> logged their COMPLETE request stream at the router's claim hook and found `CreateTable` (200,
> `CREATING`) and, 8–9 ms later, the cleanup `DeleteTable` — no `DescribeTable` at all, so
> `_wait_active` raises before one poll of its loop. Its deadline is the check's remaining
> budget minus 60 s against a 60 s per-check cap, so the loop is entered with the deadline
> already behind it whatever this emulator answers._

> _Note: this issue was identified against the code base at commit `264aab65c582d0e3d8f420ce4cad2c075876eb5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
THIS BUNDLE CONTAINS 2 CAUSES. Each cause below must be closed before this issue is submitted; the failing check ids for each cause are named with it. Neither cause's check ids are carried by any open issue.

Cause 1 of 2: a table created with a secondary index never converges to ACTIVE with that index ACTIVE, so every check that waits for the index before writing runs out its deadline.
Failing check ids: dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate, dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change.
AWS: Smithy models TableDescription.TableStatus as TableStatus (CREATING, UPDATING, DELETING, ACTIVE, ...) and GlobalSecondaryIndexDescription.IndexStatus as IndexStatus (CREATING, UPDATING, DELETING, ACTIVE); recorded behavior only for the settlement itself: after CreateTable with GlobalSecondaryIndexes and/or LocalSecondaryIndexes, DescribeTable converges within seconds to TableStatus=ACTIVE with every GlobalSecondaryIndexes[].IndexStatus=ACTIVE. That is the precondition every client (and the table_exists waiter) polls for before its first write.
Emulator: DescribeTable is polled every 2 s until the check's deadline (minutes) and never reports the terminal combination — the table or its index stays non-ACTIVE forever, so the check aborts with "table <generated-name> did not reach ACTIVE with its GSI before the deadline". The table name in that message is a per-run generated value, not a requirement.
Why: nothing that depends on a secondary index can be exercised at all. Any client that waits for ACTIVE before writing hangs indefinitely against the emulator, and a client that does not wait writes into a table whose index state it can never confirm.
Fix: table and index state settlement in the CreateTable control-plane handler and what DescribeTable reports for TableStatus/IndexStatus. Note that the open issue 20261217T073802Z-dynamodb-index-bearing-tables-never-settle-capacity-bursts.md (its Cause 1) reports the same symptom for a DIFFERENT set of six check ids and does not carry either of the two ids above, so closing that issue does not close this cause; it is reported here because the two ids above still reproduce it.
Traces: the two check ids above.

Cause 2 of 2: a strongly-consistent GetItem on a PROVISIONED table that has been idle on reads is refused ProvisionedThroughputExceededException instead of being absorbed by banked read burst capacity, and the refusal persists across the SDK's full retry budget.
Failing check ids: dynamodb.update-item-increment-on-large-item-throttled-at-one-wcu-rejected.
AWS: Smithy models ProvisionedThroughputExceededException (client error, HTTP 400) on GetItem, with message "The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API." — that sentence is fixed text with no variable part. Recorded behavior only for when it is due: unused provisioned read capacity is banked for up to 300 s (burst capacity), and read capacity is metered in a bucket separate from write capacity, so a single strongly-consistent read of a several-hundred-KB item on a table that has served no reads at all since creation is served, not throttled, even where the table is provisioned at 1 RCU.
Emulator: the read is refused. The check seeds a ~372 KB item on a table at 1 RCU / 1 WCU, exercises only writes, and then issues its first read of that table; GetItem answers ProvisionedThroughputExceededException with the message above, and keeps doing so for every one of the SDK's retries, so the call surfaces as "(reached max retries: 3)". No read had been served before it, so no read capacity had been spent.
Why: a client cannot read back anything larger than a few KB on a small provisioned table, even on a table that is completely idle. Reads that AWS serves are refused, read-after-write verification is impossible, and a client's throttle-retry path never succeeds because the refusal is not transient. Capacity planning done against the emulator is wrong by the whole size of the read burst bank.
Fix: the provisioned-throughput limiter's read bucket — accrual of unused read capacity (burst bank) and its separation from the write bucket — in the read path shared by GetItem/Query/Scan. The open issue 20261219T040309Z-dynamodb-reopens-a-provisioned-table-still-banks-no.md reports the missing burst bank on the WRITE side and does not carry this check id; this cause is the read-side counterpart and needs the read bucket fixed too.
Traces: the check id above.

## Evidence
Behavioral suite replay, service dynamodb: 1742/1824 (96%), 82 failed.

Cause 1 — [mismatch] dynamodb.batch-write-item-and-delete-item-index-capacity-arms-follow-item-estate: AssertionError "table sim2real-behav-ddbbwdl-663307bbb759 did not reach ACTIVE with its GSI before the deadline", raised by the check's _wait_active helper, which polls DescribeTable every 2 s until the deadline for TableStatus == "ACTIVE" and all GlobalSecondaryIndexes[].IndexStatus == "ACTIVE". The table was created PAY_PER_REQUEST with one GSI (gsi1, HASH gpk, Projection ALL) and one LSI (lsi1, HASH pk / RANGE lsk, Projection ALL). [mismatch] dynamodb.update-item-index-capacity-ladder-follows-key-vs-projected-change fails identically ("table sim2real-behav-ddbupl-2e1a0601eebb did not reach ACTIVE with its GSI before the deadline"). The generated table names are per-run values.

Cause 2 — [error] dynamodb.update-item-increment-on-large-item-throttled-at-one-wcu-rejected: botocore.errorfactory.ProvisionedThroughputExceededException: An error occurred (ProvisionedThroughputExceededException) when calling the GetItem operation (reached max retries: 3): The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API.
Expected: that GetItem (TableName=<table>, Key={"pk": {"S": "bulky"}}, ConsistentRead=True, ProjectionExpression="tally") is served, returning the stored tally. The table is PROVISIONED at ReadCapacityUnits=1 / WriteCapacityUnits=1 and had served no read at all before this call.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: CreateTable with BillingMode=PAY_PER_REQUEST, KeySchema (pk HASH, sk RANGE), one GlobalSecondaryIndex (gsi1: gpk HASH, Projection ALL) and one LocalSecondaryIndex (lsi1: pk HASH, lsk RANGE, Projection ALL). Poll DescribeTable for TableStatus == ACTIVE with every GlobalSecondaryIndexes[].IndexStatus == ACTIVE. Observe it never converges.
3. Cause 2: CreateTable with BillingMode=PROVISIONED and ProvisionedThroughput {ReadCapacityUnits: 1, WriteCapacityUnits: 1}; wait for ACTIVE; PutItem an item of roughly 372 KB; then, without having issued any read, call GetItem on that item with ConsistentRead=True. Observe ProvisionedThroughputExceededException on every attempt instead of the item.
4. Or replay the check ids in trace_ids.
