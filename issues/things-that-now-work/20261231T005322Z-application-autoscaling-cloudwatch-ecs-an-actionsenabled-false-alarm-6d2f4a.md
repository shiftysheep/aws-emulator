Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_wait_for#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b038ce979634d338b50673141d245512f70379ac

# application-autoscaling__cloudwatch__ecs: an ActionsEnabled=false alarm's step-scaling withholding/release lifecycle never converges — neither the muted ALARM transition nor the post-EnableAlarmActions scaling activity, desiredCount change or Action history item becomes observable

> _Note: this issue was identified against the code base at commit `b038ce979634d338b50673141d245512f70379ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableAlarmActions

## Description
One root cause, grounded in the one failing behavioral check listed under '### application-autoscaling__cloudwatch__ecs' that the suite marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the DisableAlarmActions/EnableAlarmActions suppression lifecycle for alarm-driven Application Auto Scaling never reaches an observable end state, so a client polling for it polls forever. Failing check id for this cause: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.

AWS:      a metric alarm created by PutMetricAlarm with ActionsEnabled=false still EVALUATES. Once a breaching datapoint lands and the period closes, DescribeAlarms(AlarmNames=[<alarm>], AlarmTypes=['MetricAlarm']) reports StateValue 'ALARM' with ActionsEnabled false, while NO alarm action runs: DescribeAlarmHistory(AlarmName=<alarm>, HistoryItemType='Action') returns an empty AlarmHistoryItems list and the scaled resource is untouched (ecs.DescribeServices still reports the original desiredCount). Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801): EnableAlarmActions.AlarmNames is @required with output Unit and no modelled errors; SetAlarmState takes AlarmName/StateValue/StateReason @required with errors InvalidFormatFault (400) and ResourceNotFound (404); DescribeAlarmHistory is paginated and filters on HistoryItemType. After EnableAlarmActions the alarm reports ActionsEnabled true, and the NEXT transition into ALARM (here: SetAlarmState to 'OK' to re-arm, then a fresh breaching PutMetricData) executes the alarm's AlarmActions. Where that action is an Application Auto Scaling StepScaling PolicyARN on ServiceNamespace 'ecs' / ScalableDimension 'ecs:service:DesiredCount' (Smithy com.amazonaws.applicationautoscaling#AnyScaleFrontendService: DescribeScalingActivities is paginated over ScalingActivities), the execution yields exactly ONE new activity with StatusCode 'Successful' whose Description is the fixed text 'Setting desired count to ' + <the newly computed desired count> + '.', drives ECS so DescribeServices reports that new desiredCount, and appends exactly ONE 'Action' AlarmHistoryItem whose HistorySummary is the fixed text 'Successfully executed action ' + <the policy ARN>. In both messages only the count and the ARN come from the request/state; the surrounding wording is fixed and must match it exactly. References cited by the check: API_DisableAlarmActions and the CloudWatch alarm-actions guide.

Emulator: the check never completes — the replay detail is, verbatim, 'Error: Check timed out after 60.0s'. The scenario is a chain of bounded polls (up to 360 s for the muted alarm entering ALARM, a 30 s quiet window, up to 360 s for the step-scaling activity, then up to 120 s for the Action history item) and the emulator produced none of the awaited observations before the process was killed, so at least one of them never becomes true. No HTTP status, error code or error message diverges; the divergence is a state that is never reached. Hypothesis (stated by neither the model nor the recording): either the emulator does not evaluate an alarm whose ActionsEnabled is false at all, so it never reaches ALARM and the first wait hangs; or it does not re-arm and execute AlarmActions after EnableAlarmActions + SetAlarmState('OK') + a fresh breaching datapoint; or the Application Auto Scaling step policy records no scaling activity and never moves desiredCount; or no 'Action' AlarmHistoryItem is written for the execution. The verdict does not name which wait expired, so a fixer must re-replay the check id in trace_ids to localize it.

Why:      a client that mutes an alarm for a maintenance window and later calls EnableAlarmActions is left with scaling that never resumes — the muted alarm never shows ALARM, desiredCount is never adjusted, and DescribeAlarmHistory never shows the action. The documented way to suppress alarm actions without deleting the alarm is unusable, and any tool that waits on one of these observations blocks indefinitely instead of failing fast.

Fix:      the CloudWatch crate's alarm evaluation and action-execution component (evaluate alarm state independently of ActionsEnabled; make the next ALARM transition after EnableAlarmActions execute the AlarmActions; append the 'Successfully executed action <policy ARN>' Action history item), together with the Application Auto Scaling policy-execution path such an action invokes (record the scaling activity with its Description and StatusCode, and move the ECS service's desiredCount).

Related open issues the suite did NOT treat as covering this failure — they describe this same check from earlier runs, are still unfixed, and should be closed together with this one: 20261230T110629Z-application-autoscaling-cloudwatch-ecs-an-actionsenabled-false-alarm-f40469.md, 20261229T112238Z-application-autoscaling-cloudwatch-ecs-an-actionsenabled-false-alarm.md, 20261228T214121Z-application-autoscaling-cloudwatch-ecs-an-alarm-created-with.md and 20261228T005813Z-application-autoscaling-cloudwatch-ecs-a-muted-alarm-s.md. Their recorded replay keys no longer match this run's, so the suite reported the failure as net-new. Adjacent machinery, not covering: 20261229T101039Z-application-autoscaling-cloudwatch-ecs-an-alarm-whose-alarmaction.md (the un-muted happy path), 20261229T101039Z-cloudwatch-the-disablealarmactions-enablealarmactions-suppression-lifecycle-never-reaches.md and 20261228T223451Z-cloudwatch-sns-sqs-cloudwatch-setalarmstate-s-forced-state-is-never-written.md.

Traces:   application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled.

## Evidence
Failing check application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled — verdict [mismatch].

Detail verbatim:
  Error: Check timed out after 60.0s

Scenario shape (from the replayed check source): an ECS service with desiredCount 1 on a cluster with no container instances; RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=0, MaxCapacity=1); PutScalingPolicy(PolicyType='StepScaling', StepScalingPolicyConfiguration={AdjustmentType:'ChangeInCapacity', Cooldown:0, MetricAggregationType:'Maximum', StepAdjustments:[{MetricIntervalLowerBound:0.0, ScalingAdjustment:-1}]}); PutMetricAlarm(Namespace='Sim2Real/StepScaling', MetricName='IdleSignal', Dimensions=[{Name:'Service', Value:<service>}], Statistic='Maximum', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanOrEqualToThreshold', TreatMissingData='ignore', ActionsEnabled=False, AlarmActions=[<PolicyARN>]).

Expected (AWS), in order:
  1. after PutMetricData publishes a breaching datapoint, DescribeAlarms(AlarmNames=[<alarm>], AlarmTypes=['MetricAlarm']) reports StateValue 'ALARM' (polled up to 360 s);
  2. over the next 30 s no new DescribeScalingActivities activity appears, DescribeAlarmHistory(HistoryItemType='Action') is empty, and DescribeServices still reports desiredCount 1;
  3. after EnableAlarmActions(AlarmNames=[<alarm>]), DescribeAlarms reports ActionsEnabled true;
  4. after SetAlarmState(StateValue='OK', StateReason='rearm after enabling actions') and a fresh breaching PutMetricData, DescribeScalingActivities shows exactly one new activity with StatusCode 'Successful' and Description 'Setting desired count to 0.' (polled up to 360 s), DescribeServices reports desiredCount 0, and DescribeAlarmHistory(HistoryItemType='Action') holds exactly one item with HistorySummary 'Successfully executed action <PolicyARN>' (polled up to 120 s).

Message shape: in 'Setting desired count to 0.' the fixed text is 'Setting desired count to ' + '.' and the 0 is the newly computed desiredCount taken from the policy and the scalable target's MinCapacity; in 'Successfully executed action <PolicyARN>' the fixed text is 'Successfully executed action ' and the ARN is the one PutScalingPolicy returned. The 0 and the ARN are that run's values, not part of the template.

Actual (emulator): none of the post-publish observations arrived — the check's process outlived its 60 s budget while polling and was killed. No HTTP status or error code diverges; the divergence is a state that is never reached.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ecs.CreateCluster (no container instances), ecs.RegisterTaskDefinition(requiresCompatibilities=['EC2'], networkMode='bridge', one container with memory 32), ecs.CreateService(desiredCount=1, launchType='EC2').
3. application-autoscaling.RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=0, MaxCapacity=1).
4. application-autoscaling.PutScalingPolicy(PolicyName=<policy>, PolicyType='StepScaling', StepScalingPolicyConfiguration={AdjustmentType:'ChangeInCapacity', Cooldown:0, MetricAggregationType:'Maximum', StepAdjustments:[{MetricIntervalLowerBound:0.0, ScalingAdjustment:-1}]}); keep the returned PolicyARN.
5. cloudwatch.PutMetricAlarm(Namespace='Sim2Real/StepScaling', MetricName='IdleSignal', Dimensions=[{Name:'Service', Value:<service>}], Statistic='Maximum', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanOrEqualToThreshold', TreatMissingData='ignore', ActionsEnabled=False, AlarmActions=[<PolicyARN>]).
6. cloudwatch.PutMetricData(Namespace='Sim2Real/StepScaling', MetricData=[{MetricName:'IdleSignal', Dimensions:[{Name:'Service', Value:<service>}], Value:5.0, Unit:'Count'}]), then poll cloudwatch.DescribeAlarms(AlarmNames=[<alarm>], AlarmTypes=['MetricAlarm']) for StateValue 'ALARM' — observe whether the muted alarm ever transitions.
7. Confirm that over the next 30 s no new application-autoscaling.DescribeScalingActivities activity appeared, cloudwatch.DescribeAlarmHistory(HistoryItemType='Action') is empty, and ecs.DescribeServices still reports desiredCount 1.
8. cloudwatch.EnableAlarmActions(AlarmNames=[<alarm>]); confirm DescribeAlarms reports ActionsEnabled true; cloudwatch.SetAlarmState(AlarmName=<alarm>, StateValue='OK', StateReason='rearm after enabling actions'); PutMetricData a breaching value again.
9. Poll application-autoscaling.DescribeScalingActivities for one new Successful activity with Description 'Setting desired count to 0.', ecs.DescribeServices for desiredCount 0, and cloudwatch.DescribeAlarmHistory(HistoryItemType='Action') for one 'Successfully executed action <PolicyARN>' item — observe that none arrive.
10. Re-replay the check id in trace_ids (it currently exhausts its 60 s budget while polling).
