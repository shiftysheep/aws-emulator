Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__cloudwatch.obs-appsync-3-unauthorized-burst-on-one-api-does-not-breach-sibling-api-alarm
Issue-Key: appsync__cloudwatch.obs-appsync-3-unauthorized-burst-on-one-api-does-not-breach-sibling-api-alarm|run#29|AssertionError|assert bucket2 > bucket1, f"bucket 2 {bucket2!r} must follow bucket 1 {bucket1!r}"
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 19e27fc83f328879a7c623a5a9a3065052ec40d3

# appsync__cloudwatch: RECURRENCE — a Period=60 / EvaluationPeriods=1 AWS/AppSync 4XXError alarm is graded, transitions to ALARM and notifies inside the still-open metric minute

> _Note: this issue was identified against the code base at commit `19e27fc83f328879a7c623a5a9a3065052ec40d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricAlarm

## Description
RECURRENCE of the fixed issue 20261224T173707Z-appsync-cloudwatch-a-period-60-evaluationperiods-1-alarm.md: the same check fails again at the same assertion (check line 145, `assert bucket2 > bucket1`), so that fix did not hold. This is not a new class of defect — it is the same cadence defect reappearing.

Cause 1 of 1: CloudWatch metric-alarm evaluation is not anchored to the alarm's metric period, so an AWS/AppSync 4XXError datapoint produced by a burst of rejected GraphQL requests is published, aggregated, graded, transitioned to ALARM and delivered through SNS→SQS inside the very same wall-clock minute the burst was sent in. Failing check id: appsync__cloudwatch.obs-appsync-3-unauthorized-burst-on-one-api-does-not-breach-sibling-api-alarm.

AWS: Smithy (cloudwatch PutMetricAlarm.Period): "The length, in seconds, used each time the metric specified in MetricName is evaluated. Valid values are 10, 20, 30, and any multiple of 60." With Period=60, EvaluationPeriods=1, Statistic=Sum, ComparisonOperator=GreaterThanOrEqualToThreshold and TreatMissingData=notBreaching, AWS grades one 60-second, period-anchored datapoint per evaluation tick; the AWS/AppSync aggregate for a minute is not graded until that minute's bucket has closed, so the ALARM transition and the AlarmActions notification for a burst sent in minute M are observable only in a LATER minute. The timing beyond the period itself is recorded behavior only: the recording separates the burst, the breaching datapoint, the ALARM transition and the SNS→SQS notification by more than one minute boundary.

Emulator: every stage answers immediately. In this replay the check blocks to a minute floor, sends 4 forged-api-key GraphQL requests (each correctly answered 401 UnauthorizedException), and then — all before the 5th second of that same minute — observes api A's 4XXError Sum == 4 for the still-open bucket, api B's Sum == 0, DescribeAlarms reporting alarm A in ALARM, and the alarm notification already delivered from SNS into SQS. Taking the next minute floor for the second leg therefore yields the identical minute and the check fails: "AssertionError: bucket 2 datetime.datetime(2026, 12, 29, 22, 20, tzinfo=datetime.timezone.utc) must follow bucket 1 datetime.datetime(2026, 12, 29, 22, 20, tzinfo=datetime.timezone.utc)". The datapoint values and the per-API isolation are correct; only the cadence is wrong — a 60-second period that has not closed is graded.

Why: a client that reasons about alarm cadence (a runbook, an autoscaling step policy, a deployment gate, or any consumer that attributes a transition to a particular minute bucket) cannot place a transition in time. An alarm fires against a partial, still-growing bucket, so the same breach can be graded twice (once on the partial bucket, once on the closed one), and consecutive legs of a scenario cannot be separated into distinct periods at all — every observation collapses into one minute. Downstream, the alarm-history stateReasonData.startDate can then name the wrong (open) bucket.

Fix: CloudWatch's metric-alarm evaluator — its period anchoring and scheduling (grade only periods that have CLOSED, at the alarm's Period cadence) — and the AWS/AppSync metric aggregation that feeds it.

Traces: appsync__cloudwatch.obs-appsync-3-unauthorized-burst-on-one-api-does-not-breach-sibling-api-alarm (assertion at check line 145).

## Evidence
Expected (AWS): a 4XXError burst sent in minute M on api A is graded on the CLOSED 60-second bucket for M; DescribeAlarms reports ALARM and the SNS→SQS notification arrives in a minute strictly later than M, so a second scenario leg naturally lands in a later minute bucket (bucket2 > bucket1).

Actual (emulator): within the first ~5 seconds of minute M the emulator already served GetMetricStatistics Sum=4.0 for the OPEN bucket of M on api A (and 0.0 on sibling api B), DescribeAlarms StateValue=ALARM for api A's alarm, and the alarm notification through SNS into SQS. The check's next minute floor is therefore the same minute and it fails with:
  AssertionError: bucket 2 datetime.datetime(2026, 12, 29, 22, 20, tzinfo=datetime.timezone.utc) must follow bucket 1 datetime.datetime(2026, 12, 29, 22, 20, tzinfo=datetime.timezone.utc)
The printed minute is this run's clock value and is NOT part of the requirement; the requirement is that the publish→grade→notify chain cannot complete inside the metric period it grades. Previously filed and closed as 20261224T173707Z-appsync-cloudwatch-a-period-60-evaluationperiods-1-alarm.md with the identical assertion failure.

## Steps to Reproduce
1. Create two API_KEY AppSync GraphQL APIs (A and B), each with an ACTIVE schema `type Query { ping: String }`, a NONE data source, an APPSYNC_JS UNIT resolver on Query.ping returning 'pong', and a valid API key.
2. For each api call PutMetricAlarm: Namespace=AWS/AppSync, MetricName=4XXError, Dimensions=[{GraphQLAPIId: <apiId>}], Statistic=Sum, Period=60, EvaluationPeriods=1, Threshold=3, ComparisonOperator=GreaterThanOrEqualToThreshold, TreatMissingData=notBreaching, AlarmActions=[an SNS topic subscribed to an SQS queue]. Wait for both alarms to settle in OK.
3. Block until the start of a wall-clock minute M. POST 4 GraphQL queries to api A's GRAPHQL uri with a forged x-api-key (each answers 401 UnauthorizedException), and 4 valid queries to api B.
4. Immediately poll GetMetricStatistics for api A's 4XXError Sum over [M, M+60s), DescribeAlarms for api A's alarm, and ReceiveMessage on the queue.
5. Observe Sum=4, StateValue=ALARM and the SNS notification are all available within a few seconds — still inside minute M — instead of only after M's 60-second period has closed and been evaluated. Taking a second minute floor then returns minute M again.
