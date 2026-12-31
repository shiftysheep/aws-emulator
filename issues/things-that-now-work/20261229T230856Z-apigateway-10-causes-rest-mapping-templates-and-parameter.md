Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.response-template-context-domain-and-deployment-name-the-serving-stage apigateway.response-template-context-is-canary-request-marks-requests-the-canary-serves apigateway.iam-authorization-set-on-a-deployed-method-applies-only-after-redeploy apigateway.stage-holding-100-variables-update-adding-101st-rejected-until-one-is-removed apigateway.canary-stage-variable-override-adds-a-variable-only-canary-requests-see apigateway.response-template-if-condition-truthiness-of-absent-and-false-strings apigateway.response-template-parse-json-top-level-list-number-text-and-boolean apigateway.mock-response-template-base64-decode-accepts-url-safe-unpadded-and-noisy-input apigateway.mock-request-template-response-override-holds-against-the-response-template apigateway.method-request-body-json-path-maps-into-integration-header-and-query apigateway.integration-request-mapping-from-unknown-method-source-rejected apigateway.integration-response-body-json-path-fills-method-response-headers apigateway.integration-response-mapping-from-unknown-body-source-rejected apigateway.percent-encoded-slash-stays-inside-one-path-parameter
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.response-template-context-domain-and-deployment-name-the-serving-stage|_render_until#15|AssertionError|raise AssertionError(f"the stage never rendered the expected body: {status!r} {text[:300]!r}")
Issue-Key: apigateway.response-template-context-is-canary-request-marks-requests-the-canary-serves|_render_until#18|AssertionError|raise AssertionError(f"the stage never rendered the expected body: {status!r} {text[:300]!r}")
Issue-Key: apigateway.iam-authorization-set-on-a-deployed-method-applies-only-after-redeploy|_until#17|AssertionError|raise AssertionError(f"{what}: never answered as expected, last answer was {last!r}")
Issue-Key: apigateway.stage-holding-100-variables-update-adding-101st-rejected-until-one-is-removed|run#25|AssertionError|assert status == 200 and doc == {"first": marker, "extra": ""}, (
Issue-Key: apigateway.canary-stage-variable-override-adds-a-variable-only-canary-requests-see|_settle#15|AssertionError|raise AssertionError(f"{what}: no run of {run_of} answers equal to {wanted!r} in "
Issue-Key: apigateway.response-template-if-condition-truthiness-of-absent-and-false-strings|run#16|AssertionError|assert status == 200, f"GET /flag answered {status!r}: {text[:300]!r}"
Issue-Key: apigateway.response-template-parse-json-top-level-list-number-text-and-boolean|run#23|AssertionError|assert number == {"shown": "", "equal": "no"}, (
Issue-Key: apigateway.mock-response-template-base64-decode-accepts-url-safe-unpadded-and-noisy-input|run#23|AssertionError|assert got == (200, expected), (
Issue-Key: apigateway.mock-request-template-response-override-holds-against-the-response-template|run#17|AssertionError|assert json.loads(both[3]) == {"lane": "from-request"}, (
Issue-Key: apigateway.method-request-body-json-path-maps-into-integration-header-and-query|_post_until_ok#24|AssertionError|raise AssertionError(f"POST {url} never answered 200 within {budget:.0f}s; last {status!r} {text[:200]!r}")
Issue-Key: apigateway.integration-request-mapping-from-unknown-method-source-rejected|_echoed_ref#21|AssertionError|raise AssertionError(f"POST {url} never echoed ref {ref!r} within {budget:.0f}s; last {status!r} {text[:200]!r}")
Issue-Key: api-gateway|PutIntegrationResponse|BadRequestException
Issue-Key: apigateway.integration-response-mapping-from-unknown-body-source-rejected|run#23|AssertionError|assert (code, message) == ("BadRequestException", (
Issue-Key: apigateway.percent-encoded-slash-stays-inside-one-path-parameter|run#20|AssertionError|assert got == (200, {"name": "a%2Fb", "route": "/docs/{name}"}), (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# apigateway: 10 causes — REST mapping templates and parameter mapping ($context.*, undefined $stageVariables, #if/#{else}, $util.parseJson, $util.base64Decode, responseOverride read-back, method.request.body sources, integration.response.body, mapping-refusal wording, %2F in a path parameter)

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIntegrationResponse

