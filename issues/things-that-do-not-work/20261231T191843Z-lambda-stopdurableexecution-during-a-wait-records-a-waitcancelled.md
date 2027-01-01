Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-stop-during-wait-records-caller-error
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-stop-during-wait-records-caller-error|_frozen_history#17|AssertionError|raise AssertionError(f"history of the stopped execution kept changing; last {shape!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0a45cf4c602e8a9103b41bde6b3957553c02f154

# lambda: StopDurableExecution during a wait records a WaitCancelled outcome for the interrupted wait, so a STOPPED execution's history attributes a wait outcome the stop is not

> _Note: this issue was identified against the code base at commit `0a45cf4c602e8a9103b41bde6b3957553c02f154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopDurableExecution

## Description
Cause 1 of 1: stopping a durable execution while it sits in a context.wait() makes the emulator close the open wait with a WaitCancelled event in the execution history, in addition to ExecutionStopped.
AWS: Smithy: GetDurableExecutionHistory returns Events of EventType (enum values include WaitStarted, WaitSucceeded, WaitCancelled, ExecutionStopped, InvocationCompleted). Recorded behaviour (AWS durable functions, https://docs.aws.amazon.com/lambda/latest/dg/durable-functions.html): a stop is not a wait outcome — StopDurableExecution ends the execution as STOPPED and records exactly one ExecutionStopped event carrying the caller's Error payload (ErrorType and ErrorMessage, both taken verbatim from the StopDurableExecution Error the caller sent), and the wait that was open when the stop arrived records NO terminating event at all: no WaitSucceeded and no WaitCancelled for that wait's Id. WaitCancelled is reserved for an explicit WAIT CANCEL checkpoint from the running handler, not for an external stop. Steps after the wait never start, so StepStarted names only the step that preceded the wait. Once the execution is STOPPED its history is terminal and successive GetDurableExecutionHistory reads return the same event list.
Emulator: the history of the stopped execution lists ('WaitStarted', 'wait-1', 'cooling-off') followed by ('WaitCancelled', 'wait-1', 'cooling-off') and then ('ExecutionStopped', ...) — i.e. the stop is recorded as a cancellation of the wait as well as a stop of the execution. The same history read also never settles: five consecutive GetDurableExecutionHistory reads two seconds apart never return the same event shape within the check's budget, so the execution's history is still mutating after the execution has already reached STOPPED.
Why: a client reconstructing a durable execution's timeline from GetDurableExecutionHistory sees the interrupted wait reported as having a cancellation outcome of its own. Code that distinguishes "the handler cancelled its wait" from "the caller stopped the execution" — retry/compensation logic, audit trails, step-level accounting — draws the wrong conclusion, and any consumer that treats a terminal (STOPPED) execution's history as immutable re-reads a list that keeps changing.
Fix: the StopDurableExecution handler and the durable-execution history it writes — a stop must terminate the execution without synthesising an outcome event for the open wait, and must leave the history frozen once the execution's status is terminal.
Traces: lambda.durable-stop-during-wait-records-caller-error

## Evidence
Check lambda.durable-stop-during-wait-records-caller-error (verdict: mismatch).
Scenario: a python3.13 function with DurableConfig{ExecutionTimeout:900, RetentionPeriodInDays:1} whose handler runs one durable step (stage_order), then context.wait(Duration.from_seconds(600), name="cooling-off"), then a second step (ship_order). The execution is invoked asynchronously with a DurableExecutionName, polled until its single WaitStarted event appears (WaitStartedDetails.Duration == 600), then stopped with StopDurableExecution(Error={"ErrorType": "OrderWithdrawn", "ErrorMessage": "order <order> withdrawn"}). The execution does reach Status STOPPED.
Expected: the history, once terminal, holds no event other than WaitStarted carrying the open wait's Id ([e for e in events if e.Id == wait_id and e.EventType != "WaitStarted"] == []), exactly one ExecutionStopped whose ExecutionStoppedDetails.Error.Payload carries the caller's ErrorType/ErrorMessage, and StepStarted names == ["stage_order"]; and the same list is returned on five consecutive reads.
Actual: AssertionError "history of the stopped execution kept changing; last [('ExecutionStarted', None, None), ('StepStarted', 'step-1', 'stage_order'), ('StepSucceeded', 'step-1', 'stage_order'), ('WaitStarted', 'wait-1', 'cooling-off'), ('WaitCancelled', 'wait-1', 'cooling-off'), ('ExecutionStopped', None, 'hold-1098d8f4fb89')]" — the (EventType, Id, Name) triples the emulator served. The WaitCancelled triple shares the open wait's Id 'wait-1' and name 'cooling-off', which is exactly the event AWS does not record for a stop. (The 'hold-...' suffix is this run's DurableExecutionName and the 'wait-1'/'step-1' ids are per-run mints; neither is part of the requirement.)

## Steps to Reproduce
1. Create an execution role trusted by lambda.amazonaws.com allowing lambda:CheckpointDurableExecution and lambda:GetDurableExecutionState on the function (and its qualifiers) plus the usual logs actions.
2. CreateFunction (Runtime python3.13, Handler app.lambda_handler, Timeout 60, MemorySize 256, DurableConfig={"ExecutionTimeout": 900, "RetentionPeriodInDays": 1}) with a handler decorated @durable_execution that does context.step(stage_order(...)), then context.wait(Duration.from_seconds(600), name="cooling-off"), then context.step(ship_order(...)).
3. Invoke(FunctionName=<fn>, Qualifier="$LATEST", InvocationType="Event", DurableExecutionName=<name>, Payload={"order": <id>, "hold_s": 600}) and keep the returned DurableExecutionArn.
4. Poll GetDurableExecutionHistory until a WaitStarted event appears.
5. Call StopDurableExecution(DurableExecutionArn=<arn>, Error={"ErrorType": "OrderWithdrawn", "ErrorMessage": "order <id> withdrawn"}) and poll GetDurableExecution until Status == "STOPPED".
6. Call GetDurableExecutionHistory(DurableExecutionArn=<arn>, IncludeExecutionData=True) repeatedly. Observe a WaitCancelled event sharing the open wait's Id alongside ExecutionStopped, and that successive reads do not return a stable event list.
