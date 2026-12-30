Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.describe-parameters-token-sent-with-another-path-filter-rejected ssm.get-parameters-by-path-token-sent-with-another-path-rejected ssm.get-parameters-by-path-parameter-history-token-rejected ssm.send-command-notification-role-that-does-not-exist-rejected ssm.send-command-without-notifications-keeps-an-unchecked-service-role ssm.update-association-naming-a-calendar-that-does-not-exist-rejected ssm.association-under-a-closed-change-calendar-is-skipped-and-a-new-one-under-it-open-succeeds ssm.approval-needing-more-approvals-than-approvers-fails-the-run ssm.maintenance-window-with-a-timed-out-automation-task-ends-failed
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.describe-parameters-token-sent-with-another-path-filter-rejected|_refused#14|AssertionError|raise AssertionError(f"the request was accepted and answered {answer!r}")
Issue-Key: ssm.get-parameters-by-path-token-sent-with-another-path-rejected|_refused#14|AssertionError|raise AssertionError(f"the request was accepted and answered {answer!r}")
Issue-Key: ssm.get-parameters-by-path-parameter-history-token-rejected|run#16|AssertionError|assert got == ("InvalidNextToken", _FOREIGN), (
Issue-Key: ssm.send-command-notification-role-that-does-not-exist-rejected|_refusal#14|AssertionError|raise AssertionError(f"the request was accepted, answering {result.get('Command', result)!r}")
Issue-Key: ssm.send-command-without-notifications-keeps-an-unchecked-service-role|_code_and_message#18|AssertionError|raise AssertionError(f"expected a refusal, the request was accepted: {answer.get('Command')!r}")
Issue-Key: ssm.update-association-naming-a-calendar-that-does-not-exist-rejected|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: ssm.association-under-a-closed-change-calendar-is-skipped-and-a-new-one-under-it-open-succeeds|run#19|AssertionError|assert gated == [("Skipped", "ChangeCalendarStateClosed")], (
Issue-Key: ssm.approval-needing-more-approvals-than-approvers-fails-the-run|run#7|AssertionError|assert ended == "Failed", f"a gate needing 2 of 1 approver reads {ended!r}, expected 'Failed'"
Issue-Key: ssm.maintenance-window-with-a-timed-out-automation-task-ends-failed|run#22|AssertionError|assert task_view == ("FAILED", "The maximum error count was exceeded."), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# ssm: 6 causes — NextToken is not bound to its query, SendCommand does not validate a notification ServiceRoleArn, Change Calendar gating is absent at update and at run time, an over-subscribed approval never fails, and a timed-out window automation task reports the wrong detail

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParametersByPath

## Description
Six net-new causes in the SSM service.

Cause 1 of 6: a pagination NextToken is not bound to the query that minted it.
AWS: a NextToken is only valid for the identical query. DescribeParameters given a token minted under one ParameterFilters path and re-sent with a different path is refused with HTTP 400 `InvalidNextToken` / `Query condition is inconsistent with the one that generated this token or the records no longer exist.`; GetParametersByPath given a token minted for another Path is refused the same way; and a token minted by GetParameterHistory and sent to GetParametersByPath is refused with `InvalidNextToken` / `NextToken is incompatible with the provided query conditions.` In every case the refusal consumes nothing — the token still finishes its own page walk. Smithy (com-amazonaws-ssm): GetParametersByPath and DescribeParameters both model `InvalidNextToken` (client, HTTP 400). The messages are fixed text with no variable parts.
Emulator: the two cross-path cases are ACCEPTED with HTTP 200 and return rows from the new path plus a fresh NextToken; the cross-operation case is refused but with the wrong message, `The following token is invalid: <hex token>.` — a message that also leaks the opaque token back to the caller.
Why: a paginating client that changes its filter mid-walk silently gets a coherent-looking page stitched from two different queries instead of a 400, so results are duplicated or skipped with no signal; and a client that branches on the refusal message for the cross-operation case sees text AWS never sends.
Fix: the NextToken encode/decode in the SSM parameter pagination layer must carry and verify the query identity (operation + path/filters) and raise InvalidNextToken with the two messages above.
Traces: ssm.describe-parameters-token-sent-with-another-path-filter-rejected, ssm.get-parameters-by-path-token-sent-with-another-path-rejected, ssm.get-parameters-by-path-parameter-history-token-rejected.

