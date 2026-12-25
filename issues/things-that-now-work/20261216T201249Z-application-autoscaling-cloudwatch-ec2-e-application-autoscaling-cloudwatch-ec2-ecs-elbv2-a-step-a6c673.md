Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-suspended-scale-in-holds-while-scale-out-still-fires
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 658e182e3126e10a1e0cbbf9630ec7cc642d4d0d

# application-autoscaling__cloudwatch__ec2__ecs__elbv2: a step policy whose alarm STAYS in ALARM never adds the next step once its Cooldown has elapsed, so the continuing-alarm scenario reaches no verdict inside its budget

> _Note: this issue was identified against the code base at commit `658e182e3126e10a1e0cbbf9630ec7cc642d4d0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
1 net-new root cause in the alarm-driven execution of an Application Auto Scaling StepScaling policy on an ECS scalable target (ecs:service:DesiredCount).

Cause 1 of 1: a CloudWatch alarm that remains continuously in ALARM across a step policy's Cooldown never produces the SECOND capacity movement once that cooldown, measured from the first activity's EndTime, has elapsed. The check burns its entire 600 s wall budget in bounded polls and is killed with no verdict.
  AWS:      Smithy (com.amazonaws.applicationautoscaling#PutScalingPolicy): PolicyType=StepScaling carries StepScalingPolicyConfiguration{AdjustmentType, MetricAggregationType, Cooldown, StepAdjustments}; the response returns PolicyARN (required) and Alarms, and that PolicyARN is what a CloudWatch alarm's AlarmActions names. DescribeScalingActivities returns ScalingActivities whose StartTime/EndTime bound each movement and whose Cause names the alarm and the policy. AWS's step-scaling documentation (https://docs.aws.amazon.com/autoscaling/application/userguide/step-scaling-policy-overview.html) states the rule the check encodes: while an alarm stays in ALARM the policy keeps being invoked; those invocations add nothing while the cooldown is in effect; the cooldown runs from the END of the preceding scaling activity; once it has passed the SAME still-in-ALARM alarm applies the next step adjustment. Recorded behavior: on real AWS the whole sequence (alarm -> first activity -> 120 s cooldown -> second activity) completes well inside the check's 600 s budget.
  Emulator: the check process outlives its 600 s budget and is killed ("the check timed out: its process outlived its 600s budget and was killed"). No assertion is reached, so one of its bounded polls — the alarm reaching ALARM on a sustained breach, desiredCount rising from 1 to 2, the first activity acquiring an EndTime, or the continuing alarm adding the next step after the 120 s cooldown — never converged. Hypothesis: the policy is applied only on an alarm's TRANSITION into ALARM, so an alarm that never leaves ALARM is never re-evaluated and the post-cooldown movement never happens.
  Why:      a client that relies on sustained-breach step scaling (the normal production shape — an alarm sits in ALARM for as long as load persists) sees capacity move once and then stop forever. Autoscaling stalls at the first step, the service stays under-provisioned, and DescribeScalingActivities offers no explanation.
  Fix:      the alarm-driven step-scaling execution path in this service's state (the component that consumes current alarm state and appends capacity changes / scaling activities), not the reporting handlers: a policy whose alarm is CURRENTLY in ALARM must keep being invoked while it stays there, be suppressed while the cooldown measured from the previous activity's EndTime is in effect, and apply the next StepAdjustment once that window has passed.
  Related: open issue 20261216T164816Z-application-autoscaling-cloudwatch-ec2-e-application-autoscaling-cloudwatch-ec2-ecs-elbv2-a-step.md describes the same scenario; the replay report does NOT mark this check as OWNED by it or ALREADY FILED, so it is filed here and that issue is named rather than assumed to cover it.
  Traces:   failing check application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 138/150 passed, 12 mismatched, 0 errored, 0 skipped, bootstrap_signal false.

Service heading `### application-autoscaling__cloudwatch__ec2__ecs__elbv2`: 0/2 (0%), 2 failed.

[mismatch] application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends
  Error: the check timed out: its process outlived its 600s budget and was killed

Expected (AWS): the scenario completes inside its budget with a verdict, having observed (a) the alarm in ALARM on a sustained breach, (b) desiredCount moving START -> START+STEP, (c) that activity acquiring an EndTime strictly after its StartTime, (d) no movement of desiredCount inside EndTime + Cooldown, and (e) exactly one further step applied by the SAME still-in-ALARM alarm after that window, with a scaling activity whose StartTime is at or after the window close and whose Cause names the alarm and the policy.
Actual: the process is killed at the 600 s budget before any of the check's own assertions fire — at least one bounded poll never converged, and the second capacity movement never arrived.

The cluster/service names, alarm and policy names, and the absolute timestamps are per-run values and are not part of the requirement; the requirement is that a continuing ALARM yields exactly one further step adjustment once the Cooldown measured from the previous activity's EndTime has elapsed.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an ECS Fargate cluster and a service with desiredCount 1; wait until ECS reports desiredCount 1.
3. RegisterScalableTarget ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount, MinCapacity=1, MaxCapacity=3.
4. PutScalingPolicy PolicyType=StepScaling, AdjustmentType=ChangeInCapacity, MetricAggregationType=Maximum, Cooldown=120, StepAdjustments=[{MetricIntervalLowerBound: 0.0, ScalingAdjustment: 1}]; keep the returned PolicyARN.
5. PutMetricAlarm on a high-resolution custom metric (Period=10, EvaluationPeriods=1, DatapointsToAlarm=1, ComparisonOperator=GreaterThanThreshold, Threshold=50, TreatMissingData=notBreaching) with AlarmActions=[that PolicyARN].
6. PutMetricData a breaching value (75) every few seconds and KEEP publishing for the remainder of the run, so the alarm never leaves ALARM.
7. Poll ECS DescribeServices until desiredCount becomes 2, then DescribeScalingActivities until the activity 'Setting desired count to 2.' carries an EndTime.
8. Keep publishing and keep polling desiredCount. Expected (AWS): it holds at 2 until EndTime + 120 s, then becomes 3, with a second activity whose StartTime is at/after that instant and whose Cause names the alarm and the policy. Observed: no second movement arrives; the check exhausts its 600 s budget and is killed with no verdict.
