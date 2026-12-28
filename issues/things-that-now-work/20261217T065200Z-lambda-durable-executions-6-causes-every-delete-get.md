Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.delete-durable-execution-of-a-running-execution-rejected lambda.delete-durable-execution-of-running-execution-rejected lambda.delete-durable-execution-still-running-rejected lambda.delete-durable-execution-while-running-rejected lambda.delete-unfinished-durable-execution-rejected lambda.durable-delete-of-a-running-execution-rejected lambda.durable-execution-delete-while-running-rejected-then-gone-after-stop lambda.delete-durable-execution-removes-finished-execution-and-frees-its-name lambda.deleted-durable-execution-name-starts-a-fresh-run lambda.deleted-durable-execution-reads-not-found-rejected lambda.durable-deleted-execution-is-gone-and-its-name-starts-a-new-run lambda.resume-durable-execution-after-delete-rejected lambda.resume-durable-execution-name-past-64-chars-rejected lambda.durable-execution-resume-of-unpaused-execution-rejected lambda.durable-resume-of-an-execution-that-is-not-paused-rejected lambda.durable-resume-of-an-unpaused-execution-rejected lambda.resume-durable-execution-never-paused-rejected lambda.resume-durable-execution-not-paused-rejected lambda.resume-durable-execution-of-running-execution-rejected lambda.resume-durable-execution-of-unpaused-execution-rejected lambda.resume-never-paused-durable-execution-rejected lambda.resume-of-paused-then-stopped-durable-execution-rejected lambda.durable-execution-pause-repeated-with-same-token-pauses-once lambda.pause-durable-execution-new-token-on-paused-execution-rejected lambda.durable-pause-of-a-finished-execution-rejected lambda.pause-succeeded-durable-execution-rejected lambda.durable-resume-reason-over-1024-characters-rejected lambda.pause-durable-execution-reason-past-1024-chars-rejected lambda.resume-durable-execution-reason-past-1024-chars-rejected lambda.durable-execution-arn-naming-another-region-rejected lambda.durable-execution-arn-naming-another-version-rejected lambda.durable-execution-list-by-name-and-status-together-rejected lambda.durable-execution-list-by-name-under-a-qualifier-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.delete-durable-execution-of-a-running-execution-rejected|run#19|AssertionError|assert got == ("ResourceConflictException", open_msg), (
Issue-Key: lambda.delete-durable-execution-of-running-execution-rejected|run#11|AssertionError|assert got == ("ResourceConflictException",
Issue-Key: lambda.delete-durable-execution-still-running-rejected|run#15|AssertionError|assert got == want, f"read of the deleted ended execution: expected {want!r}, got {got!r}"
Issue-Key: lambda.delete-durable-execution-while-running-rejected|run#8|AssertionError|assert refused == ("ResourceConflictException",
Issue-Key: lambda.delete-unfinished-durable-execution-rejected|run#7|AssertionError|assert got == ("ResourceConflictException", _NOT_TERMINAL), f"deleting a RUNNING execution gave {got!r}"
Issue-Key: lambda.durable-delete-of-a-running-execution-rejected|run#14|AssertionError|assert got == want, f"delete of a running execution: expected {want!r}, got {got!r}"
Issue-Key: lambda.durable-execution-delete-while-running-rejected-then-gone-after-stop|run#12|AssertionError|assert got == want, f"deleting a RUNNING execution answered {got!r}, expected {want!r}"
Issue-Key: lambda.delete-durable-execution-removes-finished-execution-and-frees-its-name|run#16|AssertionError|assert got == gone, f"GetDurableExecution after delete: expected {gone!r}, got {got!r}"
Issue-Key: lambda.deleted-durable-execution-name-starts-a-fresh-run|run#18|AssertionError|assert got == _MISSING, f"read after delete: expected {_MISSING!r}, got {got!r}"
Issue-Key: lambda.deleted-durable-execution-reads-not-found-rejected|run#20|AssertionError|assert got == ("ResourceNotFoundException", missing), (
Issue-Key: lambda.durable-deleted-execution-is-gone-and-its-name-starts-a-new-run|run#10|AssertionError|assert read == GONE, f"reading the deleted execution answered {read!r}"
Issue-Key: lambda.resume-durable-execution-after-delete-rejected|run#35|AssertionError|assert gone == ("ResourceNotFoundException", "Durable Execution does not exist"), (
Issue-Key: lambda.resume-durable-execution-name-past-64-chars-rejected|run#19|AssertionError|assert got == ("ResourceNotFoundException", "Durable Execution does not exist"), (
Issue-Key: lambda.durable-execution-resume-of-unpaused-execution-rejected|run#8|AssertionError|assert got == want, f"resuming a never-paused execution gave {got!r}, expected {want!r}"
Issue-Key: lambda.durable-resume-of-an-execution-that-is-not-paused-rejected|run#6|AssertionError|assert got == NOT_PAUSED, f"resuming an execution that is not paused answered {got!r}"
Issue-Key: lambda.durable-resume-of-an-unpaused-execution-rejected|run#15|AssertionError|assert got == want, f"resume of a running execution: expected {want!r}, got {got!r}"
Issue-Key: lambda.resume-durable-execution-never-paused-rejected|run#17|AssertionError|assert got == want, f"resume of a never-paused execution: expected {want!r}, got {got!r}"
Issue-Key: lambda.resume-durable-execution-not-paused-rejected|run#9|AssertionError|assert refused == ("ResourceConflictException",
Issue-Key: lambda.resume-durable-execution-of-running-execution-rejected|run#12|AssertionError|assert got == (
Issue-Key: lambda.resume-durable-execution-of-unpaused-execution-rejected|run#13|AssertionError|assert got == ("ResourceConflictException",
Issue-Key: lambda.resume-never-paused-durable-execution-rejected|run#6|AssertionError|assert got == ("ResourceConflictException", "Durable Execution is not paused and cannot be resumed."), f"resuming a never-paused execution gave {got!r}"
Issue-Key: lambda.resume-of-paused-then-stopped-durable-execution-rejected|run#24|AssertionError|assert got == ("ResourceConflictException",
Issue-Key: lambda.durable-execution-pause-repeated-with-same-token-pauses-once|run#16|AssertionError|assert got == already, f"a pause under another token gave {got!r}, expected {already!r}"
Issue-Key: lambda.pause-durable-execution-new-token-on-paused-execution-rejected|run#11|AssertionError|assert refused == ("ResourceConflictException", "Durable Execution is already paused."), (
Issue-Key: lambda.durable-pause-of-a-finished-execution-rejected|run#27|AssertionError|assert (code, msg) == ("ResourceConflictException", "Durable Execution is in a terminal state and cannot be paused."), (
Issue-Key: lambda.pause-succeeded-durable-execution-rejected|run#8|AssertionError|assert got == ("ResourceConflictException", "Durable Execution is in a terminal state and cannot be paused."), f"pausing a SUCCEEDED execution gave {got!r}"
Issue-Key: lambda.durable-resume-reason-over-1024-characters-rejected|run#15|AssertionError|assert got == want, f"a {len(past_max)}-character Reason was refused with {got!r}, expected {want!r}"
Issue-Key: lambda.pause-durable-execution-reason-past-1024-chars-rejected|run#14|AssertionError|assert got == ("ValidationException",
Issue-Key: lambda.resume-durable-execution-reason-past-1024-chars-rejected|run#17|AssertionError|assert got == ("ValidationException",
Issue-Key: lambda.durable-execution-arn-naming-another-region-rejected|run#17|AssertionError|assert got == ("ResourceNotFoundException", "Function not found"), (
Issue-Key: lambda.durable-execution-arn-naming-another-version-rejected|run#20|AssertionError|assert got == ("ResourceNotFoundException", "Durable Execution does not exist"), (
Issue-Key: lambda.durable-execution-list-by-name-and-status-together-rejected|_refusal#31|AssertionError|raise AssertionError(
Issue-Key: lambda.durable-execution-list-by-name-under-a-qualifier-rejected|_refusal#31|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# lambda durable executions: 6 causes — every delete/get/pause/resume refusal is emulator-worded, ARN scoping is wrong, and the list filters are not enforced

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDurableExecution

