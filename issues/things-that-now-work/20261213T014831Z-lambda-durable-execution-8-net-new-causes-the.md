Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.checkpoint-durable-execution-malformed-token-rejected lambda.checkpoint-repeated-client-token-has-one-effect lambda.checkpoint-durable-execution-token-length-bounds-rejected lambda.checkpoint-durable-execution-unknown-operation-type-rejected lambda.durable-callback-heartbeat-accepted-while-callback-open lambda.durable-callback-heartbeat-after-callback-closed-rejected lambda.durable-checkpoint-after-execution-failed-rejected lambda.durable-checkpoint-by-caller-records-step-result lambda.durable-execution-state-read-by-holder-of-live-token lambda.durable-wait-cancel-checkpoint-records-wait-cancelled lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.checkpoint-durable-execution-malformed-token-rejected|run#17|AssertionError|assert report.get("accepted") is True, (
Issue-Key: lambda.checkpoint-repeated-client-token-has-one-effect|run#15|KeyError|assert summary["first_error"] is None, f"first checkpoint refused: {summary['first_error']!r}"
Issue-Key: lambda.checkpoint-durable-execution-token-length-bounds-rejected|run#18|AssertionError|assert lengths[n] == expected[n], (
Issue-Key: lambda.checkpoint-durable-execution-unknown-operation-type-rejected|run#16|AssertionError|assert refusal == expected, f"an update of Type 'TIMER' gave {refusal!r}, expected {expected!r}"
Issue-Key: lambda|CheckpointDurableExecution|InvalidParameterValueException
Issue-Key: lambda.durable-checkpoint-after-execution-failed-rejected|run#14|KeyError|assert (ended["Status"], ended["Error"]["ErrorType"], ended["Error"]["ErrorMessage"]) == (
Issue-Key: lambda.durable-checkpoint-by-caller-records-step-result|run#22|AssertionError|assert [(o["Type"], o["Status"]) for o in opened] == [("STEP", "STARTED")], (
Issue-Key: lambda.durable-execution-state-read-by-holder-of-live-token|run#47|AssertionError|assert json.loads(described["Result"]) == json.loads(reply), (
Issue-Key: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled|run#13|AssertionError|assert result == {"order": order, "hold": "CANCELLED"}, (
Issue-Key: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error|run#18|AssertionError|assert report == {"step": "FAILED", "after_start": "STARTED", "after_cancel": "CANCELLED"}, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0d95e0d5a13d0c0f973fb89b60d222926c05f3e3

# lambda durable execution: 8 net-new causes — the handler's own checkpoint token is refused AccessDenied, CALLBACK updates are unsupported, NewExecutionState is empty, a FAILED execution carries no Error, WAIT updates read back null, and two refusal texts diverge

> _Note: this issue was identified against the code base at commit `0d95e0d5a13d0c0f973fb89b60d222926c05f3e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckpointDurableExecution

## Description
Eight net-new causes in the durable-execution plane. The open issue 20261128T011751Z-lambda-durable-execution-is-unusable-end-to-end.md owns many durable checks but not the replay keys below; 20261027T203721Z-lambda-a-durable-execution-is-accepted-but-never-runs.md and 20261028T044902Z-lambda-a-durable-execution-s-wait-for-callback.md are also open and adjacent but do not carry these keys. Each cause below is distinct and must be closed on its own.

Cause 1 of 8: a checkpoint sent with the token Lambda itself handed the running handler is refused AccessDeniedException.
AWS: Smithy: CheckpointDurableExecution POST /2025-12-01/durable-executions/{DurableExecutionArn}/checkpoint, required CheckpointToken (@length 1..2048, pattern ^[A-Za-z0-9+/]+={0,2}$), modelled errors InvalidParameterValueException(400), KMS*(502), ServiceException(500), TooManyRequestsException(429) — AccessDeniedException is not among them. The function's own execution role is the principal the durable runtime hands the token to, so a checkpoint carrying that live token must be accepted (HTTP 200 with a new CheckpointToken and NewExecutionState).
Emulator: refuses with AccessDeniedException — `User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: lambda:CheckpointDurableExecution on resource: arn:aws:lambda:<region>:<account>:function:<name>:1/durable-execut` — note the resource ARN in the message is truncated mid-segment ("/durable-execut"), so the authorization decision is being made against a malformed resource ARN. The companion idempotency check never gets a first-checkpoint outcome at all (KeyError: 'first_error' on the handler's report), i.e. no handler-side checkpoint path completes.
Why: no durable handler can checkpoint, so every durable workflow is dead on the first step; and the refusal is an error code the operation does not model, so clients cannot handle it.
Fix: the authorization/resource-ARN construction for CheckpointDurableExecution — the durable-execution resource ARN must be built whole and the token-bearing execution role must be authorized.
Traces: lambda.checkpoint-durable-execution-malformed-token-rejected, lambda.checkpoint-repeated-client-token-has-one-effect.

Cause 2 of 8: the CheckpointToken ValidationException lists its two constraint violations in the wrong order.
AWS: Smithy: CheckpointToken @length min 1 and pattern ^[A-Za-z0-9+/]+={0,2}$. Recorded behavior: for the empty string AWS emits `2 validation errors detected: Value '' at 'checkpointToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9+/]+={0,2}; Value '' at 'checkpointToken' failed to satisfy constraint: Member must have length greater than or equal to 1` — pattern violation first, length violation second. Fixed text is the "N validation errors detected: ..." template and the two constraint clauses; the variable parts are the offending value, the member path and the limit.
Emulator: emits the same two clauses in the reverse order (length first, pattern second), under the same ValidationException code.
Why: callers and test harnesses that compare the refusal message see a different message for the same invalid input.
Fix: the validation-error collector's constraint ordering for CheckpointDurableExecution input.
Traces: lambda.checkpoint-durable-execution-token-length-bounds-rejected.

