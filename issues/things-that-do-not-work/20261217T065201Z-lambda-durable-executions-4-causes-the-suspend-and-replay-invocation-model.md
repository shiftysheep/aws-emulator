Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-delete-of-open-execution-rejected lambda.durable-pause-of-succeeded-execution-rejected lambda.durable-resume-of-unpaused-execution-rejected lambda.durable-wait-elapsing-while-paused-runs-nothing-until-resumed lambda.stop-durable-execution-error-over-one-mib-rejected lambda.stop-of-paused-durable-execution-ends-it-and-resume-rejected lambda.resume-durable-execution-runs-step-withheld-while-paused lambda.durable-timed-out-invocation-records-sandbox-timeout-and-the-retry-replays lambda.durable-execution-paused-during-wait-runs-next-step-only-after-resume lambda.paused-durable-execution-holds-result-until-resumed lambda.paused-durable-execution-read-without-execution-data-omits-only-the-pause-reason lambda.durable-pause-withholds-a-completed-callback-until-resume lambda.durable-paused-execution-holds-a-completed-callback-until-resumed lambda.durable-map-past-its-failure-tolerance-fails-the-execution-rejected lambda.durable-map-tolerated-failure-completes-with-item-outcomes-in-input-order lambda.durable-parallel-results-keep-branch-order-when-the-first-branch-finishes-last lambda.durable-cancel-of-an-already-cancelled-wait-rejected lambda.durable-checkpoint-naming-one-operation-twice-rejected lambda.durable-succeeded-step-closed-again-rejected lambda.durable-wait-started-twice-under-one-id-rejected lambda.durable-history-marker-from-sibling-execution-rejected lambda.durable-failed-parent-context-leaves-its-child-wait-open lambda.durable-crashed-invocation-records-its-error-and-the-retry-replays lambda.durable-delete-removes-the-execution-and-frees-its-name lambda.durable-execution-on-latest-resumes-on-code-updated-while-it-waits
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
Issue-Key: lambda.durable-paused-execution-holds-a-completed-callback-until-resumed|run#39|AssertionError|assert len(resumed_runs) >= 1, (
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
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# lambda durable executions: 4 causes — a wait never suspends the invocation, the runtime's Python SDK has no map or parallel, and a closed operation can be closed again

## Operation
Invoke

## Description
The four causes of `20261217T065200Z-lambda-durable-executions-8-causes-waits-never-park.md`
that its fix did NOT address, carried forward here so they stay filed. That change fixed the
other four (a pause no longer closes an open callback or runs the handler on, a repeated
`ResumeDurableExecution` client token resumes once, an `Invoke` naming an execution the function
already holds answers it, and `InvokeAsync` of a durable function is refused); these four need
capabilities it did not build.

Cause 1 of 4: a durable wait does not SUSPEND the invocation, so the execution never parks.
AWS: recorded behavior only — when a durable handler waits, the invocation ENDS (the history
takes an `InvocationCompleted` event carrying that invocation's `StartTimestamp`, `EndTimestamp`
and `RequestId`), the wait stays `STARTED` until its `ScheduledEndTimestamp`, and Lambda invokes
the function AGAIN once the wait is due, replaying the operations already recorded so the handler
continues from where it parked.
Emulator: the wait is spent inside the one invocation — the handler sleeps for the span and goes
on — so no `InvocationCompleted` event is ever recorded (the emulator records that `EventType`
nowhere), the invocation is never re-made, and every check that polls for the execution to park
gives up ('timed out waiting for the execution to park in its wait; last read False').
Fix: the suspend-and-replay invocation model — an invocation that ends at a suspension point, the
`InvocationCompleted` event it records, a replayed `InitialExecutionState` carrying every
operation already recorded (so the SDK resumes rather than re-runs), and the invocation the
service makes when the wait is due.
Traces: lambda.durable-delete-of-open-execution-rejected;
lambda.durable-pause-of-succeeded-execution-rejected;
lambda.durable-resume-of-unpaused-execution-rejected;
lambda.durable-wait-elapsing-while-paused-runs-nothing-until-resumed;
lambda.stop-durable-execution-error-over-one-mib-rejected;
lambda.stop-of-paused-durable-execution-ends-it-and-resume-rejected;
lambda.resume-durable-execution-runs-step-withheld-while-paused;
lambda.durable-execution-paused-during-wait-runs-next-step-only-after-resume;
lambda.paused-durable-execution-holds-result-until-resumed;
lambda.paused-durable-execution-read-without-execution-data-omits-only-the-pause-reason;
lambda.durable-pause-withholds-a-completed-callback-until-resume;
lambda.durable-paused-execution-holds-a-completed-callback-until-resumed

