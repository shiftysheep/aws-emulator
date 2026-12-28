Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.describe-alarms-invalid-next-token-is-ignored cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored cloudwatch.op-contract-describeAlarms-dup
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.describe-alarms-invalid-next-token-is-ignored|run#10|AssertionError|assert token_names == baseline_names, (
Issue-Key: cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored|run#18|AssertionError|assert names_token == {alarm_ok, alarm_in_alarm}, (
Issue-Key: cloudwatch.op-contract-describeAlarms-dup|run#18|AssertionError|assert names_token == {alarm_ok, alarm_in_alarm}, (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: fc70540fe4ec9fd9a97996d3773a2aee40ed9dfb

# DescribeAlarms serves an empty page for an unrecognised NextToken instead of ignoring it and returning the first page

> _Note: this issue was identified against the code base at commit `fc70540fe4ec9fd9a97996d3773a2aee40ed9dfb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: DescribeAlarms treats a NextToken it never issued as a positional offset past the end of the result set and answers 200 with an empty MetricAlarms list, instead of behaving as AWS does for this operation.

Failing checks for this cause: cloudwatch.describe-alarms-invalid-next-token-is-ignored, cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored, cloudwatch.op-contract-describeAlarms-dup.

AWS: Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) models DescribeAlarms with input members AlarmNames (@length 0..100), StateValue (enum), MaxRecords (@range 1..100) and NextToken, output members MetricAlarms/CompositeAlarms/LogAlarms + NextToken, paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxRecords}, and the single modelled error InvalidNextToken (client, HTTP 400, awsQueryError code InvalidNextToken). Recorded behavior: against real AWS a DescribeAlarms call that carries an unparseable/garbage NextToken does NOT raise InvalidNextToken — the request succeeds and is served exactly as if no token had been sent, i.e. the same first page scoped by the request's AlarmNames/StateValue filters. The recordings show this for both a filtered single-alarm request (AlarmNames=[one alarm], MaxRecords=5) and a two-alarm request (AlarmNames=[ok alarm, alarm alarm], no MaxRecords): in both the response carries exactly the alarms named in AlarmNames. Hypothesis: AWS only honours tokens it minted and falls back to the unpaged first page for anything else; the model's InvalidNextToken is reserved for tokens it did mint and that have expired.

Emulator: the same calls return HTTP 200 with MetricAlarms == [] (the checks report `got set() vs baseline {'<alarm-name>'}` and `expected the garbage NextToken to be ignored and both alarms returned, got set()`). No error is raised — the emulator neither ignores the token (AWS's behavior) nor refuses it with InvalidNextToken; it decodes it into a start position beyond the last item and so serves nothing. Everything in the three checks before the token call passes, including the StateValue=ALARM / StateValue=OK filtering, so the filter and read paths are correct and the divergence is isolated to unrecognised-token handling.

Why: a client that replays a stale, truncated or externally-stored pagination token gets a silent empty page rather than either the data or a 400 it can detect. Paged walks and alarm-inventory code that resume from a persisted token conclude the account has no alarms and skip every alarm that exists; nothing in the response signals the token was bad, so the mistake is undetectable client-side.

Fix: the DescribeAlarms handler's pagination decoding — a NextToken that does not decode to a token this emulator issued must fall back to the first page (offset 0) with the request's AlarmNames/AlarmNamePrefix/StateValue/AlarmTypes filters still applied, rather than yielding an out-of-range offset. A decoded offset beyond the end of the filtered set should likewise not be produced from an unissued token.

Traces: the three failing checks listed above.

## Evidence
Expected (AWS, from the recordings): DescribeAlarms(AlarmNames=[<alarm>], MaxRecords=5, NextToken="not-a-real-token-xyz-123") returns HTTP 200 with MetricAlarms containing exactly <alarm> — identical to the same call without NextToken. DescribeAlarms(AlarmNames=[<ok alarm>, <alarm alarm>], NextToken="garbage-not-a-real-token") returns HTTP 200 with both named alarms. No InvalidNextToken is raised.
Actual (emulator): HTTP 200 with MetricAlarms == []. Assertions: "expected the garbage NextToken to be ignored and the same first page returned, got set() vs baseline {'sim2real-behav-cwprobe-alarm-<id>'}" (the alarm name is a per-run generated value, the requirement is that the page equals the token-less baseline) and "expected the garbage NextToken to be ignored and both alarms returned, got set()".
The preceding StateValue=ALARM and StateValue=OK filter assertions in two of the three checks pass, so only the unrecognised-token path diverges.

## Steps to Reproduce
1. PutMetricAlarm for one alarm (Namespace=<custom>, MetricName=CPUUtilization, Statistic=Average, Period=60, EvaluationPeriods=1, Threshold=80.0, ComparisonOperator=GreaterThanThreshold, ActionsEnabled=false).
2. DescribeAlarms(AlarmNames=[<alarm>], MaxRecords=5) — note the returned MetricAlarms as the baseline first page (contains the alarm).
3. DescribeAlarms(AlarmNames=[<alarm>], MaxRecords=5, NextToken="not-a-real-token-xyz-123").
   Expected: the same page as step 2. Actual: HTTP 200 with MetricAlarms == [].
4. Variant: create two alarms, SetAlarmState one to OK and one to ALARM, confirm StateValue filtering works, then call DescribeAlarms(AlarmNames=[both], NextToken="garbage-not-a-real-token").
   Expected: both alarms. Actual: MetricAlarms == [].
