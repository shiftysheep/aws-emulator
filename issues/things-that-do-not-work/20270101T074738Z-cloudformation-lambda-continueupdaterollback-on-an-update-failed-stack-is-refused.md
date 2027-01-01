Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.cfnuf-continue-update-rollback-and-cancel-update-on-update-failed-rejected
Issue-Key: cloudformation__lambda.cfnuf-continue-update-rollback-and-cancel-update-on-update-failed-rejected|run#7|AssertionError|assert msg == expected, f"ContinueUpdateRollback message {msg!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: ee9277d7b01888a1e409aed5bc80b83243d07b45

# ContinueUpdateRollback on an UPDATE_FAILED stack is refused with RollbackUpdatedStack's message instead of its own

> _Note: this issue was identified against the code base at commit `ee9277d7b01888a1e409aed5bc80b83243d07b45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ContinueUpdateRollback

## Description
Cause 1 of 1: the status pre-flight of ContinueUpdateRollback refuses with the wrong message — it names an internal operation (RollbackUpdatedStack) and drops the stack status, instead of AWS's ContinueUpdateRollback wording.

AWS: ContinueUpdateRollback is only valid for a stack in UPDATE_ROLLBACK_FAILED (or UPDATE_ROLLBACK_IN_PROGRESS). Called on a stack in UPDATE_FAILED it is refused with HTTP 400 and error code ValidationError (the awsQuery/service-common validation error; Smithy: cloudformation ContinueUpdateRollback, input ContinueUpdateRollbackInput.StackName, no modelled per-operation error for this class, so the refusal is the service-common ValidationError). The message is `ContinueUpdateRollback cannot be called from stack with UPDATE_FAILED status.` — the fixed text is "ContinueUpdateRollback cannot be called from stack with " ... " status." and the only variable part is the stack's current status, taken from emulator/service state (here UPDATE_FAILED). The same recording fixes the neighbouring wording: CancelUpdateStack on the same stack is refused with code ValidationError and the message `CancelUpdateStack cannot be called from current stack status` (all fixed text, no status interpolated), and a subsequent RollbackStack is accepted and drives the stack to UPDATE_ROLLBACK_COMPLETE.

Emulator: the error code is right (ValidationError) but the message served for ContinueUpdateRollback is `RollbackUpdatedStack cannot be called from current stack status`. It names RollbackUpdatedStack — an operation the client never called and which is not in the CloudFormation API surface — and it uses the "from current stack status" phrasing that belongs to CancelUpdateStack, so the stack status AWS interpolates is absent. The wording strongly suggests one shared refusal string is emitted for the whole rollback/cancel family rather than one per operation.

Why: a client that branches on, logs, or asserts the refusal message of ContinueUpdateRollback (deploy tooling distinguishing "not in a rollback-failed state" from other ValidationErrors, and operators reading the message to learn which status blocked the call) is handed the name of an operation it never invoked and no status to act on, so it cannot tell why the call was refused or which recovery call (RollbackStack) to make next.

Fix: the ContinueUpdateRollback handler's stack-status pre-flight and the error wording it serves — it must render the operation's own name and interpolate the stack's current status, not reuse the shared rollback/cancel refusal string.

Traces: cloudformation__lambda.cfnuf-continue-update-rollback-and-cancel-update-on-update-failed-rejected (mismatch).

## Evidence
Check cloudformation__lambda.cfnuf-continue-update-rollback-and-cancel-update-on-update-failed-rejected, AssertionError at its line 33:
  ContinueUpdateRollback message 'RollbackUpdatedStack cannot be called from current stack status', expected 'ContinueUpdateRollback cannot be called from stack with UPDATE_FAILED status.'

Expected (AWS): HTTP 400, Error.Code 'ValidationError', Error.Message 'ContinueUpdateRollback cannot be called from stack with <CurrentStackStatus> status.' (here UPDATE_FAILED).
Actual (emulator): HTTP 400, Error.Code 'ValidationError' (correct), Error.Message 'RollbackUpdatedStack cannot be called from current stack status'.
The stack status itself is handled correctly: the refused call did not move the stack off UPDATE_FAILED, and the positive control RollbackStack still reaches UPDATE_ROLLBACK_COMPLETE.

## Steps to Reproduce
1. CreateStack with an IAM role, an AWS::Lambda::Function, an AWS::Lambda::Version and an AWS::Lambda::Alias named LATEST pointing at the published version. Wait for CREATE_COMPLETE.
2. UpdateStack so the alias points at a version number that does not exist, driving the stack to UPDATE_FAILED.
3. Call ContinueUpdateRollback(StackName=<stack>).
4. Inspect the error: AWS answers ValidationError with 'ContinueUpdateRollback cannot be called from stack with UPDATE_FAILED status.'; the emulator answers ValidationError with 'RollbackUpdatedStack cannot be called from current stack status'.
5. (Neighbouring wording, served correctly) CancelUpdateStack on the same stack answers ValidationError 'CancelUpdateStack cannot be called from current stack status'.
