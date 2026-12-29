Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.send-command-parameters-over-document-size-limit-rejected ssm.send-command-windows-only-document-to-linux-node-rejected ssm.port-forwarding-session-relays-tcp-bytes-to-a-local-port-and-closes-on-terminate ssm.port-session-with-a-port-outside-the-document-pattern-rejected ssm.maintenance-window-executions-non-iso-executed-after-rejected ssm.maintenance-window-executions-unsupported-filter-key-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.send-command-parameters-over-document-size-limit-rejected|_wait_invocation#10|AssertionError|raise AssertionError(f"the invocation never ended within {budget_s:.0f}s: {got!r}")
Issue-Key: ssm.send-command-windows-only-document-to-linux-node-rejected|_wait_invocation#15|AssertionError|raise AssertionError(f"the invocation never ended within {budget_s:.0f}s: {got!r}")
Issue-Key: ssm.port-forwarding-session-relays-tcp-bytes-to-a-local-port-and-closes-on-terminate|_serve_locally#10|AssertionError|raise AssertionError(f"the server command never finished: {inv!r}")
Issue-Key: ssm.port-session-with-a-port-outside-the-document-pattern-rejected|run#12|AssertionError|assert got == ("InvalidParameters", f'Parameter "portNumber" has value "{_PAST_HIGHEST}" '
Issue-Key: ssm.maintenance-window-executions-non-iso-executed-after-rejected|run#13|AssertionError|assert got == (
Issue-Key: ssm.maintenance-window-executions-unsupported-filter-key-rejected|run#13|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d466a7bb48410d2061183b180fea3ddcd50b6e74

# ssm: 4 causes — Run Command invocations never reach a terminal status, the port-forwarding document's portNumber pattern admits 0, and both DescribeMaintenanceWindowExecutions filter refusals use emulator-authored wording

