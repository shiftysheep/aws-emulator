Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_wait_for#35|Timeout|return last
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: fc70540fe4ec9fd9a97996d3773a2aee40ed9dfb

# application-autoscaling__cloudwatch__ecs: a muted alarm's step-scaling differential never reaches a verdict — the alarm/policy pipeline stalls before any scaling activity is served

> _Note: this issue was identified against the code base at commit `fc70540fe4ec9fd9a97996d3773a2aee40ed9dfb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1: the ActionsEnabled=false -> EnableAlarmActions differential for an Application Auto Scaling StepScaling policy wired to a CloudWatch alarm never completes: the check is killed by the suite at its 60 s budget while polling the alarm/activity pipeline, so neither the withheld-action phase nor the post-enable scaling is ever graded.

Note: the open issue 20261227T105548Z-application-autoscaling-cloudwatch-ecs-an-alarm-whose-alarmactions.md describes the alarm-action dispatcher not invoking a scalingPolicy ARN and names this check among its trace ids, but the replay suite does not mark this failure as owned by it (its recorded replay key for this check is a different step, `_seen_over#17`), so this check is still failing and unclaimed. The cause below should be closed together with that issue, or that issue's key updated to cover the step this run stalls at.

AWS: Smithy (com.amazonaws.applicationautoscaling#AnyScaleFrontendService) PutScalingPolicy(PolicyType=StepScaling, StepScalingPolicyConfiguration{AdjustmentType, StepAdjustments, Cooldown, MetricAggregationType}) returns PolicyARN; DescribeScalingActivities returns ScalingActivities[].{ActivityId, StatusCode, Description, Cause}. Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) PutMetricAlarm carries AlarmActions and ActionsEnabled; EnableAlarmActions/DisableAlarmActions toggle it; DescribeAlarmHistory(HistoryItemType=Action) lists executed actions. AWS behavior for this scenario: with ActionsEnabled=false the alarm still evaluates the breaching datapoint and transitions to ALARM, but the action is withheld — DescribeScalingActivities gains no activity, DescribeAlarmHistory(HistoryItemType=Action) stays empty and the ECS service keeps desiredCount=1. After EnableAlarmActions the alarm reads ActionsEnabled=true, and the next transition into ALARM executes the policy: exactly one new ScalingActivity appears with StatusCode=Successful and Description "Setting desired count to <n>." (fixed sentence frame; <n> is the stepped capacity computed from the target's current capacity and the StepAdjustments), the ECS service's desiredCount reads that value, and one alarm-history Action item appears with HistorySummary "Successfully executed action <policyARN>" (fixed text; <policyARN> is the ARN PutScalingPolicy returned).

Emulator: the check produces no verdict at all — "Error: Check timed out after 60.0s". It is killed inside one of its bounded polls over the alarm/activity pipeline (the check budgets 360 s for the alarm to enter ALARM and 360 s for the resulting activity), so the emulator serves neither the alarm transition nor any ScalingActivity, no desiredCount change and no Action history item within the suite's budget. None of the differential — withheld while muted, executed once enabled — is observable.

Why: a client that mutes an alarm with DisableAlarmActions/ActionsEnabled=false and later re-enables it cannot verify either half of the contract against the emulator: no scaling ever happens, so the muted phase passes vacuously and the enabled phase never scales the ECS service. Alarm-driven Application Auto Scaling simply does not work, and the ActionsEnabled gate it is supposed to be guarded by is untestable.

Fix: the CloudWatch alarm evaluation + action dispatch path (alarm state transition from PutMetricData, and dispatch of an arn:aws:autoscaling:...:scalingPolicy:... action target into Application Auto Scaling's policy execution), the Application Auto Scaling step-policy execution that must write the ScalingActivity and update the ECS service's desiredCount, and the alarm-history writer that must append the Action item. The ActionsEnabled gate belongs in the same dispatcher so the action is withheld while false and runs on the first transition after EnableAlarmActions.

Traces: the failing check below (ends as "Check timed out after 60.0s").

## Evidence
Expected (AWS): while ActionsEnabled=false — alarm StateValue reaches ALARM, DescribeScalingActivities gains no new activity, DescribeAlarmHistory(HistoryItemType=Action) == [], ECS desiredCount == 1. After EnableAlarmActions — DescribeAlarms reports ActionsEnabled=true, and after re-arming (SetAlarmState OK) and a new breaching datapoint exactly one new ScalingActivity appears with StatusCode=Successful and Description "Setting desired count to 0.", ECS desiredCount == 0, and one Action history item with HistorySummary "Successfully executed action <policyARN>".
Actual (emulator): "Error: Check timed out after 60.0s" — the run is killed inside the bounded poll of the alarm/activity pipeline with no assertion reached; no scaling activity, no desiredCount change and no Action history item is ever served.

## Steps to Reproduce
1. Create an ECS cluster, register a task definition and create a service with desiredCount=1 (launchType=EC2, no container instances).
2. RegisterScalableTarget(ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount, MinCapacity=0, MaxCapacity=1).
3. PutScalingPolicy(PolicyType=StepScaling, StepAdjustments=[{MetricIntervalLowerBound:0.0, ScalingAdjustment:-1}], Cooldown=0, MetricAggregationType=Maximum); keep the returned PolicyARN.
4. PutMetricAlarm(Namespace=<custom>, MetricName=IdleSignal, Dimensions=[{Service:<service>}], Statistic=Maximum, Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator=GreaterThanOrEqualToThreshold, TreatMissingData=ignore, ActionsEnabled=false, AlarmActions=[<PolicyARN>]).
5. PutMetricData(Value=5.0) on that metric and poll DescribeAlarms for StateValue=ALARM — expected to reach ALARM with no scaling activity and no Action history item; the emulator never gets a verdict here.
6. EnableAlarmActions(AlarmNames=[<alarm>]), SetAlarmState(StateValue=OK), PutMetricData(Value=5.0) again, then poll DescribeScalingActivities: expected one Successful activity "Setting desired count to 0." and ECS desiredCount 0; the emulator serves none.
