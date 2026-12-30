Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: swf.decision-poll-identity-over-256-characters-rejected swf.respond-activity-task-failed-reason-over-limit-rejected
Issue-Shape-Id: com.amazonaws.swf#SimpleWorkflowService
Issue-Key: swf.decision-poll-identity-over-256-characters-rejected|run#17|AssertionError|assert got == (
Issue-Key: swf.respond-activity-task-failed-reason-over-limit-rejected|run#26|AssertionError|assert got == expected, f"a {len(too_long)}-character reason gave {got!r}"
Issue-Finder-Service: com.amazonaws.swf#SimpleWorkflowService
Issue-Trace-Services: com.amazonaws.swf#SimpleWorkflowService
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# swf: ValidationException messages for over-length string members do not match AWS (value elided with "... [N bytes]"; value echoed where AWS omits it)

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PollForDecisionTask

## Description
The emulator refuses over-length SWF string members with the right HTTP status and the right error code (ValidationException), but builds the message body differently from AWS. Two distinct message-construction causes, both grounded in failing behavioral checks.

Cause 1 of 2: PollForDecisionTask `identity` over 256 characters — the offending value is elided instead of echoed in full.
  AWS:      Smithy: PollForDecisionTask.identity -> com.amazonaws.swf#Identity, @length min 0 max 256 (no @sensitive). Recorded behavior: the call is refused with error code `ValidationException` and the message `1 validation error detected: Value '<value>' at 'identity' failed to satisfy constraint: Member must have length less than or equal to 256`. Fixed text of the template: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have length less than or equal to `. Variable parts: <value> is the identity string exactly as the request sent it, in full and unmodified; the member name (`identity`) comes from the request path to the failing member; the limit (256) comes from the member's @length max. The 257-character string in the recording is only one filling of that template, not part of it.
  Emulator: same code, but the value is cut short and a byte-count marker is appended inside the quotes: `1 validation error detected: Value 'decider-host-decider-host-...-decider-h... [257 bytes]' at 'identity' failed to satisfy constraint: Member must have length less than or equal to 256`. The `... [N bytes]` suffix is not part of any AWS message.
  Why:      clients and test suites that assert on, parse, or log the validation message see a value that is not what they sent; any consumer that extracts the rejected value from the message recovers a truncated string plus a synthetic marker, and exact-message comparisons against AWS fail.
  Fix:      the SWF input-validation layer's ValidationException message builder (the shared constraint-violation formatter used by the operations' validation), which must interpolate the member's value verbatim rather than an abbreviated, length-annotated rendering.
  Traces:   swf.decision-poll-identity-over-256-characters-rejected.

Cause 2 of 2: RespondActivityTaskFailed `reason` over 256 characters — the value is echoed at all, where AWS omits it.
  AWS:      Smithy: RespondActivityTaskFailed.reason -> com.amazonaws.swf#FailureReason, @length min 0 max 256. Recorded behavior: the call is refused with error code `ValidationException` and the message `1 validation error detected: Value at 'reason' failed to satisfy constraint: Member must have length less than or equal to 256` — i.e. for this member AWS emits the no-value form of the template, with no quoted value between `Value` and `at`. Fixed text: `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must have length less than or equal to `. Variable parts: the member name (`reason`) and the limit (256, from the member's @length max). Hypothesis: AWS suppresses the echoed value for members whose content is caller-supplied failure text; the model states only the length bound, so the no-value form is recorded behavior.
  Emulator: emits the value-bearing form, with the value additionally elided as in cause 1: `1 validation error detected: Value 'rrrrrrrr...rrr... [257 bytes]' at 'reason' failed to satisfy constraint: Member must have length less than or equal to 256`.
  Why:      a client comparing or matching the refusal message (and anything that logs it) gets an extra, unexpected quoted payload — and, where the reason carried application failure text, the emulator leaks it back into the error message when AWS deliberately does not.
  Fix:      the same SWF ValidationException message builder plus RespondActivityTaskFailed's input validation, which must select the no-value message form for `reason`.
  Traces:   swf.respond-activity-task-failed-reason-over-limit-rejected.

Note: the open issue 20261127T131402Z-swf-a-run-s-initial-decision-task-is.md (PollForDecisionTask long-polls forever) is a different defect — both checks here reached and received the refusal, so the message text is the only divergence.

## Evidence
Check swf.decision-poll-identity-over-256-characters-rejected:
  expected (code, message) == ('ValidationException', "1 validation error detected: Value '<the full 257-character identity as sent>' at 'identity' failed to satisfy constraint: Member must have length less than or equal to 256")
  actual   ('ValidationException', "1 validation error detected: Value 'decider-host-decider-host-decider-host-...-decider-h... [257 bytes]' at 'identity' failed to satisfy constraint: Member must have length less than or equal to 256")
  -> AssertionError: a 257-character identity was refused with (...)

Check swf.respond-activity-task-failed-reason-over-limit-rejected:
  expected (code, message) == ('ValidationException', "1 validation error detected: Value at 'reason' failed to satisfy constraint: Member must have length less than or equal to 256")
  actual   ('ValidationException', "1 validation error detected: Value 'rrrrrrrr...rrrr... [257 bytes]' at 'reason' failed to satisfy constraint: Member must have length less than or equal to 256")
  -> AssertionError: a 257-character reason gave (...)

In both cases the error code and the refusal itself are correct; only the message body diverges.

## Steps to Reproduce
Cause 1: RegisterDomain + RegisterWorkflowType + StartWorkflowExecution so a decision task is pending on a task list, then call PollForDecisionTask with identity set to a 257-character string (any string longer than the member's 256 @length max). Compare the returned Error.Message to the AWS template `1 validation error detected: Value '<the identity exactly as sent>' at 'identity' failed to satisfy constraint: Member must have length less than or equal to 256`.

Cause 2: In a registered domain, register a workflow type and an activity type, start an execution, poll the decider task list, respond with a ScheduleActivityTask decision, poll the worker task list for the activity task, then call RespondActivityTaskFailed with that taskToken and reason set to a 257-character string. Compare the returned Error.Message to `1 validation error detected: Value at 'reason' failed to satisfy constraint: Member must have length less than or equal to 256` (no quoted value).
