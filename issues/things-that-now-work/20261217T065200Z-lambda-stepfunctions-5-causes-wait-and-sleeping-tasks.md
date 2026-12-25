Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__stepfunctions.choice-wait-poll-loop-spaces-function-calls-by-the-wait-flat-and-in-parallel lambda__stepfunctions.start-execution-returns-before-a-sleeping-task-and-wait-hold-the-run lambda__stepfunctions.direct-lambda-task-passes-empty-null-and-empty-string-payloads-through-as-output lambda__stepfunctions.lambda-invoke-partial-function-name-arn-fails-task-rejected lambda__stepfunctions.lambda-task-resource-partial-function-arn-invokes-own-function lambda__stepfunctions.lambda-invoke-task-node-error-cause-orders-error-type-message-trace lambda__stepfunctions.oversized-error-cause-emptied-by-direct-lambda-task-truncated-by-invoke-and-fail
Issue-Key: lambda__stepfunctions.choice-wait-poll-loop-spaces-function-calls-by-the-wait-flat-and-in-parallel|_assert_loop#11|AssertionError|assert all(g >= _PAUSE_S for g in gaps), (
Issue-Key: lambda__stepfunctions.start-execution-returns-before-a-sleeping-task-and-wait-hold-the-run|run#28|AssertionError|assert first_run >= _TASK_SLEEP_S, (
Issue-Key: lambda__stepfunctions.direct-lambda-task-passes-empty-null-and-empty-string-payloads-through-as-output|run#12|AssertionError|assert desc.get("output") == payload, f"{key}: execution output was {desc.get('output')!r}, expected {payload!r}"
Issue-Key: lambda__stepfunctions.lambda-invoke-partial-function-name-arn-fails-task-rejected|run#16|AssertionError|assert cause.fullmatch(d.get("cause") or ""), f"{label}: cause was {d.get('cause')!r}"
Issue-Key: lambda__stepfunctions.lambda-task-resource-partial-function-arn-invokes-own-function|run#11|AssertionError|assert d["status"] == "SUCCEEDED", (
Issue-Key: lambda__stepfunctions.lambda-invoke-task-node-error-cause-orders-error-type-message-trace|run#10|AssertionError|assert list(own_doc) == ["errorType", "errorMessage", "trace"], (
Issue-Key: sfn|CreateStateMachine|InvalidDefinition
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# lambda__stepfunctions: 5 causes — Wait and sleeping Tasks do not hold the run, a partial function ARN is denied instead of invoked, and error causes diverge

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Five net-new causes where Step Functions' Lambda integration diverges.

Cause 1 of 5: Wait states and sleeping Tasks do not hold the execution.
AWS: recorded behavior only — a Choice/Wait poll loop spaces the function's own invocations by at least the configured wait (5 s), a Task whose handler sleeps 8 s does not report success before it ends, and StartExecution returns while the run is still held by the sleeping task and the wait.
Emulator: the function's call times were 0.031 s apart (the Wait did not wait), and the first Task 'succeeded 0.000s after it started, before its 8 s sleep ended'.
Why: any timing-dependent workflow — polling, backoff, bake windows — completes instantly and in the wrong order, so a machine that would loop on AWS does not.
Fix: the Wait state's timer and the Task state's completion gating in the state-machine executor.
Traces: lambda__stepfunctions.choice-wait-poll-loop-spaces-function-calls-by-the-wait-flat-and-in-parallel; lambda__stepfunctions.start-execution-returns-before-a-sleeping-task-and-wait-hold-the-run

Cause 2 of 5: a direct Lambda task that returns an empty payload yields 'null' instead of ''.
AWS: recorded behavior only — a direct (non-.sync) Lambda task passing an empty, null, or empty-string payload through produces '' as the execution output for the empty case.
Emulator: the execution output was 'null'.
Fix: payload pass-through in the direct Lambda task integration's result handling.
Traces: lambda__stepfunctions.direct-lambda-task-passes-empty-null-and-empty-string-payloads-through-as-output

Cause 3 of 5: a partial function ARN in Resource is turned into a region-less ARN and denied.
AWS: recorded behavior only — a Task Resource carrying a partial function ARN resolves against the state machine's own Region and invokes the function; the task does not fail on authorisation.
Emulator: the cause recorded is `User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: lambda:InvokeFunction on resource: arn:aws:lambda::<account>:function:<name> ...` — the ARN it authorised against has an empty Region segment.
Why: every state machine written with a partial ARN fails with an AccessDeniedException/AWSLambdaException that AWS does not produce.
Fix: ARN completion before authorisation in the Lambda task integration.
Traces: lambda__stepfunctions.lambda-invoke-partial-function-name-arn-fails-task-rejected; lambda__stepfunctions.lambda-task-resource-partial-function-arn-invokes-own-function

Cause 4 of 5: the Node error document in a task cause orders its members wrongly.
AWS: the Node.js error document carries errorType, errorMessage, trace in that order, and the task Cause reproduces it.
Emulator: the members, in order, were ['errorMessage', 'errorType', 'trace'].
Fix: the Node runtime's error serializer as seen through the task Cause (same ordering defect reported for lambda.unhandled-error-payload-orders-members-per-runtime).
Traces: lambda__stepfunctions.lambda-invoke-task-node-error-cause-orders-error-type-message-trace

Cause 5 of 5: an oversized error cause is not truncated and caught.
AWS: recorded behavior only — a 307200-byte error, well past the 256 KiB state payload quota, is still matched by name by a Catch transition, so the execution SUCCEEDS; the direct task empties the cause and Invoke/Fail truncate it.
Emulator: the execution ended 'FAILED'.
Fix: error-cause truncation and Catch matching in the state-machine executor.
Traces: lambda__stepfunctions.oversized-error-cause-emptied-by-direct-lambda-task-truncated-by-invoke-and-fail

Open issue 20261109T210043Z-lambda-stepfunctions-8-net-new-causes-step-functions-ignores-task.md owns other checks in this service and carries none of the five above.

## Evidence
Cause 1 — AssertionError: parallel: the function's own call times must be at least 5s apart; gaps [0.03113579750061035, 0.030963420867919922]; AssertionError: the first Task succeeded 0.000s after it started, before its 8 s sleep ended.
Cause 2 — AssertionError: stream: execution output was 'null', expected ''.
Cause 3 — AssertionError: no region: cause was 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: lambda:InvokeFunction on resource: arn:aws:lambda::<account>:function:<name> because no identity-based policy allows the lambda:InvokeFunction action (... Error Code: AccessDeniedException ...)'; AssertionError: no region: execution ended 'FAILED': 'Lambda.AWSLambdaException' with the same region-less ARN.
Cause 4 — AssertionError: the Node.js error document's members, in order, were ['errorMessage', 'errorType', 'trace'].
Cause 5 — AssertionError: a 307200-byte error, well past the 256 KiB state payload quota, must still be caught by name and SUCCEED via the Catch transition, got 'FAILED'.

## Steps to Reproduce
1. StartExecution on a machine with a Choice/Wait poll loop of 5 s invoking a Lambda each pass, flat and inside a Parallel; compare the function's recorded call times. Also run a Task whose handler sleeps 8 s and read the execution events.
2. Run a direct (non-.sync) Lambda task with an empty payload and read the execution output.
3. Run a Task whose Resource is a partial function ARN (no region) and read the task's Cause.
4. Make a nodejs handler throw and read the task Cause's member order.
5. Make a handler fail with a 307200-byte error and Catch it by name.
