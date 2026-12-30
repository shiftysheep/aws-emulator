Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-delete-of-open-execution-rejected lambda.durable-pause-of-succeeded-execution-rejected lambda.durable-resume-of-unpaused-execution-rejected lambda.durable-wait-elapsing-while-paused-runs-nothing-until-resumed lambda.stop-durable-execution-error-over-one-mib-rejected lambda.stop-of-paused-durable-execution-ends-it-and-resume-rejected lambda.resume-durable-execution-runs-step-withheld-while-paused lambda.durable-timed-out-invocation-records-sandbox-timeout-and-the-retry-replays lambda.durable-execution-paused-during-wait-runs-next-step-only-after-resume lambda.paused-durable-execution-holds-result-until-resumed lambda.paused-durable-execution-read-without-execution-data-omits-only-the-pause-reason lambda.durable-pause-withholds-a-completed-callback-until-resume lambda.durable-execution-pause-and-resume-after-completion-rejected lambda.durable-pause-holds-a-completed-callback-until-resume lambda.durable-paused-execution-holds-a-completed-callback-until-resumed lambda.pause-durable-execution-after-success-rejected lambda.paused-durable-execution-records-callback-and-finishes-only-after-resume lambda.durable-callback-completed-while-paused-runs-only-after-resume lambda.durable-map-past-its-failure-tolerance-fails-the-execution-rejected lambda.durable-map-tolerated-failure-completes-with-item-outcomes-in-input-order lambda.durable-parallel-results-keep-branch-order-when-the-first-branch-finishes-last lambda.durable-cancel-of-an-already-cancelled-wait-rejected lambda.durable-checkpoint-naming-one-operation-twice-rejected lambda.durable-succeeded-step-closed-again-rejected lambda.durable-wait-started-twice-under-one-id-rejected lambda.durable-history-marker-from-sibling-execution-rejected lambda.durable-failed-parent-context-leaves-its-child-wait-open lambda.durable-crashed-invocation-records-its-error-and-the-retry-replays lambda.durable-delete-removes-the-execution-and-frees-its-name lambda.durable-execution-on-latest-resumes-on-code-updated-while-it-waits lambda.invoke-with-a-paused-execution-name-returns-it-and-starts-none lambda.invoke-with-paused-execution-name-returns-existing-execution lambda.invoke-async-of-durable-function-rejected lambda.resume-durable-execution-repeated-client-token-resumes-once lambda.resume-durable-execution-client-token-past-64-chars-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-delete-of-open-execution-rejected|_until#5|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: lambda.durable-pause-of-succeeded-execution-rejected|_until#8|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: lambda.durable-resume-of-unpaused-execution-rejected|_until#5|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: lambda.durable-wait-elapsing-while-paused-runs-nothing-until-resumed|_until#5|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Key: lambda.stop-durable-execution-error-over-one-mib-rejected|_poll#8|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Key: lambda.stop-of-paused-durable-execution-ends-it-and-resume-rejected|_poll#4|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Key: lambda.resume-durable-execution-runs-step-withheld-while-paused|_wait_event#9|AssertionError|raise AssertionError(f"no {event_type} event in the execution history before the wait ran out")
Issue-Key: lambda.durable-timed-out-invocation-records-sandbox-timeout-and-the-retry-replays|_wait_for#10|AssertionError|raise AssertionError(f"gave up after {cap:.0f}s waiting for {label}")
Issue-Key: lambda.durable-execution-paused-during-wait-runs-next-step-only-after-resume|run#25|Timeout|seen_status.add(lam.get_durable_execution(DurableExecutionArn=held)["Status"])
Issue-Key: lambda.paused-durable-execution-holds-result-until-resumed|_await_event#23|Timeout|time.sleep(2)
Issue-Key: lambda.paused-durable-execution-read-without-execution-data-omits-only-the-pause-reason|run#19|Timeout|while "InvocationCompleted" not in _history_types(lam, arn):
Issue-Key: lambda.durable-pause-withholds-a-completed-callback-until-resume|_poll_history#19|Timeout|time.sleep(2)
Issue-Key: lambda|SendDurableExecutionCallbackSuccess|CallbackTimeoutException
Issue-Key: lambda.durable-callback-completed-while-paused-runs-only-after-resume|run#10|AssertionError|assert (twin["Status"], json.loads(twin["Result"])) == ("SUCCEEDED", {"reply": '"twin"'}), (
Issue-Key: lambda.durable-map-past-its-failure-tolerance-fails-the-execution-rejected|run#11|AssertionError|assert "FunctionError" not in control, f"the all-priced map failed: {control_body!r}"
Issue-Key: lambda.durable-map-tolerated-failure-completes-with-item-outcomes-in-input-order|run#12|AssertionError|assert answer["StatusCode"] == 200 and "FunctionError" not in answer, (
Issue-Key: lambda.durable-parallel-results-keep-branch-order-when-the-first-branch-finishes-last|run#11|AssertionError|assert "FunctionError" not in answer, f"the parallel run failed: {body!r}"
Issue-Key: lambda.durable-cancel-of-an-already-cancelled-wait-rejected|run#6|KeyError|got = tuple(json.loads(final["Result"])["again"])
Issue-Key: lambda.durable-checkpoint-naming-one-operation-twice-rejected|run#6|KeyError|got = tuple(json.loads(final["Result"])["twice"])
Issue-Key: lambda.durable-succeeded-step-closed-again-rejected|run#6|KeyError|got = tuple(json.loads(final["Result"])["again"])
Issue-Key: lambda.durable-wait-started-twice-under-one-id-rejected|run#6|KeyError|got = tuple(json.loads(final["Result"])["again"])
Issue-Key: lambda.durable-history-marker-from-sibling-execution-rejected|run#22|AssertionError|raise AssertionError(
Issue-Key: lambda.durable-failed-parent-context-leaves-its-child-wait-open|run#9|AssertionError|assert report == expected, (
Issue-Key: lambda.durable-crashed-invocation-records-its-error-and-the-retry-replays|run#13|AssertionError|assert status == "SUCCEEDED", f"execution ended {status!r}; history {kinds!r}"
Issue-Key: lambda.durable-delete-removes-the-execution-and-frees-its-name|_status#12|AssertionError|raise AssertionError(f"execution ended {got['Status']!r} while awaiting {wanted!r}: "
Issue-Key: lambda.durable-execution-on-latest-resumes-on-code-updated-while-it-waits|run#13|AssertionError|assert json.loads(done["Result"]) == {"first": "one", "resumed": "two", "reply": "go"}, (
Issue-Key: lambda|Invoke|DurableExecutionAlreadyStartedException
Issue-Key: lambda.invoke-async-of-durable-function-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, the call answered {result!r}")
Issue-Key: lambda|ResumeDurableExecution|ResourceConflictException
Issue-Key: lambda.resume-durable-execution-client-token-past-64-chars-rejected|_poll#22|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# lambda durable executions: 8 causes — waits never park, a paused execution's callback is reported timed out, and the Python durable SDK is missing map/parallel/child-context APIs

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Eight net-new causes in the durable-execution runtime itself (distinct from the refusal-wording issue filed alongside this one).

