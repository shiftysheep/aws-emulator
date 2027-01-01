Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected lambda.checkpoint-durable-execution-unknown-update-action-rejected lambda.durable-callback-closed-by-failure-rejects-a-late-success lambda.durable-callback-failure-is-recorded-as-callback-failed-in-history lambda.durable-callback-heartbeat-lapse-records-callback-timed-out-event lambda.durable-checkpoint-by-caller-records-step-result lambda.durable-stop-during-wait-records-caller-error lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected lambda.durable-sync-invoke-over-execution-limit-rejected lambda.chained-invoke-of-stopped-execution-records-stop-error
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected|run#29|AssertionError|assert got == ("InvalidParameterValueException", f"Invalid durable execution arn: '{at_bound}'"), (
Issue-Key: lambda.checkpoint-durable-execution-unknown-update-action-rejected|run#16|AssertionError|assert unknown == (
Issue-Key: lambda.durable-callback-closed-by-failure-rejects-a-late-success|_until#6|AssertionError|raise AssertionError(f"waited {timeout_s:.0f}s and {what} did not happen: {value!r}")
Issue-Key: lambda.durable-callback-failure-is-recorded-as-callback-failed-in-history|_poll#6|AssertionError|raise AssertionError(f"timed out after {timeout_s:.0f}s until {what}; last={last!r}")
Issue-Key: lambda.durable-callback-heartbeat-lapse-records-callback-timed-out-event|run#16|AssertionError|assert final["Status"] == "SUCCEEDED", (
Issue-Key: lambda.durable-checkpoint-by-caller-records-step-result|run#38|AssertionError|assert {e.get("Name") for e in mine} == {"weigh"}, f"history names the step {[e.get('Name') for e in mine]!r}"
Issue-Key: lambda.durable-stop-during-wait-records-caller-error|_frozen_history#17|AssertionError|raise AssertionError(f"history of the stopped execution kept changing; last {shape!r}")
Issue-Key: lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected the invocation to be refused, but it returned {result!r}")
Issue-Key: lambda.durable-sync-invoke-over-execution-limit-rejected|_error#20|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: lambda.chained-invoke-of-stopped-execution-records-stop-error|_wait_for#24|Timeout|return value
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: fe5a500cc3855836513f38ce4327f027b84593e9

# lambda durable executions: 8 net-new causes — two checkpoint refusal texts, create_callback never opens a callback, a lapsed heartbeat kills the execution, a caller-checkpointed StepSucceeded loses its Name, a stopped execution's history never settles, and a synchronous invoke over the 30-minute execution cap is accepted

