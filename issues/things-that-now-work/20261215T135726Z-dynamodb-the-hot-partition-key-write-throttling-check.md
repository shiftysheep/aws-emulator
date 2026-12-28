Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected|_paced_arm#16|Timeout|f.result()
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 128d4382840b1b1fb62c054a5efbfa8287646bbc

# dynamodb: the hot-partition-key write-throttling check never returns a verdict — no observed per-partition-key (KeyRangeThroughputExceeded) limiter on BatchWriteItem/PutItem

> _Note: this issue was identified against the code base at commit `128d4382840b1b1fb62c054a5efbfa8287646bbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteItem

## Description
Cause 1 of 1: a write load concentrated on a SINGLE partition key of a PROVISIONED table is not shown to be throttled by a partition-level (key-range) limiter, and the behavioral check that grades that behavior produces no verdict at all — it only ends in a replay timeout. Failing check id: dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected (verdict mismatch).

AWS:      Smithy (com.amazonaws.dynamodb#DynamoDB_20120810): ProvisionedThroughputExceededException (errorKind client, httpError 400) carries a ThrottlingReasons member of ThrottlingReasonList; ThrottlingReason has members `reason` and `resource`, and its documentation states the reason format is `ResourceType+OperationType+LimitType` where LimitType `KeyRangeThroughputExceeded` means "The request rate directed at a specific partition key value has exceeded the internal partition-level throughput limits, indicating uneven access patterns across the table's or GSI's key" space, and `resource` is "The Amazon Resource Name (ARN) of the DynamoDB table or index that experienced the throttling event". So on AWS, for a provisioned table whose WriteCapacityUnits is far above one partition's share, a writer that directs its whole offered rate at one partition key value is throttled — BatchWriteItem returns the rejected writes in UnprocessedItems and a concurrent single PutItem is refused HTTP 400 ProvisionedThroughputExceededException with ThrottlingReasons [{reason: 'TableWriteKeyRangeThroughputExceeded', resource: <the table's ARN>}] (the reason string is fixed text composed per the model's documented format; the resource is the ARN of the table under load, taken from state, never a literal from one run). The identical offered rate spread over many distinct partition keys, still inside the table's provisioned write budget, is NOT throttled: no UnprocessedItems, no error, no ThrottlingReasons. Throttled writes leave nothing behind: an item reported in UnprocessedItems is absent on a subsequent ConsistentRead, and accepted writes are all present.

Emulator: the replay produced no graded response at all — the only output is `Check timed out after 60.0s`, so NONE of the check's assertions (distributed arm unthrottled, hot arm throttled with exactly code ProvisionedThroughputExceededException, ThrottlingReasons exactly {'TableWriteKeyRangeThroughputExceeded'} naming exactly the table ARN, four-key arm landing strictly between the two, and the negative-space read-back that throttled writes never persisted) was ever evaluated. Hypothesis: the DynamoDB write-metering state meters only table-level (and index-level) capacity and has no per-partition-key limiter, so a single-hot-key writer inside the table budget is accepted at full rate and no 'TableWriteKeyRangeThroughputExceeded' reason is ever emitted. Note for the fixer, stated plainly because it is part of the picture: this check's own scripted wall clock is ~94 s (a 4 s warm-up, three 10 s paced arms and three 20 s quiesce windows, plus CreateTable and its waiter), which exceeds the suite's 60 s per-check budget, so the timeout alone does not prove the emulator is slow — the per-key limiter must be verified (and the budget raised) rather than inferred from the timeout.

Why:      a client that relies on DynamoDB's partition-level throttling sees none of it. Hot-key detection, adaptive back-pressure, retry/jitter logic and key-design tests are all driven from ThrottlingReasons; against an emulator that accepts an unbounded single-key write rate, such code is never exercised and a workload that AWS would throttle looks healthy. Conversely, if the reason strings are emitted but carry a table-level LimitType, clients that branch on 'KeyRangeThroughputExceeded' to re-shard their keys take the wrong branch.

Fix:      the DynamoDB throughput-metering state consulted by the write handlers (BatchWriteItem, PutItem, UpdateItem and the transaction paths that share it): it needs per-partition-key accounting alongside the existing table/index accounting, and the ProvisionedThroughputExceededException serializer must populate ThrottlingReasons with reason 'TableWriteKeyRangeThroughputExceeded' and resource = the table ARN when the key-range limit (not the table limit) is the binding constraint, while a writer spread across many keys inside the table budget stays unthrottled.

Traces:   dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected.

## Evidence
Failing check (verdict mismatch) dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected:

  Error: Check timed out after 60.0s

The check creates a PROVISIONED table (ReadCapacityUnits 3000, WriteCapacityUnits 4000, KeySchema pk HASH + sk RANGE), warms it across 50 partition keys at 500 writes/s, then drives three arms at an identical offered rate of 2500 1 KB writes/s for 10 s each: 50 distinct keys, a single key 'hot', and 4 keys.

Expected (AWS):
- distributed arm (50 keys): UnprocessedItems 0, no ClientError codes, no ThrottlingReasons;
- hot arm (1 key): UnprocessedItems > 0; the single-item probes raise exactly ProvisionedThroughputExceededException (HTTP 400, message 'The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API.' — fixed text, no variable part) with response ThrottlingReasons == [{reason: 'TableWriteKeyRangeThroughputExceeded', resource: <table ARN from DescribeTable>}]; the hot arm lands <= 70% of what the distributed arm landed;
- 4-key arm: strictly fewer UnprocessedItems and strictly more landed writes than the 1-key arm;
- negative space: a ConsistentRead COUNT under pk='hot' equals exactly the accepted count, and a BatchGetItem of 500 sort keys reported in UnprocessedItems returns none of them.

Actual (emulator): no response was graded — the replay ends in 'Check timed out after 60.0s', so no arm result, no error code and no ThrottlingReasons value was observed. Nothing in the replay shows a partition-level limiter existing.

Ownership: this is the only failing check in the whole suite run that the report marks neither 'ALREADY FILED' nor 'OWNED by'. The neighbouring open throughput issues do not carry it: 20261210T190358Z-dynamodb-reopens-a-putitem-of-a-large-item-to.md is about missing BURST credit on a fresh low-capacity table (table-level metering, check id dynamodb.batch-get-item-with-no-read-capacity-for-any-key-rejected) and 20261112T231149Z-dynamodb-table-state-never-converges-after-a-throughput.md is a wire issue about CreateTable/UpdateTable state convergence; neither names this check id nor the key-range reason.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. dynamodb CreateTable: KeySchema [{pk, HASH}, {sk, RANGE}], AttributeDefinitions [{pk, S}, {sk, S}], BillingMode PROVISIONED, ProvisionedThroughput {ReadCapacityUnits: 3000, WriteCapacityUnits: 4000}; wait for the table_exists waiter and read TableArn from DescribeTable.
3. Warm the table: 500 writes/s of 1 KB items for 4 s spread over 50 partition keys d0..d49 (BatchWriteItem, 25 items per call). Expect no UnprocessedItems.
4. Arm B (distributed): with a client configured retries total_max_attempts=1, drive 2500 1 KB writes/s for 10 s over the same 50 keys, with a few concurrent single PutItem probes. Expect zero UnprocessedItems, zero errors, no ThrottlingReasons.
5. Arm A (hot): drive the SAME 2500 writes/s for 10 s at a single partition key pk='hot'. On AWS, BatchWriteItem returns UnprocessedItems and the PutItem probes fail HTTP 400 ProvisionedThroughputExceededException with ThrottlingReasons [{reason: 'TableWriteKeyRangeThroughputExceeded', resource: <the table ARN>}]; the hot arm lands far fewer writes than the distributed arm. Observe whether the emulator throttles at all and what reason/resource it reports.
6. Arm C (4 keys h0..h3) at the same rate: expect throttling strictly between the 1-key and 50-key arms.
7. Read back: ConsistentRead Query Select=COUNT under pk='hot' must equal exactly the accepted count, and a BatchGetItem (ConsistentRead) of sort keys returned in UnprocessedItems must return none of them.
8. Or replay the check id in trace_ids: dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected. Note its scripted duration is ~94 s, so give it a per-check budget above the suite's current 60 s or it reports only a timeout.