Cause 2 of 6: SendCommand does not validate ServiceRoleArn when a NotificationConfig is supplied.
AWS: SendCommand carrying a NotificationConfig whose ServiceRoleArn names no existing role — and equally a request that supplies a NotificationConfig but leaves the role unusable — is refused with HTTP 400 `InvalidRole` / `ServiceRoleArn is not valid`, and no command is recorded. Smithy: SendCommand models `InvalidRole` (client, HTTP 400) alongside InvalidNotificationConfig. The message is fixed text with no variable parts.
Emulator: HTTP 200 with a full Command (`Status: 'Pending'`, `ServiceRole: 'arn:aws:iam::<account>:role/<nonexistent role>'`, the NotificationConfig echoed back), and the command is recorded.
Why: notifications are accepted against a role that cannot publish, so the command runs and no SNS notification ever arrives — a silent loss of the delivery contract that AWS refuses up front.
Fix: the ServiceRoleArn resolution in the SendCommand handler's NotificationConfig validation, before the command record is created.
Traces: ssm.send-command-notification-role-that-does-not-exist-rejected, ssm.send-command-without-notifications-keeps-an-unchecked-service-role.

Cause 3 of 6: UpdateAssociation accepts CalendarNames naming a Change Calendar document that does not exist, and consumes a version doing it.
AWS: refused with HTTP 400 `ValidationException` and the message `The specified Change Calendar Document '<calendarName>' does not exist. (Service: AmazonSSM; Status Code: 400; Error Code: InvalidDocument; Request ID: <requestId>; Proxy: null)`; the association stays at AssociationVersion '1' with no CalendarNames and its version history lists only ['1']. Smithy: UpdateAssociation models InvalidDocument (client, HTTP 400); the wrapped-exception wording is recorded behavior. Fixed text: `The specified Change Calendar Document '`, `' does not exist. (Service: AmazonSSM; Status Code: 400; Error Code: InvalidDocument; Request ID: `, `; Proxy: null)`; the variable parts are the calendar name from the request's CalendarNames and the backend request id.
Emulator: HTTP 200, the association is returned at `AssociationVersion: '2'` with `CalendarNames: ['<nonexistent calendar>']` stored.
Why: a typo'd calendar is persisted as a real gate and burns an association version, so the association reports it is calendar-gated while no calendar exists, and the subsequent legitimate update lands on version 3 rather than 2.
Fix: resolve each CalendarNames entry as a ChangeCalendar document in the UpdateAssociation handler's validation, before the new association version is minted.
Traces: ssm.update-association-naming-a-calendar-that-does-not-exist-rejected.

Cause 4 of 6: an association whose Change Calendar is CLOSED is executed instead of skipped.
AWS: when an association names a ChangeCalendar in CLOSED state, its run is not performed: the association's execution reads Status `Skipped` with DetailedStatus `ChangeCalendarStateClosed`, and the same association under an OPEN calendar runs and reads Success. Recorded behavior only; the requirement is the (Status, DetailedStatus) pair, with `ChangeCalendarStateClosed` as fixed text.
Emulator: the creation run under a closed calendar reads ('Success', 'Success') — the calendar state is never consulted at execution time.
Why: change-calendar freezes are the mechanism for blocking automation during a change freeze. A client gets associations executing inside the freeze window and cannot distinguish a skip from a run.
Fix: the association execution scheduler must evaluate every CalendarNames entry's calendar state before dispatch and record Skipped/ChangeCalendarStateClosed when any is CLOSED.
Traces: ssm.association-under-a-closed-change-calendar-is-skipped-and-a-new-one-under-it-open-succeeds.

Cause 5 of 6: an aws:approve step requiring more approvals than it has approvers never fails.
AWS: an Automation approval step whose MinRequiredApprovals exceeds the number of entries in Approvers cannot ever be satisfied, and the execution ends `Failed`. Recorded behavior only; the requirement is the terminal AutomationExecutionStatus.
Emulator: the execution stays `Waiting` until the check's budget expires — the gate is never evaluated as unsatisfiable.
Why: a runbook that can never be approved hangs forever instead of failing, so a caller waiting on a terminal status waits indefinitely and consumes the execution slot.
Fix: the aws:approve step handler in the Automation engine must compare MinRequiredApprovals against the Approvers list and fail the execution when it cannot be met.
Traces: ssm.approval-needing-more-approvals-than-approvers-fails-the-run.