Cause 3 of 8: the OperationUpdate.Type enum refusal message lists the wrong value set.
AWS: recorded behavior only — the on-disk Smithy OperationType enum is [EXECUTION, CONTEXT, STEP, WAIT, CALLBACK, CHAINED_INVOKE], but the recording shows AWS refusing an unknown Type with `1 validation error detected: Value '<value>' at 'updates.<n>.member.type' failed to satisfy constraint: Member must satisfy enum value set: [DISTRIBUTED_MAP, CALLBACK, STEP, CONTEXT, WAIT, CHAINED_INVOKE, EXECUTION]` — the live service accepts DISTRIBUTED_MAP as well and renders the set in that order. Fixed text is the template; variable parts are the rejected value, the member path, and the enum set as the service declares it.
Emulator: emits the set `[EXECUTION, CONTEXT, STEP, WAIT, CALLBACK, CHAINED_INVOKE]` — DISTRIBUTED_MAP absent and the order different.
Why: the refusal tells a client that DISTRIBUTED_MAP is not a legal operation type; a client building distributed-map durable workflows is told its correct input is invalid.
Fix: the OperationType enum used by CheckpointDurableExecution validation and the rendering of its value set in the ValidationException message.
Traces: lambda.checkpoint-durable-execution-unknown-operation-type-rejected.

Cause 4 of 8: a checkpoint update of operation type CALLBACK is refused as unsupported, with an emulator-authored message.
AWS: Smithy: OperationUpdate.Type -> OperationType includes CALLBACK and OperationUpdate carries CallbackOptions, so a CALLBACK update (e.g. a heartbeat while the callback is open) is a modelled, accepted checkpoint update; a heartbeat sent after the callback is closed is refused with the service's own refusal for a closed callback, not for an unsupported type.
Emulator: answers InvalidParameterValueException with the text `A callback's id is generated by the DurableContext when a durable function calls ctx.waitForCallback, and an OperationUpdate carries none, so a checkpoint update of operation type CALLBACK is not supported by this emulator: a callback of a durable execution is started by its own run and completed through SendDurableExecutionCallbackSuccess or SendDurableExecutionCallbackFailure.` — an emulator-authored message that names the emulator and that AWS never produces.
Why: callback heartbeats are impossible, so any durable workflow using a heartbeat-protected callback fails; and the message leaks the emulator's identity into a client-visible error.
Fix: CheckpointDurableExecution's handling of CALLBACK-typed OperationUpdates in the durable-execution state, plus removal of the emulator-authored refusal text.
Traces: lambda.durable-callback-heartbeat-accepted-while-callback-open, lambda.durable-callback-heartbeat-after-callback-closed-rejected.

Cause 5 of 8: GetDurableExecution for an execution that ended in failure omits the Error member.
AWS: Smithy: GetDurableExecutionResponse.Error -> ErrorObject (with ErrorType/ErrorMessage), alongside required Status -> ExecutionStatus. An execution that failed reports its terminal Status together with Error.ErrorType and Error.ErrorMessage.
Emulator: the response has no Error member at all (the replay raises KeyError: 'Error' reading the described execution).
Why: a client cannot learn why a durable execution failed; error-handling and retry decisions keyed on ErrorType are impossible.
Fix: the GetDurableExecution serializer and the terminal-state recording in the durable-execution state.
Traces: lambda.durable-checkpoint-after-execution-failed-rejected.

