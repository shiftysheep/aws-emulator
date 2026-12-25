Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__cloudwatch.obs-appsync-3-unauthorized-burst-on-one-api-does-not-breach-sibling-api-alarm
Issue-Key: appsync__cloudwatch.obs-appsync-3-unauthorized-burst-on-one-api-does-not-breach-sibling-api-alarm|run#29|AssertionError|assert bucket2 > bucket1, f"bucket 2 {bucket2!r} must follow bucket 1 {bucket1!r}"
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: f4dbdfa7bb3d45ddbe185ac8a4eba9851936a003

# appsync__cloudwatch: a Period=60 / EvaluationPeriods=1 alarm breaches and notifies inside the still-open metric minute, so the whole publish→evaluate→notify chain completes in under five seconds

> _Note: this issue was identified against the code base at commit `f4dbdfa7bb3d45ddbe185ac8a4eba9851936a003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricAlarm

## Description
Cause 1 of 1: CloudWatch alarm evaluation is not anchored to the metric period, so an AWS/AppSync 4XXError datapoint produced by a burst of rejected GraphQL requests is published, graded, transitioned to ALARM and delivered through SNS→SQS inside the very same wall-clock minute in which the burst was sent. Failing check ids: appsync__cloudwatch.obs-appsync-3-unauthorized-burst-on-one-api-does-not-breach-sibling-api-alarm.

AWS: Smithy (CloudWatch PutMetricAlarm.Period): "The length, in seconds, used each time the metric specified in MetricName is evaluated. Valid values are 10, 20, 30, and any multiple of 60." With Period=60, EvaluationPeriods=1, Statistic=Sum and ComparisonOperator=GreaterThanOrEqualToThreshold, AWS grades one 60-second, period-anchored datapoint per evaluation tick; an AWS/AppSync metric for a minute is not aggregated and graded until that minute's bucket has closed, so the state transition to ALARM and the AlarmActions notification for a burst sent at minute M are observable only in a LATER minute. Timing beyond the period itself is recorded behavior only: the recording shows the burst, the breaching datapoint, the ALARM transition and the SNS→SQS notification separated by more than one minute boundary.

Emulator: every stage answers immediately. In the replay the check blocks to a minute floor, sends 4 forged-api-key requests (each correctly 401 UnauthorizedException), and then observes — all before the 5th second of that same minute — api A's 4XXError Sum == 4 for the open bucket, api B's Sum == 0, DescribeAlarms reporting alarm A in ALARM, and the alarm notification already delivered from SNS into SQS. When the check then takes its next minute floor for the second leg it gets the identical minute, and fails: "AssertionError: bucket 2 datetime.datetime(2026, 12, 24, 17, 22, tzinfo=datetime.timezone.utc) must follow bucket 1 datetime.datetime(2026, 12, 24, 17, 22, tzinfo=datetime.timezone.utc)". The datapoint values and the per-api isolation are correct; only the cadence is wrong — the alarm is graded against a 60-second period that has not closed.

Why: a client that reasons about alarm cadence (a runbook, an autoscaling step policy, a deployment gate, or any test that attributes a transition to a particular minute bucket) cannot place a transition in time. An alarm fires against a partial, still-growing bucket, so the same breach can be graded twice (once on the partial bucket, once on the closed one), and consecutive scenario legs cannot be separated into distinct periods at all — every observation collapses into one minute. Note this is the complementary direction of open issue 20261029T055514Z-cloudwatch-a-slidingwindow-default-metric-alarm-never-transitions.md (which reports an alarm NOT transitioning inside an open window); that issue does not cover this check, which fails because a period-anchored alarm transitions and notifies inside an open window.

Fix: CloudWatch alarm evaluation — the metric-alarm evaluator's period anchoring and scheduling (grade only periods that have closed, at the alarm's Period cadence), and the AWS/AppSync metric aggregation that feeds it.

Traces: appsync__cloudwatch.obs-appsync-3-unauthorized-burst-on-one-api-does-not-breach-sibling-api-alarm (assertion at check line 145).

## Evidence
Expected (AWS): a 4XXError burst sent in minute M on api A is graded on the closed 60-second bucket for M; DescribeAlarms reports ALARM and the SNS→SQS notification arrives in a minute strictly later than M, so a second scenario leg naturally lands in a later minute bucket.

Actual (emulator): within the first ~4 seconds of minute M the emulator already served GetMetricStatistics Sum=4 for the open bucket of M on api A (and 0 on sibling api B), DescribeAlarms StateValue=ALARM for api A's alarm, and the alarm notification through SNS to SQS. The check's next minute floor is therefore the same minute and it fails with: AssertionError: bucket 2 datetime.datetime(2026, 12, 24, 17, 22, tzinfo=datetime.timezone.utc) must follow bucket 1 datetime.datetime(2026, 12, 24, 17, 22, tzinfo=datetime.timezone.utc). (The printed minute is this run's clock value and is not part of the requirement; the requirement is that the publish→grade→notify chain cannot complete inside the metric period it grades.)

## Steps to Reproduce
1. Create two API_KEY AppSync GraphQL APIs (A and B), each with an ACTIVE schema `type Query { ping: String }`, a NONE data source, an APPSYNC_JS UNIT resolver on Query.ping, and a valid API key.
2. For each api, PutMetricAlarm: Namespace=AWS/AppSync, MetricName=4XXError, Dimensions=[{GraphQLAPIId: <apiId>}], Statistic=Sum, Period=60, EvaluationPeriods=1, Threshold=3, ComparisonOperator=GreaterThanOrEqualToThreshold, TreatMissingData=notBreaching, AlarmActions=[an SNS topic subscribed to an SQS queue]. Wait for both alarms to settle in OK.
3. Block until the start of a wall-clock minute M. POST 4 GraphQL queries to api A's GRAPHQL uri with a forged x-api-key (each answers 401 UnauthorizedException).
4. Immediately poll GetMetricStatistics for api A's 4XXError Sum over [M, M+60s) and DescribeAlarms for api A's alarm, and receive from the SQS queue.
5. Observe that Sum=4, StateValue=ALARM and the SNS notification are all available within a few seconds — still inside minute M — instead of only after M's 60-second period has closed and been evaluated.