Cause 1 of 8: a durable wait never parks the execution.
AWS: recorded behavior only — when a durable handler calls ctx.wait/sleep the execution parks: its state reads as waiting, a WaitStarted/WaitSucceeded pair appears in the history, and the handler resumes after the wait elapses.
Emulator: every check that polls for the execution to park gave up — 'timed out waiting for the execution to park in its wait; last read False', and one reports 'no WaitSucceeded event in the execution history before the wait ran out'.
Fix: the durable-execution engine's wait/park implementation and the history events it must record.
Traces: lambda.durable-delete-of-open-execution-rejected; lambda.durable-pause-of-succeeded-execution-rejected; lambda.durable-resume-of-unpaused-execution-rejected; lambda.durable-wait-elapsing-while-paused-runs-nothing-until-resumed; lambda.stop-durable-execution-error-over-one-mib-rejected; lambda.stop-of-paused-durable-execution-ends-it-and-resume-rejected; lambda.resume-durable-execution-runs-step-withheld-while-paused; lambda.durable-timed-out-invocation-records-sandbox-timeout-and-the-retry-replays; lambda.durable-execution-paused-during-wait-runs-next-step-only-after-resume; lambda.paused-durable-execution-holds-result-until-resumed; lambda.paused-durable-execution-read-without-execution-data-omits-only-the-pause-reason; lambda.durable-pause-withholds-a-completed-callback-until-resume

