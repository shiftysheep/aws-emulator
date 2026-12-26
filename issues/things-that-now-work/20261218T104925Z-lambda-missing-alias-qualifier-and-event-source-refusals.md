Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-delete-alias-function-name-140-and-alias-name-128-bounds
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-delete-alias-function-name-140-and-alias-name-128-bounds lambda-esm-unrecognized-source-and-missing-start-timestamp-refused lambda-get-function-signed-amz-header-served-and-query-signature-refused lambda-nodejs-esm-node-http2-and-util-imports-invoke
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|DeleteAlias|4xx->2xx|$
Issue-Key: lambda|DeleteAlias|4xx->2xx|$headers.content-length
Issue-Key: lambda|DeleteAlias|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|DeleteAlias|4xx->2xx|status
Issue-Key: lambda|GetAlias|2xx->4xx|$.AliasArn
Issue-Key: lambda|GetAlias|2xx->4xx|$.Description
Issue-Key: lambda|GetAlias|2xx->4xx|$.FunctionVersion
Issue-Key: lambda|GetAlias|2xx->4xx|$.Name
Issue-Key: lambda|GetAlias|2xx->4xx|$.RevisionId
Issue-Key: lambda|GetAlias|2xx->4xx|status
Issue-Key: lambda|CreateEventSourceMapping|4xx->4xx|$.message
Issue-Key: lambda|GetFunction|4xx->4xx|$.message
Issue-Key: lambda|Invoke|2xx->2xx|$.debuglog
Issue-Key: lambda|Invoke|2xx->2xx|$.sectionLogger
Issue-Key: lambda|Invoke|2xx->2xx|$.serverRequest
Issue-Key: lambda|Invoke|2xx->2xx|$.serverResponse
Issue-Key: lambda|Invoke|2xx->2xx|$headers.x-amz-function-error
Issue-Related: 20261130T011247Z-lambda-http-header-handling-refuses-signed-origin-requests.md
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# lambda: missing alias-qualifier and event-source refusals, query-signature auth and Node builtin imports

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAlias

## Description
5 remaining net-new causes in the lambda surface: a destructive missing refusal, its follow-on read, a reworded event-source refusal, a missing auth refusal, and a runtime import failure.

Cause 1 of 5: DeleteAlias performs a delete AWS refuses, when the function name's qualifier disagrees with the alias name.
AWS: Smithy: DeleteAlias binds both FunctionName (pattern allows a trailing `:(\$LATEST|[a-zA-Z0-9-_]+)` qualifier) and Name as httpLabels and models InvalidParameterValueException (httpError 400). When the qualifier derived from FunctionName does not equal the Name label, AWS refuses with 400 and the body {"Type": "User", "message": "The derived qualifier from the function name does not match the specified qualifier."} plus x-amzn-errortype and content-length headers. The message is entirely fixed text.
Emulator: 204 with an empty body — it ignores the conflict and DELETES the alias.
Why: this is destructive. A caller that mistypes the qualifier loses an alias on the emulator that AWS would have protected, and nothing in the response says so.
Fix: DeleteAlias's validation — compare the qualifier parsed out of the FunctionName label with the Name label before touching state.
Traces: lambda-delete-alias-function-name-140-and-alias-name-128-bounds#task#7.

Cause 2 of 5: GetAlias then 404s on the alias that should still exist.
AWS: 200 with AliasArn, Name, FunctionVersion '$LATEST', Description and RevisionId.
Emulator: 404 with no body, because cause 1 deleted the alias.
Why: the state divergence is observable to any later read; the alias is simply gone.
Fix: follows from cause 1; re-replay to confirm.
Traces: lambda-delete-alias-function-name-140-and-alias-name-128-bounds#task#8.

Cause 3 of 5: CreateEventSourceMapping's missing-event-source refusal is reworded.
AWS: Smithy: CreateEventSourceMapping takes optional EventSourceArn and SelfManagedEventSource and models InvalidParameterValueException (httpError 400). A request that names neither (or names an unsupported one) is refused 400 with the fixed message 'Unrecognized event source.' — no variable part.
Emulator: the same 400 and error class, but its own sentence: 'Exactly one of EventSourceArn and SelfManagedEventSource must be specified to name the event source of the mapping'.
Why: callers that match on AWS's message, and users reading the error, see wording the service never produces.
Fix: CreateEventSourceMapping's validation — the message text for the unrecognized/absent event source.
Traces: lambda-esm-unrecognized-source-and-missing-start-timestamp-refused#task#7 and #task#8.