Cause 6 of 6: a maintenance-window AUTOMATION task whose runbook times out reports the step-level timeout instead of the task-level error-count detail.
AWS: when a window's automation task times out, DescribeMaintenanceWindowExecutionTasks reports the TASK as `FAILED` with TaskExecutionId detail `The maximum error count was exceeded.` — the window task's own verdict, not the runbook step's message. Recorded behavior only; the sentence is fixed text with no variable parts.
Emulator: reports ('FAILED', 'Step timed out while step is in progress: Rest ran past its timeoutSeconds.') — the inner Automation step message leaked into the window task's status detail.
Why: the status is right but the detail is the wrong layer's message, so a client keying on the documented window-task detail (or parsing it to distinguish a timeout from an error-count breach) matches nothing.
Fix: the maintenance-window task-status aggregation — a failed/timed-out automation invocation must roll up to the window task's own MaxErrors verdict instead of propagating the step message.
Traces: ssm.maintenance-window-with-a-timed-out-automation-task-ends-failed.

## Evidence
Cause 1: `the request was accepted and answered {'Parameters': [{'Name': '/<prefix>/south/s0', ...}], 'NextToken': '791487...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}` (DescribeParameters, token minted under another filter); `the request was accepted and answered {'Parameters': [{'Name': '/<prefix>/right/item0', ...}], 'NextToken': '38e0e5...', 'HTTPStatusCode': 200}` (GetParametersByPath, token minted for another path); `a GetParameterHistory token sent to GetParametersByPath answered ('InvalidNextToken', 'The following token is invalid: 7efc70cc...1f31.')` vs expected ('InvalidNextToken', 'NextToken is incompatible with the provided query conditions.').
Cause 2: `the request was accepted, answering {'CommandId': 'fa29f217-...', 'Status': 'Pending', 'ServiceRole': 'arn:aws:iam::<account>:role/<role>', 'NotificationConfig': {'NotificationArn': 'arn:aws:sns:...', 'NotificationEvents': ['All'], 'NotificationType': 'Command'}, ...}` and the same for the second check; expected ('InvalidRole', 'ServiceRoleArn is not valid') with no command recorded.
Cause 3: `the call was expected to be refused but succeeded: {'AssociationDescription': {'AssociationVersion': '2', 'CalendarNames': ['<nonexistent calendar>'], ...}, 'HTTPStatusCode': 200}`; expected ValidationException with the Change-Calendar-does-not-exist message and the association unchanged at version '1'.
Cause 4: `the creation run under a closed calendar read [('Success', 'Success')]`; expected [('Skipped', 'ChangeCalendarStateClosed')].
Cause 5: `a gate needing 2 of 1 approver reads 'Waiting', expected 'Failed'`.
Cause 6: `the task of a timed-out runbook was ('FAILED', 'Step timed out while step is in progress: Rest ran past its timeoutSeconds.'), expected FAILED with the maximum-error-count detail` ('The maximum error count was exceeded.').

## Steps to Reproduce
Cause 1: PutParameter several parameters under two paths; DescribeParameters(ParameterFilters=<path A>, MaxResults=1) to get a NextToken, then re-send it with ParameterFilters=<path B> — expect 400 InvalidNextToken 'Query condition is inconsistent with the one that generated this token or the records no longer exist.'. Repeat with GetParametersByPath(Path=A) -> token -> GetParametersByPath(Path=B). Then GetParameterHistory(Name, MaxResults=1) -> token -> GetParametersByPath(Path=<folder>, NextToken=token), expecting 'NextToken is incompatible with the provided query conditions.'. In all cases the token must still finish its own walk.
Cause 2: iam:CreateRole nothing (use a role ARN for a role that does not exist) and sns:CreateTopic; call SendCommand with ServiceRoleArn=<that ARN> and NotificationConfig={'NotificationArn': <topic>, 'NotificationEvents': ['All'], 'NotificationType': 'Command'} — expect 400 InvalidRole 'ServiceRoleArn is not valid'. Repeat with the NotificationConfig but no NotificationType.
Cause 3: CreateDocument + CreateAssociation, then UpdateAssociation(AssociationId, CalendarNames=['<name never created>']) — expect 400 ValidationException and DescribeAssociation still at AssociationVersion '1' with no CalendarNames.
Cause 4: CreateDocument a ChangeCalendar in CLOSED state, CreateAssociation naming it in CalendarNames, and read the association's execution — expect ('Skipped', 'ChangeCalendarStateClosed').
Cause 5: CreateDocument an Automation runbook with an aws:approve step having one Approver and MinRequiredApprovals 2; StartAutomationExecution and poll GetAutomationExecution — expect the execution to end 'Failed'.
Cause 6: Register an AUTOMATION task on a maintenance window whose runbook exceeds its step timeoutSeconds; trigger the window and read DescribeMaintenanceWindowExecutionTasks — expect ('FAILED', 'The maximum error count was exceeded.').