Cause 6 of 8: CheckpointDurableExecution's NewExecutionState reports no opened operations.
AWS: Smithy: CheckpointDurableExecutionResponse.NewExecutionState -> CheckpointUpdatedExecutionState is required. After a checkpoint that STARTs a STEP, the returned state lists that operation with Type STEP and Status STARTED.
Emulator: NewExecutionState lists the step as `[]` — the operation the checkpoint just opened is absent.
Why: the durable runtime drives replay off NewExecutionState; an empty state means a handler can never observe its own in-flight steps and will re-run or hang.
Fix: the construction of NewExecutionState in the CheckpointDurableExecution handler/state.
Traces: lambda.durable-checkpoint-by-caller-records-step-result.

Cause 7 of 8: GetDurableExecution's Result is not the payload the handler returned.
AWS: Smithy: GetDurableExecutionResponse.Result -> OutputPayload (@length 0..6291456, sensitive). For a SUCCEEDED execution, Result is exactly the handler's returned payload.
Emulator: the described execution's Result does not equal the handler's reply (the replay compares the two parsed JSON documents and they differ).
Why: a client reading an execution's outcome through the control plane gets a different answer than the one the function produced, so results read asynchronously are wrong.
Fix: the recording of the terminal payload into the durable-execution state and its read-back in GetDurableExecution.
Traces: lambda.durable-execution-state-read-by-holder-of-live-token.

Cause 8 of 8: WAIT operation updates read back as null — a cancelled wait is never recorded.
AWS: Smithy: OperationUpdate.Type includes WAIT with WaitOptions; a checkpoint that cancels an open WAIT records the wait as CANCELLED, and the handler reading its own execution state sees the wait go STARTED then CANCELLED (and a failed step as FAILED).
Emulator: the handler's report comes back all-null — `{"order": null, "hold": null}` and `{"step": null, "after_start": null, "after_cancel": null}` — so neither the wait's start, nor its cancellation, nor the sibling step's FAILED status is observable.
Why: wait/timer semantics are unusable: a durable workflow cannot cancel a wait or observe that it was cancelled.
Fix: WAIT-typed OperationUpdate handling and the execution-state read the handler uses.
Traces: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled, lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error.

## Evidence
Cause 1 — expected the checkpoint accepted; actual `AccessDeniedException ... is not authorized to perform: lambda:CheckpointDurableExecution on resource: arn:aws:lambda:us-west-2:000000000000:function:<name>:1/durable-execut` (ARN truncated mid-segment). Companion: `KeyError: 'first_error'` — the handler's report had no first-checkpoint outcome.

Cause 2 — expected `"2 validation errors detected: Value '' at 'checkpointToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9+/]+={0,2}; Value '' at 'checkpointToken' failed to satisfy constraint: Member must have length greater than or equal to 1"`; actual the same two clauses with length first and pattern second.

Cause 3 — expected `"...Member must satisfy enum value set: [DISTRIBUTED_MAP, CALLBACK, STEP, CONTEXT, WAIT, CHAINED_INVOKE, EXECUTION]"`; actual `"...Member must satisfy enum value set: [EXECUTION, CONTEXT, STEP, WAIT, CALLBACK, CHAINED_INVOKE]"`.

Cause 4 — actual `InvalidParameterValueException: A callback's id is generated by the DurableContext ... is not supported by this emulator: ...`.

Cause 5 — `KeyError: 'Error'` reading the ended execution; expected (Status, Error.ErrorType, Error.ErrorMessage).

Cause 6 — `AssertionError: START's NewExecutionState lists the step as []`; expected [("STEP", "STARTED")].

Cause 7 — `AssertionError: the execution result is not the answer the handler returned`.

Cause 8 — `AssertionError: the handler saw {'Status': 'SUCCEEDED', 'Result': '{"order": null, "hold": null}'}; expected its order back and the wait reported CANCELLED` and `... got {'step': null, 'after_start': null, 'after_cancel': null}`.

## Steps to Reproduce
1. Create a durable-config function and start a durable execution.
2. From inside the handler, call CheckpointDurableExecution with the CheckpointToken the durable runtime supplied -> emulator answers AccessDeniedException naming a truncated durable-execution resource ARN (Cause 1); repeat the same checkpoint with one ClientToken to exercise idempotency (Cause 1 companion).
3. Call CheckpointDurableExecution with CheckpointToken='' -> compare the two validation clauses' order (Cause 2).
4. Call it with Updates=[{... 'Type': 'TIMER' ...}] -> compare the enum value set in the message (Cause 3).
5. Send an OperationUpdate with Type='CALLBACK' while a callback is open, and again after it is closed -> emulator refuses both as unsupported (Cause 4).
6. Let an execution fail, then GetDurableExecution -> no Error member (Cause 5).
7. Checkpoint a STEP START and read the returned NewExecutionState -> empty list (Cause 6).
8. Let an execution succeed and GetDurableExecution -> Result differs from the handler's return (Cause 7).
9. Checkpoint a WAIT START then a WAIT cancel and read the state from the handler -> all members null (Cause 8).
