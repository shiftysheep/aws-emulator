Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-wait-started-twice-under-one-id-rejected lambda.durable-cancel-of-an-already-cancelled-wait-rejected lambda.durable-checkpoint-naming-one-operation-twice-rejected lambda.durable-succeeded-step-closed-again-rejected lambda.checkpoint-repeated-client-token-has-one-effect lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-wait-started-twice-under-one-id-rejected|run#7|AssertionError|assert got == ("InvalidParameterValueException",
Issue-Key: lambda.durable-cancel-of-an-already-cancelled-wait-rejected|run#7|AssertionError|assert got == ("InvalidParameterValueException",
Issue-Key: lambda.durable-checkpoint-naming-one-operation-twice-rejected|run#7|AssertionError|assert got == ("InvalidParameterValueException",
Issue-Key: lambda.durable-succeeded-step-closed-again-rejected|run#7|AssertionError|assert got == ("InvalidParameterValueException", "Invalid current STEP state to close."), (
Issue-Key: lambda.checkpoint-repeated-client-token-has-one-effect|run#22|AssertionError|assert summary["same_ops"] is True, f"repeat answered differently: {summary!r}"
Issue-Key: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error|run#31|AssertionError|assert details == {}, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c7c0273c26741edb7d81fad348646cfb28cb8978

# lambda: 6 net-new causes — CheckpointDurableExecution applies four updates AWS refuses (duplicate WAIT START, repeat WAIT CANCEL, same operation twice in one request, closing a SUCCEEDED STEP), its ClientToken is not idempotent, and WaitCancelledDetails leaks the CANCEL error

> _Note: this issue was identified against the code base at commit `c7c0273c26741edb7d81fad348646cfb28cb8978`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._
>
> _This report was filed with eight causes. The six below are fixed. The two that are NOT — a resumed durable execution that never leaves RUNNING (its cause 7) and a provisioned-concurrency invocation that never answers (its cause 8) — moved, with their `Issue-Trace-Ids`, their `Issue-Key` lines and their evidence, to `issues/things-that-do-not-work/20261229T120000Z-lambda-2-causes-remain-a-resumed-durable-execution-never-leaves-running-and-a-provisioned-concurrency-invoke-never-answers.md`, so neither is recorded here as working._

## Operation
CheckpointDurableExecution

## Description
Six net-new root causes in the lambda durable-execution surface, grounded in 6 failing behavioral checks. Each cause is numbered; a fixer must close all six before submitting.

Cause 1 of 6 — CheckpointDurableExecution accepts a second START for a WAIT id that is already open (check: lambda.durable-wait-started-twice-under-one-id-rejected).
AWS: Smithy: CheckpointDurableExecution, POST /2025-12-01/durable-executions/{DurableExecutionArn}/checkpoint (200), Updates: list of OperationUpdate with required Id (OperationId, @length 1-64, @pattern ^[a-zA-Z0-9-_]+$), required Type (OperationType enum: EXECUTION|CONTEXT|STEP|WAIT|CALLBACK|CHAINED_INVOKE) and required Action (OperationAction enum: START|SUCCEED|FAIL|RETRY|CANCEL); modelled error InvalidParameterValueException (client, httpError 400). The model does not state the per-operation state machine, so for the text this is recorded behavior only: a START naming the id of a WAIT that is already STARTED is refused whole with HTTP 400, error code InvalidParameterValueException and the message "Cannot start a WAIT operation that already exists." — that message is entirely fixed text (it names the operation Type from the request and carries no id, name or duration value). The refused request applies nothing: the first wait keeps its original WaitOptions.WaitSeconds, exactly one WaitStarted event is recorded for that id, and the next checkpoint with a fresh id starts normally.
Emulator: the duplicate START is accepted (HTTP 200, no error at all) — the check's in-guest probe reports ('accepted', None) where it expects ('InvalidParameterValueException', 'Cannot start a WAIT operation that already exists.').
Why: a durable handler that replays or double-emits a START (the ordinary consequence of a retried invocation) silently re-arms an open wait instead of being told its checkpoint is invalid, so the recorded duration and the history event stream diverge from what the handler believes, and no client can distinguish a fresh wait from a clobbered one.
Fix: the per-operation state-transition validation of CheckpointDurableExecution in the lambda durable-execution checkpoint handler (WAIT START against an operation already in STARTED).

