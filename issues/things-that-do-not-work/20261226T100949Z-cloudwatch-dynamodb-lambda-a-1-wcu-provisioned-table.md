Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__dynamodb__lambda.lambda-ddb-throttle-triggers-cloudwatch-alarm
Issue-Key: cloudwatch__dynamodb__lambda.lambda-ddb-throttle-triggers-cloudwatch-alarm|run#11|AssertionError|assert total_throttled > 0, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 97ed8bc424e0fedb494118feff07e51cec0ee795

# cloudwatch__dynamodb__lambda: a 1-WCU PROVISIONED table still never throttles a 240-write PutItem burst — no ProvisionedThroughputExceededException, so no AWS/DynamoDB ThrottledRequests datapoint and no alarm transition

> _Note: this issue was identified against the code base at commit `97ed8bc424e0fedb494118feff07e51cec0ee795`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutItem

## Description
Cause 1 of 1: sustained single-item writes past a PROVISIONED table's configured write capacity are never refused, so the whole throttle-to-metric-to-alarm chain behind them is unreachable. Failing check id: cloudwatch__dynamodb__lambda.lambda-ddb-throttle-triggers-cloudwatch-alarm (verdict mismatch).

AWS:      Smithy (com.amazonaws.dynamodb#DynamoDB_20120810): PutItem declares ProvisionedThroughputExceededException (errorKind client, httpError 400 [defaulted]), documented "The request was denied due to request throttling", whose `message` member is documented "You exceeded your maximum allowed provisioned throughput." and which may carry ThrottlingReasons (ThrottlingReasonList, each reason naming the impacted resource ARN). The model does not state the metering rule itself, so for the rule this is documented/recorded behavior only: a table created with ProvisionedThroughput {ReadCapacityUnits: 1, WriteCapacityUnits: 1} serves about 1 KB of writes per second plus whatever burst allowance it has accrued while idle, so a back-to-back burst of 240 ~1 KB single-item PutItem calls (3 Lambda invocations x 80 items) issued with the SDK's retries disabled draws at least one HTTP 400 ProvisionedThroughputExceededException once the steady rate and the accrued burst are spent. AWS then publishes that minute in the AWS/DynamoDB ThrottledRequests metric (Statistic Sum, Dimensions TableName=<table>, Operation=PutItem), which is what the check's pre-created alarm (Period 60, EvaluationPeriods 1, Threshold 0, GreaterThanThreshold, TreatMissingData notBreaching) evaluates to ALARM, and DescribeAlarmHistory then carries a StateUpdate item naming ALARM. In the error wording, "You exceeded your maximum allowed provisioned throughput." / "The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API." is fixed text with no variable part; the table name, the item count and the request ids are per-run values, never part of the requirement. The requirement is that writes beyond the configured AND accrued capacity are refused with that code.

Emulator: all 240 PutItem calls are answered 200. The Lambda handler builds its DynamoDB client with botocore Config(retries={"max_attempts": 0}), so no retry can mask a refusal, and it counts ClientErrors whose Error.Code is ProvisionedThroughputExceededException itself: it returns throttled=0 / succeeded=80 for each of the three invocations, and the check fails at its first assertion with "expected at least one ProvisionedThroughputExceededException from the burst; actual total_throttled=0". Write capacity is effectively unlimited for a 1/1 PROVISIONED table, so the downstream ThrottledRequests datapoint, the ALARM transition and the alarm-history StateUpdate item are never produced and stay ungraded.

Hypothesis: this is a regression of the burst-credit work. Fixed issue 20261129T182657Z-cloudwatch-dynamodb-lambda-a-1-wcu-dynamodb-table.md carried this exact check id and this exact assertion and was closed; fixed issues 20261210T190358Z-dynamodb-reopens-a-putitem-of-a-large-item-to.md and 20261219T040309Z-dynamodb-reopens-a-provisioned-table-still-banks-no.md then required a fresh/idle PROVISIONED table to bank burst credit so a large or bursty write is NOT refused. The emulator now appears to grant credit without ever exhausting it, i.e. the token bucket refills (or is unbounded) instead of being drawn down by sustained consumption. Both directions must hold at once: burst credit available on an idle table, AND refusal once the steady rate plus that credit are spent.

Why:      a client cannot exercise or regression-test its back-pressure path at all. Retry-with-backoff code, batch splitters, consumed-capacity-driven autoscaling and hot-key handling never see the refusal they exist for, so an application that would silently stall or drop writes against real DynamoDB passes here. Every monitoring behaviour layered on the throttle — the AWS/DynamoDB ThrottledRequests datapoint, the alarm's move to ALARM, its StateUpdate history item — is unreachable, so CloudWatch alarm wiring built on DynamoDB throttling cannot be validated against this emulator.

Fix:      the write-throughput metering (token-bucket / burst accounting) in the DynamoDB throughput state consulted by the PutItem handler and the sibling UpdateItem / BatchWriteItem / Transact*Items paths that share it: consumption must draw the bucket down and refuse with ProvisionedThroughputExceededException (HTTP 400, the documented message, ThrottlingReasons naming the table ARN) once the configured rate and the accrued burst are exhausted — without re-breaking the accrued-burst credit that the two REOPENS issues above restored — plus emission of the AWS/DynamoDB ThrottledRequests datapoint (Dimensions TableName, Operation) for the throttled minute so CloudWatch alarm evaluation can see it.

Related, not covering: open issue 20261215T135726Z-dynamodb-the-hot-partition-key-write-throttling-check.md concerns the per-partition-key (KeyRangeThroughputExceeded) limiter on a 4000-WCU table and carries only the check id dynamodb.hot-partition-key-throttled-while-distributed-keys-at-same-rate-rejected; it does not carry this check id and does not cover table-level capacity enforcement.

Traces:   cloudwatch__dynamodb__lambda.lambda-ddb-throttle-triggers-cloudwatch-alarm.

## Evidence
Failing check (verdict mismatch) cloudwatch__dynamodb__lambda.lambda-ddb-throttle-triggers-cloudwatch-alarm:

  File "check_cloudwatch__dynamodb__lambda_lambda_ddb_throttle_triggers_cloudwatch_alarm.py", line 79, in run
    assert total_throttled > 0, (
  AssertionError: expected at least one ProvisionedThroughputExceededException from the burst; actual total_throttled=0

Expected (AWS): at least one of the 240 PutItem calls refused HTTP 400 with Error.Code ProvisionedThroughputExceededException and the documented message "You exceeded your maximum allowed provisioned throughput." (fixed text, no variable part); then a positive AWS/DynamoDB ThrottledRequests Sum for Dimensions TableName=<the table>, Operation=PutItem; then DescribeAlarms reporting StateValue ALARM for the pre-created alarm; then a DescribeAlarmHistory StateUpdate item whose HistorySummary mentions ALARM.

Actual (emulator): 3 x 80 PutItem calls all answered 200; the in-function counter (built with botocore Config(retries={"max_attempts": 0}), so retries cannot hide a refusal) reports {"throttled": 0, "succeeded": 80} for every invocation, total_throttled=0, and the metric/alarm/alarm-history steps are never reached.

History: fixed issue 20261129T182657Z-cloudwatch-dynamodb-lambda-a-1-wcu-dynamodb-table.md lists this same check id in Issue-Trace-Ids with the identical assertion text and was closed; the behaviour is unchanged in this run. The later fixed issues 20261210T190358Z-dynamodb-reopens-a-putitem-of-a-large-item-to.md and 20261219T040309Z-dynamodb-reopens-a-provisioned-table-still-banks-no.md pushed the metering the other way (burst credit must be granted), and that issue's own text warned "a fix that only restores burst capacity would make this one worse".

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. dynamodb CreateTable with AttributeDefinitions [{pk, S}], KeySchema [{pk, HASH}] and ProvisionedThroughput {ReadCapacityUnits: 1, WriteCapacityUnits: 1}; wait for TableStatus ACTIVE.
3. cloudwatch PutMetricAlarm BEFORE the burst: Namespace AWS/DynamoDB, MetricName ThrottledRequests, Dimensions [{TableName: <table>}, {Operation: PutItem}], Statistic Sum, Period 60, EvaluationPeriods 1, Threshold 0, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching.
4. iam CreateRole trusting lambda.amazonaws.com for sts:AssumeRole, with an inline policy granting dynamodb:PutItem on * plus logs:CreateLogGroup/CreateLogStream/PutLogEvents on *.
5. lambda CreateFunction (python3.12, timeout 60, env TABLE_NAME=<table>) whose handler builds a dynamodb client with botocore Config(retries={"max_attempts": 0}) and, for i in range(80), calls PutItem(TableName=<table>, Item={"pk": {"S": "item-%d-%s" % (i, context.aws_request_id)}, "val": {"S": "x"}}), counting ClientErrors whose Error.Code == "ProvisionedThroughputExceededException" and returning {"throttled": n, "succeeded": m}.
6. Invoke the function three times with {"count": 80} and sum the returned `throttled` values. Against AWS the sum is > 0 (HTTP 400 ProvisionedThroughputExceededException once the 1 WCU/s steady rate and the accrued burst are spent); against the emulator every call is 200 and the sum is 0.
7. (Blocked by 6) Poll cloudwatch GetMetricStatistics for a positive AWS/DynamoDB ThrottledRequests Sum on those dimensions, then DescribeAlarms for StateValue ALARM and DescribeAlarmHistory (HistoryItemType StateUpdate) for an item mentioning ALARM.
8. Or replay the check id in trace_ids: cloudwatch__dynamodb__lambda.lambda-ddb-throttle-triggers-cloudwatch-alarm.
