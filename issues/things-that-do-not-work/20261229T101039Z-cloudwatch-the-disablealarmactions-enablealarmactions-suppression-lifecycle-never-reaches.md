Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action|_receive#27|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: f5e54ec7c514f35696fd3d605b11145f854dad78

# cloudwatch: the DisableAlarmActions/EnableAlarmActions suppression lifecycle never reaches an observable end state — no alarm-action notification is observable at all, so the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `f5e54ec7c514f35696fd3d605b11145f854dad78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisableAlarmActions

## Description
One root cause, grounded in the single failing behavioral check listed under '### cloudwatch' that the suite marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: alarm-action delivery driven by SetAlarmState, and the ActionsEnabled gate around it (DisableAlarmActions / EnableAlarmActions), never becomes observable — the scenario polls for its very first expected observation until the harness kills it. Failing check id for this cause: cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action.

AWS:      a metric alarm created by PutMetricAlarm with AlarmActions=[<SNS topic ARN>] has ActionsEnabled true by default, so SetAlarmState (Smithy, com.amazonaws.cloudwatch#GraniteServiceVersion20100801: AlarmName @required @length 1-255, StateValue @required enum, StateReason @required @length 0-1023, optional StateReasonData @length 0-4000, output Unit, modelled errors InvalidFormat 400 / ResourceNotFound 404) forcing a state DIFFERENT from the current one invokes the action configured for that state: SNS publishes to the topic, and a queue subscribed to that topic receives a message whose Message JSON carries AlarmName=<the alarm named in the request>, NewStateValue=<the StateValue forced>, OldStateValue=<the alarm's previous state> and NewStateReason=<the StateReason supplied in the request> (only those values come from the request/state; the member names and the delivery itself are fixed). DisableAlarmActions (Smithy: AlarmNames @required, list @length 0..100, output Unit, no modelled errors) is documented verbatim as "Disables the actions for the specified alarms. When an alarm's actions are disabled, the alarm actions do not execute when the alarm state changes.": after it DescribeAlarms reports ActionsEnabled false, and a fresh SetAlarmState transition into ALARM delivers NOTHING to the topic and leaves the subscribed queue's ApproximateNumberOfMessages at 0 for as long as it is watched. EnableAlarmActions (same signature) restores it: DescribeAlarms reports ActionsEnabled true, and the NEXT transition into ALARM delivers exactly one notification, carrying the StateReason of that transition — the withheld transition's notification must never arrive late, so the first notification seen after re-enabling must be the re-enabled one.

Emulator: the check never completes; the replay verdict is, verbatim, 'Error: Check timed out after 60.0s'. The scenario is a sequence of bounded polls on an SQS queue subscribed to the alarm's SNS topic (90 s for the positive-control notification after the first SetAlarmState('ALARM'), then an absence window of at least 60 s, then 90 s for the restored notification), and the emulator produced none of the awaited observations before the process was killed. The first wait is the positive control — a default-ActionsEnabled alarm forced to ALARM — so the emulator does not even deliver the baseline alarm-action notification through SNS to the subscribed queue, and the ActionsEnabled legs are never reached. Hypothesis (stated by neither the model nor a recording): SetAlarmState does not invoke the alarm's AlarmActions for the forced transition (or the SNS->SQS fan-out for an alarm-sourced publish is not wired), so every later leg of the lifecycle is unreachable; the replay output does not distinguish which wait expired, so a fixer must re-replay the check to localize it. Related open issues that do NOT cover this one: 20261228T223451Z-cloudwatch-sns-sqs-cloudwatch-setalarmstate-s-forced-state-is-never-written.md records that the FORCED notification IS delivered while the stored state is not updated (the opposite observation), and 20261024T030130Z-cloudwatch-rds-cloudwatch-metric-alarms-never-evaluate-or-fire-their.md concerns evaluation-driven alarms, not the ActionsEnabled gate; neither carries this check's replay key.

Why:      a client cannot use the documented way to suppress alarm actions without deleting the alarm. Nothing is delivered when actions are enabled, so a notification pipeline (alarm -> SNS -> SQS/email/runbook) is silent; and because nothing is delivered at all, an operator cannot distinguish 'actions suppressed as asked' from 'alarm plumbing broken', and tooling that waits for the post-EnableAlarmActions notification blocks indefinitely instead of failing.

Fix:      the CloudWatch crate's alarm state-transition / action-execution component — a state transition (including one forced by SetAlarmState) must invoke the alarm's AlarmActions/OKActions and publish to an SNS topic action with the AlarmName/OldStateValue/NewStateValue/NewStateReason payload, DisableAlarmActions must gate exactly that invocation while leaving the transition itself observable, and EnableAlarmActions must restore it for subsequent transitions without releasing suppressed ones.

Traces:   cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action.

## Evidence
Failing check cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action — verdict [mismatch].

Detail verbatim:
  Error: Check timed out after 60.0s

Scenario shape (from the replayed check source): CreateTopic; CreateQueue; SetQueueAttributes with a Policy allowing sns.amazonaws.com sqs:SendMessage from the topic ARN; Subscribe(Protocol='sqs'); PutMetricAlarm(Namespace=<unique ns>, MetricName='Errors', Statistic='Average', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanThreshold', TreatMissingData='missing', AlarmActions=[<topic ARN>]).

Expected (AWS), in order:
  1. SetAlarmState(StateValue='ALARM', StateReason='behavioral-check-baseline') delivers exactly one SNS->SQS notification whose Message JSON has AlarmName=<the alarm> (polled up to 90 s) — the positive control;
  2. SetAlarmState(StateValue='OK'), then DisableAlarmActions(AlarmNames=[<alarm>]): DescribeAlarms reports ActionsEnabled false;
  3. SetAlarmState(StateValue='ALARM', StateReason='behavioral-check-suppressed'): over a window of at least 60 s no message is received and GetQueueAttributes ApproximateNumberOfMessages is 0;
  4. EnableAlarmActions(AlarmNames=[<alarm>]): DescribeAlarms reports ActionsEnabled true; SetAlarmState('OK') then SetAlarmState('ALARM', StateReason='behavioral-check-restored') delivers exactly one notification, and the only NewStateReason seen since the baseline is 'behavioral-check-restored', with NewStateValue='ALARM'.

Actual (emulator): none of these observations arrived — the check's process outlived its 60 s budget while polling (the first poll is the positive control of step 1), i.e. the emulator leaves the sequence permanently unresolved rather than answering with a wrong value. No notification was observed on the queue subscribed to the alarm's topic.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. sns.CreateTopic and sqs.CreateQueue; sqs.SetQueueAttributes with a Policy allowing Principal {"Service": "sns.amazonaws.com"} to sqs:SendMessage on the queue ARN when aws:SourceArn equals the topic ARN; sns.Subscribe(TopicArn=<topic>, Protocol='sqs', Endpoint=<queue ARN>).
3. cloudwatch.PutMetricAlarm(AlarmName=<alarm>, Namespace=<custom ns>, MetricName='Errors', Statistic='Average', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanThreshold', TreatMissingData='missing', AlarmActions=[<topic ARN>]).
4. cloudwatch.SetAlarmState(AlarmName=<alarm>, StateValue='ALARM', StateReason='baseline') and poll sqs.ReceiveMessage: expected one notification whose Message JSON names the alarm; observe that none arrives (this alone reproduces the stall).
5. cloudwatch.SetAlarmState(StateValue='OK'), then cloudwatch.DisableAlarmActions(AlarmNames=[<alarm>]) and cloudwatch.DescribeAlarms(AlarmNames=[<alarm>]): expected ActionsEnabled false.
6. cloudwatch.SetAlarmState(StateValue='ALARM', StateReason='suppressed') and watch the queue for >= 60 s: expected no message and ApproximateNumberOfMessages 0.
7. cloudwatch.EnableAlarmActions(AlarmNames=[<alarm>]); DescribeAlarms must report ActionsEnabled true; cloudwatch.SetAlarmState('OK') then SetAlarmState('ALARM', StateReason='restored'): expected exactly one notification, with NewStateReason='restored' and NewStateValue='ALARM', and no late delivery of the suppressed transition.
8. Re-replay the check id in trace_ids (it currently exhausts its budget while polling).
