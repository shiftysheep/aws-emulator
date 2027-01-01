Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateAuthorizer|4xx->4xx|$.message
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|$.message
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|status
Issue-Key: apigateway|GetAuthorizers|2xx->2xx|$.items[*]
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 0d64a803dac47dc20901e225693c503aac051ae0

# apigateway CreateAuthorizer validation diverges: wrong identity-source message and EnableSimpleResponses never refused

> _Note: this issue was identified against the code base at commit `0d64a803dac47dc20901e225693c503aac051ae0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
The CreateAuthorizer request validator for API Gateway v2 is wrong in two independent ways: the identity-source refusal it does emit is worded differently from AWS's, and the EnableSimpleResponses/AuthorizerPayloadFormatVersion compatibility rule is not checked at all, so an authorizer AWS refuses outright is created and then becomes visible to reads. THREE root causes, all on service `apigateway`. ALL THREE must be closed before this issue is submitted.

Cause 1 of 3: the CreateAuthorizer identity-source refusal message is emulator-authored, not AWS's wording (fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing, step task#8).
AWS: Smithy (com.amazonaws.apigatewayv2): CreateAuthorizer POST /v2/apis/{ApiId}/authorizers, success code 201, errors BadRequestException (400), ConflictException (409), NotFoundException (404), TooManyRequestsException (429). Member IdentitySource (jsonName identitySource, target IdentitySourceList, clientOptional+@required) is documented: "For a REQUEST authorizer ... the identity source can be headers, query string parameters, stage variables, and context parameters. For example ... route.request.header.Auth, route.request.querystring.Name for WebSocket APIs. For HTTP APIs, use selection expressions prefixed with $, for example, $request.header.Auth". A WebSocket API therefore rejects the $-prefixed HTTP-API form with 400 BadRequestException. The recorded 400 body carries the message, whose FIXED text is: "Invalid request identity source expression: <expr>. The sources must be separated by comma, and each source must be either a request parameter, matching 'route.request.querystring|header.[a-zA-Z0-9._-]+', or a stage variable, matching 'stageVariables.[a-zA-Z0-9._-]+', or a context parameter, matching 'context.[a-zA-Z0-9._-]+'" — the only VARIABLE part is <expr>, the offending identity-source expression echoed verbatim from the request (recorded as $request.header.Authorization). The three regex literals, their order (request parameter, then stage variable, then context parameter), the comma before each "or", and the wording "context parameter" are all fixed text.
Emulator: answers 400 as required, but with its own prose: "Invalid request identity source expression: $request.header.Authorization. The sources must be separated by comma, and each source must be either a request parameter, matching 'route.request.(querystring|header).[a-zA-Z0-9._$-]+' or a context variable, matching 'context.[a-zA-Z0-9._$-]+' or a stage variable, matching 'stageVariables.[a-zA-Z0-9._$-]+'". It parenthesises the querystring|header alternation, adds `$` to every character class, reorders the clauses to put the context clause before the stage-variable clause, renames "context parameter" to "context variable", and drops the commas before "or".
Why: the status and error class are right, so a client sees a refusal — but the message is a requirement, and clients, SDK error matchers, test fixtures and operator runbooks that assert on or surface this sentence (including the documented regexes a user is supposed to read and correct their expression from) get text AWS never sends. The emulator's text also advertises a different grammar than AWS enforces (`$` inside the parameter name class), so a user who follows it writes an expression real AWS rejects.
Fix: the CreateAuthorizer input validation for the identity-source expression (the component that formats the BadRequestException message) must emit AWS's fixed sentence exactly, interpolating only the offending expression from the request.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#8.

Cause 2 of 3: CreateAuthorizer accepts EnableSimpleResponses with AuthorizerPayloadFormatVersion 1.0 and answers 201 where AWS refuses 400 (fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing, step task#9).
AWS: Smithy (com.amazonaws.apigatewayv2): CreateAuthorizer input members EnableSimpleResponses (jsonName enableSimpleResponses, target __boolean, documented "Specifies whether a Lambda authorizer returns a response in a simple format. By default, a Lambda authorizer must return an IAM policy. If enabled, the Lambda authorizer can return a boolean value instead of an IAM policy. Supported only for HTTP APIs.") and AuthorizerPayloadFormatVersion (jsonName authorizerPayloadFormatVersion, target StringWithLengthBetween1And64); modeled error BadRequestException (400). The simple-response format exists only for payload format version 2.0, so a REQUEST authorizer that sets enableSimpleResponses together with authorizerPayloadFormatVersion 1.0 is refused before anything is created. The recorded response is 400 with the message 'EnableSimpleResponses can only be set for AuthorizerPayloadFormatVersion "2.0".' — this message is entirely fixed text, with no value taken from the request — and an x-amzn-ErrorType header naming the error class.
Emulator: answers 201 Created with a full CreateAuthorizerResponse and no message and no x-amzn-ErrorType header at all; the replay records `status: expected 400, got 201`, `$.message: missing (expected 'EnableSimpleResponses can only be set for AuthorizerPayloadFormatVersion "2.0".', got None)` and `$headers.x-amzn-errortype: missing`. The illegal authorizer is persisted (authorizerPayloadFormatVersion 1.0 with enableSimpleResponses true).
Why: a client gets a success for a configuration AWS rejects, so it proceeds to attach the authorizer to routes and deploy a stage that could never exist on AWS; the mis-configuration surfaces only later (or never), and negative tests that assert the 400 pass vacuously. The stored authorizer is in a state AWS guarantees is unreachable, so any behaviour keyed off enableSimpleResponses under payload format 1.0 is undefined.
Fix: the CreateAuthorizer handler's validation must check the EnableSimpleResponses/AuthorizerPayloadFormatVersion compatibility rule before any state is written and return 400 BadRequestException with AWS's fixed message and the x-amzn-ErrorType header the other refusals on this operation carry.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#9.

Cause 3 of 3: GetAuthorizers lists the authorizer the refused CreateAuthorizer should never have created (fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing, step task#14).
AWS: Smithy (com.amazonaws.apigatewayv2): GetAuthorizers GET /v2/apis/{ApiId}/authorizers returns 200 with Items (jsonName items, __listOfAuthorizer). Because every CreateAuthorizer in this fixture is refused, the API has no authorizers and the recorded 200 carries an empty collection — the fixture is explicitly the "invalid settings refused and create nothing" contract: a refused create leaves no state behind for a subsequent read to find.
Emulator: answers 200 but Items has one element — the authorizer wrongly created by Cause 2 (authorizerType REQUEST, authorizerPayloadFormatVersion 1.0, enableSimpleResponses true, identitySource [$request.header.Authorization]). The replay records `$.items[0]: extra (expected None, got {...})`.
Why: the read path confirms the refusal was not honoured — a client that lists authorizers to verify nothing was created, or that reconciles desired vs actual state, sees a resource AWS says does not exist and will try to update, attach or delete it. Note this is the downstream read of Cause 2's write: the emulator's own list response is the evidence that the refusal must happen before state is written, and a fix that only changes the status code without rolling back/never writing leaves this read diverging.
Fix: the same CreateAuthorizer validation gate as Cause 2 must run before the authorizer is inserted into service state, so the authorizer store stays empty and GetAuthorizers returns no items; no change to the GetAuthorizers serializer itself is needed.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#14.

No open issue covers these three wire steps: the replay reports all three clusters with no owning issue and no stub, while the other clusters in this corpus are owned (e.g. 20261029T220031Z-apigateway-mutating-operations-answer-the-modeled-http-code.md for DeleteVpcLink's 204/202). Open apigateway/apigatewayv2 authorizer issues are about data-plane authorization behaviour (e.g. 20261227T161311Z-apigateway-lambda-logs-the-lambda-token-authorizer-deny--r2.md, 20261229T142911Z-apigatewayv2-lambda-the-403-websocket-connect-handshake-carries.md), not CreateAuthorizer control-plane validation, and 20261229T231120Z-apigatewayv2-apiendpoint-is-published-as-a-bare-listener.md is filed on the different service token `apigatewayv2` and carries no replay key for these steps.

## Evidence
Wire corpus replay (trace set simparity-wire-aws-v1) against the emulator built from this checkout: 169 fixtures replayed, 1505 steps, 1482 passed, 23 mismatched, 0 errored, 0 blocked; score 98.5%; 11 divergence clusters. The three clusters below are reported with owned_by [] and stub_path "".

[mismatch] service=apigateway CreateAuthorizer, status 400 -> 400
  fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing, step task#8
  divergence_key: service=apigateway|CreateAuthorizer|status=400->400|keys=$.message
  detail: $.message: value_mismatch
    expected "Invalid request identity source expression: $request.header.Authorization. The sources must be separated by comma, and each source must be either a request parameter, matching 'route.request.querystring|header.[a-zA-Z0-9._-]+', or a stage variable, matching 'stageVariables.[a-zA-Z0-9._-]+', or a context parameter, matching 'context.[a-zA-Z0-9._-]+'"
    actual   "Invalid request identity source expression: $request.header.Authorization. The sources must be separated by comma, and each source must be either a request parameter, matching 'route.request.(querystring|header).[a-zA-Z0-9._$-]+' or a context variable, matching 'context.[a-zA-Z0-9._$-]+' or a stage variable, matching 'stageVariables.[a-zA-Z0-9._$-]+'"
  affected (1): apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#8
  Fixed text vs variable: everything outside the echoed expression is fixed; the expression ($request.header.Authorization here) is the only part taken from the request.

[mismatch] service=apigateway CreateAuthorizer, status 400 -> 201
  fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing, step task#9
  divergence_key: service=apigateway|CreateAuthorizer|status=400->201|keys=$.message,$headers.x-amzn-errortype,status
  detail: status: expected 400, got 201
          $.message: missing (expected 'EnableSimpleResponses can only be set for AuthorizerPayloadFormatVersion "2.0".', got None)
          $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  affected (1): apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#9

[mismatch] service=apigateway GetAuthorizers, status 200 -> 200
  fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing, step task#14
  divergence_key: service=apigateway|GetAuthorizers|status=200->200|keys=$.items[0]
  detail: $.items[0]: extra (expected None, got {'authorizerId': 'x26iqi', 'authorizerPayloadFormatVersion': '1.0', 'authorizerType': 'REQUEST', 'authorizerUri': 'arn:aws:apigateway:us-west-2:lambda:path/2015-03-31/functions/arn:aws:lambda:us-west-2:000000000000:function:sim2real-probe-agw2-refuse-ff66afb3/invocations', 'enableSimpleResponses': True, 'identitySource': ['$request.header.Authorization'], 'name': 'sim2real-probe-agw2-auth-5c2e1800'})
  affected (1): apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#14

Expected: (1) the identity-source refusal carries AWS's exact sentence; (2) CreateAuthorizer with enableSimpleResponses=true and authorizerPayloadFormatVersion "1.0" answers 400 BadRequestException with the message 'EnableSimpleResponses can only be set for AuthorizerPayloadFormatVersion "2.0".' and an x-amzn-ErrorType header; (3) GetAuthorizers for that API returns 200 with no items.
Actual: (1) emulator-authored prose with a different grammar, clause order and terminology; (2) 201 Created with no message and no x-amzn-ErrorType; (3) 200 listing the authorizer created by (2).
The generated ids and names in the recorded detail (authorizerId `x26iqi`, the function and authorizer names carrying a per-run suffix, the account id and region in the ARN) are per-run values and are not part of the requirement; the requirement is that no item is listed at all.

Model evidence (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json), via smithy_query:
  CreateAuthorizer — POST /v2/apis/{ApiId}/authorizers, code 201; errors BadRequestException(400), ConflictException(409), NotFoundException(404), TooManyRequestsException(429).
  CreateAuthorizerRequest.IdentitySource — jsonName identitySource, target IdentitySourceList, clientOptional true, required true; doc states route.request.* selection expressions for WebSocket APIs and $-prefixed expressions for HTTP APIs.
  CreateAuthorizerRequest.EnableSimpleResponses — jsonName enableSimpleResponses, target __boolean; doc "Supported only for HTTP APIs" and describes the simple (boolean) response format.
  CreateAuthorizerRequest.AuthorizerPayloadFormatVersion — jsonName authorizerPayloadFormatVersion, target StringWithLengthBetween1And64.
  GetAuthorizers — GET /v2/apis/{ApiId}/authorizers, code 200; output Items (jsonName items, __listOfAuthorizer).

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator.
2. Replay the wire fixture corpus simparity-wire-aws-v1 (replay_wire_corpus), or replay the single fixture `apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing`.
3. Cause 1 — stop at step `task#8`: it calls CreateAuthorizer on a WebSocket API with identitySource ["$request.header.Authorization"] (the HTTP-API $-prefixed form). The emulator answers 400 as expected, but `$.message` is its own prose; compare it character by character with AWS's recorded sentence, which parenthesises nothing, orders the clauses request parameter / stage variable / context parameter, says "context parameter", puts a comma before each "or", and omits `$` from the parameter-name character classes.
4. Cause 2 — continue to step `task#9`: it calls CreateAuthorizer with authorizerType REQUEST, authorizerPayloadFormatVersion "1.0" and enableSimpleResponses true. The emulator answers 201 with a created authorizer; AWS answers 400 with 'EnableSimpleResponses can only be set for AuthorizerPayloadFormatVersion "2.0".' and an x-amzn-ErrorType header.
5. Cause 3 — continue to step `task#14`: it calls GetAuthorizers for the same ApiId. The emulator returns 200 with one item — the authorizer step 4 should never have created — where AWS returns no items, since this fixture refuses every create and expects nothing to exist.
6. Re-run after the fix: step task#8 must match AWS's message exactly, step task#9 must be 400 with the fixed message and the error-type header, and step task#14 must list no authorizers.
