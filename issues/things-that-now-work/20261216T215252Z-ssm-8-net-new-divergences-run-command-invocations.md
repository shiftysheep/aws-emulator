Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.send-command-parameters-over-document-size-limit-rejected ssm.send-command-windows-only-document-to-linux-node-rejected ssm.port-forwarding-session-relays-tcp-bytes-to-a-local-port-and-closes-on-terminate ssm.send-command-notification-without-service-role-rejected ssm.send-command-service-role-not-trusting-ssm-rejected-invalid-role ssm.deregister-default-host-management-refused-for-role-without-its-grant ssm.port-session-with-a-port-outside-the-document-pattern-rejected ssm.maintenance-window-executions-non-iso-executed-after-rejected ssm.maintenance-window-executions-unsupported-filter-key-rejected ssm.resume-signal-after-a-pause-step-timed-out-rejected ssm.resume-signal-to-a-timed-out-automation-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.send-command-parameters-over-document-size-limit-rejected|_wait_invocation#10|AssertionError|raise AssertionError(f"the invocation never ended within {budget_s:.0f}s: {got!r}")
Issue-Key: ssm.send-command-windows-only-document-to-linux-node-rejected|_wait_invocation#15|AssertionError|raise AssertionError(f"the invocation never ended within {budget_s:.0f}s: {got!r}")
Issue-Key: ssm.port-forwarding-session-relays-tcp-bytes-to-a-local-port-and-closes-on-terminate|_serve_locally#10|AssertionError|raise AssertionError(f"the server command never finished: {inv!r}")
Issue-Key: ssm.send-command-notification-without-service-role-rejected|_refusal#15|AssertionError|raise AssertionError(f"the send was expected to be refused, yet it was accepted: {sent!r}")
Issue-Key: ssm.send-command-service-role-not-trusting-ssm-rejected-invalid-role|run#13|AssertionError|assert refused == ("InvalidRole", "ServiceRoleArn is not valid"), (
Issue-Key: ssm.deregister-default-host-management-refused-for-role-without-its-grant|_refusal#25|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ssm.port-session-with-a-port-outside-the-document-pattern-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: ssm.maintenance-window-executions-non-iso-executed-after-rejected|run#10|AssertionError|raise AssertionError(f"no run of the window listed under ExecutedAfter in {budget:.0f}s")
Issue-Key: ssm.maintenance-window-executions-unsupported-filter-key-rejected|run#10|AssertionError|raise AssertionError(f"no run of the window listed under ExecutedAfter in {budget:.0f}s")
Issue-Key: ssm.resume-signal-after-a-pause-step-timed-out-rejected|_await#8|AssertionError|raise AssertionError(
Issue-Key: ssm.resume-signal-to-a-timed-out-automation-rejected|run#23|AssertionError|assert message.startswith("Failed to process signal Resume, automation ") and message.endswith(
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# SSM: 8 net-new divergences — Run Command invocations never finish, notification role checks missing, StartSession port validation, maintenance-window runs never appear, pause timeout and signal wording

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Eight further net-new root causes in the emulator's SSM surface, disjoint from the ten filed alongside this issue. Each cause is numbered and carries its own failing check ids.

Cause 1 of 8: a command invocation of a customer-created document never reaches a terminal status.
AWS: recorded behavior only. After SendCommand against an online managed node, GetCommandInvocation moves Pending -> InProgress -> Success/Failed and fills ResponseCode, ExecutionStartDateTime, ExecutionEndDateTime and StandardOutputContent.
Emulator: GetCommandInvocation keeps answering Status 'Pending', StatusDetails 'Pending', ResponseCode -1 and empty Execution*DateTime for the whole budget; the invocation never runs. The same stall is what leaves a port-forwarding helper command 'InProgress' forever.
Why: any caller that waits for a command to finish (the SSM waiters, maintenance-window tasks, operator scripts) blocks until its own timeout, and output/exit status is never observable.
Fix: the Run Command invocation execution path (the component that dispatches a Pending invocation to the node and records its terminal status/output).
Traces: ssm.send-command-parameters-over-document-size-limit-rejected, ssm.send-command-windows-only-document-to-linux-node-rejected, ssm.port-forwarding-session-relays-tcp-bytes-to-a-local-port-and-closes-on-terminate.