Cause 2 of 6 — CheckpointDurableExecution accepts a second CANCEL of an already-cancelled WAIT (check: lambda.durable-cancel-of-an-already-cancelled-wait-rejected).
AWS: Smithy as above; InvalidParameterValueException (client, 400) is the modelled refusal. Recorded behavior only for the text: a CANCEL naming a WAIT that does not exist or has already completed is refused with HTTP 400, error code InvalidParameterValueException and the message "Cannot cancel a WAIT operation that does not exist or has already completed." — entirely fixed text, parameterised only by the operation Type taken from the request. The refusal records no second WaitCancelled event (the id's history stays exactly [WaitStarted, WaitCancelled]) and leaves the checkpoint token usable for the following step.
Emulator: the second CANCEL is accepted (HTTP 200, no error) — the probe reports ('accepted', None).
Why: a handler that cancels a wait twice (again, the normal shape of a replayed invocation) gets no signal that the second cancel was a no-op, and the history it reads back no longer tells it which checkpoint actually closed the wait.
Fix: the same state-transition validation in the CheckpointDurableExecution handler (WAIT CANCEL against an operation that is absent or already closed).

Cause 3 of 6 — CheckpointDurableExecution accepts a request that updates the same operation id twice (check: lambda.durable-checkpoint-naming-one-operation-twice-rejected).
AWS: Smithy as above — Updates is a list, and nothing in the model forbids a repeated Id, so this is recorded behavior only: a single CheckpointDurableExecution whose Updates name one operation id twice (here two STEP STARTs of the same Id) is refused WHOLE with HTTP 400, error code InvalidParameterValueException and the message "Cannot update the same operation twice in a single request." — entirely fixed text with no request values in it. Because the request is refused whole, nothing from it is applied; a later single request that STARTs and then SUCCEEDs that same id in one call is accepted and records StepStarted then StepSucceeded.
Emulator: the duplicate-id request is accepted (HTTP 200, no error) — the probe reports ('accepted', None).
Why: a client cannot rely on a checkpoint being all-or-nothing. A malformed batch is partially applied instead of refused, so the operation table and the history stream the handler replays from contain updates AWS would never have recorded.
Fix: request-level validation of CheckpointDurableExecution.Updates in the lambda checkpoint handler (reject a repeated OperationUpdate.Id before any update is applied).

Cause 4 of 6 — CheckpointDurableExecution accepts FAIL on a STEP that has already SUCCEEDED (check: lambda.durable-succeeded-step-closed-again-rejected).
AWS: Smithy as above; InvalidParameterValueException (client, 400). Recorded behavior only for the text: closing a STEP that is already closed is refused with HTTP 400, error code InvalidParameterValueException and the message "Invalid current STEP state to close." — entirely fixed text, parameterised only by the operation Type from the request. The refused FAIL does not overwrite the step: the id's history stays [StepStarted, StepSucceeded] and the step keeps its original Payload, while a FAIL against a step still in STARTED is accepted and records StepFailed with the update's Error.
Emulator: the FAIL on the succeeded step is accepted (HTTP 200, no error) — the probe reports ('accepted', None).
Why: a completed step's recorded result can be overwritten by a late or replayed FAIL, so a durable execution's outcome is not stable: a client reading history sees a step that succeeded reported as failed.
Fix: the STEP close-transition validation in the CheckpointDurableExecution handler.

Cause 5 of 6 — CheckpointDurableExecution's ClientToken is not idempotent: a repeat answers a different NewExecutionState (check: lambda.checkpoint-repeated-client-token-has-one-effect).
AWS: Smithy: CheckpointDurableExecution carries @idempotent and its input ClientToken is marked @idempotencyToken (@length 1-64, @pattern ^[\x21-\x7E]+$); output NewExecutionState (CheckpointUpdatedExecutionState, required) carries Operations. Recorded behavior: two CheckpointDurableExecution calls made with the SAME ClientToken, the same CheckpointToken and the same Updates have one effect and answer identically — the second call's NewExecutionState.Operations (the (Id, Status) set) equals the first call's, and the token the second call returns can then be used to close the step.
Emulator: both calls succeed (no error on either), but the two answers' NewExecutionState.Operations differ — the recorded summary is {'first_error': None, 'second_error': None, 'stale_error': ['InvalidParameterValueException', 'Invalid checkpoint token'], 'same_ops': False, 'finish_error': None}. The repeat is applied as a fresh effect and reflected differently instead of being replayed from the token.
Why: idempotency on a checkpoint is exactly what makes a retried durable invocation safe. A client that retries a checkpoint after a network timeout gets a different view of the execution state than the one it already acted on, so the handler's local replay and the service's operation table disagree.
Fix: ClientToken idempotency in the CheckpointDurableExecution handler — a repeat under a recorded token must replay the stored response rather than re-apply the Updates.

Cause 6 of 6 — WaitCancelledDetails carries the CANCEL update's Error instead of being empty (check: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error).
AWS: Smithy: OperationUpdate.Error (ErrorObject) is accepted on any action, and the history event's details shape is the only place the recording constrains. Recorded behavior only: when a WAIT is cancelled by a CANCEL checkpoint that carries an Error, the history records one WaitCancelled event under the wait's own Id and Name whose WaitCancelledDetails is EMPTY ({}) — the CANCEL's error is not reflected into the wait's details. (The same error supplied on a STEP FAIL in the same execution IS recorded, as StepFailedDetails.Error.Payload, so the asymmetry is the requirement.)
Emulator: WaitCancelledDetails is populated with the CANCEL update's error — recorded value {'Error': {'Payload': {'ErrorMessage': <the update's ErrorMessage>, 'ErrorType': <the update's ErrorType>}, 'Truncated': False}} where AWS records {}.
Why: a client reading GetDurableExecutionHistory cannot distinguish a wait that was cancelled from one that failed with an error, because the emulator gives a cancellation a failure-shaped detail body that AWS never emits.
Fix: the WaitCancelled history-event serializer in the lambda durable-execution history/state component (drop the error from a CANCEL on a WAIT).

## Evidence
Cause 1: AssertionError: a second START of the open wait should be refused, got ('accepted', None) — expected ('InvalidParameterValueException', 'Cannot start a WAIT operation that already exists.'); the refused START must also leave the first wait at its original 600 s duration and record only one WaitStarted for that id.
Cause 2: AssertionError: a second CANCEL of the wait should be refused, got ('accepted', None) — expected ('InvalidParameterValueException', 'Cannot cancel a WAIT operation that does not exist or has already completed.'); the id's history must stay ['WaitStarted', 'WaitCancelled'].
Cause 3: AssertionError: two STARTs of one operation in a request should be refused, got ('accepted', None) — expected ('InvalidParameterValueException', 'Cannot update the same operation twice in a single request.'); the refused request must apply nothing.
Cause 4: AssertionError: failing the succeeded step should be refused, got ('accepted', None) — expected ('InvalidParameterValueException', 'Invalid current STEP state to close.'); the step must keep its StepSucceeded result.
Cause 5: AssertionError: repeat answered differently: {'first_error': None, 'second_error': None, 'stale_error': ['InvalidParameterValueException', 'Invalid checkpoint token'], 'same_ops': False, 'finish_error': None} — two CheckpointDurableExecution calls with the same ClientToken, CheckpointToken and Updates answered different NewExecutionState.Operations.
Cause 6: AssertionError: a wait cancelled by a CANCEL checkpoint records empty details, got {'Error': {'Payload': {'ErrorMessage': 'the customer withdrew the order during the cooling-off period', 'ErrorType': 'OrderWithdrawn'}, 'Truncated': False}} — AWS records WaitCancelledDetails == {} (the values shown are this run's fixture error, not part of the requirement).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Causes 1-5: create a function with DurableConfig and an execution role allowed lambda:CheckpointDurableExecution + lambda:GetDurableExecutionState, invoke it with InvocationType=Event and a DurableExecutionName, and from inside the handler drive CheckpointDurableExecution with the invocation's CheckpointToken.
3. Cause 1: push Updates=[{Id:'cool-1',Type:'WAIT',Action:'START',WaitOptions:{WaitSeconds:600}}], then push the same Id again with Action START and WaitSeconds 120; read the error code and message.
4. Cause 2: START a WAIT, CANCEL it, then CANCEL the same Id again; read the error code and message, then read GetDurableExecutionHistory for that Id.
5. Cause 3: send ONE CheckpointDurableExecution whose Updates list names the same STEP Id twice with Action START; read the error code and message, then confirm nothing from that request was applied.
6. Cause 4: START a STEP, SUCCEED it with a payload, then send Action FAIL with an Error for the same Id; read the error code and message and confirm the step keeps its result.
7. Cause 5: call CheckpointDurableExecution twice with an identical ClientToken, CheckpointToken and Updates and compare the two answers' NewExecutionState.Operations.
8. Cause 6: START a WAIT then CANCEL it with an Error object, and read WaitCancelledDetails from GetDurableExecutionHistory.
