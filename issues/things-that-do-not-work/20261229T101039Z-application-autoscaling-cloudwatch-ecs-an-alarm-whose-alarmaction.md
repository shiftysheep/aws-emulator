Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action|_wait_for#33|Timeout|return last
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f5e54ec7c514f35696fd3d605b11145f854dad78

# application-autoscaling__cloudwatch__ecs: an alarm whose AlarmAction is a step policy's PolicyARN never runs the policy — no scaling activity, no desiredCount change and no Action history become observable (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `f5e54ec7c514f35696fd3d605b11145f854dad78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
One root cause, grounded in the single failing behavioral check listed under '### application-autoscaling__cloudwatch__ecs' that the suite marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the happy path of alarm-driven Application Auto Scaling — a breaching CloudWatch metric alarm whose AlarmActions entry is an Application Auto Scaling StepScaling PolicyARN — never reaches an observable end state, so a client polling for the scaling activity, the new desiredCount or the Action history item polls forever. Failing check id for this cause: application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action.

AWS:      PutScalingPolicy on ServiceNamespace 'ecs', ResourceId 'service/<cluster>/<service>', ScalableDimension 'ecs:service:DesiredCount' with PolicyType 'StepScaling' returns a PolicyARN of the fixed shape arn:aws:autoscaling:<region>:<account>:scalingPolicy:<id>:resource/ecs/service/<cluster>/<service>:policyName/<policy name> (only region, account, the generated id, cluster/service and policy name are values from the request/state), and DescribeScalingPolicies echoes that same ARN. Used as a CloudWatch AlarmActions entry, that ARN is executed when the alarm transitions to ALARM: with StepAdjustments [{MetricIntervalLowerBound: 0.0, ScalingAdjustment: -1}], AdjustmentType 'ChangeInCapacity', Cooldown 0 and a service at desiredCount 1 with MinCapacity 0, the execution drives ECS UpdateService so DescribeServices reports desiredCount 0, and DescribeScalingActivities (Smithy, com.amazonaws.applicationautoscaling#AnyScaleFrontendService: ServiceNamespace @required, ResourceId @length 1-1600, ScalableDimension enum, paginated on NextToken/ScalingActivities) gains exactly ONE new activity for that ResourceId/ScalableDimension with StatusCode 'Successful', Description the fixed text 'Setting desired count to ' + <the new desired count> + '.' and Cause the fixed text 'monitor alarm ' + <alarm name> + ' in state ALARM triggered policy ' + <policy name>. CloudWatch records the execution as one DescribeAlarmHistory item of HistoryItemType 'Action' (Smithy cloudwatch: DescribeAlarmHistory takes HistoryItemType/ScanBy and returns AlarmHistoryItems) whose HistorySummary is the fixed text 'Successfully executed action ' + <the policy ARN>.

Emulator: the check never completes; the replay verdict is, verbatim, 'Error: Check timed out after 60.0s'. The scenario publishes one breaching datapoint with PutMetricData and then polls, bounded (360 s for a new Successful scaling activity, then 120 s for the Action history item); the emulator produced none of the awaited observations before the process was killed. Hypothesis (stated by neither the model nor a recording): either the alarm never evaluates the published datapoint into ALARM, or a transition into ALARM does not execute an AlarmActions entry that is an Application Auto Scaling scalingPolicy ARN (so no activity is recorded and ECS UpdateService is never called), or the execution is never written to alarm history as an 'Action' item; the replay output does not say which of the two waits expired, so a fixer must re-replay the check to localize it. Related open issues that do NOT cover this one: 20261228T214121Z-application-autoscaling-cloudwatch-ecs-an-alarm-created-with.md and 20261229T043825Z-application-autoscaling-cloudwatch-ecs-an-alarm-created-with-aa129f.md cover the ActionsEnabled=false (muted alarm) variant, and 20261226T104344Z-application-autoscaling-ecs-a-step-scaling-activity-is.md covers an activity reported Successful too early; none of them carries this check's replay key, and this check never gets as far as an activity at all.

Why:      alarm-driven step scaling — the documented way to scale an ECS service from a CloudWatch alarm — produces no effect: the service's desiredCount is never adjusted, DescribeScalingActivities never shows the action, and DescribeAlarmHistory never records it, so a client that waits on any of these (console, CDK smoke test, autoscaling runbook) blocks indefinitely rather than failing, and capacity never follows the metric.

Fix:      the CloudWatch crate's alarm evaluation / action-execution component, where an AlarmActions entry naming an Application Auto Scaling scalingPolicy ARN must execute that policy and append an 'Action' AlarmHistoryItem, together with the Application Auto Scaling policy-execution path it invokes (record the scaling activity with its Description/Cause and StatusCode, and call ECS UpdateService to move desiredCount).

Traces:   application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action.

## Evidence
Failing check application-autoscaling__cloudwatch__ecs.alarm-firing-a-step-policy-arn-scales-the-service-in-and-logs-the-action — verdict [mismatch].

Detail verbatim:
  Error: Check timed out after 60.0s

Scenario shape (from the replayed check source): ecs.CreateCluster (no container instances) + RegisterTaskDefinition + CreateService(desiredCount=1, launchType='EC2'); RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=0, MaxCapacity=1); PutScalingPolicy(PolicyType='StepScaling', StepScalingPolicyConfiguration={AdjustmentType:'ChangeInCapacity', StepAdjustments:[{MetricIntervalLowerBound:0.0, ScalingAdjustment:-1}], Cooldown:0, MetricAggregationType:'Maximum'}); PutMetricAlarm(Namespace='Sim2Real/StepScaling', MetricName='IdleSignal', Dimensions=[{Name:'Service', Value:<service>}], Statistic='Maximum', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanOrEqualToThreshold', TreatMissingData='ignore', AlarmActions=[<PolicyARN>]); PutMetricData(Value=5.0).

Expected (AWS), in order:
  1. PutScalingPolicy returns a PolicyARN matching arn:aws:autoscaling:<region>:<account>:scalingPolicy:<id>:resource/ecs/service/<cluster>/<service>:policyName/<policy> and DescribeScalingPolicies lists exactly that ARN;
  2. after the breaching datapoint, DescribeScalingActivities shows exactly one NEW activity with StatusCode 'Successful', Description 'Setting desired count to 0.' and Cause 'monitor alarm <alarm> in state ALARM triggered policy <policy>' (polled up to 360 s);
  3. ecs.DescribeServices reports desiredCount 0;
  4. cloudwatch.DescribeAlarmHistory(HistoryItemType='Action', ScanBy='TimestampAscending') holds exactly one item with HistorySummary 'Successfully executed action <PolicyARN>' (polled up to 120 s).

Actual (emulator): none of the post-breach observations arrived — the check's process outlived its 60 s budget while polling and was killed, i.e. the emulator leaves the sequence permanently unresolved rather than answering with a wrong value.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ecs.CreateCluster (no container instances), ecs.RegisterTaskDefinition (EC2/bridge), ecs.CreateService(desiredCount=1, launchType='EC2').
3. application-autoscaling.RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=0, MaxCapacity=1).
4. application-autoscaling.PutScalingPolicy(PolicyName=<policy>, PolicyType='StepScaling', StepScalingPolicyConfiguration={AdjustmentType:'ChangeInCapacity', StepAdjustments:[{MetricIntervalLowerBound:0.0, ScalingAdjustment:-1}], Cooldown:0, MetricAggregationType:'Maximum'}); keep the PolicyARN and confirm DescribeScalingPolicies echoes it.
5. cloudwatch.PutMetricAlarm(Namespace='Sim2Real/StepScaling', MetricName='IdleSignal', Dimensions=[{Name:'Service', Value:<service>}], Statistic='Maximum', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanOrEqualToThreshold', TreatMissingData='ignore', AlarmActions=[<PolicyARN>]).
6. cloudwatch.PutMetricData(Namespace='Sim2Real/StepScaling', MetricData=[{MetricName:'IdleSignal', Dimensions:[{Name:'Service', Value:<service>}], Value:5.0, Unit:'Count'}]).
7. Poll application-autoscaling.DescribeScalingActivities(ServiceNamespace='ecs', ResourceId=<resource id>, ScalableDimension='ecs:service:DesiredCount') for a new activity with StatusCode 'Successful', Description 'Setting desired count to 0.' and Cause 'monitor alarm <alarm> in state ALARM triggered policy <policy>' — observe that none appears.
8. ecs.DescribeServices: expected desiredCount 0; and cloudwatch.DescribeAlarmHistory(AlarmName=<alarm>, HistoryItemType='Action') : expected one item 'Successfully executed action <PolicyARN>' — observe neither arrives.
9. Re-replay the check id in trace_ids (it currently exhausts its budget while polling).
