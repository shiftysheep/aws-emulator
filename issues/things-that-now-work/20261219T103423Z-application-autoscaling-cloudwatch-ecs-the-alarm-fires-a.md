Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action|_wait_for#33|Timeout|return last
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# application-autoscaling__cloudwatch__ecs: the alarm-fires-a-step-policy-ARN scenario reaches no verdict — no new scaling activity ever settles Successful inside the budget

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingActivities

## Description
Cause 1 of 1: a CloudWatch metric alarm whose AlarmActions name an Application Auto Scaling step-scaling policy ARN never drives that policy to an observable, settled outcome — the scenario produces no verdict at all inside its replay budget.

AWS:      recorded behavior only (the Smithy models constrain neither activity counts nor alarm-action timing; CloudWatch documents the gate at the alarm-actions guide, Application Auto Scaling at API_PutScalingPolicy). Once a breaching datapoint lands and the alarm transitions to ALARM, the policy executes ONCE: DescribeScalingActivities for ServiceNamespace=ecs / ResourceId=service/<cluster>/<service> / ScalableDimension=ecs:service:DesiredCount gains exactly one new activity whose Description is 'Setting desired count to <N>.' (fixed text 'Setting desired count to ' plus the count the step adjustment lands on, '.'), whose Cause is 'monitor alarm <alarm name> in state ALARM triggered policy <policy name>' (fixed text with the alarm and policy names taken from the request) and whose StatusCode reaches 'Successful'; DescribeServices then reports that same desiredCount; and DescribeAlarmHistory(HistoryItemType='Action') holds exactly one item whose HistorySummary is 'Successfully executed action <policy ARN>' (fixed text 'Successfully executed action ' plus the policy ARN from the alarm's AlarmActions).

Emulator: the check is killed at the suite's 60 s budget ('Error: Check timed out after 60.0s') with nothing graded. Its completion wait is `new = [activities not seen before]`, done when `bool(new) and all(a['StatusCode'] == 'Successful' for a in new)`, so the budget is spent with that predicate never satisfied: either no activity is recorded for the alarm's action at all, or a recorded activity never leaves a non-terminal StatusCode. This is a regression against the earlier state of this same check: open issue 20261217T070027Z-application-autoscaling-cloudwatch-ecs-one-alarm-breach-logs.md records that the same wait DID complete at commit c5e27df55e9d73157e80501985ef2547d59981df and the check then failed on the activity COUNT (two activities, the extra one 'Attempting to scale due to alarm triggered'), i.e. the activities were produced and read Successful; at this commit the wait no longer completes at all. Neither that issue nor the sibling 20261217T085447Z-application-autoscaling-cloudwatch-ecs-a-step-policy-fired.md carries this check's current replay key (the suite did not mark the check OWNED or ALREADY FILED), and 20261218T062951Z-...-the-muted-alarm-actionsenabled-27109f.md covers the ActionsEnabled gate rather than this plain firing path; a triager may merge this with 20261217T070027Z.

Why:     a client cannot observe alarm-driven step scaling at all: a scaling runbook that waits for DescribeScalingActivities to report a Successful activity (the documented way to confirm a policy ran) never gets one, so neither the desiredCount change nor the alarm's Action history can be confirmed, and automation built on that signal hangs instead of proceeding.

Fix:     the Application Auto Scaling alarm-action execution path and its scaling-activity ledger — the alarm's action dispatch into step-policy execution plus the activity record's terminal StatusCode/StatusMessage for `ecs:service:DesiredCount` targets, and the CloudWatch alarm-history Action item written beside it.

Traces:  failing check application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action (verdict mismatch, 'Check timed out after 60.0s').

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed, 172 mismatched, 62 errored, bootstrap_signal false. Service heading `### application-autoscaling__cloudwatch__ecs`: 0/2 (0%), 2 failed; the sibling check is marked OWNED, this one carries no OWNED / ALREADY FILED marker.

[mismatch] application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action
  Expected (AWS): exactly one new scaling activity, Description 'Setting desired count to 0.', Cause 'monitor alarm <alarm> in state ALARM triggered policy <policy>', StatusCode 'Successful'; DescribeServices desiredCount 0; one DescribeAlarmHistory Action item 'Successfully executed action <policy ARN>'.
  Actual (emulator): 'Error: Check timed out after 60.0s' — the check never completes, so none of the above is served. The unsatisfied wait is the check's `_wait_for(_new_activity, 'a successful scaling activity from the alarm's policy', 360)`, whose predicate is `bool(new) and all(a['StatusCode'] == 'Successful' for a in new)`.
  Contrast: at commit c5e27df55e9d73157e80501985ef2547d59981df the same wait completed and the check failed its next assertion ('one breach gave 2 scaling activities'), per open issue 20261217T070027Z.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateCluster, RegisterTaskDefinition (networkMode bridge, requiresCompatibilities EC2) and CreateService with desiredCount 1, launchType EC2, in a cluster with no container instances.
3. RegisterScalableTarget ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount, MinCapacity 0, MaxCapacity 1.
4. PutScalingPolicy PolicyType=StepScaling with StepAdjustments [{MetricIntervalLowerBound: 0.0, ScalingAdjustment: -1}], Cooldown 0, MetricAggregationType Maximum; keep the returned PolicyARN.
5. PutMetricAlarm on a custom namespace metric with Period 60, EvaluationPeriods 1, Threshold 1.0, ComparisonOperator GreaterThanOrEqualToThreshold, TreatMissingData ignore and AlarmActions=[<PolicyARN>].
6. PutMetricData a breaching datapoint (Value 5.0).
7. Poll DescribeScalingActivities for the resource id until a new activity reads StatusCode 'Successful'. Observed: no such activity appears; the scenario consumes the whole budget and is killed with nothing graded (no desiredCount change and no DescribeAlarmHistory Action item are ever observable).