Cause 4 of 5: a request carrying a query-string SigV4 signature is routed instead of refused.
AWS: recorded behavior only (the model does not describe transport auth). The Lambda endpoint does not accept query-string (presigned) SigV4 for control-plane calls: it answers 403 with {"message": "Missing Authentication Token"} before any resource lookup. 'Missing Authentication Token' is fixed text with no variable part.
Emulator: 404 ResourceNotFoundException (x-amzn-errortype: ResourceNotFoundException) with 'Function not found: <function ARN>' — it accepted the query-signed request, resolved it to GetFunction and reported on the resource instead.
Why: the caller is told the function is missing when the real fault is that the request was not authenticated the way the endpoint requires; code that retries on 404 by recreating the function does the wrong thing, and the response leaks whether a resource exists to an unauthenticated caller.
Fix: the request authentication layer in front of the lambda handlers — reject query-string signatures with 403 'Missing Authentication Token' before dispatch. The open issue 20261130T011247Z-lambda-http-header-handling-refuses-signed-origin-requests.md owns adjacent clusters in this family but not this replay key.
Traces: lambda-get-function-signed-amz-header-served-and-query-signature-refused#task#4.

Cause 5 of 5: a nodejs ESM handler that imports node:http2 and node:util fails to execute.
AWS: recorded behavior only. The handler imports from node:util and node:http2 and returns the typeof each imported binding; AWS answers 200 with X-Amz-Function-Error absent and the payload {"debuglog": "function", "sectionLogger": "function", "serverRequest": "function", "serverResponse": "function"} — i.e. util.debuglog, util's section logger, and http2's Http2ServerRequest/Http2ServerResponse are all callable in the managed runtime.
Emulator: 200 but with X-Amz-Function-Error: Unhandled and none of those four keys in the payload — the import throws, so the handler never produces its result.
Why: any nodejs function importing these standard builtins fails at invoke time on the emulator while working on AWS; the failure is reported as an Unhandled function error, so it looks like the customer's code is broken.
Fix: the nodejs runtime's module resolution/sandbox — the node:http2 and node:util builtins (at minimum Http2ServerRequest, Http2ServerResponse and debuglog) must be importable. The open issue 20261217T065200Z-lambda-nodejs-runtime-10-causes-missing-web-crypto.md covers other missing nodejs builtins/globals but does not carry this replay key.
Traces: lambda-nodejs-esm-node-http2-and-util-imports-invoke#task#5 and #task#7.

## Evidence
Cause 1 — lambda-delete-alias-function-name-140-and-alias-name-128-bounds#task#7: expected 400 with {'Type': 'User', 'message': 'The derived qualifier from the function name does not match the specified qualifier.'} plus x-amzn-errortype/content-length; got 204 with an empty body.
Cause 2 — #task#8: expected 200 with AliasArn/Name/FunctionVersion '$LATEST'/Description/RevisionId; got 404 with none of them.
Cause 3 — lambda-esm-unrecognized-source-and-missing-start-timestamp-refused#task#7 (400/400): $.message expected 'Unrecognized event source.', got 'Exactly one of EventSourceArn and SelfManagedEventSource must be specified to name the event source of the mapping'.
Cause 4 — lambda-get-function-signed-amz-header-served-and-query-signature-refused#task#4: expected 403 with 'Missing Authentication Token'; got 404 with x-amzn-errortype ResourceNotFoundException and 'Function not found: <function ARN>'.
Cause 5 — lambda-nodejs-esm-node-http2-and-util-imports-invoke#task#5 (200/200): expected $.debuglog/$.sectionLogger/$.serverRequest/$.serverResponse all 'function' and no x-amz-function-error; got all four absent and x-amz-function-error 'Unhandled'.

## Steps to Reproduce
1. Replay fixture lambda-delete-alias-function-name-140-and-alias-name-128-bounds: DELETE /2015-03-31/functions/{name}:{qualifier}/aliases/{other-name} (task#7) — expect 400, observe 204; then GET the alias (task#8) — expect 200, observe 404.
2. Replay fixture lambda-esm-unrecognized-source-and-missing-start-timestamp-refused task#7: POST /2015-03-31/event-source-mappings with neither EventSourceArn nor SelfManagedEventSource and compare the 400 message.
3. Replay fixture lambda-get-function-signed-amz-header-served-and-query-signature-refused task#4: GET /2015-03-31/functions/{name} signed with a query-string SigV4 signature and compare status/message against 403 'Missing Authentication Token'.
4. Replay fixture lambda-nodejs-esm-node-http2-and-util-imports-invoke task#5: invoke the nodejs ESM handler that imports node:util and node:http2 and inspect the payload and X-Amz-Function-Error.
