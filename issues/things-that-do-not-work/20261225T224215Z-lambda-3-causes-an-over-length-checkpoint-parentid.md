Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.checkpoint-durable-execution-parent-id-over-length-rejected lambda.resume-durable-execution-name-past-64-chars-rejected lambda.provisioned-concurrency-invocation-reports-no-init-duration
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.checkpoint-durable-execution-parent-id-over-length-rejected|run#19|AssertionError|assert seen.get("over") == ["ValidationException", expected], (
Issue-Key: lambda.resume-durable-execution-name-past-64-chars-rejected|_poll#26|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Key: lambda.provisioned-concurrency-invocation-reports-no-init-duration|_invoke_tail#6|Timeout|resp = lam.invoke(FunctionName=target, LogType="Tail", Payload=b"{}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f758111bfb83c70845fab9a93f537c64bcee5c35

# lambda: 3 causes — an over-length checkpoint ParentId is not refused ValidationException, a resumed durable execution never finishes, and a READY provisioned-concurrency Invoke never answers

> _Note: this issue was identified against the code base at commit `f758111bfb83c70845fab9a93f537c64bcee5c35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckpointDurableExecution

## Description
Three net-new causes, all in the Lambda service.

Cause 1 of 3: CheckpointDurableExecution does not refuse an over-length Updates[].ParentId, and the refusal is not observable to the handler that made the call.
AWS: Smithy: CheckpointDurableExecution input member Updates targets OperationUpdates -> OperationUpdate; OperationUpdate.ParentId targets OperationId with @length min 1 max 64 and @pattern ^[a-zA-Z0-9-_]+$. A value one character past that maximum is a constraint violation, refused before any operation is recorded. Recorded behavior for the refusal: code ValidationException, message "1 validation error detected: Value '<the value>' at 'updates.<zero-based index>.member.parentId' failed to satisfy constraint: Member must have length less than or equal to 64" — the fixed text is "<n> validation error detected: Value '" / "' at '" / "' failed to satisfy constraint: Member must have length less than or equal to ", and the variable parts are the rejected value, the member path built from the request's list index, and the modeled maximum (64). The same call with a 64-character ParentId is accepted and the child operation is recorded with that ParentId.
Emulator: the in-handler call with a 65-character ParentId produced neither the refusal nor a recorded acceptance: the check's own probe for the outcome read None. Hypothesis: the handler reports its outcome through its return value and the emulator's Invoke answers the durable handler's {"Status", "Result"} envelope verbatim rather than the execution's Result, so the dictionary the caller parses has no key for the probe; which would also mean an over-length ParentId that IS silently accepted would be invisible. Either way, the modeled 64-character ceiling on ParentId is not demonstrably enforced and the ValidationException sentence above is not produced.
Why: a durable handler that builds a child operation id from caller data relies on the service refusing an id past 64 characters with a ValidationException it can catch and classify; here it gets no refusal to catch, and an over-long parent id can end up in the execution history (or the whole checkpoint silently differ) with no error at all.
Fix: CheckpointDurableExecution's input validation (the per-member length/pattern enforcement over Updates[].ParentId, which must run before any operation update is applied) and the Invoke path for durable functions, which must answer the execution's Result rather than the handler's durable envelope.
Traces: lambda.checkpoint-durable-execution-parent-id-over-length-rejected.

Cause 2 of 3: ResumeDurableExecution is accepted on a PAUSED execution but the execution never finishes — it reads RUNNING forever.
AWS: Smithy: ResumeDurableExecution (POST /2025-12-01/durable-executions/{DurableExecutionArn}/resume, success 202) resumes a PAUSED execution; the execution then continues from where it parked, and an execution whose handler only waits a fixed duration and returns reaches a terminal Status of SUCCEEDED with Result carrying the handler's return value, and its history carries exactly one ExecutionPaused and one ExecutionResumed event.
Emulator: the two refusal legs ahead of it are right — a well-formed-but-unknown 64-character execution name answers ResourceNotFoundException "Durable Execution does not exist", a 65-character one answers InvalidParameterValueException "Invalid durable execution arn: '<arn>'" (that name length is past the ARN @pattern's execution-name segment), and the execution still reads PAUSED after both. The accepted ResumeDurableExecution on the execution's own ARN then moves it to RUNNING and it stays RUNNING: GetDurableExecution still reports Status 'RUNNING' after the whole wait, for a handler whose only durable step is a 25-second wait. The execution never reaches SUCCEEDED, so neither its Result nor its ExecutionPaused/ExecutionResumed history can be read.
Why: a client that pauses and resumes a durable execution never observes it complete — every resume-then-await workflow hangs, and the resumed execution occupies its retention window as RUNNING until its ExecutionTimeout.
Fix: the durable-execution scheduler/state machine behind ResumeDurableExecution — the transition out of PAUSED must re-arm the parked wait and let the execution run to a terminal status. Related open issue 20261217T065200Z-lambda-durable-executions-8-causes-waits-never-park.md describes waits that never park; it does not carry this check's replay key and does not cover the resume path.
Traces: lambda.resume-durable-execution-name-past-64-chars-rejected.

Cause 3 of 3: an Invoke of a version whose provisioned concurrency reports READY never answers.
AWS: Smithy: PutProvisionedConcurrencyConfig (PUT /2019-09-30/functions/{FunctionName}/provisioned-concurrency, success 202) reports Status from ProvisionedConcurrencyStatusEnum (IN_PROGRESS | READY | FAILED) with AllocatedProvisionedConcurrentExecutions and AvailableProvisionedConcurrentExecutions. Recorded behavior: once the allocation reads READY with capacity available, an Invoke of that qualifier is served by a standing environment and answers at once; its LogType='Tail' tail carries exactly one REPORT line with no 'Init Duration' field and a separate INIT_REPORT line that does carry Init Duration, while a first-ever $LATEST invocation's REPORT does carry Init Duration and a warm reuse does not.
Emulator: the check does not complete at all — 'Check timed out after 60.0s'. Nothing of the REPORT/INIT_REPORT accounting is read, because the call under test does not answer inside the caller's wait.
Why: every caller of a provisioned-concurrency-backed qualifier blocks instead of being served, which is the opposite of what provisioned concurrency is for.
Note: open issue 20261119T010000Z-lambda-4-causes-of-the-parent-report-remain-provisioned-concurrency-never-answers-the-node-exit-envelope-the-heap-off-heap-split-and-the-absent-ruby-runtime.md names this same check id in its Issue-Trace-Ids and describes the same symptom as its Cause 1, but its recorded Issue-Key is the FunctionError assertion the check used to fail on, so the replay no longer binds this failure to it and it was not reported as owned; it is re-filed here so it is not recorded as working. A fixer closing that issue's Cause 1 closes this one.
Fix: the Invoke admission path for a qualifier with a READY provisioned allocation — a standing, initialised environment must not be charged against the in-flight run envelope whose wait is longer than a caller's deadline.
Traces: lambda.provisioned-concurrency-invocation-reports-no-init-duration.

## Evidence
Cause 1 — lambda.checkpoint-durable-execution-parent-id-over-length-rejected:
    expected = ("1 validation error detected: Value '<65 x o>' at 'updates.1.member.parentId' failed to "
                "satisfy constraint: Member must have length less than or equal to 64")
    assert seen.get("over") == ["ValidationException", expected]
Actual, as the replay reports it:
    AssertionError: a 65-character ParentId was answered None
(the handler records either ["accepted", ""] or [code, message] for that call, so None means neither reached the caller).
Fixed text vs. values: "<n> validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to " are fixed; the rejected value, the member path 'updates.<index>.member.parentId' (index from the request's Updates list) and the limit 64 (the model's @length max on OperationId) are the variable parts.

Cause 2 — lambda.resume-durable-execution-name-past-64-chars-rejected:
    lam.resume_durable_execution(DurableExecutionArn=arn)
    final = _poll(..., lambda d: d["Status"] not in ("RUNNING", "PAUSING", "PAUSED"), 240, "the resumed execution to finish")
Actual:
    AssertionError: gave up waiting for the resumed execution to finish; last read {... 'Status': 'RUNNING', 'DurableConfig': {'RetentionPeriodInDays': 1, 'ExecutionTimeout': 900}, ...}
Expected: Status 'SUCCEEDED' with Result == the handler's return value, and a history containing exactly one ExecutionPaused and one ExecutionResumed. The two refusal legs ahead of it passed: ('ResourceNotFoundException', 'Durable Execution does not exist') at a 64-character execution name and ('InvalidParameterValueException', "Invalid durable execution arn: '<arn>'") at 65.

Cause 3 — lambda.provisioned-concurrency-invocation-reports-no-init-duration:
    Error: Check timed out after 60.0s
The blocked call is lam.invoke(FunctionName='<fn>:<version>', LogType='Tail', Payload=b'{}') after get_provisioned_concurrency_config reports Status READY; expected is one REPORT line without 'Init Duration' plus an INIT_REPORT line with it.

## Steps to Reproduce
Cause 1:
1. CreateFunction(Runtime='python3.13', DurableConfig={'ExecutionTimeout':120,'RetentionPeriodInDays':1}) with a handler that, inside the execution, calls CheckpointDurableExecution with Updates=[{'Id':'inner-over','ParentId':'o'*65,'Type':'STEP','Action':'START','Name':'over'}] and reports the outcome in its return value.
2. PublishVersion, then Invoke the version. Read the response payload: the outcome of that checkpoint is not reported, and no ValidationException naming 'updates.0.member.parentId' is observable. A 64-character ParentId in the same shape must be accepted and recorded.

Cause 2:
1. CreateFunction(Runtime='python3.13', DurableConfig={'ExecutionTimeout':900,'RetentionPeriodInDays':1}) with a handler that performs a 25-second durable wait and returns its input.
2. Invoke(InvocationType='Event', DurableExecutionName=<name>) and wait for Status RUNNING.
3. PauseDurableExecution, wait for Status PAUSED.
4. ResumeDurableExecution(DurableExecutionArn=<the execution's own ARN>) and poll GetDurableExecution: it reads RUNNING indefinitely and never reaches SUCCEEDED.

Cause 3:
1. CreateFunction(Runtime='python3.12', MemorySize=512) with a slow module scope; Invoke(LogType='Tail') once on $LATEST (REPORT carries Init Duration).
2. PublishVersion, PutProvisionedConcurrencyConfig(Qualifier=<version>, ProvisionedConcurrentExecutions=1), poll GetProvisionedConcurrencyConfig until Status READY.
3. Invoke(FunctionName='<fn>:<version>', LogType='Tail') — the call does not answer.