Cause 2 of 8: SendDurableExecutionCallbackSuccess against a paused execution answers CallbackTimeoutException.
AWS: recorded behavior only — pausing an execution holds an open callback; a success sent while paused is accepted and delivered when the execution resumes. The callback is neither timed out nor completed by the pause.
Emulator: `CallbackTimeoutException: ... The callback is either timed out or already completed`.
Fix: the callback lifecycle in the durable-execution engine — a pause must not close or expire an open callback.
Traces: lambda.durable-execution-pause-and-resume-after-completion-rejected; lambda.durable-pause-holds-a-completed-callback-until-resume; lambda.durable-paused-execution-holds-a-completed-callback-until-resumed; lambda.pause-durable-execution-after-success-rejected; lambda.paused-durable-execution-records-callback-and-finishes-only-after-resume; lambda.durable-callback-completed-while-paused-runs-only-after-resume

Cause 3 of 8: the Python durable SDK shipped in the runtime is missing map/parallel types.
AWS: recorded behavior only — aws_durable_execution_sdk_python exposes CompletionConfig (aws_durable_execution_sdk_python.config) and ParallelBranch, so a distributed map with a failure tolerance and a parallel with ordered branches import and run.
Emulator: the handler fails at import — `Unable to import module 'index': cannot import name 'CompletionConfig' from 'aws_durable_execution_sdk_python.config' (unknown location)` / `cannot import name 'ParallelBranch' from 'aws_durable_execution_sdk_python'`, errorType Runtime.ImportModuleError.
Fix: the Python durable SDK bundled into the execution environment.
Traces: lambda.durable-map-past-its-failure-tolerance-fails-the-execution-rejected; lambda.durable-map-tolerated-failure-completes-with-item-outcomes-in-input-order; lambda.durable-parallel-results-keep-branch-order-when-the-first-branch-finishes-last

Cause 4 of 8: re-closing an already-closed step/wait is not refused, so the handler's own result lacks the second outcome.
AWS: recorded behavior only — cancelling an already-cancelled wait, checkpointing one operation id twice, closing a succeeded step again and starting a wait twice under one id are each refused, and the handler records that refusal.
Emulator: the handler's returned object has no key for the second attempt at all (the check reads KeyError 'again' / 'twice'), so no refusal was produced.
Fix: idempotency/state checks on OperationUpdate handling in CheckpointDurableExecution and the engine's per-operation state machine.
Traces: lambda.durable-cancel-of-an-already-cancelled-wait-rejected; lambda.durable-checkpoint-naming-one-operation-twice-rejected; lambda.durable-succeeded-step-closed-again-rejected; lambda.durable-wait-started-twice-under-one-id-rejected

Cause 5 of 8: history and state content is wrong for sibling markers, failed parent contexts, crashed invocations and code updates mid-wait.
AWS: recorded behavior only — a history marker issued for another execution is refused; a failed parent context leaves its child wait STARTED and then only the parent FAILED; a crashed invocation records its error and the retry replays to SUCCEEDED; an execution held in a wait keeps its checkpoint and resumes on code updated while it waited.
Emulator: a marker issued for another execution was accepted and returned that execution's events; the failed-parent state read SUCCEEDED with every leg STARTED; the crashed execution ended FAILED with history ['ExecutionStarted','StepStarted','StepSucceeded','ExecutionFailed']; the held execution did not keep its checkpoint.
Fix: the execution-history store and the marker/pagination token scoping in the durable-execution engine.
Traces: lambda.durable-history-marker-from-sibling-execution-rejected; lambda.durable-failed-parent-context-leaves-its-child-wait-open; lambda.durable-crashed-invocation-records-its-error-and-the-retry-replays; lambda.durable-delete-removes-the-execution-and-frees-its-name; lambda.durable-execution-on-latest-resumes-on-code-updated-while-it-waits

Cause 6 of 8: Invoke naming an existing paused execution raises DurableExecutionAlreadyStartedException.
AWS: recorded behavior only — invoking with the name of an execution that already exists returns that execution (its DurableExecutionArn) and starts none; it is not an error.
Emulator: `DurableExecutionAlreadyStartedException: Execution already started: <arn>`.
Fix: the Invoke path's durable-execution name resolution.
Traces: lambda.invoke-with-a-paused-execution-name-returns-it-and-starts-none; lambda.invoke-with-paused-execution-name-returns-existing-execution

