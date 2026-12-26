Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.delete-durable-execution-of-running-execution-rejected lambda.durable-delete-of-a-running-execution-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.delete-durable-execution-of-running-execution-rejected|run#25|AssertionError|assert reused["DurableExecutionArn"] == arn, "the reused name minted a different execution ARN"
Issue-Key: lambda.durable-delete-of-a-running-execution-rejected|_status#19|AssertionError|raise AssertionError(f"execution ended {got['Status']!r} while awaiting {wanted!r}: "
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: daa740bdbd6ec1c9e3ead6139ca0e68714e779b3

# lambda durable executions: 2 net-new causes — a deleted execution name does not mint its own handle again on reuse, and SendDurableExecutionCallbackSuccess's Result never reaches the waiting handler

> _Note: this issue was identified against the code base at commit `daa740bdbd6ec1c9e3ead6139ca0e68714e779b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendDurableExecutionCallbackSuccess

## Description
Two net-new root causes in the durable-execution surface, both grounded in failing checks of the `lambda` service that the replay report does not mark ALREADY FILED or OWNED. Neither is covered by the open durable issues: 20261130T120000Z-lambda-durable-callback-plane-chained-invoke-child-handle-and-undisclosed-refusal-wordings.md covers the callback FAILURE sentence, the after-stop callback and the chained child's handle; 20261217T065200Z-lambda-durable-executions-6-causes-every-delete-get.md covers the delete/get/pause/resume refusal WORDINGS and list filters; 20261213T014831Z-lambda-durable-execution-8-net-new-causes-the.md covers the handler's own checkpoint token and CALLBACK updates. The two causes below are the delivery of a callback's Result payload and the identity of a re-used execution name, which none of those name.

Cause 1 of 2: a durable execution name freed by DeleteDurableExecution does not mint the same handle when it is re-used.
AWS: recorded behavior only (the model states the shape of the handle, not its derivation). Smithy: `Invoke` carries `DurableExecutionName` in header `X-Amz-Durable-Execution-Name` (@length min 1 max 64, @pattern `^[a-zA-Z0-9-_]+$`) and answers `DurableExecutionArn` in header `X-Amz-Durable-Execution-Arn` (@length min 1 max 1024, @pattern `^arn:([a-zA-Z0-9-]+):lambda:([a-zA-Z0-9-]+):(\d{12}):function:([a-zA-Z0-9_-]+):(\$LATEST(?:\.PUBLISHED)?|[0-9]+)/durable-execution/([a-zA-Z0-9_-]+)/([a-zA-Z0-9_-]+)$`); `DeleteDurableExecution` is `DELETE /2025-12-01/durable-executions/{DurableExecutionArn}` answering 202 with a required `DeletionRequestTimestamp`. The recording shows that the handle is DETERMINED by the request — partition, region, account, function name, qualifier and the `DurableExecutionName` — and carries no per-start unique component: after the execution is stopped, deleted, and the deletion has finished (GetDurableExecutionHistory then refuses `ResourceNotFoundException` / `Durable Execution does not exist`), a fresh `Invoke` of the same FunctionName at the same Qualifier with the SAME `DurableExecutionName` answers 202 with a `DurableExecutionArn` byte-identical to the deleted execution's, and that new execution has exactly one `ExecutionStarted` event carrying its own `Input.Payload`.
Emulator: the re-used name is accepted (202) but answers a DIFFERENT `DurableExecutionArn`, so the handle the caller already holds for that name no longer addresses the new run. The replay fails on `assert reused["DurableExecutionArn"] == arn` with `AssertionError: the reused name minted a different execution ARN`.
Why: the durable-execution handle is the only name a client has for a run it started asynchronously; AWS lets a caller address an execution purely from (function, qualifier, execution name), which is what makes the name a de-duplication key and what `DurableExecutionAlreadyStartedException` is defined against. A client that re-uses a freed name and then reads history, stops, pauses or deletes by the handle it computed addresses nothing, and every read keyed on the stored handle answers `ResourceNotFoundException` for a run that is in fact live.
Fix: the handle minted when a durable execution is registered, in the `Invoke` handler and the durable-execution state it registers into — the last two ARN segments must be derived from the request's function/qualifier and `DurableExecutionName`, not from a per-start identifier.
Traces: lambda.delete-durable-execution-of-running-execution-rejected (the refusal of the delete while RUNNING, the retained history and the accepted delete after STOP all pass; only the re-used name's handle diverges).

Cause 2 of 2: SendDurableExecutionCallbackSuccess resumes the execution but delivers an empty payload instead of its Result.
AWS: Smithy: `SendDurableExecutionCallbackSuccess` is `POST /2025-12-01/durable-execution-callbacks/{CallbackId}/succeed`; `CallbackId` is an @httpLabel (@required, @length min 1 max 1024, @pattern `^[A-Za-z0-9+/]+={0,2}$`) and `Result` is the @httpPayload blob (@length min 0 max 1048576, @sensitive); the output is empty and modelled errors are `CallbackTimeoutException`, `InvalidParameterValueException`, `ResourceNotFoundException`, the four KMS errors, `ServiceException` and `TooManyRequestsException`. Recorded behavior: the `Result` bytes are handed to the handler's parked `wait_for_callback` VERBATIM — completing the callback identified by `CallbackStartedDetails$CallbackId` with `Result=b'"kept"'` makes the run return `{"tag": "live", "answer": "kept"}` and `GetDurableExecution` reads `Status: SUCCEEDED` with that document as `Result`.
Emulator: the call is accepted and the execution is resumed, but the waiting handler receives an EMPTY payload rather than the `Result` blob, so the guest's own parse of it raises and the run ends `FAILED` with `Error` `{"ErrorType": "JSONDecodeError", "ErrorMessage": "Expecting value: line 1 column 1 (char 0)"}` — the message a JSON parse of an empty string produces — instead of reaching `SUCCEEDED`. The `ErrorType`/`ErrorMessage` quoted here are the GUEST's exception for an empty input, not an AWS error code: the requirement is that no error is recorded at all, because the payload must not be empty.
Why: every durable workflow that parks on a callback and is resumed by a result — the whole point of `wait_for_callback` — loses the result. A client that signals success with a payload sees the execution fail with a parse error it did not cause, `GetDurableExecution$Result` never carries the handler's return value, and the subsequent accepted `DeleteDurableExecution` of a SUCCEEDED execution is never reached.
Fix: the durable callback state that resumes a parked wait and the guest SDK's wait seam — the `Result` blob recorded by `SendDurableExecutionCallbackSuccess` must be the value returned to the parked `wait_for_callback`, unchanged and un-emptied.
Traces: lambda.durable-delete-of-a-running-execution-rejected (the `ResourceConflictException` refusal of the delete while the execution waits, and the retained `CallbackStartedDetails` history, both pass; the execution then fails instead of succeeding once the callback is signalled).

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout.

Cause 1 — [mismatch] lambda.delete-durable-execution-of-running-execution-rejected:
```
File "check_lambda_delete_durable_execution_of_running_execution_rejected.py", line 259, in run
    assert reused["DurableExecutionArn"] == arn, "the reused name minted a different execution ARN"
