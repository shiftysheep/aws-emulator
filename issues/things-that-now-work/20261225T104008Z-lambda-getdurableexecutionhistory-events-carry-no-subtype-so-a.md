Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-history-reports-callback-timeout-error-type
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-history-reports-callback-timeout-error-type|run#18|AssertionError|assert set(callbacks) == {"signature", "receipt"}, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: b12b0c59b1cc420da0ebfea8f6a90cc08bba06bb

# lambda: GetDurableExecutionHistory events carry no SubType, so a durable execution's callback events cannot be grouped by operation family

> _Note: this issue was identified against the code base at commit `b12b0c59b1cc420da0ebfea8f6a90cc08bba06bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDurableExecutionHistory

## Description
Cause 1 of 1: the Event objects GetDurableExecutionHistory returns omit the SubType member (or set it to something other than the operation family), so no event in a durable execution's history can be attributed to the Callback family.
AWS: Smithy (lambda) models GetDurableExecutionHistory (GET /2025-12-01/durable-executions/{DurableExecutionArn}/history) returning the required list Events of com.amazonaws.lambda#Event. Event carries both EventType (enum: ExecutionStarted … CallbackStarted, CallbackSucceeded, CallbackFailed, CallbackTimedOut …) and SubType (target OperationSubType, length 1-32, pattern ^[a-zA-Z0-9-_]+$), documented as "The subtype of the event, providing additional categorization." Recorded behavior: for every event belonging to a wait-for-callback operation — CallbackStarted and its terminal CallbackSucceeded / CallbackFailed / CallbackTimedOut — SubType is "Callback", so a client can select one operation's events by (SubType, Name/Id) without enumerating every EventType value.
Emulator: the execution itself behaves correctly — the durable Invoke returns 202, a CallbackStarted event does appear for the first wait (the check reads its CallbackStartedDetails.CallbackId and answers it with SendDurableExecutionCallbackSuccess), the second callback expires and the execution settles SUCCEEDED with the expected Result — but when the full paged history (GetDurableExecutionHistory with IncludeExecutionData=true, following NextMarker) is filtered on Event.SubType == "Callback", not one event matches: the history holds callback events for []. SubType is simply not being serialized on these events.
Why: a client that groups a durable execution's history by operation — the Console timeline, the durable-execution SDK, and any consumer pairing each CallbackStarted with its CallbackSucceeded/CallbackTimedOut — keys on SubType; with it absent every callback operation is invisible to that grouping and the consumer concludes the execution performed no callbacks, even though the CallbackStarted/CallbackTimedOut events are present under EventType.
Fix: the serializer/state for GetDurableExecutionHistory's Event — populate Event.SubType with the operation family when the history record is emitted ("Callback" for the CallbackStarted/Succeeded/Failed/TimedOut family), alongside the EventType it already sets.
Traces: lambda.durable-history-reports-callback-timeout-error-type. Related but not covering: 20261130T120000Z-lambda-durable-callback-plane-chained-invoke-child-handle-and-undisclosed-refusal-wordings.md and 20261217T065200Z-lambda-durable-executions-8-causes-waits-never-park.md both concern the callback plane's behavior, not the SubType member of the history event; the replay report does not mark this check as owned by either.

## Evidence
Failing check: [mismatch] lambda.durable-history-reports-callback-timeout-error-type

Replay output:
  File "check_lambda_durable_history_reports_callback_timeout_error_type.py", line 289, in run
    assert set(callbacks) == {"signature", "receipt"}, (
  AssertionError: history holds callback events for []

Expected vs actual:
  expected: GetDurableExecutionHistory(DurableExecutionArn=<arn>, IncludeExecutionData=true) returns, among its Events, the four events of the two wait_for_callback operations, each with SubType == "Callback" — for the answered wait (Name starting "await-signature"): EventType CallbackStarted then CallbackSucceeded; for the unanswered one (Name starting "await-receipt"): CallbackStarted (CallbackStartedDetails.Timeout == 3) then CallbackTimedOut sharing the same Id, with CallbackTimedOutDetails.Error == {"Payload": {"ErrorType": "Callback.Timeout"}, "Truncated": false}.
  actual:   no event in the whole paged history has SubType == "Callback" (the set of grouped callback operations is empty), even though a CallbackStarted event for "await-signature" is present and readable earlier in the same check and the execution settles SUCCEEDED with Result {"signed": "<signature>", "receipt": "expired"}.

Smithy: com.amazonaws.lambda#Event.SubType -> OperationSubType (length 1-32, pattern ^[a-zA-Z0-9-_]+$), "The subtype of the event, providing additional categorization."; Event.EventType enum includes CallbackStarted/CallbackSucceeded/CallbackFailed/CallbackTimedOut.

## Steps to Reproduce
1. Create an IAM role trusted by lambda.amazonaws.com with AWSLambdaBasicExecutionRole plus logs:* / lambda:CheckpointDurableExecution / lambda:GetDurableExecutionState.
2. CreateFunction (python3.13, Timeout 60, DurableConfig {ExecutionTimeout: 600, RetentionPeriodInDays: 1}) whose @durable_execution handler calls context.wait_for_callback(name="await-signature", timeout 300s), then context.wait_for_callback(name="await-receipt", timeout 3s) inside a try/except that returns {"signed": ..., "receipt": "expired"}.
3. Invoke it with InvocationType=Event and a DurableExecutionName; keep the returned DurableExecutionArn.
4. Poll GetDurableExecutionHistory until a CallbackStarted event for "await-signature" appears, and answer it with SendDurableExecutionCallbackSuccess(CallbackId=<its CallbackStartedDetails.CallbackId>).
5. Poll GetDurableExecution until the status leaves RUNNING; it is SUCCEEDED with the expected Result.
6. Read the full history (GetDurableExecutionHistory, IncludeExecutionData=true, following NextMarker) and group the events by Event.SubType == "Callback": the group is empty, where AWS yields the four callback events of the two waits.
