Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonpath-variables-read-across-fields-and-types stepfunctions.failing-parallel-branch-records-map-state-aborted-for-its-sibling-map
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonpath-variables-read-across-fields-and-types|run#6|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.failing-parallel-branch-records-map-state-aborted-for-its-sibling-map|run#11|AssertionError|assert types.count("MapStateAborted") == 1, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 2b114f3d20ff626c78a99cd13c5569d6a29996f9

# stepfunctions: 3 causes — Wait's SecondsPath cannot read an Assign'd variable, a numeric SecondsPath inside an inline Map does not hold the iteration, and a failing Parallel branch aborts nothing in its sibling branch

> _Note: this issue was identified against the code base at commit `2b114f3d20ff626c78a99cd13c5569d6a29996f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Three net-new root causes in Wait-state evaluation and in Parallel/Map abort semantics. No existing open issue carries them (the nearest, 20261217T075200Z-stepfunctions-9-causes-states-datalimitexceeded-is-not-catchable.md and 20261221T160956Z-stepfunctions-a-distributed-map-run-over-an-inline.md, are about catchability/retrier validation and DISTRIBUTED Map Runs, not Wait evaluation or branch aborts). Nothing here reopens a fixed issue.

Cause 1 of 3 — Wait's `SecondsPath` does not resolve a JSONPath variable reference.
AWS: in JSONPath mode a variable set by a state's `Assign` (here `"wVar.$": "$.waitSecs"`) is readable by later states through the `$var` form wherever a reference path is accepted, including a Wait state's `SecondsPath` (recorded behavior and https://docs.aws.amazon.com/step-functions/latest/dg/workflow-variables.html: variables are readable from InputPath, OutputPath, Parameters, ResultSelector, ItemsPath, ItemSelector, intrinsic arguments and a state's own path fields). A Wait with `"SecondsPath": "$wVar"` where wVar is the number 1 waits one second and continues; the execution ends SUCCEEDED. Smithy says nothing about ASL field evaluation (recorded behavior only).
Emulator: the execution ends FAILED with error `States.Runtime` and cause `An error occurred while executing the state 'WaitProbe' (entered at the event id #37). The SecondsPath parameter does not reference an input value: $wVar` — the `$var` form is only looked up in the state input, never in the variable scope, so a valid machine is failed outright.
Why: a client's machine that stores a wait duration in a variable (the documented way to pass values past a state that rewrites its output) fails at runtime instead of waiting; because the failure is `States.Runtime`, it is not retriable/catchable as a modelling error either, so the whole execution dies on a construct AWS accepts.
Fix: the Wait state's SecondsPath/TimestampPath resolution in the JSONPath reference-path evaluator — `$<name>`/`$<name>.<path>` must resolve against the execution's assigned-variable scope before being reported as not referencing an input value.
Traces: stepfunctions.jsonpath-variables-read-across-fields-and-types.

Cause 2 of 3 — a numeric `SecondsPath` wait inside an INLINE Map iteration does not hold the iteration for its duration.
AWS: a Wait state with `"SecondsPath": "$.pause"` resolving to 300 holds that Map iteration ~300 seconds; while it waits, the iteration is still running and records no WaitStateExited/MapIterationSucceeded (recorded behavior only; https://docs.aws.amazon.com/step-functions/latest/dg/state-wait.html).
Emulator: with items [{"pause":300},{"pause":300}] both iterations record WaitStateEntered and then WaitStateExited/MapIterationSucceeded within a couple of seconds — before a sibling Parallel branch's `"Seconds": 3` Wait even exits — so the Map reaches MapStateSucceeded/MapStateExited. The per-item wait duration read through SecondsPath is effectively zero.
Why: any client whose workflow paces work with a path-sourced Wait (polling back-off, settle windows, per-item throttling) gets no pacing at all: downstream states run immediately, and timing-dependent branches (a timeout racing a wait, a cancellation arriving during a wait) resolve the wrong way.
Fix: the Wait state handler's duration computation for the SecondsPath form inside an inline Map's ItemProcessor — the resolved number must be honoured as the wait duration (the literal `Seconds` form is honoured, so only the path-sourced value is dropped).
Traces: stepfunctions.failing-parallel-branch-records-map-state-aborted-for-its-sibling-map.

Cause 3 of 3 — a failing Parallel branch aborts nothing in its sibling branch: no `MapStateAborted`, `MapIterationAborted` or `WaitStateAborted` is ever recorded.
AWS: when one Parallel branch fails, Step Functions cancels every state still running in the other branches; the history records `MapStateAborted` for a Map that was cut short (and no MapStateSucceeded/MapStateExited for it), `MapIterationAborted` per in-flight iteration and `WaitStateAborted` for each Wait that was cancelled, ordered FailStateEntered → MapStateAborted → ParallelStateFailed → ExecutionFailed. These event types are modelled: Smithy `HistoryEventType` enum includes MapStateAborted, MapIterationAborted, WaitStateAborted, TaskStateAborted, ParallelStateAborted (https://docs.aws.amazon.com/step-functions/latest/dg/state-parallel.html).
Emulator: the recorded history for the failing run contains none of the *Aborted types — it is ExecutionStarted, ParallelStateEntered, ParallelStateStarted, MapStateEntered, ChoiceStateEntered, MapStateStarted, ChoiceStateExited, MapIterationStarted, WaitStateEntered, MapIterationStarted, WaitStateEntered, WaitStateExited, MapIterationSucceeded, WaitStateEntered, WaitStateExited, MapIterationSucceeded, MapStateSucceeded, MapStateExited, WaitStateExited, FailStateEntered, ParallelStateFailed, ExecutionFailed. The sibling Map runs to MapStateSucceeded/MapStateExited where AWS records MapStateAborted, and the abort vocabulary appears to be unimplemented (Cause 2 lets the Map finish early, but even then a branch failure must cut short whatever is still running rather than let it complete).
Why: history is the audit record clients reconcile against. A consumer of GetExecutionHistory sees a Map that SUCCEEDED inside a Parallel the service reports as FAILED — work reported as completed that AWS reports as cancelled — and any consumer that keys on the *Aborted event types (dashboards, retry drivers, per-iteration bookkeeping) never sees them at all.
Fix: the Parallel state's branch-failure handling in the execution engine — on the first branch failure it must cancel the remaining branches' in-flight states and emit MapStateAborted/MapIterationAborted/WaitStateAborted (and suppress the aborted Map's Succeeded/Exited events) before ParallelStateFailed.
Traces: stepfunctions.failing-parallel-branch-records-map-state-aborted-for-its-sibling-map.

## Evidence
Cause 1 — expected: execution SUCCEEDED with Parallel output [null, "deep", true, "big", {"echoed":"v=hello","fromArr":20,"fromObj":"deep"}, [{"product":17},{"product":27},{"product":37}]]. Actual: status=FAILED error='States.Runtime' cause="An error occurred while executing the state 'WaitProbe' (entered at the event id #37). The SecondsPath parameter does not reference an input value: $wVar" (check line 286).

Causes 2 and 3 — expected history for the run whose second Parallel branch Fails while the first branch's inline Map is waiting 300 s per item: exactly one MapStateAborted, no MapStateSucceeded and no MapStateExited, MapIterationAborted x2, WaitStateAborted x2, exactly one WaitStateExited (the failing branch's 3 s settle), no MapIterationSucceeded, ordered FailStateEntered < MapStateAborted < ParallelStateFailed, last event ExecutionFailed. Actual (check line 181): ['ExecutionStarted','ParallelStateEntered','ParallelStateStarted','MapStateEntered','ChoiceStateEntered','MapStateStarted','ChoiceStateExited','MapIterationStarted','WaitStateEntered','MapIterationStarted','WaitStateEntered','WaitStateExited','MapIterationSucceeded','WaitStateEntered','WaitStateExited','MapIterationSucceeded','MapStateSucceeded','MapStateExited','WaitStateExited','FailStateEntered','ParallelStateFailed','ExecutionFailed'] — MapStateAborted count 0, both 300 s iteration Waits exited, the Map succeeded and exited, no *Aborted event of any kind.

## Steps to Reproduce
Cause 1:
1. Create a STANDARD state machine whose first state is a Pass with Assign {"wVar.$": "$.waitSecs", "bVar.$": "$.flag", ...} followed by a state of Type Wait with "SecondsPath": "$wVar" and "OutputPath": "$bVar".
2. StartExecution with input {"waitSecs": 1, "flag": true, ...} and poll DescribeExecution.
3. The emulator ends FAILED/States.Runtime naming SecondsPath; AWS waits 1 s and succeeds with output true.

Causes 2 and 3:
1. Create a STANDARD state machine with a Parallel state of two branches: branch A is an INLINE Map over ItemsPath $.items whose ItemProcessor is a single Wait with "SecondsPath": "$.pause"; branch B is a Choice on $.broken that, when true, waits 3 s and then enters a Fail state (Error "Branch.Broken").
2. StartExecution with input {"broken": true, "items": [{"pause": 300}, {"pause": 300}]} and poll DescribeExecution to terminal.
3. GetExecutionHistory (paginated) and list the event types: the 300 s iteration Waits exit within seconds and the Map records MapStateSucceeded/MapStateExited, and no MapStateAborted / MapIterationAborted / WaitStateAborted event is present.
4. The control run with {"broken": false, "items": [{"pause": 0}, ...]} behaves correctly (MapStateSucceeded, no abort), so only the cut-short path diverges.
