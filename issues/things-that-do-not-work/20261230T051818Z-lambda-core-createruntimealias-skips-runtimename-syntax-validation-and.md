Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-core-create-runtime-alias-runtime-name-length-edges
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-core-create-runtime-alias-runtime-name-length-edges
Issue-Shape-Id: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Key: lambda-core|CreateRuntimeAlias|4xx->4xx|$.Type
Issue-Key: lambda-core|CreateRuntimeAlias|4xx->4xx|$.message
Issue-Key: lambda-core|CreateRuntimeAlias|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda-core|CreateRuntimeAlias|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 63352c8605b635babed176bb94b6862ba2440138

# lambda-core CreateRuntimeAlias skips RuntimeName syntax validation and answers 404 not 400

> _Note: this issue was identified against the code base at commit `63352c8605b635babed176bb94b6862ba2440138`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRuntimeAlias

## Description
1 cause.

Cause 1 of 1 — CreateRuntimeAlias resolves the {RuntimeName} path label against state before checking that the label is a syntactically valid runtime identifier, so a malformed/over-long identifier is reported as a missing resource instead of a bad request.
AWS: Smithy com.amazonaws.lambdacore#CreateRuntimeAlias (POST /2026-10-01/runtimes/{RuntimeName}/aliases) binds RuntimeName to RuntimeIdentifier with @length min 2 max 2048 and @pattern '^(arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\\d{1}:\\d{12}:runtime/)?[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]$', and the operation models InvalidParameterValueException (errorKind client, httpError 400, members Type and message) as well as ResourceNotFoundException (404). The recording shows the syntax refusal running BEFORE any lookup: HTTP 400, x-amzn-errortype: InvalidParameterValueException, $.Type 'User', and $.message of the form \"com.amazon.arn.ARNSyntaxException: Invalid function name. Function name must match: '[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]': <RuntimeName as supplied>\". Message rule: the fixed text is \"com.amazon.arn.ARNSyntaxException: Invalid function name. Function name must match: '[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]': \" (including the embedded pattern literal and the trailing ': '); the only variable part is the offending identifier echoed from the request path — in the recorded step an 'arn:aws' prefix followed by a long run of 'a's. Do not hard-code that recorded value; echo whatever the request supplied.
Emulator: answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException, $.Message 'Runtime does not exist', and no $.Type and no $.message member at all — i.e. the handler goes straight to the runtime lookup, finds nothing (as it must, since the identifier cannot name anything), and reports absence.
Why: a client that sent a syntactically invalid runtime identifier — a truncated or concatenated ARN, a name over the 128-character name limit, an identifier with uppercase or illegal characters — is told the runtime does not exist. It is a non-retryable 4xx in both cases, but the classification is wrong: the client retries against other identifiers or tries to create the runtime instead of fixing the malformed argument, and SDK error handling that branches on ResourceNotFoundException vs InvalidParameterValueException takes the wrong path. It also means the emulator never exercises the identifier-syntax rule at all, so every malformed-identifier negative test passes for the wrong reason.
Fix: CreateRuntimeAlias's input validation — the RuntimeIdentifier length/pattern check on the {RuntimeName} path label — must run ahead of the handler's state lookup and raise InvalidParameterValueException with Type='User' and the ARN-syntax message; the ResourceNotFoundException path should only be reachable for a well-formed identifier that names nothing.
Traces: lambda-core-create-runtime-alias-runtime-name-length-edges#task#5.

Related but not covering: the open issue '20261023T022015Z-lambda-core-admits-requests-aws-refuses-and-misclassifies.md' reports the same validate-before-lookup inversion for the NETWORK CONNECTOR operations (UpdateNetworkConnector, CreateNetworkConnector, GetNetworkConnector). It carries none of this cluster's replay keys and names no runtime operation, so this divergence is net-new; a fixer may nonetheless find the two share a root cause in how handlers order validation against state resolution.

## Evidence
lambda-core-create-runtime-alias-runtime-name-length-edges#task#5, CreateRuntimeAlias:
- status: expected 400, got 404.
- $headers.x-amzn-errortype: expected 'InvalidParameterValueException', got 'ResourceNotFoundException' (shape_mismatch).
- $.Type: missing — expected 'User', got None.
- $.message: value_mismatch — expected \"com.amazon.arn.ARNSyntaxException: Invalid function name. Function name must match: '[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]': <the over-long arn:aws... identifier supplied in the request path>\"; the emulator returned $.Message 'Runtime does not exist' and no $.message member.
Divergence key: service=lambda-core|CreateRuntimeAlias|status=400->404|keys=$.Type,$.message,$headers.x-amzn-errortype,status (1 affected step).

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus) against the emulator built from this checkout.
2. POST /2026-10-01/runtimes/<identifier that violates RuntimeIdentifier's @pattern/@length, e.g. an 'arn:aws' prefix followed by a long run of characters>/aliases with a valid alias body (fixture lambda-core-create-runtime-alias-runtime-name-length-edges, step task#5).
3. Observe HTTP 404 with x-amzn-errortype: ResourceNotFoundException and $.Message 'Runtime does not exist', instead of HTTP 400 with x-amzn-errortype: InvalidParameterValueException, $.Type 'User' and the ARNSyntaxException message echoing the supplied identifier.
4. Re-replay lambda-core-create-runtime-alias-runtime-name-length-edges#task#5 to confirm the status, error type, $.Type and $.message now match.
