Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_seen_over#17|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8974c22e711ce80c8a17d9b3c05708742c3e3d21

# application-autoscaling__cloudwatch__ecs: an alarm created with ActionsEnabled=false never converges — the muted alarm's ALARM transition and the post-EnableAlarmActions step-scaling activity never become observable (check hangs until killed)

> _Note: this issue was identified against the code base at commit `8974c22e711ce80c8a17d9b3c05708742c3e3d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableAlarmActions

## Description
One root cause, grounded in the single failing behavioral check listed under '### application-autoscaling__cloudwatch__ecs' that the suite marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the muted-alarm / EnableAlarmActions path of alarm-driven Application Auto Scaling never reaches an observable end state, so a client polling for it polls forever. Failing check id for this cause: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.

AWS:      a CloudWatch metric alarm created with PutMetricAlarm(ActionsEnabled=false) still EVALUATES normally: when the configured datapoints breach the threshold its StateValue transitions to ALARM and DescribeAlarms reports StateValue 'ALARM' with ActionsEnabled false, but NO alarm action is executed and DescribeAlarmHistory(HistoryItemType='Action') returns an empty AlarmHistoryItems list. After EnableAlarmActions(AlarmNames=[<alarm>]) — Smithy (cloudwatch): EnableAlarmActions.AlarmNames @required, list @length 0..100, output Unit, no modeled errors — DescribeAlarms reports ActionsEnabled true, and the NEXT transition into ALARM (here forced by SetAlarmState(StateValue='OK') — Smithy: AlarmName/StateValue/StateReason all @required — followed by a fresh breaching PutMetricData) executes the AlarmActions. For an AlarmAction that is an Application Auto Scaling StepScaling policy ARN on ServiceNamespace 'ecs', ScalableDimension 'ecs:service:DesiredCount', that execution produces a scaling activity readable through DescribeScalingActivities whose Description is the fixed text 'Setting desired count to ' + <the new desired count> + '.', drives ECS UpdateService so DescribeServices reports the new desiredCount, and adds one DescribeAlarmHistory item of HistoryItemType 'Action' whose HistorySummary is the fixed text 'Successfully executed action ' + <the policy ARN> (only the count and the policy ARN are values from the request/state; the surrounding wording is fixed). Smithy (cloudwatch): DescribeAlarmHistory takes HistoryItemType and returns AlarmHistoryItems.

Emulator: the check never completes — the replay verdict is, verbatim, 'Error: Check timed out after 60.0s'. The scenario is a sequence of bounded polls (360 s for the muted alarm entering ALARM, then a 30 s quiet window, then 360 s for the step-scaling activity, then 120 s for the Action history item), and the emulator produced none of the awaited observations before the process was killed, so at least one of these never becomes true against the emulator. Note the sibling check already filed as 20261226T104344Z-application-autoscaling-ecs-a-step-scaling-activity-is.md shows that plain alarm wiring and policy execution DO work in this emulator, so what is specific here is the actions-disabled/enabled path. Hypothesis (not stated by the model or a recording): either the emulator does not evaluate an alarm whose ActionsEnabled is false at all (so it never reaches ALARM, and the very first wait hangs), or it does not re-arm and execute actions after EnableAlarmActions + SetAlarmState, or it never records an 'Action' AlarmHistoryItem; the replay output does not distinguish which of the four waits expired, so a fixer must re-replay the check to localize it.

Why:     a client that mutes an alarm during a maintenance window and later calls EnableAlarmActions is left with scaling that never resumes: the service's desiredCount is never adjusted and DescribeAlarmHistory never shows the action, so the whole ActionsEnabled lifecycle (DisableAlarmActions/EnableAlarmActions, the documented way to suppress alarm actions without deleting the alarm) is unusable, and any tooling that waits on these observations blocks indefinitely rather than failing.

Fix:     the CloudWatch crate's alarm evaluation and action-execution component — alarm state evaluation must run independently of ActionsEnabled, EnableAlarmActions must make the next transition into ALARM execute the alarm's AlarmActions, and executing an action must append an AlarmHistoryItem of HistoryItemType 'Action' with the 'Successfully executed action <policy ARN>' summary — together with the Application Auto Scaling policy-execution path that such an action invokes (it must record the scaling activity and call ECS UpdateService).

Traces:  application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.

## Evidence
Failing check application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled — verdict [mismatch].

Detail verbatim:
  Error: Check timed out after 60.0s

Scenario shape (from the replayed check source): an ECS service with desiredCount 1 on a cluster with no container instances; RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=0, MaxCapacity=1); PutScalingPolicy(PolicyType='StepScaling', StepAdjustments=[{MetricIntervalLowerBound: 0.0, ScalingAdjustment: -1}], Cooldown=0, MetricAggregationType='Maximum'); PutMetricAlarm(Namespace='Sim2Real/StepScaling', MetricName='IdleSignal', Statistic='Maximum', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanOrEqualToThreshold', TreatMissingData='ignore', ActionsEnabled=False, AlarmActions=[<PolicyARN>]).

Expected (AWS), in order:
  1. after PutMetricData publishes a breaching datapoint, DescribeAlarms(AlarmNames=[<alarm>], AlarmTypes=['MetricAlarm']) reports StateValue 'ALARM' (polled up to 360 s);
  2. over the following 30 s no new DescribeScalingActivities activity appears, DescribeAlarmHistory(HistoryItemType='Action') is empty, and DescribeServices still reports desiredCount 1;
  3. after EnableAlarmActions, DescribeAlarms reports ActionsEnabled true;
  4. after SetAlarmState(StateValue='OK') and a fresh breaching PutMetricData, DescribeScalingActivities shows exactly one new activity with StatusCode 'Successful' and Description 'Setting desired count to 0.' (polled up to 360 s), DescribeServices reports desiredCount 0, and DescribeAlarmHistory(HistoryItemType='Action') has one item with HistorySummary 'Successfully executed action <PolicyARN>' (polled up to 120 s).

Actual (emulator): none of these observations arrived; the check's process outlived its 60 s budget while polling and was killed, i.e. the emulator leaves the sequence permanently unresolved rather than answering with a wrong value.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ecs.CreateCluster (no container instances) and ecs.CreateService with desiredCount 1, launchType EC2.
3. application-autoscaling.RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=0, MaxCapacity=1).
4. application-autoscaling.PutScalingPolicy(PolicyType='StepScaling', StepScalingPolicyConfiguration={AdjustmentType:'ChangeInCapacity', Cooldown:0, MetricAggregationType:'Maximum', StepAdjustments:[{MetricIntervalLowerBound:0.0, ScalingAdjustment:-1}]}); keep the PolicyARN.
5. cloudwatch.PutMetricAlarm over a custom metric with ActionsEnabled=False, AlarmActions=[<PolicyARN>], Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanOrEqualToThreshold', TreatMissingData='ignore'.
6. cloudwatch.PutMetricData publishing a breaching value, then poll cloudwatch.DescribeAlarms for StateValue 'ALARM' — observe whether the muted alarm ever transitions.
7. Confirm no scaling activity and no DescribeAlarmHistory(HistoryItemType='Action') item appeared, and desiredCount is still 1.
8. cloudwatch.EnableAlarmActions(AlarmNames=[<alarm>]); check DescribeAlarms reports ActionsEnabled true; cloudwatch.SetAlarmState(StateValue='OK', StateReason='rearm'); PutMetricData a breaching value again.
9. Poll application-autoscaling.DescribeScalingActivities for a new Successful activity 'Setting desired count to 0.', ecs.DescribeServices for desiredCount 0, and cloudwatch.DescribeAlarmHistory(HistoryItemType='Action') for 'Successfully executed action <PolicyARN>' — observe that they never arrive.
10. Re-replay the check id in trace_ids (it currently exhausts its budget while polling).