## Description
Six net-new causes in the durable-execution control plane. The emulator refuses with the right HTTP status and error code but authors its own message text, so every client that matches on the message diverges.

Cause 1 of 6: DeleteDurableExecution of a non-terminal execution.
AWS: ResourceConflictException, HTTP 409 (Smithy: DeleteDurableExecution errors ResourceConflictException httpError 409), message exactly `Durable Execution is not in a terminal state and cannot be deleted.` — fixed text with no variable part.
Emulator: `The durable execution <execution-arn> is RUNNING: this operation is only valid for a durable execution that is in a terminal state (SUCCEEDED, FAILED, STOPPED, or TIMED_OUT)`.
Fix: the DeleteDurableExecution handler's refusal message.
Traces: lambda.delete-durable-execution-of-a-running-execution-rejected; lambda.delete-durable-execution-of-running-execution-rejected; lambda.delete-durable-execution-still-running-rejected; lambda.delete-durable-execution-while-running-rejected; lambda.delete-unfinished-durable-execution-rejected; lambda.durable-delete-of-a-running-execution-rejected; lambda.durable-execution-delete-while-running-rejected-then-gone-after-stop

Cause 2 of 6: reading or resuming a deleted/unknown durable execution.
AWS: ResourceNotFoundException, HTTP 404 (Smithy: GetDurableExecution/ResumeDurableExecution error ResourceNotFoundException httpError 404), message exactly `Durable Execution does not exist` — fixed text, no ARN interpolated.
Emulator: `Durable execution not found: <execution-arn>`.
Fix: the durable-execution lookup's not-found message, shared by GetDurableExecution and ResumeDurableExecution.
Traces: lambda.delete-durable-execution-removes-finished-execution-and-frees-its-name; lambda.deleted-durable-execution-name-starts-a-fresh-run; lambda.deleted-durable-execution-reads-not-found-rejected; lambda.durable-deleted-execution-is-gone-and-its-name-starts-a-new-run; lambda.resume-durable-execution-after-delete-rejected; lambda.resume-durable-execution-name-past-64-chars-rejected

