Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_wait_for#29|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 129d6a06bf6e85c35ddd8abd673a368617c1a816

# application-autoscaling__cloudwatch__ecs: the ActionsEnabled=false alarm / EnableAlarmActions step-scaling scenario never settles, so the muted-then-unmuted step policy reaches no verdict

> _Note: this issue was identified against the code base at commit `129d6a06bf6e85c35ddd8abd673a368617c1a816`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricAlarm

## Description
Cause 1 of 1: a CloudWatch metric alarm created with ActionsEnabled=false whose AlarmActions name an Application Auto Scaling StepScaling policy ARN never drives the documented muted / un-muted sequence to a settled state, and the whole scenario is killed at the runner's 60 s wall clock without a single one of its assertions being reached.
  AWS: recorded behavior only for the end-to-end sequence; the pieces are modelled and documented. Smithy: cloudwatch PutMetricAlarm.ActionsEnabled (boolean, default true) with AlarmActions holding an Application Auto Scaling policy ARN; cloudwatch DisableAlarmActions/EnableAlarmActions and SetAlarmState; application-autoscaling PutScalingPolicy (PolicyType StepScaling, StepScalingPolicyConfiguration.AdjustmentType ChangeInCapacity, StepAdjustments, Cooldown, MetricAggregationType) and DescribeScalingActivities over ServiceNamespace `ecs`, ScalableDimension `ecs:service:DesiredCount`. AWS documents (API_DisableAlarmActions, monitoring/alarm-actions) that an alarm with actions disabled still evaluates and still transitions to ALARM, but runs NO action on that transition: DescribeScalingActivities records no new activity, DescribeAlarmHistory with HistoryItemType=Action returns an empty list, and the ECS service's desiredCount is unchanged. After EnableAlarmActions, DescribeAlarms reports ActionsEnabled=true, and the NEXT transition to ALARM executes the policy: exactly one new ScalingActivity appears with StatusCode `Successful` and Description `Setting desired count to 0.`, DescribeServices reports desiredCount 0, and DescribeAlarmHistory grows one Action item whose HistorySummary is `Successfully executed action <policy ARN>` (the sentence is fixed text, the ARN is the PolicyARN PutScalingPolicy returned).
  Emulator: nothing in that sequence settles — the replay reports `Check timed out after 60.0s`, so the process was killed while still blocked. The check's own waits (the 360 s poll for the muted alarm to enter ALARM, the 30 s hold for stray activities, the 360 s poll for the post-enable activity, the 120 s poll for the Action history item) all raise their own quoted AssertionError when exceeded, so a kill instead of a message means the emulator was still inside a call or a poll that never returns a terminal value: the alarm published against with PutMetricData never reaches ALARM, and/or no scaling activity and no Action history item ever appears.
  Why: a client that mutes an alarm while it tunes a step policy and then re-enables it gets neither half of the contract: it cannot observe that the muted alarm withheld the scaling action, and it cannot observe that re-enabling it scales the ECS service — the service's desiredCount never moves and DescribeScalingActivities/DescribeAlarmHistory never report the execution, so no alarm-driven scaling can be verified or relied on.
  Fix: the CloudWatch alarm evaluation/alarm-action state (alarm state transition on ingested datapoints, ActionsEnabled gating, Action history items) together with the Application Auto Scaling step-scaling policy execution path that a policy-ARN alarm action must drive (DescribeScalingActivities record, ECS UpdateService desiredCount).
  Traces: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.

Related open issues that describe the same check but do not carry its replay key in this run (the suite did not mark the check as owned): 20261217T130635Z-application-autoscaling-cloudwatch-ecs-the-muted-alarm-actionsenabled.md, 20261218T062951Z-application-autoscaling-cloudwatch-ecs-the-muted-alarm-actionsenabled-27109f.md, 20261218T111255Z-application-autoscaling-cloudwatch-ecs-the-actions-disabled-alarm-0c3ab8.md. The fixed issue 20261216T235215Z-application-autoscaling-cloudwatch-ecs-the-actions-disabled-alarm.md claimed this scenario; it still reaches no verdict.

## Evidence
Check application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.
Expected (AWS): PutMetricAlarm(ActionsEnabled=false, AlarmActions=[<step policy ARN>], Period 60, EvaluationPeriods 1, Threshold 1.0, GreaterThanOrEqualToThreshold, TreatMissingData=ignore) → after PutMetricData breaches, DescribeAlarms reports StateValue `ALARM`; DescribeScalingActivities shows no new activity over the following window; DescribeAlarmHistory(HistoryItemType=Action) is []; DescribeServices reports desiredCount 1. Then EnableAlarmActions → DescribeAlarms reports ActionsEnabled=true; SetAlarmState(OK) + a second breach → exactly one new ScalingActivity with StatusCode `Successful` and Description `Setting desired count to 0.`; DescribeServices reports desiredCount 0; DescribeAlarmHistory(HistoryItemType=Action) holds one item with HistorySummary `Successfully executed action <PolicyARN>`.
Actual (emulator): `Check timed out after 60.0s` — the check process was killed while still blocked. Every wait inside the check raises its own AssertionError quoting its last read when its budget is exceeded, so the kill shows no step produced a terminal observation: neither the ALARM transition nor any scaling activity nor any Action history item ever appeared. None of the assertions above was evaluated.

## Steps to Reproduce
1. ecs CreateCluster, RegisterTaskDefinition (EC2, bridge, one 32 MiB container) and CreateService with desiredCount 1 and launchType EC2 in a cluster with no container instances.
2. application-autoscaling RegisterScalableTarget(ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount, MinCapacity 0, MaxCapacity 1).
3. application-autoscaling PutScalingPolicy(PolicyType=StepScaling, AdjustmentType=ChangeInCapacity, StepAdjustments=[{MetricIntervalLowerBound 0.0, ScalingAdjustment -1}], Cooldown 0, MetricAggregationType=Maximum) and keep the returned PolicyARN.
4. cloudwatch PutMetricAlarm with ActionsEnabled=false and AlarmActions=[PolicyARN] over a custom metric, Period 60, EvaluationPeriods 1, Threshold 1.0, GreaterThanOrEqualToThreshold, TreatMissingData=ignore.
5. cloudwatch PutMetricData with a breaching value; poll DescribeAlarms for StateValue ALARM.
6. Hold and confirm DescribeScalingActivities records nothing new, DescribeAlarmHistory(HistoryItemType=Action) is empty and desiredCount stays 1.
7. cloudwatch EnableAlarmActions, SetAlarmState(OK), PutMetricData again; poll DescribeScalingActivities for one Successful activity `Setting desired count to 0.`, DescribeServices for desiredCount 0 and DescribeAlarmHistory for the `Successfully executed action <PolicyARN>` item.
8. Observe the sequence never settles and the check is killed at the runner's 60 s budget.
9. Replay: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.
