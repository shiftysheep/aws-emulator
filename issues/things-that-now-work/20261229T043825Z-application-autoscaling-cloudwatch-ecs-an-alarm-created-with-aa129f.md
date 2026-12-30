Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_wait_for#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f98582cabf3e2d8f64ff104ca6ca7b10d33fb0d3

# application-autoscaling__cloudwatch__ecs: an alarm created with ActionsEnabled=false still never converges — neither the muted alarm's ALARM transition nor the post-EnableAlarmActions step-scaling activity becomes observable (check killed at its budget)

> _Note: this issue was identified against the code base at commit `f98582cabf3e2d8f64ff104ca6ca7b10d33fb0d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableAlarmActions

## Description
One root cause, grounded in the single failing behavioral check listed under '### application-autoscaling__cloudwatch__ecs' that the suite marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: the muted-alarm / EnableAlarmActions path of alarm-driven Application Auto Scaling never reaches an observable end state, so a client polling for it polls forever. Failing check id for this cause: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.
AWS:      a CloudWatch metric alarm created with PutMetricAlarm(ActionsEnabled=false) still EVALUATES normally: once the configured datapoints breach the threshold its StateValue transitions to ALARM and DescribeAlarms reports StateValue 'ALARM' with ActionsEnabled false, while NO alarm action runs and DescribeAlarmHistory(HistoryItemType='Action') returns an empty AlarmHistoryItems list. After EnableAlarmActions(AlarmNames=[<alarm>]) — Smithy (cloudwatch): EnableAlarmActions.AlarmNames @required, a list of up to 100 names, output Unit, no modelled errors — DescribeAlarms reports ActionsEnabled true, and the NEXT transition into ALARM (here forced with SetAlarmState(AlarmName/StateValue/StateReason, all @required) to 'OK' followed by a fresh breaching PutMetricData) executes the AlarmActions. For an AlarmAction that is an Application Auto Scaling StepScaling policy ARN on ServiceNamespace 'ecs' / ScalableDimension 'ecs:service:DesiredCount', that execution produces a DescribeScalingActivities activity with StatusCode 'Successful' whose Description is the fixed text 'Setting desired count to ' + <the new desired count> + '.', drives ECS UpdateService so DescribeServices reports the new desiredCount, and appends exactly one DescribeAlarmHistory item of HistoryItemType 'Action' whose HistorySummary is the fixed text 'Successfully executed action ' + <the policy ARN>. Only the count and the policy ARN are values from the request/state; the surrounding wording is fixed. References cited by the check: API_DisableAlarmActions and the alarm-actions guide.
Emulator: the check never completes — the replay verdict is, verbatim, 'Error: Check timed out after 60.0s'. The scenario is a sequence of bounded polls (up to 360 s for the muted alarm entering ALARM, a 30 s quiet window, up to 360 s for the step-scaling activity, then up to 120 s for the Action history item) and the emulator produced none of the awaited observations before the process was killed, so at least one of them never becomes true. Hypothesis (stated by neither the model nor a recording): either the emulator does not evaluate an alarm whose ActionsEnabled is false at all, so it never reaches ALARM and the very first wait hangs, or it does not re-arm and execute the actions after EnableAlarmActions + SetAlarmState, or it never records an 'Action' AlarmHistoryItem. The verdict does not say which of the four waits expired, so a fixer must re-replay the check to localize it.
Why:      a client that mutes an alarm for a maintenance window and later calls EnableAlarmActions is left with scaling that never resumes: the service's desiredCount is never adjusted and DescribeAlarmHistory never shows the action, so the documented way to suppress alarm actions without deleting the alarm (DisableAlarmActions/EnableAlarmActions) is unusable, and tooling that waits on these observations blocks indefinitely instead of failing.
Fix:      the CloudWatch crate's alarm evaluation and action-execution component — alarm state evaluation must run independently of ActionsEnabled, EnableAlarmActions must make the next transition into ALARM execute the alarm's AlarmActions, and executing one must append an AlarmHistoryItem of HistoryItemType 'Action' with the 'Successfully executed action <policy ARN>' summary — together with the Application Auto Scaling policy-execution path such an action invokes (record the scaling activity and call ECS UpdateService). The open issue '20261228T214121Z-application-autoscaling-cloudwatch-ecs-an-alarm-created-with.md' describes this same check from an earlier run and is still unfixed; it does not carry this run's replay key (the check now expires at a different poll), so the suite reported the failure as net-new — it should be closed together with that issue. Broader open issues on alarm evaluation and action delivery name the same machinery for other services: '20261024T030130Z-cloudwatch-rds-cloudwatch-metric-alarms-never-evaluate-or-fire-their.md', '20261226T082640Z-cloudwatch-a-metric-alarm-s-alarmactions-still-deliver.md' and '20261228T223451Z-cloudwatch-sns-sqs-cloudwatch-setalarmstate-s-forced-state-is-never-written.md'.
Traces:   application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.

## Evidence
Failing check application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled — verdict [mismatch].

Detail verbatim:
  Error: Check timed out after 60.0s

Scenario shape (from the replayed check source): an ECS service with desiredCount 1 on a cluster with no container instances; RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=0, MaxCapacity=1); PutScalingPolicy(PolicyType='StepScaling', StepScalingPolicyConfiguration={AdjustmentType:'ChangeInCapacity', Cooldown:0, MetricAggregationType:'Maximum', StepAdjustments:[{MetricIntervalLowerBound:0.0, ScalingAdjustment:-1}]}); PutMetricAlarm(Namespace='Sim2Real/StepScaling', MetricName='IdleSignal', Dimensions=[{Name:'Service', Value:<service>}], Statistic='Maximum', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanOrEqualToThreshold', TreatMissingData='ignore', ActionsEnabled=False, AlarmActions=[<PolicyARN>]).

Expected (AWS), in order:
  1. after PutMetricData publishes a breaching datapoint, DescribeAlarms(AlarmNames=[<alarm>], AlarmTypes=['MetricAlarm']) reports StateValue 'ALARM' (polled up to 360 s);
  2. over the next 30 s no new DescribeScalingActivities activity appears, DescribeAlarmHistory(HistoryItemType='Action') is empty, and DescribeServices still reports desiredCount 1;
  3. after EnableAlarmActions, DescribeAlarms reports ActionsEnabled true;
  4. after SetAlarmState(StateValue='OK') and a fresh breaching PutMetricData, DescribeScalingActivities shows exactly one new Successful activity with Description 'Setting desired count to 0.' (polled up to 360 s), DescribeServices reports desiredCount 0, and DescribeAlarmHistory(HistoryItemType='Action') holds one item with HistorySummary 'Successfully executed action <PolicyARN>' (polled up to 120 s). The fixed text of those two messages is 'Setting desired count to ' + <count> + '.' and 'Successfully executed action ' + <policy ARN>; the count 0 and the ARN are this scenario's values.

Actual (emulator): none of these observations arrived — the check's process outlived its 60 s budget while polling and was killed, so the emulator leaves the sequence permanently unresolved rather than answering with a wrong value.

## Steps to Reproduce
1. Clone the checkout and boot the emulator.
2. ecs.CreateCluster (no container instances) and ecs.CreateService with desiredCount 1, launchType EC2.
3. application-autoscaling.RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=0, MaxCapacity=1).
4. application-autoscaling.PutScalingPolicy(PolicyType='StepScaling', StepScalingPolicyConfiguration={AdjustmentType:'ChangeInCapacity', Cooldown:0, MetricAggregationType:'Maximum', StepAdjustments:[{MetricIntervalLowerBound:0.0, ScalingAdjustment:-1}]}); keep the PolicyARN.
5. cloudwatch.PutMetricAlarm over a custom metric with ActionsEnabled=False, AlarmActions=[<PolicyARN>], Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanOrEqualToThreshold', TreatMissingData='ignore'.
6. cloudwatch.PutMetricData publishing a breaching value, then poll cloudwatch.DescribeAlarms for StateValue 'ALARM' — observe whether the muted alarm ever transitions.
7. Confirm no scaling activity and no DescribeAlarmHistory(HistoryItemType='Action') item appeared and desiredCount is still 1.
8. cloudwatch.EnableAlarmActions(AlarmNames=[<alarm>]); confirm DescribeAlarms reports ActionsEnabled true; cloudwatch.SetAlarmState(StateValue='OK', StateReason='rearm after enabling actions'); PutMetricData a breaching value again.
9. Poll application-autoscaling.DescribeScalingActivities for a new Successful activity 'Setting desired count to 0.', ecs.DescribeServices for desiredCount 0, and cloudwatch.DescribeAlarmHistory(HistoryItemType='Action') for 'Successfully executed action <PolicyARN>' — observe that they never arrive.
10. Re-replay the check id in trace_ids (it currently exhausts its budget while polling).