Cause 3 of 6: Pause/Resume state-conflict refusals.
AWS: ResourceConflictException, HTTP 409. Resuming an execution that is not paused: `Durable Execution is not paused and cannot be resumed.` Pausing an execution that is already paused: `Durable Execution is already paused.` Both are fixed text with no ARN or status interpolated; the same fixed-text form applies to pausing an execution that is no longer running.
Emulator: `The durable execution <arn> is RUNNING: this operation is only valid for a durable execution that is PAUSED or PAUSING`, `... is PAUSED: this operation is only valid for a durable execution that is RUNNING`, `... is SUCCEEDED: this operation is only valid for a durable execution that is RUNNING`, `... is STOPPED: ...`.
Fix: the PauseDurableExecution and ResumeDurableExecution handlers' refusal messages.
Traces: lambda.durable-execution-resume-of-unpaused-execution-rejected; lambda.durable-resume-of-an-execution-that-is-not-paused-rejected; lambda.durable-resume-of-an-unpaused-execution-rejected; lambda.resume-durable-execution-never-paused-rejected; lambda.resume-durable-execution-not-paused-rejected; lambda.resume-durable-execution-of-running-execution-rejected; lambda.resume-durable-execution-of-unpaused-execution-rejected; lambda.resume-never-paused-durable-execution-rejected; lambda.resume-of-paused-then-stopped-durable-execution-rejected; lambda.durable-execution-pause-repeated-with-same-token-pauses-once; lambda.pause-durable-execution-new-token-on-paused-execution-rejected; lambda.durable-pause-of-a-finished-execution-rejected; lambda.pause-succeeded-durable-execution-rejected

Cause 4 of 6: the Reason length ValidationException echoes the submitted value.
AWS: ValidationException, message `1 validation error detected: Value at 'reason' failed to satisfy constraint: Member must have length less than or equal to 1024` — the member path and the limit are the variable parts; the submitted value is NOT echoed (Smithy: PauseDurableExecution.Reason / ResumeDurableExecution.Reason are @sensitive, length max 1024).
Emulator: `1 validation error detected: Value '<the whole 1025-byte reason>... [1025 bytes]' at 'reason' failed to satisfy constraint: Member must have length less than or equal to 1024` — it prints a sensitive value.
Fix: the shared constraint-violation serializer, which must omit the value for @sensitive members.
Traces: lambda.durable-resume-reason-over-1024-characters-rejected; lambda.pause-durable-execution-reason-past-1024-chars-rejected; lambda.resume-durable-execution-reason-past-1024-chars-rejected