Cause 2 of 8: SendCommand accepts a NotificationConfig with no ServiceRoleArn.
AWS: recorded behavior only. A SendCommand carrying NotificationConfig (NotificationArn + NotificationEvents + NotificationType) but no ServiceRoleArn is refused HTTP 400 InvalidNotificationConfig with message "ServiceRoleArn is a required parameter to enable notification." (all fixed text) and no command is created.
Emulator: answers HTTP 200 and returns a Command whose ServiceRole is '' while NotificationConfig is populated.
Why: a command that can never deliver its notifications is accepted, so the caller believes notifications are configured and silently receives none. Open issue 20261213T210106Z-sns-ssm-reopens-the-notificationconfig-servicerolearn-cross-check.md records the same cross-check for the sns__ssm check; it does not carry this check's replay key.
Fix: the SendCommand handler's NotificationConfig validation.
Traces: ssm.send-command-notification-without-service-role-rejected.

Cause 3 of 8: SendCommand accepts a notification ServiceRoleArn whose trust policy omits ssm.amazonaws.com.
AWS: recorded behavior only. A ServiceRoleArn naming a role that trusts only another principal (e.g. lambda.amazonaws.com) is refused HTTP 400 InvalidRole with message "ServiceRoleArn is not valid" (all fixed text); once the role's trust policy is updated to trust ssm.amazonaws.com the identical SendCommand is accepted.
Emulator: the send with the untrusting role is accepted and answers a CommandId.
Why: a misconfigured notification role is never reported, so notifications fail silently and a negative test that AWS passes fails here.
Fix: the SendCommand handler's ServiceRoleArn trust-policy cross-check.
Traces: ssm.send-command-service-role-not-trusting-ssm-rejected-invalid-role.

Cause 4 of 8: DeregisterDefaultHostManagementConfiguration is not authorized against the caller's identity policy.
AWS: recorded behavior only. A session whose role policy allows only ssm:GetServiceSetting is admitted for GetServiceSetting and refused HTTP 400 AccessDeniedException for the deregister with message "User: <caller-arn> is not authorized to perform: ssm:DeregisterDefaultHostManagementConfiguration on resource: <resource-arn> because no identity-based policy allows the ssm:DeregisterDefaultHostManagementConfiguration action" — fixed text with the caller's assumed-role session ARN and the resource ARN taken from the request and the caller's identity.
Emulator: the call answers HTTP 200 with an empty body under that restricted session.
Why: least-privilege is not enforced on this operation — a principal with read-only rights can turn off Default Host Management for the account, and policy tests that rely on the denial pass wrongly.
Fix: the authorization check of the DeregisterDefaultHostManagementConfiguration handler.
Traces: ssm.deregister-default-host-management-refused-for-role-without-its-grant.

