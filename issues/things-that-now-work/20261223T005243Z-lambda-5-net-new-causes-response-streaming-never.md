Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes lambda.deep-lambda-runtime-truth-stream-error-after-first-chunk-rejected-in-trailer lambda.recursion-config-terminate-stops-a-self-invocation-chain lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes|_stream#8|Timeout|resp = lam.invoke_with_response_stream(
Issue-Key: lambda.deep-lambda-runtime-truth-stream-error-after-first-chunk-rejected-in-trailer|_stream#8|Timeout|resp = lam.invoke_with_response_stream(
Issue-Key: lambda.recursion-config-terminate-stops-a-self-invocation-chain|_run_chain#10|Timeout|resp = lam.invoke(
Issue-Key: lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected|_assert_fits#5|AssertionError|assert match and mib <= int(match.group(1)) <= memory_mb, (
Issue-Key: lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion|run#20|Timeout|time.sleep(2)
Issue-Key: lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt|run#40|Timeout|resp = lam.invoke(FunctionName=name, Payload=b"{}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f837b5fb4f05511f5c5232286eaee7d79e22e997

# lambda: 5 net-new causes — response streaming never delivers a chunk before the handler returns, RecursiveLoop=Terminate is never enforced, REPORT reports 'Max Memory Used: 1 MB', an async 35 s invocation never completes, and a 6,000-entry S3 layer is never served under /opt

> _Note: this issue was identified against the code base at commit `f837b5fb4f05511f5c5232286eaee7d79e22e997`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeWithResponseStream, Invoke, PutFunctionRecursionConfig, PublishLayerVersion

## Description
Five net-new root causes in the lambda invoke/runtime surface, all grounded in failing behavioural checks that no open issue carries the replay key for. Each cause is numbered below with its own failing check ids.

=== Cause 1 of 5: a response-streaming invocation delivers no chunk to the client until the handler has returned ===
AWS: InvokeWithResponseStream (Smithy: POST /2021-11-15/functions/{FunctionName}/response-streaming-invocations; output member EventStream targets InvokeWithResponseStreamResponseEvent with @streaming, ResponseStreamContentType bound to the Content-Type header). The event stream is incremental: bytes a handler passes to awslambda.streamifyResponse's stream.write() are framed into PayloadChunk events and reach the caller WHILE the handler is still running, and a handler that throws after it has already written is reported in the terminal InvokeComplete event (ErrorCode/ErrorDetails) in the trailer, not by replacing the chunks already sent.
Emulator: both streaming checks are consumed by the whole 60 s harness budget and report 'Check timed out after 60.0s'. Each handler writes chunk 1 and then BLOCKS until the client acknowledges that chunk by tagging the function with the nonce the chunk carried; the client can only tag once it has actually received chunk 1. The handler therefore never observes the ack, blocks on its own 60 s deadline, and the check never reaches a verdict — the signature of the response being buffered to completion before anything is forwarded.
Why: a client that consumes a streamed reply incrementally (time-to-first-byte, progressive rendering, long-running generation) sees nothing at all until the handler finishes, and a failure raised after the first write is indistinguishable from a failure raised before it. Any causal handshake between the streaming handler and its caller deadlocks.
Fix: the InvokeWithResponseStream handler's event-stream serializer and the invoke path that feeds it — chunks must be framed and flushed as the runtime produces them, with the terminal InvokeComplete event carrying the error after the already-sent chunks. Related but NOT covering these checks: open issues 20261128T180000Z-lambda-response-streaming-is-buffered-to-completion-and-re-framed.md and 20261128T120000Z-lambda-invokewithresponsestream-answers-its-whole-event-stream-at-once.md — neither carries these two replay keys.
Traces: lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes, lambda.deep-lambda-runtime-truth-stream-error-after-first-chunk-rejected-in-trailer.

