Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-execution-state-read-by-holder-of-live-token lambda.checkpoint-repeated-client-token-has-one-effect lambda.durable-wait-cancel-checkpoint-records-wait-cancelled lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error lambda.checkpoint-durable-execution-malformed-token-rejected lambda.durable-checkpoint-after-execution-failed-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-execution-state-read-by-holder-of-live-token|run#47|AssertionError|assert json.loads(described["Result"]) == json.loads(reply), (
Issue-Key: lambda.checkpoint-repeated-client-token-has-one-effect|run#15|KeyError|assert summary["first_error"] is None, f"first checkpoint refused: {summary['first_error']!r}"
Issue-Key: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled|run#13|AssertionError|assert result == {"order": order, "hold": "CANCELLED"}, (
Issue-Key: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error|run#18|AssertionError|assert report == {"step": "FAILED", "after_start": "STARTED", "after_cancel": "CANCELLED"}, (
Issue-Key: lambda.checkpoint-durable-execution-malformed-token-rejected|run#17|AssertionError|assert report.get("accepted") is True, (
Issue-Key: lambda.durable-checkpoint-after-execution-failed-rejected|run#14|KeyError|assert (ended["Status"], ended["Error"]["ErrorType"], ended["Error"]["ErrorMessage"]) == (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 83c63d38d6e357ff996ee1786479198009402302

# lambda durable executions: 3 causes — GetDurableExecution.Result and a durable Invoke's payload are a {Status,Result} envelope instead of the handler's output, and a FAILED execution carries no Error object

> _Note: this issue was identified against the code base at commit `83c63d38d6e357ff996ee1786479198009402302`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDurableExecution

## Description
THREE net-new root causes in the durable-execution result/outcome surface, reached by six failing checks that the replay report marked neither ALREADY FILED nor OWNED. The open durable-execution issues 20261217T065200Z-lambda-durable-executions-8-causes-waits-never-park.md, 20261227T035416Z-lambda-durable-executions-8-net-new-causes-two.md, 20261227T170729Z-lambda-7-net-new-causes-listdurableexecutionsbyfunction-mutual-exclusion.md and 20261225T224215Z-lambda-3-causes-an-over-length-checkpoint-parentid.md describe neighbouring defects (waits never parking, reworded refusals) but carry none of these replay keys, so these causes are filed here. In all six checks the durable machinery itself worked — the function was created with DurableConfig, the execution started and reached SUCCEEDED/FAILED, checkpoints were accepted and the history recorded steps — and the divergence is purely in how the execution's OUTCOME is reported.

