Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-get-runtime-management-config-length-edges
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-get-runtime-management-config-length-edges lambda-put-runtime-management-config-length-edges lambda-get-durable-execution-well-formed-arn-refusals
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|GetRuntimeManagementConfig|4xx->4xx|$.Message
Issue-Key: lambda|GetRuntimeManagementConfig|4xx->4xx|$.Type
Issue-Key: lambda|GetRuntimeManagementConfig|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|GetRuntimeManagementConfig|4xx->4xx|status
Issue-Key: lambda|PutRuntimeManagementConfig|4xx->4xx|$.Message
Issue-Key: lambda|PutRuntimeManagementConfig|4xx->4xx|$.Type
Issue-Key: lambda|PutRuntimeManagementConfig|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|PutRuntimeManagementConfig|4xx->4xx|status
Issue-Key: lambda|GetDurableExecution|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 97aa4c0809c183c2dbcae0e0960eadc5c76c4aa7

# lambda: path-label identifier refusals diverge — runtime-management-config qualifier answered 400 Aliases-not-allowed instead of 404, durable-execution ARN message reworded

> _Note: this issue was identified against the code base at commit `97aa4c0809c183c2dbcae0e0960eadc5c76c4aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRuntimeManagementConfig

## Description
Three net-new causes, all in how Lambda refuses a request whose resource identifier arrives in an HTTP path label. In every one the emulator substitutes its own classification or its own sentence for the one AWS sends, so a client that branches on the HTTP status, the error code or the message text takes a different path against the emulator than against Lambda.

Cause 1 of 3: GetRuntimeManagementConfig with a maximum-length alias qualifier on the FunctionName label is refused as an invalid name instead of resolved and reported not found.
AWS: FunctionName is a path label targeting NamespacedFunctionName, @length 1-256, pattern `^(arn:(aws[a-zA-Z-]*)?:lambda:)?((eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:)?(\d{12}:)?(function:)?([a-zA-Z0-9-_\.]+)(:(\$LATEST(\.PUBLISHED)?|[a-zA-Z0-9-_]+))?$` (Smithy: GetRuntimeManagementConfig.FunctionName) — the trailing `:<qualifier>` group explicitly admits an alias name of `[a-zA-Z0-9-_]+`, so a fully qualified ARN carrying an alias qualifier is a WELL-FORMED name. AWS therefore does not reject it on syntax; it resolves it, finds nothing, and answers ResourceNotFoundException, HTTP 404 (Smithy: GetRuntimeManagementConfig errors ResourceNotFoundException httpError 404), with header `x-amzn-errortype: ResourceNotFoundException` and a body carrying `Type` = `User` and `Message` = `Function not found: <fully-qualified-function-arn>` — the fixed text is `Function not found: `, and the variable part is the caller's own FunctionName value echoed back as the fully qualified ARN (`arn:aws:lambda:<region>:<account>:function:<name>:<qualifier>`).
Emulator: HTTP 400 with `x-amzn-errortype: InvalidParameterValueException`, no `Type` member at all, and `Message` = `The provided function name <arn>:<qualifier> is invalid. Aliases are not allowed.` — a sentence Lambda does not send for this operation, and a refusal of a name the model's own pattern admits.
Why: a client that catches ResourceNotFoundException to create-on-miss, or that treats 4xx-but-not-404 as a permanent caller bug, mis-handles a simple missing-function read: it sees a validation failure for a name it constructed correctly and never reaches its not-found branch. Retry/idempotency wrappers keyed on the error code diverge too.
Fix: the GetRuntimeManagementConfig handler's FunctionName resolution — it must accept an alias qualifier in the path label (per the NamespacedFunctionName pattern) and fall through to the shared not-found path rather than raising an aliases-not-allowed validation error. The `Type: User` member and the `x-amzn-errortype` header must come from that not-found error's serializer.
Traces: lambda-get-runtime-management-config-length-edges#task#4

Cause 2 of 3: PutRuntimeManagementConfig has the same defect on the same path label.
AWS: PutRuntimeManagementConfig.FunctionName is the same NamespacedFunctionName label with the same @length 1-256 and the same pattern admitting a trailing alias qualifier, and PutRuntimeManagementConfig models ResourceNotFoundException httpError 404 (Smithy: PutRuntimeManagementConfig errors). A fully qualified ARN with an alias qualifier that names no function is answered 404 ResourceNotFoundException, `Type` = `User`, `Message` = `Function not found: <fully-qualified-function-arn>` — again fixed text plus the caller's own ARN.
Emulator: HTTP 400 InvalidParameterValueException `The provided function name <arn>:<qualifier> is invalid. Aliases are not allowed.`, with no `Type` member.
Why: same as cause 1, on the write path — a caller setting runtime management for a function that does not exist cannot distinguish a missing function from a malformed request, so it cannot decide whether to create the function or fix its input.
Fix: the PutRuntimeManagementConfig handler's FunctionName resolution; it shares the qualifier-parsing component with cause 1, so both should be closed by correcting that shared resolver rather than each handler separately.
Traces: lambda-put-runtime-management-config-length-edges#task#4

Cause 3 of 3: the GetDurableExecution invalid-ARN refusal drops the offending ARN and re-cases the sentence.
AWS: DurableExecutionArn is a required path label, @length 1-1024, pattern `^arn:([a-zA-Z0-9-]+):lambda:([a-zA-Z0-9-]+):(\d{12}):function:([a-zA-Z0-9_-]+):(\$LATEST(?:\.PUBLISHED)?|[0-9]+)/durable-execution/([a-zA-Z0-9_-]+)/([a-zA-Z0-9_-]+)$` (Smithy: GetDurableExecution.DurableExecutionArn), and GetDurableExecution models InvalidParameterValueException httpError 400. The recorded refusal of an ARN that is structurally well formed but unacceptable is HTTP 400 InvalidParameterValueException with message `Invalid durable execution arn: '<durable-execution-arn>'` — the fixed text is `Invalid durable execution arn: ` followed by the caller's own DurableExecutionArn in single quotes; the ARN itself is the variable part, taken verbatim from the request path.
Emulator: HTTP 400 with the message `Invalid Durable Execution ARN` — the ARN is omitted entirely and the words are re-cased, so the response no longer says WHICH identifier was rejected.
Why: a caller submitting several durable-execution ARNs cannot tell from the response which one was rejected, and log scraping or message matching on the documented sentence fails. Note the open behavioral issue 20261217T065200Z-lambda-durable-executions-6-causes-every-delete-get.md discusses durable-execution ARN handling (its cause 5 concerns ARN scoping and asserts the emulator EMITS an `Invalid durable execution arn: '<arn>'` sentence); it does NOT cover this divergence, in which the emulator now emits a different, ARN-less sentence where the recording requires that one. This divergence is net-new and is not owned by that issue.
Fix: the GetDurableExecution handler's DurableExecutionArn validation — its InvalidParameterValueException message must be rebuilt as the fixed `Invalid durable execution arn: ` prefix plus the request's ARN interpolated in single quotes, instead of a constant string.
Traces: lambda-get-durable-execution-well-formed-arn-refusals#task#3

## Evidence
Cause 1 — fixture lambda-get-runtime-management-config-length-edges, step task#4, GetRuntimeManagementConfig: status expected 404, got 400. `$.Message` expected `Function not found: arn:aws:lambda:us-west-2:000000000000:function:<fn>:<128-char-qualifier>`, got `The provided function name arn:aws:lambda:us-west-2:000000000000:function:<fn>:<128-char-qualifier> is invalid. Aliases are not allowed.`. `$.Type` expected `User`, got (absent). `$headers.x-amzn-errortype` got `InvalidParameterValueException` where a ResourceNotFoundException is required.

Cause 2 — fixture lambda-put-runtime-management-config-length-edges, step task#4, PutRuntimeManagementConfig: status expected 404, got 400. `$.Message` expected `Function not found: arn:aws:lambda:us-west-2:000000000000:function:<fn>:<128-char-qualifier>`, got `The provided function name arn:aws:lambda:us-west-2:000000000000:function:<fn>:<128-char-qualifier> is invalid. Aliases are not allowed.`. `$.Type` expected `User`, got (absent). `$headers.x-amzn-errortype` got `InvalidParameterValueException`.

Cause 3 — fixture lambda-get-durable-execution-well-formed-arn-refusals, step task#3, GetDurableExecution: status 400 on both sides, but `$.message` expected `Invalid durable execution arn: '<durable-execution-arn>'` (the request's ARN, single-quoted) and got the constant `Invalid Durable Execution ARN`.

(Function names, account ids, regions and the generated qualifier in the recordings are per-run values filling the message template; the requirements are the status, the error code, the `Type` member and the fixed text of each message.)

## Steps to Reproduce
1. Cause 1: call GetRuntimeManagementConfig with FunctionName set to a fully qualified function ARN for a function that does not exist, with a 128-character alias qualifier appended (`arn:aws:lambda:us-west-2:<account>:function:<name>:<128 chars of [a-zA-Z0-9-_]>`). AWS answers HTTP 404, `x-amzn-errortype: ResourceNotFoundException`, body `{"Type":"User","Message":"Function not found: <that same ARN>"}`. The emulator answers HTTP 400 InvalidParameterValueException with an aliases-not-allowed sentence and no `Type`.
2. Cause 2: issue the same request as PUT to /2021-07-20/functions/{FunctionName}/runtime-management-config with a valid UpdateRuntimeOn. AWS answers the same 404 ResourceNotFoundException; the emulator answers the same 400.
3. Cause 3: call GetDurableExecution with a durable-execution ARN that matches the DurableExecutionArn pattern but is not acceptable (e.g. one whose region segment names no real region, `arn:aws:lambda:xx-fake-9:<account>:function:<fn>:$LATEST/durable-execution/<name>/<id>`). AWS answers HTTP 400 InvalidParameterValueException with `message` = `Invalid durable execution arn: '<the ARN submitted>'`; the emulator answers `Invalid Durable Execution ARN` with no ARN.
4. Re-replay fixtures lambda-get-runtime-management-config-length-edges#task#4, lambda-put-runtime-management-config-length-edges#task#4 and lambda-get-durable-execution-well-formed-arn-refusals#task#3 to confirm all three causes are closed.