## Description
Ten net-new root causes in the REST API data plane's Velocity mapping-template engine and its request/response parameter mapping. Each is independent; all were found by the behavioral suite against the apigateway service and all must be closed before this issue is submitted.

Cause 1 of 10: a response template that references $context.deploymentId, $context.domainName, $context.domainPrefix, $context.accountId or $context.isCanaryRequest makes the stage answer 500.
AWS: the mapping-template reference (https://docs.aws.amazon.com/apigateway/latest/developerguide/api-gateway-mapping-template-reference.html) defines these $context keys for every request a stage serves: deploymentId is the id of the deployment the stage currently points at, domainName is the Host authority the caller reached, domainPrefix is its first label, accountId is the API owner's account, and isCanaryRequest is true only for a request the stage's canary served. A template reading them renders their values and the method response is served 200. Smithy: PutIntegrationResponse.responseTemplates is MapOfStringToString — the model places no restriction on which $context keys a template may read, so this is recorded behavior plus the documented variable list.
Emulator: a MOCK integration whose integration response template is e.g. '{"domain": "$context.domainName", "prefix": "$context.domainPrefix", "deployment": "$context.deploymentId", "owner": "$context.accountId"}' is never served: every GET on the deployed stage answers 500 with body {"message": "Internal server error"} until the check's poll deadline. The same happens for '{"canary": "$context.isCanaryRequest", "deployment": "$context.deploymentId"}' and for '{"path": "$context.resourcePath", "deployment": "$context.deploymentId"}'.
Why: a client cannot render the serving deployment, the host it was reached on, or the owning account into a mocked or transformed response at all — the route does not merely render an empty value, it fails the whole request with a 500, which a caller must read as an emulator outage rather than a template it can fix. Every scenario that uses $context.deploymentId as the marker of which deployment a stage serves becomes unobservable.
Fix: the $context variable table of the REST mapping-template evaluator, and the per-request context the data-plane handler populates before rendering an integration response.
Traces: apigateway.response-template-context-domain-and-deployment-name-the-serving-stage, apigateway.response-template-context-is-canary-request-marks-requests-the-canary-serves, apigateway.iam-authorization-set-on-a-deployed-method-applies-only-after-redeploy.

Cause 2 of 10: a template reference to a stage variable the stage does not define makes the stage answer 500 instead of rendering the empty string.
AWS: an unresolved Velocity reference renders as the empty string; a stage whose variables lack the referenced key serves the response with that position empty (recorded behavior; the mapping-template reference documents $stageVariables.<name> as the lookup, with no error for a missing key).
Emulator: a response template '{"first": "$stageVariables.slot000", "extra": "$stageVariables.extra"}' served by a stage that defines slot000 but not 'extra' answers 500 {"message": "Internal server error"}; the same template starts working only once 'extra' is added. '{"tier": "$stageVariables.tier", "flavour": "$stageVariables.flavour", ...}' on a stage defining only tier likewise never answers 200.
Why: a template written for a variable a canary adds (or one that is simply optional) breaks the route for every request instead of rendering blank, so stage-variable-driven configuration cannot be used at all, and canary stageVariableOverrides are unobservable.
Fix: the $stageVariables resolution in the REST mapping-template evaluator — an absent key must resolve to the empty string, not raise.
Traces: apigateway.stage-holding-100-variables-update-adding-101st-rejected-until-one-is-removed, apigateway.canary-stage-variable-override-adds-a-variable-only-canary-requests-see.

Cause 3 of 10: a response template using #if / #{else} / #end makes the stage answer 500.
AWS: VTL conditionals are supported in mapping templates. #if is false only for the boolean false (or a null reference's falsity rules); a header absent from the request and a reference never assigned both read as a set empty string, which #if takes as TRUE, and the string 'false' is a non-empty string, so #if($flag) is true for it while #if($flag == 'false') is also true. The route is served 200 with the rendered conditionals.
Emulator: '#set($flag = $input.params(\'x-flag\'))' followed by keys rendered as "#if($flag)yes#{else}no#end" answers 500 {"message": "Internal server error"} on every GET, with no header set and with x-flag set.
Why: any template with a conditional — the common way to branch a mocked response — takes the whole route down with a 500 rather than rendering either branch.
Fix: the directive support of the REST mapping-template evaluator (#if/#{else}/#end parsing and the truthiness rule for an empty-string reference).
Traces: apigateway.response-template-if-condition-truthiness-of-absent-and-false-strings.

Cause 4 of 10: $util.parseJson applied to a top-level JSON value that is not an object or array yields that value instead of nothing.
AWS: $util.parseJson of a top-level number, bare text or boolean does not produce a usable object; rendering the parsed result produces an empty value and an equality test against the source text is false (recorded behavior only — the mapping-template reference documents $util.parseJson(jsonString) as taking a JSON string and returning an object representation).
Emulator: for a top-level 41 the template rendered {"shown": "41", "equal": "yes"}; the recorded answer is {"shown": "", "equal": "no"}.
Why: a template that guards on whether a backend payload parsed to a structure takes the wrong branch, silently echoing scalar text where AWS renders nothing.
Fix: the $util.parseJson implementation in the REST mapping-template evaluator.
Traces: apigateway.response-template-parse-json-top-level-list-number-text-and-boolean.

Cause 5 of 10: $util.base64Decode does not accept the URL-safe alphabet (and unpadded/noisy input), so it decodes to the wrong bytes.
AWS: $util.base64Decode tolerates the URL-safe alphabet ('-' for '+', '_' for '/'), missing padding and non-alphabet noise, decoding to the same bytes the standard form decodes to (recorded behavior only).
Emulator: the url-safe form 'R3LDvMOfZSB-Pz4gfj4_w6k=' answered 200 with body b'Gr\xc3\xbc\xc3\x9fe O\xcf\x88\x1f\xef\xbf\xbd\xef\xbf\xbd:' where the recorded decode is b'Gr\xc3\xbc\xc3\x9fe ~?> ~>?\xc3\xa9' — '-' and '_' were taken as standard-alphabet characters rather than remapped. (The quoted bytes are the check's own payload; the requirement is the alphabet mapping, not these bytes.)
Why: a template decoding a URL-safe base64 value — the form JWT segments and signed tokens use — silently produces corrupted bytes rather than the original payload.
Fix: the $util.base64Decode implementation in the REST mapping-template evaluator.
Traces: apigateway.mock-response-template-base64-decode-accepts-url-safe-unpadded-and-noisy-input.

Cause 6 of 10: a response template reading $context.responseOverride.header.<name> back sees its OWN value instead of the value the request template set, which is the one actually served.
AWS: when both the integration request template and the integration response template set the same $context.responseOverride.header entry, the request template's value wins and is served; a read of that entry from the response template reads back the winning (request-template) value (https://docs.aws.amazon.com/apigateway/latest/developerguide/apigateway-override-request-response-parameters.html).
Emulator: the served status and headers were right (202 with X-Lane: from-request and X-Late: late-only), but the body rendered from '{"lane": "$context.responseOverride.header.X-Lane"}' in the response template was {"lane": "from-response"} instead of {"lane": "from-request"}.
Why: the override map the response template reads is not the map that is served, so a template that echoes its own overrides into the body reports a header value the client never receives.
Fix: the $context.responseOverride store in the REST mapping-template evaluator — the response template's write must not shadow an earlier request-template write in the value it reads back.
Traces: apigateway.mock-request-template-response-override-holds-against-the-response-template.

Cause 7 of 10: an integration request parameter sourced from method.request.body.<JSONPath> makes the route answer 500.
AWS: method.request.body.<JSONPath> is a documented integration-request parameter source (https://docs.aws.amazon.com/apigateway/latest/developerguide/rest-api-parameter-mapping-sources.html): the named field of the client's JSON body is sent to the backend as the mapped header or query-string value, per request, and a path naming no field of the body sends an empty value. PutIntegration stores the mapping (GetIntegration reads it back) and the stage serves 200.
Emulator: GetIntegration reads the mapping back correctly, but every POST through the deployed stage answers 500 {"message": "Internal server error"} — e.g. requestParameters {"integration.request.header.x-sku": "method.request.body.line.sku", "integration.request.querystring.qty": "method.request.body.line.count"} never reaches the backend.
Why: body-sourced parameter mapping, the standard way to lift a field out of a request body into a backend header or query value, is unusable: the request fails outright instead of being forwarded.
Fix: the integration-request parameter mapping in the data-plane handler — resolving a method.request.body.<JSONPath> source against the buffered request body.
Traces: apigateway.method-request-body-json-path-maps-into-integration-header-and-query, apigateway.integration-request-mapping-from-unknown-method-source-rejected.

Cause 8 of 10: PutIntegrationResponse refuses the whole-body source 'integration.response.body'.
AWS: a method response header may be mapped from integration.response.body.<JSONPath> for one field OR from integration.response.body for the whole backend body; both are accepted and stored, and a path naming no field sends its header empty (https://docs.aws.amazon.com/apigateway/latest/developerguide/rest-api-parameter-mapping-sources.html). Smithy: PutIntegrationResponse.responseParameters is MapOfStringToString with no modeled constraint on the value.
Emulator: PutIntegrationResponse with responseParameters {"method.response.header.X-Whole-Body": "integration.response.body"} is refused 400 BadRequestException 'Invalid mapping expression specified: integration.response.body; an integration response parameter value must be a static value enclosed in single quotes, integration.response.header.{name}, integration.response.body.{JSON-expression}, context.{variable} or stageVariables.{name}'. The validator's own sentence lists integration.response.body.{JSON-expression} but rejects the bare form it is the general case of.
Why: a client cannot copy the backend body into a response header at all; the call is refused at configuration time, so the API can never be created.
Fix: the responseParameters source validation for PutIntegrationResponse (its handler's mapping-expression validator) — 'integration.response.body' with no JSON expression must be accepted.
Traces: apigateway.integration-response-body-json-path-fills-method-response-headers.

Cause 9 of 10: the BadRequestException message for an unknown integration-response mapping source is not AWS's wording.
AWS: PutIntegrationResponse refuses a responseParameters value that is not a quoted static value, integration.response.header.<name>, integration.response.body[.<JSONPath>], context.<variable> or stageVariables.<name> with 400 BadRequestException and message 'Invalid mapping expression specified: Validation Result: warnings : [], errors : [Invalid mapping expression specified: <source>]'. Fixed text: 'Invalid mapping expression specified: Validation Result: warnings : [], errors : [Invalid mapping expression specified: ' and the closing ']'; the only variable part is <source>, the rejected expression copied from the request (here 'integration.response.payload.ticket.ref').
Emulator: the code is right (BadRequestException) but the message is 'Invalid mapping expression specified: integration.response.payload.ticket.ref; an integration response parameter value must be a static value enclosed in single quotes, integration.response.header.{name}, integration.response.body.{JSON-expression}, context.{variable} or stageVariables.{name}' — emulator-authored prose in place of AWS's Validation Result envelope.
Why: a client or CDK/CFN provider that matches on the refusal text (or surfaces it to a user) sees a sentence AWS never sends, so the diagnosis it reports is wrong.
Fix: the mapping-expression validator's error message in the PutIntegrationResponse handler.
Traces: apigateway.integration-response-mapping-from-unknown-body-source-rejected.

Cause 10 of 10: a percent-encoded slash in a path segment is decoded before binding, so %2F splits or alters the path parameter.
AWS: %2F inside one path segment stays inside that segment and the greedy-less path parameter binds the still-encoded text: GET /docs/a%2Fb on a route /docs/{name} binds name = 'a%2Fb' and $context.resourcePath is '/docs/{name}'.
Emulator: the same request answered 200 with {'name': 'a/b', 'route': '/docs/{name}'} — the parameter was percent-decoded before binding.
Why: a client that encodes a slash to keep an identifier in one segment gets a value with a raw '/' in it, so an id, key or path-like name round-trips wrong and downstream routing or lookups by that value fail.
Fix: path-parameter binding in the data-plane router — bind the raw (still percent-encoded) segment text.
Traces: apigateway.percent-encoded-slash-stays-inside-one-path-parameter.

## Evidence
All failures are from the behavioral suite's apigateway service, run against the emulator in this checkout.

Cause 1 — AssertionError: the stage never rendered the expected body: 500 '{"message": "Internal server error"}' (both $context response-template checks); AssertionError: the unsigned GET on the NONE method: never answered as expected, last answer was (500, '{"message": "Internal server error"}').
Cause 2 — AssertionError: the stage at 100 variables served 500 {'message': 'Internal server error'}; AssertionError: the base deployment before any canary: no run of 5 answers equal to {'tier': 'base', 'flavour': '', 'deployment': '<id>'} in 5.0s; last answers [None, None, None, None, None].
Cause 3 — AssertionError: GET /flag answered 500: '{"message": "Internal server error"}'.
Cause 4 — AssertionError: a top-level 41 should parse to an empty value; rendered {'shown': '41', 'equal': 'yes'} (expected {'shown': '', 'equal': 'no'}).
Cause 5 — AssertionError: the url-safe form 'R3LDvMOfZSB-Pz4gfj4_w6k=' should decode to the same b'Gr\xc3\xbc\xc3\x9fe ~?> ~>?\xc3\xa9', got 200 b'Gr\xc3\xbc\xc3\x9fe O\xcf\x88\x1f\xef\xbf\xbd\xef\xbf\xbd:'.
Cause 6 — AssertionError: the response template should read the request template's X-Lane back, got '{"lane": "from-response"}' (expected {"lane": "from-request"}); the served status/headers 202 / X-Lane: from-request / X-Late: late-only were correct.
Cause 7 — AssertionError: POST https://<host>/<api>/live/order never answered 200 within 10s; last 500 '{"message": "Internal server error"}'; AssertionError: POST https://<host>/<api>/beta/entry never echoed ref 'r-<hex>' within 10s; last 500 '{"message": "Internal server error"}'.
Cause 8 — botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the PutIntegrationResponse operation: Invalid mapping expression specified: integration.response.body; an integration response parameter value must be a static value enclosed in single quotes, integration.response.header.{name}, integration.response.body.{JSON-expression}, context.{variable} or stageVariables.{name}. Expected: the call accepted and the X-Whole-Body header carrying the whole backend body.
Cause 9 — AssertionError: an unknown mapping source must be refused; got 'BadRequestException' 'Invalid mapping expression specified: integration.response.payload.ticket.ref; an integration response parameter value must be a static value enclosed in single quotes, ...'. Expected message: 'Invalid mapping expression specified: Validation Result: warnings : [], errors : [Invalid mapping expression specified: integration.response.payload.ticket.ref]'.
Cause 10 — AssertionError: GET /docs/a%2Fb answered (200, {'name': 'a/b', 'route': '/docs/{name}'}), expected one segment bound as 'a%2Fb'.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (run_behavioral_suite).
2. Re-replay the checks listed in trace_ids; all are under the '### apigateway' heading.
3. Minimal repros per cause:
   - Causes 1-3: CreateRestApi (REGIONAL) -> CreateResource -> PutMethod(GET, NONE) -> PutIntegration(type=MOCK, requestTemplates {'application/json': '{"statusCode": 200}'}) -> PutMethodResponse(200) -> PutIntegrationResponse(200) with a responseTemplate that reads $context.deploymentId (c1), $stageVariables.<undefined> (c2), or uses #if(...)yes#{else}no#end (c3) -> CreateDeployment(stageName) -> GET the stage path: each answers 500 {"message": "Internal server error"}.
   - Cause 4: responseTemplate calling $util.parseJson on a top-level number and rendering the result.
   - Cause 5: responseTemplate calling $util.base64Decode on 'R3LDvMOfZSB-Pz4gfj4_w6k='.
   - Cause 6: set $context.responseOverride.header.X-Lane in the MOCK request template and again in the response template, then render $context.responseOverride.header.X-Lane in the response body.
   - Cause 7: PutIntegration(type=HTTP) with requestParameters {'integration.request.header.x-sku': 'method.request.body.line.sku'}, deploy, POST {"line": {"sku": "s"}}.
   - Cause 8: PutIntegrationResponse with responseParameters {'method.response.header.X-Whole-Body': 'integration.response.body'}.
   - Cause 9: PutIntegrationResponse with responseParameters {'method.response.header.X-Ticket': 'integration.response.payload.ticket.ref'} and read the refusal message.
   - Cause 10: CreateResource pathPart '{name}' under /docs, deploy, GET /docs/a%2Fb and read the bound parameter.