Cause 7 of 8: InvokeAsync of a durable function is accepted.
AWS: recorded behavior only — a durable function cannot be invoked through the deprecated InvokeAsync operation and the request is refused.
Emulator: answered HTTP 202 {'Status': 202}.
Fix: the InvokeAsync handler's precondition on durable functions.
Traces: lambda.invoke-async-of-durable-function-rejected

Cause 8 of 8: ResumeDurableExecution is not idempotent on its ClientToken.
AWS: ResumeDurableExecution carries an @idempotencyToken ClientToken (Smithy: ClientToken length 1-64, pattern ^[\x21-\x7E]+$), so a repeated token resumes once and the second call is accepted; an over-length token is refused at validation and the resumed execution still finishes.
Emulator: the second call with the same token answered ResourceConflictException 'The durable execution <arn> is RUNNING: ...', and in the over-length-token check the resumed execution never finished (still RUNNING at the deadline).
Fix: ClientToken idempotency handling in the ResumeDurableExecution handler.
Traces: lambda.resume-durable-execution-repeated-client-token-resumes-once; lambda.resume-durable-execution-client-token-past-64-chars-rejected

Why: durable workflows cannot be exercised at all against the emulator — waits do not hold, callbacks are lost on pause, map/parallel code will not import, and replaying an idempotent resume errors.

## Evidence
Cause 1 — AssertionError: timed out waiting for the execution to park in its wait; last read False (and 'no WaitSucceeded event in the execution history before the wait ran out'; four related checks end with `Error: Check timed out after 60.0s`).
Cause 2 — botocore.errorfactory.CallbackTimeoutException: An error occurred (CallbackTimeoutException) when calling the SendDurableExecutionCallbackSuccess operation: The callback is either timed out or already completed.
Cause 3 — AssertionError: the all-priced map failed: {'errorMessage': "Unable to import module 'index': cannot import name 'CompletionConfig' from 'aws_durable_execution_sdk_python.config' (unknown location)", 'errorType': 'Runtime.ImportModuleError'}; same for ParallelBranch.
Cause 4 — KeyError: 'again' / KeyError: 'twice' raised while reading the handler's result for the second attempt.
Cause 5 — AssertionError: a marker issued for another execution was accepted, returning events [3, 4] of [1..10]; AssertionError: the state should list the wait STARTED, then only its FAILED parent, got {'Status': 'SUCCEEDED', 'Result': '{"wait_before_parent_failed": "STARTED", "parent": "FAILED", ...}'}; AssertionError: execution ended 'FAILED'; history ['ExecutionStarted','StepStarted','StepSucceeded','ExecutionFailed'].
Cause 6 — botocore.errorfactory.DurableExecutionAlreadyStartedException: ... Execution already started: <arn>.
Cause 7 — AssertionError: expected a refusal, the call answered {'HTTPStatusCode': 202, ..., 'Status': 202}.
Cause 8 — botocore.errorfactory.ResourceConflictException: ... when calling the ResumeDurableExecution operation: The durable execution <arn> is RUNNING: this operation is only valid for a durable execution that is PAUSED or PAUSING.

## Steps to Reproduce
1. Invoke a durable function whose handler waits, then poll GetDurableExecution for the parked state and GetDurableExecutionHistory for WaitStarted/WaitSucceeded.
2. Open a callback, PauseDurableExecution, then SendDurableExecutionCallbackSuccess — AWS accepts it and delivers it after ResumeDurableExecution.
3. Deploy a Python durable handler importing CompletionConfig and ParallelBranch and Invoke it.
4. Cancel an already-cancelled wait / checkpoint one operation id twice / close a succeeded step again / start a wait twice under one id.
5. Replay a history marker issued for another execution; fail a parent context holding a child wait; crash an invocation and let it retry; UpdateFunctionCode while an execution waits.
6. Invoke with the name of an existing paused execution — AWS returns that execution.
7. InvokeAsync a durable function — AWS refuses.
8. ResumeDurableExecution twice with the same ClientToken — AWS resumes once and accepts the replay.
