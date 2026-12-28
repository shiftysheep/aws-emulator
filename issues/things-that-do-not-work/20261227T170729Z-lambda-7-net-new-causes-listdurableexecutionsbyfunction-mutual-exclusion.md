Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-execution-list-by-name-and-status-together-rejected lambda.durable-execution-list-by-name-under-a-qualifier-rejected lambda.durable-resume-reason-over-1024-characters-rejected lambda.pause-durable-execution-reason-past-1024-chars-rejected lambda.resume-durable-execution-reason-past-1024-chars-rejected lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes lambda.deep-lambda-runtime-truth-stream-error-after-first-chunk-rejected-in-trailer lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt lambda.recursion-config-terminate-stops-a-self-invocation-chain lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-execution-list-by-name-and-status-together-rejected|run#32|AssertionError|assert got == ("InvalidParameterValueException",
Issue-Key: lambda.durable-execution-list-by-name-under-a-qualifier-rejected|run#32|AssertionError|assert got == ("InvalidParameterValueException",
Issue-Key: lambda.durable-resume-reason-over-1024-characters-rejected|_until#19|AssertionError|raise AssertionError(f"gave up waiting for {label}; last read {seen!r}")
Issue-Key: lambda.pause-durable-execution-reason-past-1024-chars-rejected|_poll#23|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Key: lambda.resume-durable-execution-reason-past-1024-chars-rejected|_poll#21|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Key: lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes|_stream#8|Timeout|resp = lam.invoke_with_response_stream(
Issue-Key: lambda.deep-lambda-runtime-truth-stream-error-after-first-chunk-rejected-in-trailer|_stream#8|Timeout|resp = lam.invoke_with_response_stream(
Issue-Key: lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion|run#20|Timeout|time.sleep(2)
Issue-Key: lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt|run#40|Timeout|resp = lam.invoke(FunctionName=name, Payload=b"{}")
Issue-Key: lambda.recursion-config-terminate-stops-a-self-invocation-chain|_run_chain#10|Timeout|resp = lam.invoke(
Issue-Key: lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected|_assert_fits#5|AssertionError|assert match and mib <= int(match.group(1)) <= memory_mb, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 688c9d6ce53680c716d43ea9ddbe59fdce9569c3

# lambda: 7 net-new causes — ListDurableExecutionsByFunction mutual-exclusion refusals are reworded, a resumed durable execution never leaves RUNNING, streamed first chunks never reach the client, async Invoke/6000-file layer/recursion-Terminate scenarios never settle, and Max Memory Used under-reports

