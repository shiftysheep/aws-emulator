Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_wait_for#34|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: a4bfd80e2a0fc009087ef858aa00bd791924c35e

# application-autoscaling__cloudwatch__ecs: the muted-alarm (ActionsEnabled=false) then EnableAlarmActions step-scaling scenario still reaches no verdict — the check is killed at its budget

> _Note: this issue was identified against the code base at commit `a4bfd80e2a0fc009087ef858aa00bd791924c35e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableAlarmActions

## Description
Cause 1 of 1: an alarm created with ActionsEnabled=false and later enabled with EnableAlarmActions never drives its Application Auto Scaling step policy to an OBSERVABLE outcome — the scenario produces no verdict at all inside its budget.

AWS:      recorded behavior only (no model constraint covers the sequencing; CloudWatch documents the gate at API_DisableAlarmActions and the alarm-actions guide). While ActionsEnabled=false the alarm still evaluates and transitions to ALARM but runs no action: DescribeScalingActivities for the scalable target gains no activity, DescribeAlarmHistory(HistoryItemType='Action') stays empty and the ECS service's desiredCount is unchanged. After EnableAlarmActions, DescribeAlarms reports ActionsEnabled true and the next transition into ALARM executes the policy: one scaling activity whose Description is 'Setting desired count to <N>.' (fixed text 'Setting desired count to ', variable <N> the count the step adjustment lands on) reaching StatusCode 'Successful', DescribeServices reporting that same desiredCount, and exactly one Action history item whose HistorySummary is 'Successfully executed action <policy ARN>' (fixed text 'Successfully executed action ', variable part the policy ARN from the request).

Emulator: replay reports 'Error: Check timed out after 60.0s' — no response is recorded for the muted phase, the enable phase or the alarm-history phase, so neither the withholding of the scaling action while actions are disabled nor its execution after EnableAlarmActions is observable. Hypothesis: the check's completion wait requires every NEW scaling activity to read StatusCode 'Successful', and in this checkout no activity of an `ecs:service:DesiredCount` target ever leaves 'InProgress' (the ECS fulfilment gate reported separately for the `application-autoscaling__ecs` heading in this same sweep), so that wait can never be satisfied and the check is killed at its budget.

Why:      a client cannot use ActionsEnabled / EnableAlarmActions to gate scaling: it has no way to confirm that a muted alarm withheld its scaling action or that enabling actions resumed it, so a scaling runbook built on that gate silently has no verifiable effect.

Fix:      the alarm-action execution path linking a CloudWatch metric alarm's ActionsEnabled state to Application Auto Scaling step-policy execution — the alarm evaluation/action dispatch plus the scaling-activity and alarm-history records it must write — and, for the completion signal, the activity ledger's terminal status for ECS targets.

Traces:   failing check application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled. The open issue 20261217T130635Z-application-autoscaling-cloudwatch-ecs-the-muted-alarm-actionsenabled.md describes this same scenario but does not carry this check's current replay key (the suite did not mark the check OWNED), and the siblings 20261217T085447Z-application-autoscaling-cloudwatch-ecs-a-step-policy-fired.md and 20261217T070027Z-application-autoscaling-cloudwatch-ecs-one-alarm-breach-logs.md cover the double-activity wording rather than the ActionsEnabled gate; a triager may merge this with 20261217T130635Z.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 155/168 passed, 11 mismatched, 2 errored, bootstrap_signal false. Service heading `### application-autoscaling__cloudwatch__ecs`: 1/2, 1 failed — the check below, carrying no ALREADY FILED / OWNED marker.

[mismatch] application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
  Expected (AWS): while ActionsEnabled=false — the alarm reaches StateValue ALARM, DescribeScalingActivities gains no new activity, DescribeAlarmHistory(HistoryItemType='Action') returns [], DescribeServices reports the unchanged desiredCount. After EnableAlarmActions — DescribeAlarms reports ActionsEnabled true, one new activity 'Setting desired count to <N>.' reaching StatusCode 'Successful', DescribeServices reports <N>, and one Action history item 'Successfully executed action <policy ARN>'.
  Actual (emulator): 'Error: Check timed out after 60.0s' — the check never completes, so none of the above is served. The check's wait predicate is `bool(new) and all(a['StatusCode'] == 'Successful' for a in new)` over the activities added after the alarm fired.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateCluster, RegisterTaskDefinition (bridge, EC2) and CreateService with desiredCount 1 in a cluster with no container instances.
3. RegisterScalableTarget ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount, MinCapacity 0, MaxCapacity 1.
4. PutScalingPolicy PolicyType=StepScaling with StepAdjustments [{MetricIntervalLowerBound: 0.0, ScalingAdjustment: -1}], Cooldown 0, MetricAggregationType Maximum.
5. PutMetricAlarm on the driver metric with ActionsEnabled=false and AlarmActions=[<policy ARN>].
6. PutMetricData a breaching datapoint, poll DescribeAlarms until ALARM, then read DescribeScalingActivities, DescribeAlarmHistory(HistoryItemType='Action') and DescribeServices — nothing should have scaled.
7. EnableAlarmActions, SetAlarmState OK, PutMetricData the breaching datapoint again, then poll DescribeScalingActivities for a new activity reaching StatusCode='Successful', DescribeServices for the scaled-in desiredCount, and DescribeAlarmHistory for the single 'Successfully executed action <policy ARN>' item. Observed: the sequence never completes — no activity of the target ever leaves 'InProgress' and the check is killed at its budget.