Cause 1 of 3 — GetDurableExecution.Result is a two-member {"Status","Result"} envelope, not the payload the handler returned.
AWS: Smithy (com.amazonaws.lambda): GetDurableExecution (GET /2025-12-01/durable-executions/{DurableExecutionArn}) output member Result targets OutputPayload — a @sensitive string, @length min 0 max 6291456 — and the response already carries the execution's state in its own required Status member (ExecutionStatus enum) plus a separate Error member (ErrorObject). Result is the output payload of the execution: the bytes the durable handler returned, so json.loads(Result) is the handler's own object.
Emulator: Result is a JSON document of exactly two members — Status, duplicating the response's Status, and Result, holding the handler's payload as an embedded JSON *string* — i.e. the handler's object is one level deeper and string-encoded. Shape observed: {"Status": "SUCCEEDED", "Result": "{\"order\": \"<execution name>\", \"accepted\": true}"}. The fixed text is the two member names Status and Result; the status value, and everything inside the inner string, come from the execution's state and the handler's return value.
Why: Result is the only place a caller can read what a durable execution produced. A client that parses Result gets a wrapper with no business fields — every key the handler returned is missing at the top level, and a client that does find them must double-decode a string that AWS never sends. Any step that branches on the returned document (an orchestration reading an order id, a status field, a cancelled/failed marker) takes the wrong branch or crashes on a KeyError.
Fix: the durable-execution state (where an invocation's return value is recorded as the execution Result) and the GetDurableExecution handler's serializer — store and serve the handler's returned payload verbatim as Result, and report the execution's state only through the response's Status member.
Traces: lambda.durable-execution-state-read-by-holder-of-live-token, lambda.checkpoint-repeated-client-token-has-one-effect, lambda.durable-wait-cancel-checkpoint-records-wait-cancelled, lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error.

Cause 2 of 3 — the response payload of a RequestResponse Invoke of a durable function is the same envelope instead of the handler's return value.
AWS: recorded behavior only (Invoke's response body is the handler's returned JSON, unwrapped; the durable execution is identified out-of-band through the response's DurableExecutionArn). A handler that returns {"issued_token": "<token>", "accepted": true} is answered with exactly that object, StatusCode 200 and no FunctionError.
Emulator: StatusCode 200 and no FunctionError, but the body is {"Status": "SUCCEEDED", "Result": "<the handler's JSON as a string>"} — the same wrapper as Cause 1, so every key the handler returned reads as absent.
Why: a synchronous caller of a durable function receives none of the fields its handler returned; it must know to unwrap a member AWS does not send, and code that reads a field directly sees None.
Fix: the Invoke handler's response path for durable functions — return the handler's payload as the response body and keep the execution's status out of it.
Traces: lambda.checkpoint-durable-execution-malformed-token-rejected.

Cause 3 of 3 — a durable execution that ended FAILED carries no Error object.
AWS: Smithy: GetDurableExecution output member Error targets ErrorObject, a structure of ErrorMessage, ErrorType, ErrorData (all @sensitive) and StackTrace (list). An execution whose handler failed it reads Status=FAILED with Error populated — ErrorType and ErrorMessage being the type and message the failure was raised with, and ErrorData the machine-readable payload supplied with it.
Emulator: the GetDurableExecution response for the ended execution has no Error member at all — reading it raises KeyError: 'Error' — so the failure's type, message and data are unobtainable.
Why: Error is the only machine-readable statement of why a durable execution failed. Without it a client cannot distinguish a business failure from an infrastructure one, cannot retry selectively, and cannot surface the failure reason; combined with Cause 1 a failed execution reports neither a usable Result nor an Error.
Fix: the durable-execution state and the GetDurableExecution serializer — record the failure's ErrorType/ErrorMessage/ErrorData (and StackTrace when present) on the execution and emit them in the Error member whenever the execution is in a failed state.
Traces: lambda.durable-checkpoint-after-execution-failed-rejected.

## Evidence
Cause 1 — lambda.durable-execution-state-read-by-holder-of-live-token [mismatch]: after the execution reached SUCCEEDED, `described = lam.get_durable_execution(DurableExecutionArn=arn, IncludeExecutionData=True)` then `assert json.loads(described["Result"]) == json.loads(reply)` failed with: AssertionError: the execution result is not the answer the handler returned: '{"Status": "SUCCEEDED", "Result": "{\\"order\\": \\"ledger-b2151b073bf2\\", \\"accepted\\": true}"}'. Expected Result to parse to the handler's reply {"order": "<execution name>", "accepted": true}. Everything before it passed: the 202 Event invoke, the DurableExecutionArn shape, GetDurableExecutionState with the live token (one EXECUTION operation, STARTED, InputPayload equal to the invoke payload), the accepted checkpoint, and MaxItems=1/NextMarker paging of the two operations.
Same cause, lambda.durable-wait-cancel-checkpoint-records-wait-cancelled [mismatch]: `result = json.loads(detail["Result"])`; AssertionError: the handler saw {'Status': 'SUCCEEDED', 'Result': '{"order": "ord-2502bc54d57f", "hold": "CANCELLED"}'}; expected its order back and the wait reported CANCELLED — i.e. the expected object is exactly the inner string.
Same cause, lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error [mismatch]: AssertionError: the step should read FAILED and the wait STARTED then CANCELLED, got {'Status': 'SUCCEEDED', 'Result': '{"step": "FAILED", "after_start": "STARTED", "after_cancel": "CANCELLED"}'}.
Same cause, lambda.checkpoint-repeated-client-token-has-one-effect [error]: `summary = json.loads(done["Result"])` then `summary["first_error"]` raised KeyError: 'first_error' — the envelope has only Status and Result, so none of the handler's keys exist at the top level.
Cause 2 — lambda.checkpoint-durable-execution-malformed-token-rejected [mismatch]: a RequestResponse `lam.invoke(FunctionName=fn, Qualifier=version, Payload=b"{}")` answered StatusCode 200 with no FunctionError, but `report.get("accepted")` was absent: AssertionError: a checkpoint with the token Lambda issued to the handler was refused: {'Status': 'SUCCEEDED', 'Result': '{"issued_token": "k9jgjDnoSMWl1M3rL9FTKA==", "accepted": true}'} — the check even re-parses a string payload once, so the failure is the extra envelope, not the encoding.
Cause 3 — lambda.durable-checkpoint-after-execution-failed-rejected [error]: `ended = get_durable_execution(arn)` polled to a terminal status, then `assert (ended["Status"], ended["Error"]["ErrorType"], ended["Error"]["ErrorMessage"]) == ("FAILED", "PackingHalted", "label printer offline")` raised KeyError: 'Error'. The check then needs Error.ErrorData (a JSON report carrying the handler's last checkpoint token) to drive the rest of the scenario, so the absent member blocks it entirely.

## Steps to Reproduce
1. Create an execution role with AWSLambdaBasicDurableExecutionRolePolicy and CreateFunction with DurableConfig={"ExecutionTimeout": 120, "RetentionPeriodInDays": 1}, a handler that returns a JSON object of its own (e.g. {"order": "<id>", "accepted": true}); wait for State=Active.
2. Cause 2: Invoke it RequestResponse. The response body is {"Status": "SUCCEEDED", "Result": "<handler JSON as a string>"}; AWS answers the handler's object itself.
3. Cause 1: Invoke it with InvocationType=Event and DurableExecutionName=<name> (202 + DurableExecutionArn), poll GetDurableExecution until Status is terminal, then read Result with IncludeExecutionData=True. Result is the same two-member envelope instead of the handler's payload.
4. Cause 3: run a durable handler that fails its execution (e.g. a FAIL checkpoint / raised failure carrying type "PackingHalted", message "label printer offline" and a JSON ErrorData). GetDurableExecution on that execution returns no Error member, so ErrorType/ErrorMessage/ErrorData cannot be read.
5. Or replay the six check ids in trace_ids.