=== Cause 2 of 5: PutFunctionRecursionConfig RecursiveLoop=Terminate does not stop a self-invocation chain ===
AWS: PutFunctionRecursionConfig (Smithy: PUT /2024-08-31/functions/{FunctionName}/recursion-config; RecursiveLoop is @required, enum values Allow | Terminate). With Terminate, Lambda's recursive-loop guardrail stops a function that invokes itself after approximately 16 invocations in one request chain, and the invoke that is stopped fails with Invoke's modelled error RecursiveInvocationException — HTTP 400, error code 'RecursiveInvocationException', message 'Lambda has detected your function being invoked in a recursive loop with other Amazon Web Services resources and stopped your function's invocation.' (fixed text, no variable parts). With Allow the identical chain is not interrupted.
Emulator: the check is consumed by the whole 60 s budget and reports 'Check timed out after 60.0s'. Hypothesis: the Terminate setting is recorded by PutFunctionRecursionConfig/GetFunctionRecursionConfig but never consulted on Invoke, so no RecursiveInvocationException is ever raised and all three legs of the check (Allow, Terminate, Allow again) run full nested synchronous chains to their cap instead of the Terminate leg being cut short.
Why: the guardrail that exists to stop runaway recursive invocations is absent, so a client testing that its loop protection works gets a silent pass while an unbounded self-invocation chain runs; and code that catches RecursiveInvocationException never sees it.
Fix: the Invoke handler's recursion guard — the per-request-chain invocation counter and the refusal it raises — plus the state the recursion config is read from.
Traces: lambda.recursion-config-terminate-stops-a-self-invocation-chain.

=== Cause 3 of 5: the invocation REPORT line always reports 'Max Memory Used: 1 MB' ===
AWS: recorded behavior only (the REPORT line is not modelled). Every invocation emits a log line of the fixed form 'REPORT RequestId: <id>\tDuration: <n> ms\tBilled Duration: <n> ms\tMemory Size: <n> MB\tMax Memory Used: <n> MB' — the labels are fixed text and every number is taken from the invocation: Memory Size is the function's configured MemorySize and Max Memory Used is the peak memory the sandbox actually consumed, so a handler that allocates and touches N MiB reports a Max Memory Used at or above N and at or below the configured Memory Size.
Emulator: for a nodejs22.x function configured with a roomy MemorySize whose handler allocates and page-touches 1536 MiB, the REPORT line reports 'Max Memory Used: 1 MB' — AssertionError: "nodejs22.x: Max Memory Used '1 MB' is not between 1536 and 2048 MB". The value is a constant, not a measurement.
Why: a client cannot right-size a function, cannot tell a memory-hungry invocation from a cheap one, and cannot detect the approach to an out-of-memory condition — every invocation looks like it used 1 MB.
Fix: the invoke path's REPORT emitter — Max Memory Used must be the sandbox's measured peak for that invocation, not a placeholder.
Traces: lambda.nodejs-and-python-out-of-memory-after-memory-size-lowered-rejected.

=== Cause 4 of 5: an asynchronous (Event) invocation of a long-running handler never completes ===
AWS: Invoke with InvocationType=Event (Smithy: X-Amz-Invocation-Type header, enum InvocationType) is queued and answered immediately with HTTP 202 and an empty payload; Lambda then runs the handler once, to completion, up to the function's configured Timeout, and does not retry a successful invocation. A 35-second handler under a timeout above 35 s therefore runs exactly once and emits one REPORT and one handler log line for one request id.
Emulator: the check is consumed by the whole 60 s budget and reports 'Check timed out after 60.0s' — the single completed run (and its one 'run-marker <request-id> <tag>' log line) never becomes observable within the budget, so the once-to-completion contract reaches no verdict.
Why: a client using asynchronous invocation for work longer than a few seconds cannot tell whether its event ran, ran once, or ran at all; retry/duplicate-suppression behaviour built on the at-least-once contract cannot be exercised.
Fix: the async (Event) invoke queue and its worker — a queued invocation must be driven to completion independently of the caller's connection, and its REPORT and handler output must be delivered to the function's log stream.
Traces: lambda.async-event-invoke-of-35-second-handler-runs-it-once-to-completion.