> _Note: this issue was identified against the code base at commit `fe5a500cc3855836513f38ce4327f027b84593e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckpointDurableExecution

## Description
Eight net-new root causes in the Lambda durable-execution surface, all grounded in failing behavioral checks that the replay report does NOT mark ALREADY FILED or OWNED. Open issues 20261217T065200Z-lambda-durable-executions-8-causes-waits-never-park.md, 20261217T065200Z-lambda-durable-executions-6-causes-every-delete-get.md, 20261213T014831Z-lambda-durable-execution-8-net-new-causes-the.md, 20261028T044902Z-lambda-a-durable-execution-s-wait-for-callback.md and 20261225T104008Z-lambda-getdurableexecutionhistory-events-carry-no-subtype-so-a.md sit next to these but carry none of the replay keys listed below; none of them covers a cause here.

=== Cause 1 of 8: CheckpointDurableExecution validates the checkpoint token before the DurableExecutionArn ===
AWS: Smithy: CheckpointDurableExecution.DurableExecutionArn is an @httpLabel, @required, @length(min 1, max 1024) member with pattern ^arn:([a-zA-Z0-9-]+):lambda:([a-zA-Z0-9-]+):(\d{12}):function:([a-zA-Z0-9_-]+):(\$LATEST(?:\.PUBLISHED)?|[0-9]+)/durable-execution/([a-zA-Z0-9_-]+)/([a-zA-Z0-9_-]+)$; modelled error InvalidParameterValueException (client, httpError 400). Recorded behavior: a well-formed at-maximum (1024-character) DurableExecutionArn that names no existing execution is refused 400 InvalidParameterValueException with the message "Invalid durable execution arn: '<arn>'" — fixed text "Invalid durable execution arn: " followed by the request's own DurableExecutionArn in single quotes; the ARN is the variable part and is taken verbatim from the request.
Emulator: answers 400 InvalidParameterValueException with the message "Invalid checkpoint token" — it reaches the token check first and never reports the unaddressable ARN. The code is right, the message names the wrong parameter.
Why: a client that keys its retry/repair logic on the message (or on which input the service named) is told to mint a fresh checkpoint token when the real fault is an execution ARN that addresses nothing, so it retries forever against an ARN that can never resolve.
Fix: the refusal ordering and message of the CheckpointDurableExecution handler's input validation — the ARN must be resolved (and refused by ARN) before the CheckpointToken is examined.
Traces: lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected.

=== Cause 2 of 8: the ValidationException for an out-of-enum Updates[].Action lists the enum set in the wrong order ===
AWS: Smithy: CheckpointDurableExecution.Updates targets OperationUpdates of OperationUpdate, whose @required Action member targets the enum OperationAction. Recorded behavior: Action 'PAUSE' is refused 400 ValidationException with "1 validation error detected: Value 'PAUSE' at 'updates.1.member.action' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEED, START, RETRY, CANCEL, FAIL]". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEED, START, RETRY, CANCEL, FAIL]" — including that bracketed list and its order. Variable parts: the rejected value and the member path (the 1-based index of the offending element of Updates). Note the model declares the enum in a different order ([START, SUCCEED, FAIL, RETRY, CANCEL]); AWS's message does not follow the model's declaration order, so the recorded order is the requirement.
Emulator: same code and same path, but renders the set in model-declaration order: "... Member must satisfy enum value set: [START, SUCCEED, FAIL, RETRY, CANCEL]". The neighbouring legal Action START is refused correctly (InvalidParameterValueException / "Invalid checkpoint token"), so only the enum-set rendering diverges.
Why: a client or test that asserts on AWS's refusal text — the only machine-readable statement of which actions are legal — sees a different list and treats the refusal as a different fault.
Fix: the serializer that builds the enum-constraint ValidationException message for OperationAction must emit AWS's recorded value order, not the Smithy declaration order.
Traces: lambda.checkpoint-durable-execution-unknown-update-action-rejected.

=== Cause 3 of 8: DurableContext.create_callback never records a CallbackStarted event, so no CallbackId is ever published ===
AWS: Smithy: EventType includes CallbackStarted, CallbackSucceeded, CallbackFailed and CallbackTimedOut; Event.CallbackStartedDetails targets CallbackStartedDetails whose CallbackId is @required with @length(min 1, max 1024) and pattern ^[A-Za-z0-9+/]+={0,2}$. Recorded behavior: a durable handler that calls context.create_callback(name=...) causes GetDurableExecutionHistory to record a CallbackStarted event carrying that CallbackStartedDetails.CallbackId, which is the handle the outside world answers with SendDurableExecutionCallbackSuccess/Failure.
Emulator: GetDurableExecutionHistory never lists a CallbackStarted event for such an execution — polling the history for one yields None for the whole poll window, so the callback id a caller must answer on never exists. (This is the create_callback entry point; the open issue 20261028T044902Z names wait_for_callback, a different entry point, and does not carry these replay keys.)
Why: every outside-world handshake built on create_callback is unreachable — a client can neither complete nor fail the callback, and the execution can only end by timing out.
Fix: the durable-execution runtime/state that services create_callback must register the CALLBACK operation and append a CallbackStarted event with a minted CallbackId to the execution history.
Traces: lambda.durable-callback-closed-by-failure-rejects-a-late-success, lambda.durable-callback-failure-is-recorded-as-callback-failed-in-history.

=== Cause 4 of 8: a lapsed callback heartbeat fails the whole execution instead of raising inside the handler ===
AWS: recorded behavior only. A callback created with a heartbeat timeout shorter than its overall timeout, left un-heartbeated, lapses: the lapse is delivered to the handler as a CallbackError from the callback's result(), so a handler that catches it returns normally and the execution ends SUCCEEDED; the history records CallbackStarted then CallbackTimedOut for that operation, CallbackTimedOutDetails.Error.Payload.ErrorType is "Callback.Heartbeat" (the heartbeat, not the overall timeout), the history ends in ExecutionSucceeded and holds neither CallbackSucceeded nor CallbackFailed. A later SendDurableExecutionCallbackSuccess on that id is refused CallbackTimeoutException "The callback is either timed out or already completed" (Smithy: CallbackTimeoutException, client error, httpError 400).
Emulator: the execution ends FAILED with Error {"ErrorType": "CallbackTimeoutError", "ErrorMessage": "The callback is either timed out or already completed"} — the lapse is raised as a terminal execution failure instead of being handed to the handler, so the handler's except branch never runs and the execution never reaches SUCCEEDED.
Why: a workflow written to degrade gracefully when an approval never arrives is killed instead; the caller sees FAILED with a control-plane refusal string as the execution error, and the compensating path the handler implements is dead code.
Fix: the durable-execution runtime's callback timeout handling — a heartbeat lapse must resume the invocation with a CallbackError and record CallbackTimedOut (ErrorType "Callback.Heartbeat"), not fail the execution.
Traces: lambda.durable-callback-heartbeat-lapse-records-callback-timed-out-event.

=== Cause 5 of 8: a StepSucceeded recorded by a caller's checkpoint carries no Name ===
AWS: Smithy: Event.Name targets OperationName (@length 1..256, pattern ^[\x20-\x7E]+$) and is carried by the history events of an operation; OperationUpdate.Name is the customer-provided name for the operation. Recorded behavior: when a caller closes a STEP with CheckpointDurableExecution(Updates=[{Id, Type: STEP, Action: SUCCEED, Payload}]), both history events for that operation id — StepStarted and StepSucceeded — carry the operation's Name, and GetDurableExecutionState reports the operation with that same Name.
Emulator: the two events are present and in the right order, but only StepStarted carries the Name; the StepSucceeded event's Name is absent (the check reads ['weigh', None] for the pair). GetDurableExecutionState does report the name, so the loss is in the history event projection alone.
Why: a consumer that groups or labels history by Event.Name (the documented way to read a durable execution's audit trail) loses the identity of every step closure, so a step appears to start under a name and succeed under none.
Fix: the serializer/state that projects history events for CheckpointDurableExecution-closed operations must copy the operation's Name onto the StepSucceeded event, as it already does for StepStarted.
Traces: lambda.durable-checkpoint-by-caller-records-step-result.

=== Cause 6 of 8: a STOPPED execution's history never settles across successive reads ===
AWS: Smithy: GetDurableExecutionHistory is @readonly and @paginated (Marker/NextMarker/MaxItems, items Events). Recorded behavior: once StopDurableExecution has been accepted and GetDurableExecution reports STOPPED, the execution is terminal and its history is immutable — repeated reads return the same events, in the same order, with the same Id and Name on each.
Emulator: after the execution reads STOPPED, five consecutive GetDurableExecutionHistory reads two seconds apart never agree within the 120-second settle window; the (EventType, Id, Name) shape keeps changing. The last shape observed was [('ExecutionStarted', None, None), ('StepStarted', 'step-1', 'stage_order'), ('StepSucceeded', 'step-1', 'stage_order'), ('WaitStarted', 'wait-1', 'cooling-off'), ('ExecutionStopped', None, 'hold-<id>')] — so the terminal content exists, but the read is not stable. Hypothesis: the history is paged or ordered from an unordered collection, or events are still being appended after the stop.
Why: a terminal execution's audit trail is the one thing a client may read once and trust; here any two reads can disagree, so no consumer can decide what happened, and pagination over Marker/NextMarker can drop or duplicate events.
Fix: the state backing GetDurableExecutionHistory — events must be stored and paged in a stable total order, and no event may be appended once the execution is terminal.
Traces: lambda.durable-stop-during-wait-records-caller-error.

=== Cause 7 of 8: a synchronous invoke of a durable function whose ExecutionTimeout exceeds 30 minutes is accepted ===
AWS: Smithy: DurableConfig.ExecutionTimeout is an integer in @range(min 1, max 31622400) seconds and applies to the whole durable execution; Invoke's modelled client errors include InvalidParameterValueException (400). Recorded behavior: a RequestResponse (synchronous) Invoke of a durable function configured with DurableConfig.ExecutionTimeout greater than 1800 s is refused 400 InvalidParameterValueException with the message "You cannot synchronously invoke a durable function with an executionTimeout greater than 30 minutes." (entirely fixed text), and the refused call starts no durable execution — ListDurableExecutionsByFunction for the requested execution name stays empty. The same function invoked with InvocationType Event is accepted (202) and runs to SUCCEEDED, and lowering ExecutionTimeout to 1800 s makes the synchronous invoke succeed.
Emulator: the synchronous invoke is accepted with HTTP 200, StatusCode 200, ExecutedVersion $LATEST and a freshly minted x-amz-durable-execution-arn / DurableExecutionArn — the 30-minute synchronous cap is not enforced at all, and a durable execution is created that AWS would never have started.
Why: a client relying on the cap gets a long-running execution silently started behind a synchronous call that AWS refuses up front; the guard that keeps a 30-minute-plus workflow off the synchronous path does not exist, and the refused-call-starts-nothing invariant is broken.
Fix: the Invoke handler's durable precondition check — for InvocationType RequestResponse against a function with DurableConfig.ExecutionTimeout > 1800, refuse with the modelled InvalidParameterValueException and that message before any execution is registered.
Traces: lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected, lambda.durable-sync-invoke-over-execution-limit-rejected.

=== Cause 8 of 8: a wait_for_callback workflow chained from a stopped execution never reaches an observable state ===
AWS: recorded behavior only. A durable workflow that parks on wait_for_callback and is then chained-invoked from an execution that has been stopped records the caller's stop error on the chained leg, inside the check's budget.
Emulator: the replay reports only "Error: Check timed out after 60.0s" for this check — no leg of it completed within the 60-second budget, so the chained invoke never records the stop error. The report gives no stack frame, so the exact stalling leg is not isolated by the replay; it is adjacent to Cause 3 (the callback plane never opens) but is listed as its own failing check and is not covered by it.
Why: a client cannot observe the outcome of a chained invoke whose parent has been stopped; the call simply never answers.
Fix: the durable-execution runtime's chained-invoke/wait_for_callback progression — identify the leg that never settles and make it reach a terminal, readable state.
Traces: lambda.chained-invoke-of-stopped-execution-records-stop-error.

## Evidence
Cause 1 — expected ('InvalidParameterValueException', "Invalid durable execution arn: '<1024-char arn>'"); got ('InvalidParameterValueException', 'Invalid checkpoint token'). Replay: AssertionError: a 1024-character DurableExecutionArn naming no execution was answered ('InvalidParameterValueException', 'Invalid checkpoint token').

Cause 2 — expected ('ValidationException', "1 validation error detected: Value 'PAUSE' at 'updates.1.member.action' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEED, START, RETRY, CANCEL, FAIL]"); got the same code and path but the set rendered as [START, SUCCEED, FAIL, RETRY, CANCEL]. The control call with Action START was answered ('InvalidParameterValueException', 'Invalid checkpoint token') as AWS does, isolating the divergence to the enum-set rendering.

Cause 3 — expected a CallbackStarted event in GetDurableExecutionHistory carrying CallbackStartedDetails.CallbackId; got none. Replay: AssertionError: waited 30s and the workflow opens its callback did not happen: None; AssertionError: timed out after 30s until the execution opens its callback; last=None.

Cause 4 — expected Status SUCCEEDED with Result {"outcome": "lapsed", ...}, history CallbackStarted then CallbackTimedOut with CallbackTimedOutDetails.Error.Payload.ErrorType == 'Callback.Heartbeat', ending in ExecutionSucceeded. Got Status 'FAILED' with Error {'ErrorMessage': 'The callback is either timed out or already completed', 'ErrorType': 'CallbackTimeoutError'}.

Cause 5 — expected {e['Name'] for e in the operation's events} == {'weigh'} over [StepStarted, StepSucceeded]; got names ['weigh', None]. GetDurableExecutionState for the same operation did report Name 'weigh', Status SUCCEEDED and the checkpointed Result, so only the history event lost the name.

Cause 6 — expected five identical consecutive GetDurableExecutionHistory reads once the execution reads STOPPED; got "history of the stopped execution kept changing" for the whole 120 s window, last shape [('ExecutionStarted', None, None), ('StepStarted', 'step-1', 'stage_order'), ('StepSucceeded', 'step-1', 'stage_order'), ('WaitStarted', 'wait-1', 'cooling-off'), ('ExecutionStopped', None, 'hold-<id>')].

Cause 7 — expected ('InvalidParameterValueException', 'You cannot synchronously invoke a durable function with an executionTimeout greater than 30 minutes.') and no execution registered; got HTTP 200 / StatusCode 200 with ExecutedVersion '$LATEST' and a minted DurableExecutionArn of the form arn:<partition>:lambda:<region>:<account>:function:<fn>:$LATEST/durable-execution/<name>/<id> (both checks returned a successful response object instead of raising).

Cause 8 — Error: Check timed out after 60.0s, with no further frame.

## Steps to Reproduce
Replay the behavioral suite and re-run the checks listed in trace_ids. By cause:
1. Create a durable function; call CheckpointDurableExecution with a syntactically valid, 1024-character DurableExecutionArn that names no execution and any well-formed base64 CheckpointToken; read the Error Code and Message.
2. Run a durable execution to SUCCEEDED, then call CheckpointDurableExecution with an unissued token and Updates=[{Id, Type: STEP, Action: 'PAUSE', Name}]; compare the ValidationException message, then repeat with Action 'START' to confirm the control path.
3. Invoke (InvocationType Event, with a DurableExecutionName) a handler that calls context.create_callback(name=...) and then awaits its result; poll GetDurableExecutionHistory for a CallbackStarted event and its CallbackStartedDetails.CallbackId.
4. Same, but create the callback with CallbackConfig(timeout=300 s, heartbeat_timeout=6 s) and send no heartbeat; wait for a terminal status and read Status, Result and the history's callback events.
5. Start a durable execution whose handler hands its DurableExecutionArn and CheckpointToken to the caller; from the caller send START then SUCCEED for one STEP id via CheckpointDurableExecution, let the execution finish, then read GetDurableExecutionHistory(IncludeExecutionData=True) and compare Name on the StepStarted and StepSucceeded events for that id.
6. Start a durable execution that parks in a wait, call StopDurableExecution with an Error object, poll until GetDurableExecution reports STOPPED, then call GetDurableExecutionHistory repeatedly (2 s apart) and compare the (EventType, Id, Name) shape across reads.
7. Create a durable function with DurableConfig.ExecutionTimeout=1801, wait for Active, then Invoke it with InvocationType RequestResponse and a DurableExecutionName; expect the refusal and expect ListDurableExecutionsByFunction to show no execution of that name.
8. Re-run lambda.chained-invoke-of-stopped-execution-records-stop-error and observe where the 60-second budget is consumed.
