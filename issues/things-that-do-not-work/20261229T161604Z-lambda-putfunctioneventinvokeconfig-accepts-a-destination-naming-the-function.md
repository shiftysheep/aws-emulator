Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.async-destination-naming-the-function-itself-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.async-destination-naming-the-function-itself-rejected|_refused_with#16|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# lambda PutFunctionEventInvokeConfig accepts a destination naming the function itself instead of refusing it with InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFunctionEventInvokeConfig

## Description
Cause 1 of 1: PutFunctionEventInvokeConfig stores an asynchronous-invoke destination that names the configured function itself, where AWS refuses the call and leaves the stored configuration untouched. Failing check: lambda.async-destination-naming-the-function-itself-rejected.

AWS: Smithy (com-amazonaws-lambda-awsgirapiservice) models PutFunctionEventInvokeConfig as PUT /2019-09-25/functions/{FunctionName}/event-invoke-config with DestinationConfig{OnSuccess,OnFailure} and the modelled client error InvalidParameterValueException (httpError 400). A self-referential async destination is a documented refusal: naming the same function as its own OnSuccess or OnFailure destination is rejected with HTTP 400, error code InvalidParameterValueException and the message "You can't specify the function as a destination for itself." — that message is entirely fixed text, it interpolates nothing from the request. The refusal is per side: it applies when the function's own ARN appears under OnSuccess and when it appears under OnFailure, and because the put is refused the previously stored configuration (DestinationConfig and MaximumRetryAttempts) must read back unchanged on GetFunctionEventInvokeConfig. Naming a DIFFERENT function on either side stays accepted — only the self-reference is refused.

Emulator: the call is accepted. For a function whose event-invoke config already held another function on both sides, a put of DestinationConfig={"OnSuccess":{"Destination":"<the function's own ARN>"}} answered HTTP 200 with the self-destination echoed back: DestinationConfig {'OnSuccess': {'Destination': 'arn:aws:lambda:<region>:<account>:function:<name>-src'}, 'OnFailure': {}} and MaximumRetryAttempts 0. No error was raised at all, and the stored configuration was overwritten with the self-reference (and with an emptied OnFailure) rather than being preserved.

Why: a client that relies on AWS rejecting self-referential destinations gets the opposite outcome in two ways. First, the guard-rail is gone: a configuration that would make a function its own success/failure sink is persisted, so an async invoke can feed its own result back into itself — the infinite-fan-out that this refusal exists to prevent. Second, the refusal is supposed to be a no-op; here the refused put mutates state, so error-handling code that re-reads the configuration after catching InvalidParameterValueException instead finds the configuration replaced (other-function destinations dropped, OnFailure cleared). Negative tests and IaC drift checks that assert on the 400/InvalidParameterValueException pair see a 200.

Fix: belongs in the request validation of the PutFunctionEventInvokeConfig handler in the lambda service crate (the same validation that already range-checks MaximumRetryAttempts/MaximumEventAgeInSeconds): before any state mutation, compare each supplied DestinationConfig destination ARN with the target function's own ARN (unqualified and qualified forms) and refuse the whole request with HTTP 400 InvalidParameterValueException and the fixed message above, leaving the stored FunctionEventInvokeConfig exactly as it was. UpdateFunctionEventInvokeConfig takes the same rule.

Traces: lambda.async-destination-naming-the-function-itself-rejected (mismatch) — AssertionError "expected a refusal, the call returned {...'HTTPStatusCode': 200...}".

## Evidence
Check lambda.async-destination-naming-the-function-itself-rejected, verdict mismatch.
Expected (AWS): ClientError with Error.Code == "InvalidParameterValueException" and Error.Message == "You can't specify the function as a destination for itself." (HTTP 400), for OnSuccess and for OnFailure alike; GetFunctionEventInvokeConfig afterwards still reports the previously accepted DestinationConfig (the other function on both sides) and MaximumRetryAttempts 0.
Actual (emulator): HTTP 200. Response body echoed FunctionArn 'arn:aws:lambda:us-west-2:000000000000:function:sim2real-selfdest-<id>-src:$LATEST', MaximumRetryAttempts 0, DestinationConfig {'OnSuccess': {'Destination': 'arn:aws:lambda:us-west-2:000000000000:function:sim2real-selfdest-<id>-src'}, 'OnFailure': {}} — the self-destination was stored and the pre-existing OnFailure destination was dropped. The check's helper raised: AssertionError: expected a refusal, the call returned {...}. (Account id, region, generated function name, request id and timestamps above are per-run values, not part of the requirement.)

## Steps to Reproduce
1. CreateFunction two python3.13 functions, <base>-src and <base>-dst, on an execution role allowed to invoke them; wait for both Active.
2. PutFunctionEventInvokeConfig(FunctionName=<base>-src, MaximumRetryAttempts=0, DestinationConfig={OnSuccess:{Destination:<arn of -dst>}, OnFailure:{Destination:<arn of -dst>}}) — accepted, reads back on GetFunctionEventInvokeConfig.
3. PutFunctionEventInvokeConfig(FunctionName=<base>-src, MaximumRetryAttempts=0, DestinationConfig={OnSuccess:{Destination:<arn of -src>}}) — i.e. the function's own ARN.
   Expected: HTTP 400 InvalidParameterValueException "You can't specify the function as a destination for itself."; observed: HTTP 200 with the self-destination stored.
4. Repeat step 3 with the ARN under OnFailure — same divergence.
5. GetFunctionEventInvokeConfig(FunctionName=<base>-src): expected the step-2 configuration unchanged; observed the overwritten configuration.