> _Note: this issue was identified against the code base at commit `688c9d6ce53680c716d43ea9ddbe59fdce9569c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDurableExecutionsByFunction

## Description
Seven net-new root causes in the lambda surface, grounded in 11 failing behavioral checks. Each cause is numbered; a fixer must close all seven before submitting.

Cause 1 of 7 — ListDurableExecutionsByFunction mutual-exclusion refusals carry emulator-authored message text (checks: lambda.durable-execution-list-by-name-and-status-together-rejected, lambda.durable-execution-list-by-name-under-a-qualifier-rejected).
AWS: Smithy: ListDurableExecutionsByFunction, GET /2025-12-01/functions/{FunctionName}/durable-executions, with DurableExecutionName (@httpQuery, @length 1-64), Statuses (@httpQuery, list @length 1-10) and Qualifier (@httpQuery, @length 1-128); modelled error InvalidParameterValueException (client, httpError 400). The model does not state the mutual-exclusion rule, so for the texts this is recorded behavior only: AWS refuses DurableExecutionName+Statuses with InvalidParameterValueException and the message "Cannot filter by DurableExecutionName and Statuses", and DurableExecutionName+Qualifier with InvalidParameterValueException and "Cannot filter by DurableExecutionName when both FunctionName and Qualifier are provided". Both messages are entirely fixed text — they name the API members, and carry no value from the request or from state.
Emulator: the error code and 400 status are right, but the messages are "Cannot filter by name and status" and "Cannot filter by name and qualifier".
Why: a client (or an operator) that matches or reads the refusal text sees a message that names no API member, so the rule that was violated cannot be identified from the response; message-text assertions in SDK integration suites fail.
Fix: the request validation of ListDurableExecutionsByFunction in the lambda operation handler (the mutual-exclusion checks that build the InvalidParameterValueException message).

Cause 2 of 7 — a resumed durable execution never leaves RUNNING, so nothing after the resume can be observed (checks: lambda.durable-resume-reason-over-1024-characters-rejected, lambda.pause-durable-execution-reason-past-1024-chars-rejected, lambda.resume-durable-execution-reason-past-1024-chars-rejected).
AWS: Smithy: PauseDurableExecution (POST /2025-12-01/durable-executions/{DurableExecutionArn}/pause, 202) and ResumeDurableExecution (POST .../resume, 202), each with Reason @length max 1024 (@sensitive) and errors InvalidParameterValueException (400) / ResourceConflictException (409). Recorded behavior: after a pause with an accepted Reason and a resume, the execution runs on and reaches a terminal status (SUCCEEDED), and GetDurableExecution then serves that terminal status with its result; an over-length Reason is refused without disturbing the execution.
Emulator: GetDurableExecution keeps answering 200 with Status 'RUNNING' for the whole wait — the recorded read shows DurableExecutionName/FunctionArn/InputPayload/StartTimestamp/DurableConfig present with Status 'RUNNING' and no terminal status or EndTimestamp — so each of the three checks gives up waiting ("gave up waiting for the resumed execution to finish/end"). The 1024-character Reason bound these checks exist to grade is never reached.
Why: a client that pauses and resumes a durable execution and then polls GetDurableExecution waits forever: the execution is parked permanently, its result is never served, and no Reason-length refusal behavior is reachable at all.
Fix: the durable-execution state machine behind PauseDurableExecution/ResumeDurableExecution (resuming must re-admit the parked execution so it runs to a terminal status). Related open issue 20261225T224215Z-lambda-3-causes-an-over-length-checkpoint-parentid.md names "a resumed durable execution never finishes" but does not carry these three checks' replay keys.

Cause 3 of 7 — a streamed response's first chunk does not reach the client before the handler finishes (checks: lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes, lambda.deep-lambda-runtime-truth-stream-error-after-first-chunk-rejected-in-trailer).
AWS: recorded behavior only: InvokeWithResponseStream delivers each write of a streamifyResponse handler to the caller as the handler makes it, before the handler returns; an error raised after the first chunk is reported in the response's trailing error frame while the chunks already written stay delivered.
Emulator: both checks are killed by the harness after 60 s with no verdict. Their handler writes chunk 1 and then blocks until the client acknowledges that chunk by tagging the function, so a response that is not delivered incrementally makes the handler block until its own deadline and the check never returns. Hypothesis: the response is buffered to completion before any byte is sent, so the acknowledgement handshake can never close.
Why: a client consuming InvokeWithResponseStream gets no incremental delivery and no trailing-error framing — streaming applications (progressive rendering, long-running generators) hang or see the whole payload at once.
Fix: the InvokeWithResponseStream data path in the lambda invoke handler (chunk forwarding and the trailing error frame). Related open issue 20261128T180000Z-lambda-response-streaming-is-buffered-to-completion-and-re-framed.md describes the same family but does not carry these checks' replay keys.

Cause 4 of 7 — an asynchronous (Event) invoke of a long-running handler never settles (check: lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion).
AWS: recorded behavior only: Invoke with InvocationType=Event answers 202 immediately and the handler then runs exactly once to completion (its REPORT/log line for that one request id appears), with no duplicate invocation.
Emulator: the check is killed by the harness after 60 s with no verdict. Hypothesis: the Event invoke is not completed off the request path (it blocks the caller, is retried, or the single completed run is never recorded), so the check's wait for exactly one completed run never resolves.
Why: callers relying on fire-and-forget asynchronous invocation cannot tell whether work ran, ran once, or ran at all.
Fix: the asynchronous (Event) invoke path in the lambda invoke handler and its completion/accounting.

Cause 5 of 7 — a layer published from S3 containing 6000 files is not served under /opt (check: lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt).
AWS: recorded behavior only: PublishLayerVersion with an S3-hosted zip of 6000 files mints a version whose whole content is mounted under /opt in the execution environment, so the handler can read every file.
Emulator: the check is killed by the harness after 60 s with no verdict. Hypothesis: the S3-sourced layer content is never fetched/expanded into the execution environment, so the handler's enumeration of /opt never answers.
Fix: layer content resolution from S3 and its materialisation under /opt in the lambda execution-environment path.

Cause 6 of 7 — the function recursion configuration Terminate does not stop a self-invocation chain (check: lambda.recursion-config-terminate-stops-a-self-invocation-chain).
AWS: recorded behavior only: with PutFunctionRecursionConfig RecursiveLoop=Terminate, a function that invokes itself is stopped by the service at approximately 16 recursive invocations, so a chain capped at 20 never completes end to end.
Emulator: the check is killed by the harness after 60 s with no verdict. Hypothesis: no recursion guardrail is applied, so the self-invocation chain runs on (or deadlocks) instead of being terminated.
Why: an accidental self-invocation loop is never cut off — the guardrail that exists to bound runaway cost and concurrency does nothing.
Fix: recursion detection/termination in the lambda invoke path, driven by the function's recursion configuration.

Cause 7 of 7 — the REPORT line's Max Memory Used under-reports the memory the handler actually held (check: lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected).
AWS: recorded behavior only: the invocation's REPORT line reports Max Memory Used at least as large as the resident allocation the handler is known to hold and no larger than the configured MemorySize, so a handler that pins N MiB inside a roomy MemorySize reports Max Memory Used in [N, MemorySize].
Emulator: for nodejs22.x the REPORT line reported a Max Memory Used below the allocation the handler holds (recorded run: '1521 MB' for a handler holding 1536 MiB under a 2048 MB MemorySize). The reported figure is an approximation that does not account for the handler's allocation, not a per-run clock or id difference: it is systematically below the floor.
Why: callers use Max Memory Used to size MemorySize and to detect memory pressure; an under-report hides out-of-memory risk and makes right-sizing advice wrong.
Fix: the memory accounting that produces the REPORT line in the lambda invoke/execution-environment path.

## Evidence
Cause 1: assert got == ("InvalidParameterValueException", "Cannot filter by DurableExecutionName and Statuses") -> AssertionError: filtering by name and status together answered ('InvalidParameterValueException', 'Cannot filter by name and status'); assert got == ("InvalidParameterValueException", "Cannot filter by DurableExecutionName when both FunctionName and Qualifier are provided") -> AssertionError: filtering by name under a qualifier answered ('InvalidParameterValueException', 'Cannot filter by name and qualifier').
Cause 2: AssertionError: gave up waiting for the resumed execution to end; last read None / AssertionError: gave up waiting for the resumed execution to finish; last read {... 'Status': 'RUNNING', 'DurableConfig': {'RetentionPeriodInDays': 1, 'ExecutionTimeout': 900} ...} (HTTP 200 on GetDurableExecution throughout).
Cause 3: both deep-lambda-runtime-truth-stream checks -> 'Error: Check timed out after 60.0s'; the handler blocks after writing chunk 1 until the client acknowledges that chunk, so nothing is delivered incrementally.
Cause 4: lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion -> 'Error: Check timed out after 60.0s'.
Cause 5: lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt -> 'Error: Check timed out after 60.0s'.
Cause 6: lambda.recursion-config-terminate-stops-a-self-invocation-chain -> 'Error: Check timed out after 60.0s'.
Cause 7: AssertionError: nodejs22.x: Max Memory Used '1521 MB' is not between 1536 and 2048 MB (assert match and mib <= int(match.group(1)) <= memory_mb).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1: start a durable execution, then call ListDurableExecutionsByFunction with FunctionName + DurableExecutionName + Statuses, and again with FunctionName + Qualifier=$LATEST + DurableExecutionName; read the error code and message.
3. Cause 2: start a durable execution that waits, PauseDurableExecution it, ResumeDurableExecution it, then poll GetDurableExecution for a terminal status.
4. Cause 3: create a Node.js streamifyResponse function that writes chunk 1 and blocks until the client tags the function, then call InvokeWithResponseStream and observe when the first chunk arrives.
5. Cause 4: Invoke a 35-second handler with InvocationType=Event and wait for exactly one completed run.
6. Cause 5: PublishLayerVersion from an S3 zip of 6000 files, attach it, and have the handler enumerate /opt.
7. Cause 6: PutFunctionRecursionConfig RecursiveLoop=Terminate on a function that invokes itself with a 20-deep cap, then invoke it.
8. Cause 7: on nodejs22.x with MemorySize 2048, hold ~1536 MiB in the handler and read Max Memory Used from the REPORT line.
