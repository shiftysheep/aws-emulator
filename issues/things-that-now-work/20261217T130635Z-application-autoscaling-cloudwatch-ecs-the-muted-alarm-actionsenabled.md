Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_seen_over#17|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# application-autoscaling__cloudwatch__ecs: the muted-alarm (ActionsEnabled=false) then EnableAlarmActions step-scaling scenario never reaches a verdict — the check is killed at its budget

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableAlarmActions

## Description
Cause 1 of 1: an alarm created with ActionsEnabled=false, and later enabled with EnableAlarmActions, never drives its Application Auto Scaling step policy to an observable outcome inside the check's budget.
AWS: PutMetricAlarm with ActionsEnabled=false and AlarmActions=[<scaling policy ARN>] still evaluates the metric and transitions to ALARM, but runs no action: DescribeScalingActivities for the scalable target gains no activity and DescribeAlarmHistory(HistoryItemType="Action") stays empty, so the ECS service's desiredCount is unchanged. After EnableAlarmActions, DescribeAlarms reports ActionsEnabled true, and the next transition into ALARM (here re-armed with SetAlarmState OK then a fresh breaching datapoint) executes the policy: one scaling activity with Description "Setting desired count to 0." and StatusCode Successful appears, DescribeServices reports desiredCount 0, and DescribeAlarmHistory gains exactly one Action item whose HistorySummary is "Successfully executed action <policy ARN>" (fixed text "Successfully executed action ", variable part the policy ARN from the request). Documented by AWS at API_DisableAlarmActions and the alarm-actions guide, both cited by the check; no model constraint covers the sequencing.
Emulator: the scenario produces no verdict at all — replay reports 'Error: Check timed out after 60.0s' with no emulator response recorded for the muted phase, the enable phase or the alarm-history phase, so neither the withholding of the action while actions are disabled nor its execution after EnableAlarmActions is observable.
Why: a client cannot use ActionsEnabled/EnableAlarmActions to gate scaling: it has no way to confirm that a muted alarm withheld its scaling action or that enabling actions resumed it, and a scaling runbook built on that gate silently has no effect it can verify.
Fix: the alarm-action execution path that links a CloudWatch metric alarm's ActionsEnabled state to Application Auto Scaling step-policy execution — the alarm evaluation/action dispatch and the scaling-activity + alarm-history records it must write. The sibling check in the same group is already filed as 20261217T070027Z-application-autoscaling-cloudwatch-ecs-one-alarm-breach-logs.md (one breach logging two scaling activities); that issue does not carry this check's replay key and does not cover the ActionsEnabled gate.
Traces: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.

## Evidence
Expected (AWS): while ActionsEnabled=false — the alarm reaches StateValue ALARM, DescribeScalingActivities gains no new activity, DescribeAlarmHistory(HistoryItemType="Action") returns [], DescribeServices reports desiredCount 1. After EnableAlarmActions — DescribeAlarms reports ActionsEnabled true, one new activity with Description "Setting desired count to 0." and StatusCode Successful, DescribeServices reports desiredCount 0, and one Action history item with HistorySummary "Successfully executed action <policy ARN>".
Actual (emulator): 'Error: Check timed out after 60.0s' — the check (replayed against a registered scalable target with a StepScaling policy of ChangeInCapacity -1, Cooldown 0, MetricAggregationType Maximum, and a muted alarm on Sim2Real/StepScaling IdleSignal) never completes, so none of the above is served.

## Steps to Reproduce
1. CreateCluster, RegisterTaskDefinition (bridge, EC2) and CreateService with desiredCount 1 in a cluster with no container instances.
2. RegisterScalableTarget for ServiceNamespace ecs, ResourceId service/<cluster>/<service>, ScalableDimension ecs:service:DesiredCount, MinCapacity 0, MaxCapacity 1.
3. PutScalingPolicy PolicyType StepScaling with StepAdjustments [{MetricIntervalLowerBound: 0.0, ScalingAdjustment: -1}], Cooldown 0, MetricAggregationType Maximum.
4. PutMetricAlarm on Sim2Real/StepScaling IdleSignal with ActionsEnabled=false, AlarmActions=[<policy ARN>], Threshold 1.0, GreaterThanOrEqualToThreshold, EvaluationPeriods 1, Period 60, TreatMissingData ignore.
5. PutMetricData a breaching datapoint (Value 5.0) and poll DescribeAlarms until ALARM; then poll DescribeScalingActivities and DescribeAlarmHistory(HistoryItemType="Action") and DescribeServices — nothing should have scaled.
6. EnableAlarmActions, SetAlarmState OK, PutMetricData the breaching datapoint again, and poll DescribeScalingActivities / DescribeServices / DescribeAlarmHistory for the single successful scale-in.