Cause 2 of 4: the Python durable SDK shipped in the runtime has no map or parallel types.
AWS: recorded behavior only — `aws_durable_execution_sdk_python` exposes `CompletionConfig`
(`aws_durable_execution_sdk_python.config`) and `ParallelBranch`, so a distributed map with a
failure tolerance and a parallel with ordered branches import and run: the map's item outcomes
come back in INPUT order, a map past its failure tolerance fails the execution, and a parallel's
results keep BRANCH order however the branches finish.
Emulator: the handler fails at import — `Unable to import module 'index': cannot import name
'CompletionConfig' from 'aws_durable_execution_sdk_python.config' (unknown location)` / `cannot
import name 'ParallelBranch' from 'aws_durable_execution_sdk_python'`, errorType
`Runtime.ImportModuleError`. Neither `context.map` nor `context.parallel` exists either.
Fix: the Python durable SDK bundled into the execution environment
(`src/state/execution/durable_sdk_guest.rs`): the two types and the two operations that drive
them, each checkpointed as the operations of the model already are.
Traces: lambda.durable-map-past-its-failure-tolerance-fails-the-execution-rejected;
lambda.durable-map-tolerated-failure-completes-with-item-outcomes-in-input-order;
lambda.durable-parallel-results-keep-branch-order-when-the-first-branch-finishes-last

Cause 3 of 4: re-closing an already-closed step or wait is not refused, so the handler's own
result lacks the second outcome.
AWS: recorded behavior only — cancelling an already-cancelled wait, checkpointing one operation
id twice, closing a succeeded step again and starting a wait twice under one id are each refused,
and the handler records that refusal.
Emulator: the handler's returned object has no key for the second attempt at all (the check reads
KeyError 'again' / 'twice'), so no refusal was produced: `CheckpointDurableExecution` applies
every update it is given.
Fix: the per-operation state machine behind `CheckpointDurableExecution` — an update that closes
an operation already closed, or starts one already started, is refused, with the retried step
(whose failed attempt is NOT a close) still admitted.
Traces: lambda.durable-cancel-of-an-already-cancelled-wait-rejected;
lambda.durable-checkpoint-naming-one-operation-twice-rejected;
lambda.durable-succeeded-step-closed-again-rejected;
lambda.durable-wait-started-twice-under-one-id-rejected

Cause 4 of 4: history and state content is wrong for sibling markers, failed parent contexts,
crashed invocations and code updated mid-wait.
AWS: recorded behavior only — a history marker issued for another execution is refused; a failed
parent context leaves its child wait `STARTED` and then only the parent `FAILED`; a crashed
invocation records its error and the RETRY replays to `SUCCEEDED`; an execution held in a wait
keeps its checkpoint and resumes on code updated while it waited.
Emulator: a marker issued for another execution was accepted and returned that execution's
events; the failed-parent state read `SUCCEEDED` with every leg `STARTED`; the crashed execution
ended `FAILED` with history ['ExecutionStarted','StepStarted','StepSucceeded','ExecutionFailed'];
the held execution did not keep its checkpoint.
Fix: the execution-history store and the marker/pagination token scoping, and — for the crashed
invocation and the code update — the same re-invocation model cause 1 names.
Traces: lambda.durable-history-marker-from-sibling-execution-rejected;
lambda.durable-failed-parent-context-leaves-its-child-wait-open;
lambda.durable-crashed-invocation-records-its-error-and-the-retry-replays;
lambda.durable-delete-removes-the-execution-and-frees-its-name;
lambda.durable-execution-on-latest-resumes-on-code-updated-while-it-waits

Why: durable workflows that wait, that fan work out over a map or a parallel, or that rely on an
invocation being retried cannot be exercised against the emulator, and a handler that drives the
checkpoint API itself sees no refusal where AWS gives one.

## Evidence
Cause 1 — AssertionError: timed out waiting for the execution to park in its wait; last read
False (and 'no WaitSucceeded event in the execution history before the wait ran out'); Timeout:
`while "InvocationCompleted" not in _history_types(lam, arn)`.
Cause 2 — AssertionError: the all-priced map failed: {'errorMessage': "Unable to import module
'index': cannot import name 'CompletionConfig' from 'aws_durable_execution_sdk_python.config'
(unknown location)", 'errorType': 'Runtime.ImportModuleError'}; same for ParallelBranch.
Cause 3 — KeyError: 'again' / KeyError: 'twice' raised while reading the handler's result for the
second attempt.
Cause 4 — AssertionError: a marker issued for another execution was accepted, returning events
[3, 4] of [1..10]; AssertionError: the state should list the wait STARTED, then only its FAILED
parent, got {'Status': 'SUCCEEDED', 'Result': '{"wait_before_parent_failed": "STARTED", "parent":
"FAILED", ...}'}; AssertionError: execution ended 'FAILED'; history
['ExecutionStarted','StepStarted','StepSucceeded','ExecutionFailed'].

## Steps to Reproduce
1. Invoke a durable function whose handler waits, then poll GetDurableExecutionHistory for
   `InvocationCompleted` beside the `WaitStarted` that is still open, and GetDurableExecution for
   the execution that is still RUNNING; AWS parks the execution and invokes the function again
   when the wait is due.
2. Deploy a Python durable handler importing `CompletionConfig` and `ParallelBranch` and Invoke
   it.
3. Cancel an already-cancelled wait / checkpoint one operation id twice / close a succeeded step
   again / start a wait twice under one id, each through CheckpointDurableExecution.
4. Replay a history marker issued for another execution; fail a parent context holding a child
   wait; crash an invocation and let it retry; UpdateFunctionCode while an execution waits.
