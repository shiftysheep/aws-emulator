Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action|_wait_for#24|Timeout|time.sleep(2)
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_seen_over#17|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# application-autoscaling__cloudwatch__ecs: an alarm whose AlarmActions names a StepScaling PolicyARN never runs the policy, so no scaling activity is ever produced

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1: a CloudWatch metric alarm whose AlarmActions carries an Application Auto Scaling scalingPolicy ARN does not execute that policy when the alarm transitions to ALARM, so DescribeScalingActivities never gains a new activity and the alarm-driven step-scaling scenario reaches no verdict at all.

AWS: PutScalingPolicy(PolicyType=StepScaling) returns a PolicyARN of the form arn:aws:autoscaling:<region>:<account>:scalingPolicy:<id>:resource/ecs/service/<cluster>/<service>:policyName/<policyName>, and CloudWatch creates an alarm action for it. One period after a breaching datapoint lands, the alarm goes to ALARM, invokes the policy, and Application Auto Scaling records exactly one scaling activity whose StatusCode becomes Successful, whose Description is "Setting desired count to <n>." and whose Cause is "monitor alarm <alarmName> in state ALARM triggered policy <policyName>" (the fixed text is the sentence frame; <n>, <alarmName> and <policyName> come from the request and the target's current capacity). The ECS service's desiredCount then reads the stepped value, and DescribeAlarmHistory(HistoryItemType="Action") holds one item with HistorySummary "Successfully executed action <policyARN>". Smithy (application-autoscaling): PutScalingPolicy -> PolicyARN; DescribeScalingActivities -> ScalingActivities[].{StatusCode,Description,Cause}. Smithy (cloudwatch): PutMetricAlarm.AlarmActions, DescribeAlarmHistory.HistoryItemType=Action. For the ActionsEnabled=false twin, AWS withholds the action entirely while actions are disabled and runs it only after EnableAlarmActions.

Emulator: neither check ever observes a new scaling activity. Both spend their entire run inside the bounded poll for "a successful scaling activity from the alarm's policy" (budget 360 s in the check) and are killed by the suite at 60 s with no further output, so no scaling activity, no desiredCount change and no Action history item is ever served. Nothing downstream of the alarm transition is graded, including the ActionsEnabled=false/EnableAlarmActions differential.

Why: a client that wires an Application Auto Scaling step policy to a CloudWatch alarm sees the alarm breach and nothing happen — the service is never scaled, DescribeScalingActivities stays empty, and the alarm's history records no action. Autoscaling behaviour cannot be exercised against the emulator at all.

Fix: the CloudWatch alarm-action dispatcher must recognise an arn:aws:autoscaling:...:scalingPolicy:... action target and invoke Application Auto Scaling's ExecutePolicy path; Application Auto Scaling's step-policy execution must write the activity (StatusCode/Description/Cause), update the ECS service's desiredCount, and CloudWatch must append the Action item to the alarm history. The ActionsEnabled gate belongs in the same dispatcher.

Traces: the two failing checks below (both end as "Check timed out after 60.0s").

## Evidence
Expected (AWS): one new ScalingActivity with StatusCode=Successful, Description "Setting desired count to 0.", Cause "monitor alarm <alarm> in state ALARM triggered policy <policy>"; ECS desiredCount 0; one DescribeAlarmHistory Action item with HistorySummary "Successfully executed action <policyARN>".
Actual (emulator): no new activity ever appears. Both checks are killed inside the wait: "Error: Check timed out after 60.0s" — the harness never gets past `_wait_for(_new_activity, "a successful scaling activity from the alarm's policy", 360)`.

## Steps to Reproduce
1. Create an ECS service wanting one task; register a scalable target (ServiceNamespace=ecs, ScalableDimension=ecs:service:DesiredCount, Min 0 / Max 1).
2. PutScalingPolicy(PolicyType=StepScaling, StepAdjustments=[{MetricIntervalLowerBound:0, ScalingAdjustment:-1}], Cooldown=0, MetricAggregationType=Maximum) and keep the returned PolicyARN.
3. PutMetricAlarm over a custom namespace/metric with Dimensions=[{Service:<service>}], Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator=GreaterThanOrEqualToThreshold, AlarmActions=[<PolicyARN>].
4. PutMetricData with Value=5.0 on that metric.
5. Poll DescribeScalingActivities for the target: no new activity ever appears, and ECS describe_services keeps desiredCount=1; DescribeAlarmHistory(HistoryItemType="Action") stays empty.
6. Repeat with ActionsEnabled=false then EnableAlarmActions: the action is still never executed.
