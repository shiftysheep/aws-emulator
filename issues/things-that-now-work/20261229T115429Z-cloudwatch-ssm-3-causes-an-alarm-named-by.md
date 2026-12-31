Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ssm.automation-alarm-named-by-its-arn-rejected-as-unreadable cloudwatch__ssm.rate-controlled-start-rejected-while-its-alarm-is-in-alarm cloudwatch__ssm.alarm-opsitem-action-reuses-the-open-item-until-it-is-resolved
Issue-Key: cloudwatch__ssm.automation-alarm-named-by-its-arn-rejected-as-unreadable|_refused#16|AssertionError|raise AssertionError(f"StartAutomationExecution was accepted, expected a refusal: {answer!r}")
Issue-Key: cloudwatch__ssm.rate-controlled-start-rejected-while-its-alarm-is-in-alarm|_refusal#14|AssertionError|raise AssertionError(f"expected the start to be refused, but it returned {result!r}")
Issue-Key: cloudwatch__ssm.alarm-opsitem-action-reuses-the-open-item-until-it-is-resolved|_wait_count#9|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# cloudwatch/ssm: 3 causes — an alarm named by ARN and a rate-controlled start both bypass AlarmConfiguration validation, and an ssm:opsItem alarm action opens no OpsItem

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
Three net-new causes on the CloudWatch<->SSM alarm boundary. The open issue 20261127T125407Z-cloudwatch-ssm-3-causes-startautomationexecution-ignores-its-alarmconfiguration.md covers the plain name-based AlarmConfiguration refusals and the PutMetricAlarm ssm:opsItem ARN validation; it does NOT carry the replay keys below, which are the ARN-reference form, the rate-controlled form, and the delivery side of the opsItem action.

Cause 1 of 3: AlarmConfiguration.Alarms[].Name given the alarm's ARN is accepted.
AWS: an alarm reference that is not a readable alarm NAME (an ARN is not a name) polls as UNKNOWN, so StartAutomationExecution is refused with HTTP 400 `InvalidAutomationExecutionParametersException` and the message `The following Cloudwatch alarm(s) were not in a compliant state: <reference> in state: UNKNOWN`; no execution is created. Smithy: StartAutomationExecution models InvalidAutomationExecutionParametersException (client, HTTP 400); AlarmConfiguration.Alarms[].Name is a name, not an ARN. Message fixed text: `The following Cloudwatch alarm(s) were not in a compliant state: ` and ` in state: `; the variable parts are the alarm reference exactly as the request gave it and the polled state (`UNKNOWN` here).
Emulator: HTTP 200 with a fresh AutomationExecutionId.
Why: a caller that gates a runbook on an alarm but passes the ARN (a common mistake AWS rejects loudly) gets a silent start instead of a 400, so the gate is silently absent.
Fix: the AlarmConfiguration alarm-reference resolution in the StartAutomationExecution handler — a reference that does not resolve to an alarm name must poll UNKNOWN and refuse.
Traces: cloudwatch__ssm.automation-alarm-named-by-its-arn-rejected-as-unreadable.

Cause 2 of 3: a rate-controlled start (TargetParameterName/Targets/MaxConcurrency/MaxErrors) with its alarm already in ALARM is accepted.
AWS: refused with HTTP 400 `InvalidAutomationExecutionParametersException` and `The following Cloudwatch alarm(s) were not in a compliant state: <alarmName> in state: ALARM`, and the runbook is left with no executions at all. Same fixed/variable split as Cause 1, with the state `ALARM`.
Emulator: returns 200 and an AutomationExecutionId, and the rate-controlled execution is created and listed.
Why: the rate-control code path skips the alarm gate entirely, so a fleet-wide, rate-controlled change proceeds during exactly the incident it was configured to stand down for — the blast radius is larger than for the single-target form.
Fix: the same AlarmConfiguration precondition must run on the rate-controlled branch of the StartAutomationExecution handler (before any execution record or target expansion), not only the single-target branch.
Traces: cloudwatch__ssm.rate-controlled-start-rejected-while-its-alarm-is-in-alarm.

Cause 3 of 3: an `ssm:opsitem` alarm action is reported as executed but creates no OpsItem.
AWS: an alarm whose AlarmActions contains `arn:aws:ssm:<region>:<account>:opsitem:<severity>` opens one OpsItem when the alarm enters ALARM, titled `CloudWatch alarm - '<alarmName>' is in ALARM state`, with Severity equal to the severity in the ARN and Status `Open`, and an id matching `oi-[0-9a-f]{12}`; re-entering ALARM while that item is Open opens no second item, and once it is Resolved the next ALARM opens a new one. Recorded behavior only for the de-duplication window.
Emulator: DescribeAlarmHistory records `Successfully executed action arn:aws:ssm:<region>:<account>:opsitem:4`, but DescribeOpsItems lists no OpsItem naming the alarm for the whole 300 s budget across repeated ALARM transitions.
Why: the alarm reports a successful delivery that never happened, so OpsCenter stays empty while CloudWatch claims the incident was filed. The de-duplication and re-open semantics cannot be observed at all.
Fix: the CloudWatch alarm-action delivery path for the ssm:opsItem action form — it must call into OpsCenter to create the item (and reuse the open one) instead of only recording a history entry.
Traces: cloudwatch__ssm.alarm-opsitem-action-reuses-the-open-item-until-it-is-resolved.

## Evidence
Cause 1: `StartAutomationExecution was accepted, expected a refusal: {'AutomationExecutionId': 'c2748534-...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`; expected ('InvalidAutomationExecutionParametersException', 'The following Cloudwatch alarm(s) were not in a compliant state: <alarmArn> in state: UNKNOWN').
Cause 2: `expected the start to be refused, but it returned 'e2571d72-2dd5-4255-8ae1-8c23b1e94ef0'`; expected ('InvalidAutomationExecutionParametersException', 'The following Cloudwatch alarm(s) were not in a compliant state: <alarmName> in state: ALARM') with no executions left on the runbook.
Cause 3: `expected 1 OpsItem(s) for the alarm, found {}; actions ['Successfully executed action arn:aws:ssm:<region>:<account>:opsitem:4']` — the action history says delivered, DescribeOpsItems returns nothing.

## Steps to Reproduce
Cause 1: CreateDocument a runbook; PutMetricAlarm an alarm; call StartAutomationExecution with AlarmConfiguration={'IgnorePollAlarmFailure': False, 'Alarms': [{'Name': '<the alarm ARN>'}]}. Expect 400 InvalidAutomationExecutionParametersException, got 200.
Cause 2: PutMetricAlarm an alarm, SetAlarmState it to ALARM, then StartAutomationExecution with TargetParameterName/Targets plus MaxConcurrency/MaxErrors and AlarmConfiguration naming that alarm. Expect 400 and zero executions on the runbook; got 200 and an execution.
Cause 3: PutMetricAlarm with AlarmActions=['arn:aws:ssm:<region>:<account>:opsitem:4'] and ActionsEnabled, then SetAlarmState OK->ALARM. Poll DescribeOpsItems with a Title filter on the alarm name: AWS yields one Open OpsItem titled "CloudWatch alarm - '<alarm>' is in ALARM state" with Severity '4'; the emulator yields none while DescribeAlarmHistory(HistoryItemType='Action') reports the action succeeded.