=== Cause 5 of 5: a layer published from S3 with 6,000 entries is never served whole under /opt ===
AWS: PublishLayerVersion accepts Content as {S3Bucket, S3Key} and mints a version whose Content.CodeSize and Content.CodeSha256 describe the uploaded archive byte-for-byte; when that layer version is attached to a function, the entire archive is extracted under /opt, so every one of its 6,000 files, their paths and their bytes (including an 8 MiB stored blob) are readable by the handler and a node_modules module in it resolves.
Emulator: the check is consumed by the whole 60 s budget and reports 'Check timed out after 60.0s' — the publish/attach/invoke sequence never reaches the point where the handler can report the file count, byte total, path-tree digest and blob digest it found under /opt.
Why: a function whose dependencies arrive as a wide layer cannot be verified to actually have them; a client gets no signal distinguishing 'layer served whole' from 'layer served partially or not at all'. Related but NOT covering this check: open issue 20261118T101500Z-lambda-a-layers-native-file-is-not-loaded-or-run-and-a-large.md.
Fix: the layer-content path — S3-sourced layer ingestion in the PublishLayerVersion handler and the /opt mount the invoke path builds from attached layer versions.
Traces: lambda.layer-from-s3-with-6000-files-is-served-whole-under-opt.

## Evidence
Cause 1 — expected: the client receives chunk 1 (and can acknowledge it by tagging the function) while the handler is still blocked, so chunk 2 reports acked=true and a post-write throw surfaces in the terminal InvokeComplete event. Actual: 'Error: Check timed out after 60.0s' for both lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes and lambda.deep-lambda-runtime-truth-stream-error-after-first-chunk-rejected-in-trailer — the handler's 60 s ack wait never resolves, which is only possible if nothing is forwarded until the handler returns.

Cause 2 — expected: with RecursiveLoop=Terminate the self-invocation chain stops at a depth below the 20-deep cap and at or above 8, with stopped_by == 'RecursiveInvocationException' (HTTP 400, code RecursiveInvocationException, message 'Lambda has detected your function being invoked in a recursive loop with other Amazon Web Services resources and stopped your function's invocation.'), while the Allow legs before and after reach depth 20. Actual: 'Error: Check timed out after 60.0s' — no refusal is ever raised.

Cause 3 — expected: REPORT ... Max Memory Used: <peak> MB, with 1536 <= peak <= 2048 for a handler that allocated and touched 1536 MiB. Actual: AssertionError at check_lambda_nodejs_and_python_out_of_memory_after_memory_size_lowered_rejected.py line 198: "nodejs22.x: Max Memory Used '1 MB' is not between 1536 and 2048 MB".

Cause 4 — expected: Invoke(InvocationType='Event') answers 202 at once and the 35-second handler then runs exactly once, leaving one 'run-marker <request-id> <tag>' line and one REPORT for that request id. Actual: 'Error: Check timed out after 60.0s'.

Cause 5 — expected: PublishLayerVersion from S3 reports Content.CodeSize == len(archive) and Content.CodeSha256 == the archive's base64 SHA-256, and the attached layer's 6,000 files, their byte total, their path/content digest and the 8 MiB blob's size and SHA-256 are all readable by the handler under /opt. Actual: 'Error: Check timed out after 60.0s'.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Cause 1: create a nodejs function whose handler is wrapped in awslambda.streamifyResponse, writes one JSON chunk, then polls ListTags on its own ARN until the caller tags it with the nonce from that chunk; call InvokeWithResponseStream and, as soon as the first PayloadChunk arrives, TagResource the function with that nonce. Observe the handler never sees the tag. Repeat with the handler throwing after its second write and observe the error is not reported in the terminal InvokeComplete event.
3. Cause 2: create a function that synchronously invokes itself with depth+1 up to a cap of 20; PutFunctionRecursionConfig(RecursiveLoop='Allow') and run the chain (reaches depth 20), then PutFunctionRecursionConfig(RecursiveLoop='Terminate') and run the identical chain. Observe it is not stopped with RecursiveInvocationException.
4. Cause 3: create a nodejs22.x function with a MemorySize of 2048, whose handler allocates and page-touches 1536 MiB; Invoke it and read the REPORT line from its log group. Observe 'Max Memory Used: 1 MB'.
5. Cause 4: create a python function whose handler sleeps 35 s, prints 'run-marker <request id> <tag>' and returns; Invoke it with InvocationType='Event' and poll the log group for that marker and the matching REPORT.
6. Cause 5: build a zip holding 6,000 small files under <pkg>/ plus an 8 MiB stored blob, PutObject it to S3, PublishLayerVersion with Content={S3Bucket,S3Key}, attach the version to a nodejs22.x function and Invoke a handler that requires the module and walks /opt/nodejs/node_modules reporting the file count, byte total and digests.
