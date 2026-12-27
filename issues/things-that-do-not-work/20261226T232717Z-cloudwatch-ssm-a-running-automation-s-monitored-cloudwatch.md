Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ssm.automation-cancelled-when-monitored-alarm-enters-alarm-mid-run cloudwatch__ssm.automation-stops-when-watched-alarm-vanishes-unless-poll-failure-ignored
Issue-Key: cloudwatch__ssm.automation-cancelled-when-monitored-alarm-enters-alarm-mid-run|run#17|AssertionError|assert stopped["AutomationExecutionStatus"] == "Cancelled", (
Issue-Key: cloudwatch__ssm.automation-stops-when-watched-alarm-vanishes-unless-poll-failure-ignored|run#19|AssertionError|assert strict["AutomationExecutionStatus"] == "Cancelled", (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ssm#AmazonSSM
Issue-Commit: c8db51a0ec02484261a959454da29b37e28e0a56

# cloudwatch__ssm: a running automation's monitored CloudWatch alarm is never polled — an alarm entering ALARM, or being deleted, lets the execution run every step to Success instead of cancelling it

> _Note: this issue was identified against the code base at commit `c8db51a0ec02484261a959454da29b37e28e0a56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomationExecution

## Description
Cause 1 of 1: the Automation engine does not poll the AlarmConfiguration of a RUNNING execution, so neither of the two mid-run alarm interlocks fires. The execution runs every step and ends 'Success' with no FailureMessage and no TriggeredAlarms, in both the "alarm enters ALARM" and the "alarm is deleted while IgnorePollAlarmFailure is false" shapes. Failing checks: cloudwatch__ssm.automation-cancelled-when-monitored-alarm-enters-alarm-mid-run, cloudwatch__ssm.automation-stops-when-watched-alarm-vanishes-unless-poll-failure-ignored.

AWS: Smithy — StartAutomationExecution takes AlarmConfiguration (com.amazonaws.ssm#AlarmConfiguration: required Alarms, an AlarmList @length 1..1, and IgnorePollAlarmFailure, a boolean defaulting to false and documented "When this value is true, your automation or command continues to run in cases where we can't retrieve alarm status information from CloudWatch"). GetAutomationExecution -> AutomationExecution surfaces TriggeredAlarms (AlarmStateInformation: required Name, required State of enum ExternalAlarmState) and FailureMessage. Recorded behavior: while an execution runs, SSM polls the configured alarm; when it enters ALARM the execution is cancelled before its next step and ends AutomationExecutionStatus 'Cancelled' with FailureMessage "Cancelled due to Alarm(s)" (fixed text, no per-run values) and TriggeredAlarms [{Name: <the configured alarm's name>, State: 'ALARM'}], at least one step reported 'Cancelled' and the last declared step NOT 'Success'. When the alarm no longer exists and IgnorePollAlarmFailure is false, the run is stopped the same way, with TriggeredAlarms [{Name: <alarm>, State: 'UNKNOWN'}]; with IgnorePollAlarmFailure true the identical runbook runs to 'Success' with no TriggeredAlarms. Reference: https://docs.aws.amazon.com/systems-manager/latest/userguide/automation-cw-alarm-monitoring.html

Emulator: both executions are accepted and simply run to completion. For the ALARM transition the execution ends 'Success' (expected 'Cancelled'); for the deleted alarm the strict (IgnorePollAlarmFailure=false) execution also ends 'Success' with FailureMessage None (expected 'Cancelled' / "Cancelled due to Alarm(s)"). No TriggeredAlarms are ever published and no step is Cancelled; the AlarmConfiguration is stored and echoed but never consulted after the start, and the lenient twin is indistinguishable from the strict one.

Why: the alarm interlock is the mechanism a caller uses to abort a change while an incident is in progress. A runbook that AWS stops at the first step boundary after the breach runs to the end on the emulator, so an alarm-gated remediation or deployment keeps making changes during the very condition it was configured to abort on, and a client polling GetAutomationExecution sees a clean 'Success' with no TriggeredAlarms — it cannot even tell afterwards that the alarm fired. The IgnorePollAlarmFailure flag has no observable effect at all.

Why (related, not covering): open issue 20261127T125407Z-cloudwatch-ssm-3-causes-startautomationexecution-ignores-its-alarmconfiguration.md describes the same engine gap as its Cause 2 and names these check ids, but the replay reports both checks as UNOWNED (their replay keys have changed: the executions no longer hang 'InProgress' to the harness cap, they now reach a terminal 'Success'), so they are filed here rather than assumed covered. The start-time refusals (an alarm already in ALARM, an unreadable alarm) are that issue's Cause 1 and are NOT part of this cause.

Fix: the Automation engine's alarm-polling/cancellation loop in the ssm crate — a running execution must, between steps, read the state of every alarm in its AlarmConfiguration, cancel the run when an alarm reads ALARM (or, with IgnorePollAlarmFailure false, when the alarm cannot be read at all), mark the pending/current steps Cancelled, and publish FailureMessage "Cancelled due to Alarm(s)" plus a TriggeredAlarms entry naming the alarm with State 'ALARM' (or 'UNKNOWN' when it could not be read).

Traces: cloudwatch__ssm.automation-cancelled-when-monitored-alarm-enters-alarm-mid-run, cloudwatch__ssm.automation-stops-when-watched-alarm-vanishes-unless-poll-failure-ignored.

## Evidence
Check cloudwatch__ssm.automation-cancelled-when-monitored-alarm-enters-alarm-mid-run, assertion at line 117:
  AssertionError: the execution whose alarm fired ended 'Success'
  Expected: AutomationExecutionStatus 'Cancelled', FailureMessage "Cancelled due to Alarm(s)", TriggeredAlarms [{'Name': <watched alarm>, 'State': 'ALARM'}], at least one step 'Cancelled' and the last of the 8 aws:sleep steps not 'Success'.
  Actual: the execution ran all 8 steps and ended 'Success' after SetAlarmState(StateValue='ALARM') on the alarm named in its AlarmConfiguration.

Check cloudwatch__ssm.automation-stops-when-watched-alarm-vanishes-unless-poll-failure-ignored, assertion at line 108:
  AssertionError: with IgnorePollAlarmFailure=false and the alarm gone the execution ended 'Success': None
  Expected: AutomationExecutionStatus 'Cancelled', FailureMessage "Cancelled due to Alarm(s)", TriggeredAlarms [{'Name': <alarm>, 'State': 'UNKNOWN'}].
  Actual: 'Success' with FailureMessage None, after DeleteAlarms removed the alarm (DescribeAlarms confirmed it was gone) while the execution was InProgress.

In both checks the alarm name is a per-run generated value that fills the TriggeredAlarms[].Name slot; the fixed requirements are the status 'Cancelled', the fixed FailureMessage text "Cancelled due to Alarm(s)" and the State value ('ALARM' for a breach, 'UNKNOWN' for an unreadable/deleted alarm). The lenient (IgnorePollAlarmFailure=true) leg of the second check is the positive control and is served correctly ('Success', no TriggeredAlarms).

## Steps to Reproduce
1. CreateDocument an Automation runbook (schemaVersion 0.3) with 8 aws:sleep steps of PT15S each.
2. PutMetricAlarm two alarms with TreatMissingData='ignore' and SetAlarmState both to OK.
3. StartAutomationExecution twice on that runbook, one with AlarmConfiguration {IgnorePollAlarmFailure: false, Alarms: [{Name: <watched>}]} and one naming the alarm left OK.
4. Wait until the first execution is InProgress, then SetAlarmState(AlarmName=<watched>, StateValue='ALARM').
5. Poll GetAutomationExecution for both to a terminal status. Expected: the watched one is 'Cancelled' with FailureMessage "Cancelled due to Alarm(s)" and TriggeredAlarms [{Name: <watched>, State: 'ALARM'}], with at least one step 'Cancelled'; the twin is 'Success' with no TriggeredAlarms. Observed: both 'Success', no TriggeredAlarms, every step 'Success'.
6. Repeat with one alarm and two executions (IgnorePollAlarmFailure false and true), and DeleteAlarms the alarm once the strict one is InProgress. Expected: the strict execution ends 'Cancelled' with TriggeredAlarms [{Name: <alarm>, State: 'UNKNOWN'}] and the lenient one 'Success'. Observed: both 'Success', FailureMessage None.