> _Note: this issue was identified against the code base at commit `d466a7bb48410d2061183b180fea3ddcd50b6e74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Four net-new root causes in the emulator's SSM surface, each numbered and carrying its own failing check ids. All four are in the `ssm` service.

Resolved issue 20261216T215252Z-ssm-8-net-new-divergences-run-command-invocations.md carries the replay keys of all six checks below, but it is RESOLVED and does not cover them: its Cause 1 (invocations never finish) is still reproducible unchanged, while its Cause 5 and Cause 6 fixes moved those checks past their old failure point onto the new, distinct refusal-wording divergences described as Causes 2-4 here. None of these calls is refused where the recording succeeds, so none of them is a re-opened refusal.

Cause 1 of 4: a Run Command invocation never reaches a terminal status.
AWS: recorded behavior only; the model frames it. Smithy CommandInvocationStatus = [Pending, InProgress, Delayed, Success, Cancelled, TimedOut, Failed, Cancelling], and GetCommandInvocation's output models ResponseCode, ExecutionStartDateTime, ExecutionElapsedTime, ExecutionEndDateTime and StandardOutputContent. After SendCommand against an online managed node, GetCommandInvocation walks Pending -> InProgress -> a terminal status (Success/Failed/TimedOut/Cancelled) and fills ResponseCode and the Execution* timestamps with the run's real values.
Emulator: GetCommandInvocation keeps answering a non-terminal status for the whole polling budget — Status 'Pending' / StatusDetails 'Pending' with ResponseCode -1 and empty ExecutionStartDateTime, ExecutionElapsedTime and ExecutionEndDateTime for a customer-created Command document, and Status 'InProgress' / StatusDetails 'In Progress' with the same empty fields for an AWS-RunShellScript send. The invocation is never dispatched, so no output or exit status is ever recorded.
Why: every caller that waits for a command to finish — the SSM waiters, maintenance-window RUN_COMMAND tasks, any operator script polling GetCommandInvocation — blocks until its own timeout and never observes ResponseCode, stdout or stderr; downstream work that is gated on a command completing (here, starting a loopback server before opening a port-forwarding session) can never start.
Fix: the Run Command invocation execution path in the SSM crate — the component that picks a Pending invocation up, dispatches it to the node, and records the terminal status, ResponseCode, Execution* timestamps and output.
Traces: ssm.send-command-parameters-over-document-size-limit-rejected, ssm.send-command-windows-only-document-to-linux-node-rejected, ssm.port-forwarding-session-relays-tcp-bytes-to-a-local-port-and-closes-on-terminate.

Cause 2 of 4: the bundled AWS-StartPortForwardingSession document's portNumber allowedPattern admits port 0.
AWS: recorded behavior only. The document's portNumber parameter admits 1..65535, i.e. the allowedPattern `^([1-9]|[1-9][0-9]{1,3}|[1-5][0-9]{4}|6[0-4][0-9]{3}|65[0-4][0-9]{2}|655[0-2][0-9]|6553[0-5])$`, and StartSession with a value outside it is refused HTTP 400 InvalidParameters with the message `Parameter "portNumber" has value "<value>" not matching "<pattern>".` Fixed text: `Parameter "`, `" has value "`, `" not matching "`, `".`; variable parts: the parameter name and the rejected value taken from the request, and the pattern taken from the document being started.
Emulator: the refusal's code and template are right, but the pattern it quotes begins `^([0-9]|` instead of `^([1-9]|` — the bundled document carries an allowedPattern whose first alternative is `[0-9]`. The quoted requirement is therefore wrong, and the same wrong pattern means StartSession accepts portNumber "0", which AWS refuses.
Why: a client reading the refusal is told a pattern that is not the document's, and a port session on port 0 — which the real service refuses — is opened here, so DescribeSessions lists a session AWS would never have created.
Fix: the allowedPattern of the portNumber parameter in the emulator's bundled AWS-StartPortForwardingSession document (and hence the pattern the StartSession handler's document-parameter validation enforces and interpolates into the refusal).
Traces: ssm.port-session-with-a-port-outside-the-document-pattern-rejected.

Cause 3 of 4: DescribeMaintenanceWindowExecutions refuses a non-ISO filter value with a generic constraint-violation message instead of AWS's date message.
AWS: recorded behavior only; the model states the rule. Smithy DescribeMaintenanceWindowExecutionsRequest$Filters: "Values. An array of strings, each between 1 and 256 characters. Supported values are date/time strings in a valid ISO 8601 date/time format, such as 2024-11-04T05:00:00Z." A value that is not such an instant is refused HTTP 400 ValidationException with the message `Given date '<value>' is not in a valid ISO 8601 date/time format.` Fixed text: `Given date '` and `' is not in a valid ISO 8601 date/time format.`; the only variable part is the rejected value, taken verbatim from the request.
Emulator: the same ValidationException code, but the message is the framework's constraint-violation template — `Value '<value>' at 'filters.1.member.values.1.member' failed to satisfy constraint: Member must be a date/time string in a valid ISO 8601 date/time format, such as 2024-11-04T05:00:00Z` — naming a member path AWS does not report for this check and omitting AWS's `Given date ...` sentence.
Why: this filter value is validated by the operation, not by a Smithy constraint trait, so a client matching AWS's wording (or parsing the message for the offending date) sees a different sentence and a member path that AWS never emits for this operation.
Fix: the DescribeMaintenanceWindowExecutions handler's ExecutedBefore/ExecutedAfter value validation and its refusal message template, which must not fall through to the generic member-constraint formatter.
Traces: ssm.maintenance-window-executions-non-iso-executed-after-rejected.

Cause 4 of 4: DescribeMaintenanceWindowExecutions refuses an unsupported filter key with emulator-authored wording.
AWS: recorded behavior only; the model states the rule. Smithy DescribeMaintenanceWindowExecutionsRequest$Filters: "Key. A string between 1 and 128 characters. Supported keys include ExecutedBefore and ExecutedAfter." Any other key is refused HTTP 400 ValidationException with the message `<Key> is an invalid Window Execution filter key.` Fixed text: ` is an invalid Window Execution filter key.`; the variable part is the rejected key, taken verbatim from the request (unquoted, leading the sentence).
Emulator: the same ValidationException code with an invented sentence — `Filter key '<Key>' isn't one of the keys this operation narrows maintenance window executions by: ExecutedBefore, ExecutedAfter` — which quotes the key, enumerates the supported keys and has no terminating period.
Why: the message is a requirement of the error class; a client that matches or logs AWS's refusal text gets a sentence AWS never emits, and negative tests written against the real service fail against the emulator.
Fix: the DescribeMaintenanceWindowExecutions handler's filter-key validation refusal message template.
Traces: ssm.maintenance-window-executions-unsupported-filter-key-rejected.

## Evidence
Cause 1 — ssm.send-command-parameters-over-document-size-limit-rejected and ssm.send-command-windows-only-document-to-linux-node-rejected: after SendCommand(DocumentName=<customer Command document>, InstanceIds=[<online node>]), GetCommandInvocation answered {'Status': 'Pending', 'StatusDetails': 'Pending', 'ResponseCode': -1, 'ExecutionStartDateTime': '', 'ExecutionElapsedTime': '', 'ExecutionEndDateTime': '', 'StandardOutputContent': ''} (HTTP 200) until the check gave up — "AssertionError: the invocation never ended within 0s: {...}". Expected a terminal Status ('Success') with the document's stdout.
ssm.port-forwarding-session-relays-tcp-bytes-to-a-local-port-and-closes-on-terminate: SendCommand(DocumentName='AWS-RunShellScript') answered a CommandId and GetCommandInvocation then stayed {'Status': 'InProgress', 'StatusDetails': 'In Progress', 'ResponseCode': -1, 'ExecutionStartDateTime': '', 'ExecutionEndDateTime': ''} — "AssertionError: the server command never finished: {...}". Expected the invocation to reach 'Success'.

Cause 2 — ssm.port-session-with-a-port-outside-the-document-pattern-rejected: StartSession(Target=<node>, DocumentName='AWS-StartPortForwardingSession', Parameters={'portNumber': ['65536']}) was refused ('InvalidParameters', 'Parameter "portNumber" has value "65536" not matching "^([0-9]|[1-9][0-9]{1,3}|[1-5][0-9]{4}|6[0-4][0-9]{3}|65[0-4][0-9]{2}|655[0-2][0-9]|6553[0-5])$".'); expected the identical code and template with the document's pattern `^([1-9]|[1-9][0-9]{1,3}|[1-5][0-9]{4}|6[0-4][0-9]{3}|65[0-4][0-9]{2}|655[0-2][0-9]|6553[0-5])$` (first alternative `[1-9]`, not `[0-9]`).

Cause 3 — ssm.maintenance-window-executions-non-iso-executed-after-rejected: DescribeMaintenanceWindowExecutions(WindowId=<mw-...>, Filters=[{'Key': 'ExecutedAfter', 'Values': ['05/08/2024 15:16']}]) gave ('ValidationException', "Value '05/08/2024 15:16' at 'filters.1.member.values.1.member' failed to satisfy constraint: Member must be a date/time string in a valid ISO 8601 date/time format, such as 2024-11-04T05:00:00Z"); expected ('ValidationException', "Given date '05/08/2024 15:16' is not in a valid ISO 8601 date/time format.") — the quoted value is the request's, the rest of the sentence is fixed.

Cause 4 — ssm.maintenance-window-executions-unsupported-filter-key-rejected: DescribeMaintenanceWindowExecutions(WindowId=<mw-...>, Filters=[{'Key': 'StartTimeAfter', 'Values': [<ISO instant>]}]) gave ('ValidationException', "Filter key 'StartTimeAfter' isn't one of the keys this operation narrows maintenance window executions by: ExecutedBefore, ExecutedAfter"); expected ('ValidationException', 'StartTimeAfter is an invalid Window Execution filter key.') — the leading key is the request's, the rest of the sentence is fixed.

## Steps to Reproduce
Replay the behavioral suite and re-run the checks listed in trace_ids. Minimal reproductions:
1. (Cause 1) Launch an Amazon Linux node with an instance profile carrying AmazonSSMManagedInstanceCore and wait for PingStatus Online. CreateDocument a schemaVersion 2.2 Command document with one aws:runShellScript step, SendCommand(DocumentName=<that document>, InstanceIds=[<node>]), then poll GetCommandInvocation: it never leaves 'Pending' (ResponseCode -1, empty Execution* timestamps). Repeat with DocumentName='AWS-RunShellScript': the invocation sits at 'InProgress' instead.
2. (Cause 2) ssm.start_session(Target=<online node>, DocumentName='AWS-StartPortForwardingSession', Parameters={'portNumber': ['65536']}) and read Error.Code/Error.Message — the quoted pattern starts with `^([0-9]|`. Then ssm.start_session(... Parameters={'portNumber': ['0']}): AWS refuses it, the emulator opens a session.
3. (Cause 3) ssm.create_maintenance_window(Schedule='at(<an instant ~2 min out>)', ScheduleTimezone='Etc/UTC', Duration=1, Cutoff=0, AllowUnassociatedTargets=True), then ssm.describe_maintenance_window_executions(WindowId=<id>, Filters=[{'Key': 'ExecutedAfter', 'Values': ['05/08/2024 15:16']}]) and read Error.Message.
4. (Cause 4) Against the same window, ssm.describe_maintenance_window_executions(WindowId=<id>, Filters=[{'Key': 'StartTimeAfter', 'Values': ['2024-11-04T05:00:00Z']}]) and read Error.Message.