Cause 5 of 6: a durable-execution ARN naming another Region or another version is classified wrongly.
AWS: recorded behavior only — an ARN that is well formed but names a different Region is not an InvalidParameterValueException about an "Invalid durable execution arn", and an ARN that names a different version resolves against that version rather than being reported with an ARN-bearing not-found message.
Emulator: another Region answered InvalidParameterValueException `Invalid durable execution arn: '<arn>'`; version 1's ARN answered ResourceNotFoundException `Durable execution not found: <arn>`.
Fix: the DurableExecutionArn parser/scoper in the durable-execution handlers (the Smithy pattern for DurableExecutionArn admits any Region and `$LATEST|$LATEST.PUBLISHED|[0-9]+`).
Traces: lambda.durable-execution-arn-naming-another-region-rejected; lambda.durable-execution-arn-naming-another-version-rejected

Cause 6 of 6: the durable-execution listing ignores its filter constraints.
AWS: recorded behavior only — listing by name together with a status, and listing by name under a qualifier, are refused; neither returns executions.
Emulator: both answered 1 execution.
Fix: the durable-execution list handler's parameter validation.
Traces: lambda.durable-execution-list-by-name-and-status-together-rejected; lambda.durable-execution-list-by-name-under-a-qualifier-rejected

Why (all): SDK error handling, retry wrappers and runbooks keyed on the AWS message text behave differently against the emulator, and cause 4 additionally prints a value AWS deliberately redacts.

## Evidence
Cause 1 — AssertionError: delete of a running execution: expected ('ResourceConflictException', 409, 'Durable Execution is not in a terminal state and cannot be deleted.'), got ('ResourceConflictException', 409, 'The durable execution <arn> is RUNNING: this operation is only valid for a durable execution that is in a terminal state (SUCCEEDED, FAILED, STOPPED, or TIMED_OUT)').
Cause 2 — AssertionError: read of the deleted ended execution: expected ('ResourceNotFoundException', 404, 'Durable Execution does not exist'), got ('ResourceNotFoundException', 404, 'Durable execution not found: <arn>').
Cause 3 — AssertionError: resume of a running execution: expected ('ResourceConflictException', 409, 'Durable Execution is not paused and cannot be resumed.'), got ('ResourceConflictException', 409, 'The durable execution <arn> is RUNNING: this operation is only valid for a durable execution that is PAUSED or PAUSING'); and AssertionError: a pause under another token gave ('ResourceConflictException', 'The durable execution <arn> is PAUSED: ...'), expected ('ResourceConflictException', 'Durable Execution is already paused.').
Cause 4 — AssertionError: a 1025-character Reason was refused with ('ValidationException', "1 validation error detected: Value '<value>... [1025 bytes]' at 'reason' failed to satisfy constraint: Member must have length less than or equal to 1024"), expected ('ValidationException', "1 validation error detected: Value at 'reason' failed to satisfy constraint: Member must have length less than or equal to 1024").
Cause 5 — AssertionError: reading the execution under another Region's ARN answered ('InvalidParameterValueException', "Invalid durable execution arn: '<arn>'"); AssertionError: reading the execution under version 1's ARN answered ('ResourceNotFoundException', 'Durable execution not found: <arn>').
Cause 6 — AssertionError: the listing was answered with 1 execution(s).

## Steps to Reproduce
1. Start a durable execution, then DeleteDurableExecution while it is RUNNING — AWS: 409 ResourceConflictException 'Durable Execution is not in a terminal state and cannot be deleted.'
2. Stop it, delete it, then GetDurableExecution — AWS: 404 ResourceNotFoundException 'Durable Execution does not exist'.
3. ResumeDurableExecution on a RUNNING execution — AWS: 409 'Durable Execution is not paused and cannot be resumed.'; PauseDurableExecution twice — AWS: 409 'Durable Execution is already paused.'
4. PauseDurableExecution/ResumeDurableExecution with a 1025-character Reason — AWS omits the value from the ValidationException message.
5. GetDurableExecution with the same execution ARN rewritten to another Region, and to version 1.
6. List durable executions filtering by name plus status, and by name under a qualifier — AWS refuses both.