AssertionError: the reused name minted a different execution ARN
```
Expected: Invoke(FunctionName=fn, Qualifier="$LATEST", InvocationType="Event", DurableExecutionName=<the deleted run's name>) answers 202 with the SAME DurableExecutionArn as the deleted execution.
Actual: 202 with a different DurableExecutionArn.
Earlier assertions in the same check pass, so they are the fixed requirements this cause sits behind: the delete of a RUNNING execution is refused ("ResourceConflictException", "Durable Execution is not in a terminal state and cannot be deleted."), the execution still reads RUNNING and keeps its CallbackStarted history, the delete after STOP answers a DeletionRequestTimestamp, and both the history read and a second delete of the gone execution answer ("ResourceNotFoundException", "Durable Execution does not exist").

Cause 2 — [mismatch] lambda.durable-delete-of-a-running-execution-rejected:
```
File "check_lambda_durable_delete_of_a_running_execution_rejected.py", line 268, in run
    done = _status(lam, arn, "SUCCEEDED")
AssertionError: execution ended 'FAILED' while awaiting 'SUCCEEDED':
  {'ErrorMessage': 'Expecting value: line 1 column 1 (char 0)', 'ErrorType': 'JSONDecodeError'}
```
Expected: after `send-durable-execution-callback-success --callback-id <CallbackStartedDetails.CallbackId> --result '"kept"'`, GetDurableExecution reads Status SUCCEEDED and Result {"tag": "live", "answer": "kept"}.
Actual: Status FAILED, with the guest's own parse error for an EMPTY payload, i.e. the Result blob did not reach the parked wait_for_callback.
The refusal that the check is named for passes: DeleteDurableExecution on the execution still waiting on its callback is refused, the execution still reads RUNNING and its history still holds CallbackStartedDetails.

## Steps to Reproduce
Both reproduce against a durable Python function (`@durable_execution` handler) invoked asynchronously with a `DurableExecutionName`.

Cause 1:
1. `aws lambda invoke --function-name <fn> --qualifier '$LATEST' --invocation-type Event --cli-binary-format raw-in-base64-out --payload '{"order":"C-9"}'` with header `X-Amz-Durable-Execution-Name: <name>`; record the returned `DurableExecutionArn` as ARN1.
2. Wait for `CallbackStarted` in `get-durable-execution-history`, then `stop-durable-execution --durable-execution-arn ARN1` and wait for Status STOPPED.
3. `delete-durable-execution --durable-execution-arn ARN1`; poll until `get-durable-execution-history` refuses `ResourceNotFoundException`.
4. Invoke again with the SAME `<name>` and a different payload. Compare the answered `DurableExecutionArn` to ARN1 — AWS returns ARN1; the emulator returns a different handle.

Cause 2:
1. Invoke the function asynchronously with a `DurableExecutionName`; the handler parks on `context.wait_for_callback(..., name="gate")` and returns `{"tag": event["tag"], "answer": json.loads(answer)}`.
2. Read `get-durable-execution-history` for `CallbackStartedDetails.CallbackId`.
3. `aws lambda send-durable-execution-callback-success --callback-id <CallbackId> --result '"kept"'` (the `Result` httpPayload blob).
4. Poll `get-durable-execution` — AWS reports SUCCEEDED with Result `{"tag":"live","answer":"kept"}`; the emulator reports FAILED with ErrorType `JSONDecodeError` because the handler was resumed with an empty payload.