Cause 5 of 8: StartSession accepts a portNumber outside the port document's pattern.
AWS: recorded behavior only. StartSession with the port-forwarding document and portNumber 65536 (past the document parameter's allowedPattern) is refused HTTP 400 InvalidParameters with message 'Parameter "portNumber" has value "<value>" not matching "<pattern>".' — fixed text with the rejected value from the request and the pattern from the document — and no session is opened; 65535 is accepted.
Emulator: answers HTTP 200 with a SessionId, TokenValue and StreamUrl, opening a session for an out-of-range port.
Why: document parameter patterns are not enforced at StartSession, so a session is created that the real service refuses, and DescribeSessions then lists a session AWS would not have.
Fix: the StartSession handler's document-parameter validation.
Traces: ssm.port-session-with-a-port-outside-the-document-pattern-rejected.

Cause 6 of 8: a maintenance window scheduled with at(<now>) never produces an execution.
AWS: recorded behavior only. A window created with Schedule at(<an instant now>), Duration 1, Cutoff 0 runs once, and DescribeMaintenanceWindowExecutions with an ExecutedAfter filter set to an instant before the window lists that run (WindowExecutionId is a UUID).
Emulator: DescribeMaintenanceWindowExecutions returns no execution for the whole budget, so the window never ran (or the run is never recorded).
Why: anything that depends on a window actually opening — tasks, their invocations, their output — never happens, and listings that AWS populates stay empty.
Fix: the maintenance-window scheduler/state (the component that opens a window at its scheduled instant and records a WindowExecution).
Traces: ssm.maintenance-window-executions-non-iso-executed-after-rejected, ssm.maintenance-window-executions-unsupported-filter-key-rejected.

Cause 7 of 8: an aws:pause step past its timeoutSeconds does not time out.
AWS: recorded behavior only. An Automation whose aws:pause step carries timeoutSeconds and is left unanswered ends the execution TimedOut with that step TimedOut and the following step Pending (never run).
Emulator: the execution stays 'Waiting' with steps {gate: 'Waiting', after: 'Pending'} past the timeout, indefinitely.
Why: an approval/pause that nobody answers never releases, so an automation AWS would have ended occupies the account forever and the TimedOut terminal state that callers watch for never arrives.
Fix: the aws:pause step handling in the Automation execution engine (honour timeoutSeconds).
Traces: ssm.resume-signal-after-a-pause-step-timed-out-rejected.

Cause 8 of 8: SendAutomationSignal's invalid-state refusal message does not name the status or the signal rule.
AWS: recorded behavior only. A Resume sent to an execution that is not Waiting is refused HTTP 400 InvalidAutomationSignalException with message "Failed to process signal Resume, automation <execution-id> is in <Status> status. Resume signal can only be sent to automations in Waiting status." — fixed text with the execution id from the request and the execution's current status from the emulator's state (the signal name appears twice).
Emulator: answers the same code with "Failed to process signal Resume, automation <execution-id>. The signal isn't valid for the current Automation execution.", which names neither the status nor the Waiting rule.
Why: the caller cannot tell from the refusal why the signal was rejected or what state the run is in, and a test matching AWS's documented wording fails. Open issue 20261208T090000Z-ssm-automation-signal-and-idempotency-refusal-wording.md records this wording for other signal checks; it does not carry this check's replay key.
Fix: the SendAutomationSignal handler's invalid-state refusal message template.
Traces: ssm.resume-signal-to-a-timed-out-automation-rejected.

## Evidence
Cause 1 — AssertionError: the invocation never ended within 0s: {'CommandId': ..., 'Status': 'Pending', 'StatusDetails': 'Pending', 'ResponseCode': -1, 'ExecutionStartDateTime': '', 'ExecutionEndDateTime': ''}; and "the server command never finished: {... 'Status': 'InProgress', 'StatusDetails': 'In Progress' ...}".
Cause 2 — AssertionError: the send was expected to be refused, yet it was accepted: {'Command': {... 'ServiceRole': '', 'NotificationConfig': {'NotificationArn': 'arn:aws:sns:...', 'NotificationEvents': ['Success','Failed'], 'NotificationType': 'Invocation'} ...}}; expected ('InvalidNotificationConfig', 'ServiceRoleArn is a required parameter to enable notification.').
Cause 3 — AssertionError: a role trusting only lambda.amazonaws.com was answered '<command-id>'; expected ('InvalidRole', 'ServiceRoleArn is not valid').
Cause 4 — AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'content-length': '2'}}; expected ('AccessDeniedException', 'User: <arn> is not authorized to perform: ssm:DeregisterDefaultHostManagementConfiguration on resource: <arn> because no identity-based policy allows the ssm:DeregisterDefaultHostManagementConfiguration action').
Cause 5 — AssertionError: the call was expected to be refused but returned {'SessionId': 'emulator-...', 'TokenValue': '...', 'StreamUrl': 'wss://.../v1/data-channel/...'}; expected ('InvalidParameters', 'Parameter "portNumber" has value "65536" not matching "<document pattern>".').
Cause 6 — AssertionError: no run of the window listed under ExecutedAfter in 538s (window created with Schedule at(<now>), Duration 1, Cutoff 0).
Cause 7 — AssertionError: run still 'Waiting' (steps {'gate': 'Waiting', 'after': 'Pending'}) after 30s; expected the run TimedOut with the pause step TimedOut.
Cause 8 — AssertionError: a Resume to the timed-out run was refused with message "Failed to process signal Resume, automation <id>. The signal isn't valid for the current Automation execution."; expected "... automation <id> is in TimedOut status. Resume signal can only be sent to automations in Waiting status."

## Steps to Reproduce
Replay the behavioral suite and re-run the checks in trace_ids. Minimal reproductions:
1. Create a Command document, SendCommand to an online managed node, poll GetCommandInvocation.
2. ssm.send_command(InstanceIds=[...], DocumentName=<doc>, NotificationConfig={'NotificationArn': <topic>, 'NotificationEvents':['Success','Failed'], 'NotificationType':'Invocation'}) with no ServiceRoleArn.
3. Create an IAM role trusting only lambda.amazonaws.com and pass its ARN as ServiceRoleArn with a NotificationConfig.
4. Assume a role whose only grant is ssm:GetServiceSetting, then call DeregisterDefaultHostManagementConfiguration.
5. ssm.start_session(Target=<node>, DocumentName='AWS-StartPortForwardingSession', Parameters={'portNumber':['65536']}).
6. ssm.create_maintenance_window(Schedule='at(<now>)', Duration=1, Cutoff=0, AllowUnassociatedTargets=True) then poll describe_maintenance_window_executions.
7. Start an Automation whose aws:pause step sets timeoutSeconds and never signal it.
8. SendAutomationSignal Resume to an execution that is TimedOut and read Error.Message.
