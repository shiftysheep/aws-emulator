Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.body-validator-exclusive-minimum-refuses-the-bound-itself-rejected apigateway.body-validator-refuses-quantity-not-a-multiple-of-the-pack-size apigateway.body-validator-refuses-value-matching-both-one-of-branches apigateway.mock-request-template-value-changed-by-escape-javascript-rejected-400 apigateway.mock-response-template-escape-javascript-escapes-line-breaks-and-non-ascii-as-unicode apigateway.request-template-escape-javascript-writes-non-ascii-as-unicode-escapes apigateway.mock-request-override-values-read-back-in-the-same-request-template apigateway.request-template-response-override-carries-into-the-method-response apigateway.response-template-reads-the-request-override-the-request-template-set apigateway.put-method-unknown-authorization-type-rejected-lower-case-stored-canonical apigateway.update-method-replace-authorization-type-unknown-value-rejected apigateway.get-sdk-ruby-parameters-name-the-generated-gem apigateway.ruby-sdk-parameters-name-the-generated-gem apigateway.openapi3-request-authorizer-ttl-past-3600-rejected-while-3600-imports apigateway.flush-caches-bypass-ttl apigateway.response-template-context-request-id-names-each-invoke apigateway.private-api-default-name-resolves-to-execute-api-endpoint-addresses-in-the-vpc apigateway.private-api-endpoint-specific-name-is-not-answered-until-the-endpoint-is-associated-rejected apigateway.regional-custom-domain-cname-in-the-vpc-answers-the-execute-api-endpoint-addresses apigateway.deploy-authorizer-cfn-enforces-identity-source
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.body-validator-exclusive-minimum-refuses-the-bound-itself-rejected|run#20|AssertionError|assert _reasons(over.get("log", "")) == [expected], (
Issue-Key: apigateway.body-validator-refuses-quantity-not-a-multiple-of-the-pack-size|run#23|AssertionError|assert _reasons(part.get("log", "")) == [expected], (
Issue-Key: apigateway.body-validator-refuses-value-matching-both-one-of-branches|run#22|AssertionError|assert _reasons(double.get("log", "")) == [
Issue-Key: apigateway.mock-request-template-value-changed-by-escape-javascript-rejected-400|run#8|AssertionError|assert (status, body) == refused, (
Issue-Key: apigateway.mock-response-template-escape-javascript-escapes-line-breaks-and-non-ascii-as-unicode|run#7|AssertionError|assert (status, body) == (200, expected), (
Issue-Key: apigateway.request-template-escape-javascript-writes-non-ascii-as-unicode-escapes|run#13|AssertionError|assert got == (201, {"escaped": "upper-hex"}), (
Issue-Key: apigateway.mock-request-override-values-read-back-in-the-same-request-template|run#13|AssertionError|assert status == 200, (
Issue-Key: apigateway.request-template-response-override-carries-into-the-method-response|run#14|AssertionError|assert got.status_code == 418, (
Issue-Key: apigateway.response-template-reads-the-request-override-the-request-template-set|run#15|Timeout|time.sleep(2)
Issue-Key: apigateway.put-method-unknown-authorization-type-rejected-lower-case-stored-canonical|_refusal#11|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {result!r}")
Issue-Key: apigateway.update-method-replace-authorization-type-unknown-value-rejected|_rejection#13|AssertionError|raise AssertionError(f"expected UpdateMethod to be refused; it returned {answer!r}")
Issue-Key: apigateway.get-sdk-ruby-parameters-name-the-generated-gem|run#28|AssertionError|assert spec_names == [gem], f"the gemspec names the gem {spec_names!r}, expected [{gem!r}]"
Issue-Key: apigateway.ruby-sdk-parameters-name-the-generated-gem|_assert_gem#11|AssertionError|assert fields == {"name": gem, "summary": summary}, f"the gemspec declares {fields!r}"
Issue-Key: apigateway.openapi3-request-authorizer-ttl-past-3600-rejected-while-3600-imports|_import_refusal#18|AssertionError|raise AssertionError(f"the import was accepted as API {api.get('name')!r} with "
Issue-Key: apigateway.flush-caches-bypass-ttl|_poll_for_stable_id#30|AssertionError|raise AssertionError(
Issue-Key: apigateway.response-template-context-request-id-names-each-invoke|_ids#19|AssertionError|assert XRID_SHAPE.fullmatch(xrid), (
Issue-Key: apigateway.private-api-default-name-resolves-to-execute-api-endpoint-addresses-in-the-vpc|run#8|AssertionError|assert rcode == 3, f"RCODE {rcode!r} for an unused API id's name before any endpoint exists, expected 3"
Issue-Key: apigateway.private-api-endpoint-specific-name-is-not-answered-until-the-endpoint-is-associated-rejected|_wait_for#10|Timeout|seen = probe()
Issue-Key: apigateway.regional-custom-domain-cname-in-the-vpc-answers-the-execute-api-endpoint-addresses|_wait_for#19|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apigateway: 10 causes — validator reason wording, escapeJavaScript, request overrides, authorizationType enum, SDK gemspec, caching, apigw trace id, import TTL bound, private DNS

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMethod

## Description
Ten distinct root causes in the apigateway emulator, each with its own failing checks. A fixer must close all ten.

Cause 1 of 4... (numbered in full below).

Cause 1 of 10: the request validator's rejection reasons are not AWS's wording.
AWS: when a body validator refuses a request the execution log records 'Request body does not match model schema for content type application/json: ' followed by the json-schema reasons in brackets, e.g. '[numeric instance is not strictly greater than the required minimum 10]', '[remainder of division is not zero (20 / 6)]', '[instance failed to match exactly one schema (matched 2 out of 2)]'; the refusal itself is 400 with x-amzn-ErrorType BadRequestException and body {"message": "Invalid request body"} (recorded behavior only for the reason text; the model types the refusal as BadRequestException/400). The bracketed sentence is fixed text; the bound, the dividend/divisor and the subschema counts are taken from the request's schema and body.
Emulator: logs '[must be > 10 but got 10]', '[20 is not multipleOf 6]' and '[oneOf failed, subschemas 0, 1 matched]'.
Why: anything that reads the execution log to learn which constraint failed (support tooling, log-based assertions, CloudWatch metric filters) cannot match AWS's reason text.
Fix: the reason formatter of the request-validator component used by test-invoke and the execute-api data plane.
Traces: apigateway.body-validator-exclusive-minimum-refuses-the-bound-itself-rejected, apigateway.body-validator-refuses-quantity-not-a-multiple-of-the-pack-size, apigateway.body-validator-refuses-value-matching-both-one-of-branches.

Cause 2 of 10: $util.escapeJavaScript does not escape non-ASCII characters.
AWS: escapeJavaScript renders every non-ASCII character as an upper-case-hex \uXXXX escape, escapes a line break as \n, a quote as \" and a forward slash as \/ — so 'línea 1\nzwei "日" a/b' becomes 'l\u00EDnea 1\nzwei \"\u65E5\" a\/b' and 'café €\nend' becomes 'caf\u00E9 \u20AC\nend' (recorded behavior only; the VTL utility is not in the Smithy model). A request template whose escaped value differs from the raw value is refused 400.
Emulator: leaves non-ASCII literal ('línea 1\nzwei \"日\" a/b', 'Zürich'), so the response body differs and the request that AWS refuses 400 is served 200.
Why: templates that escape user input for JSON/JS embedding emit different bytes than AWS, and a refusal class disappears.
Fix: the escapeJavaScript implementation in the VTL $util of the mapping-template engine.
Traces: apigateway.mock-request-template-value-changed-by-escape-javascript-rejected-400, apigateway.mock-response-template-escape-javascript-escapes-line-breaks-and-non-ascii-as-unicode, apigateway.request-template-escape-javascript-writes-non-ascii-as-unicode-escapes.

Cause 3 of 10: $context.requestOverride / $context.responseOverride set in a request template are not applied.
AWS: a value assigned to $context.requestOverride.* is readable later in the same request template, and $context.responseOverride.status set in the request template reaches the method response (the stage answers 418 in the trace's shape).
Emulator: reading an override back in the same request template makes the MOCK answer 500 {"message": "Internal server error"}; responseOverride.status is ignored and the stage answers 200 with the mapped body; the third check never completes.
Why: the documented override mechanism silently does nothing, and the failure surfaces as a 500 rather than the intended status.
Fix: the request-template evaluation in the integration-request stage — the $context override namespaces and their hand-off to the integration/method response.
Traces: apigateway.mock-request-override-values-read-back-in-the-same-request-template, apigateway.request-template-response-override-carries-into-the-method-response, apigateway.response-template-reads-the-request-override-the-request-template-set.

Cause 4 of 10: PutMethod and UpdateMethod accept an unknown authorizationType.
AWS: authorizationType is one of NONE, AWS_IAM, CUSTOM or COGNITO_USER_POOLS (a lower-case spelling is stored canonically); any other value is refused 400 BadRequestException and nothing is stored. The model types PutMethod.authorizationType as a required String with no enum, so the admissible set is recorded behavior only.
Emulator: PutMethod with authorizationType 'FOO' answers 201 and stores it; UpdateMethod replacing it with 'BAR' answers 200 and stores it.
Why: a typo'd authorization type is persisted and the method is deployed unauthorized rather than being rejected at configure time.
Fix: authorizationType validation in the PutMethod/UpdateMethod handlers.
Traces: apigateway.put-method-unknown-authorization-type-rejected-lower-case-stored-canonical, apigateway.update-method-replace-authorization-type-unknown-value-rejected.

Cause 5 of 10: the generated Ruby SDK's gemspec does not name the gem.
AWS: GetSdk with sdkType 'ruby' and the service-name parameter returns a zip whose .gemspec declares the gem name built from that parameter (the check's expected name is derived from the parameter it passed).
Emulator: the gemspec names no gem at all — the check reads [] / {} where a name declaration must be.
Why: the downloaded SDK cannot be built or installed; `gem build` fails on a nameless gemspec.
Fix: the GetSdk ruby generator's gemspec template, which must interpolate the sdkType parameters.
Traces: apigateway.get-sdk-ruby-parameters-name-the-generated-gem, apigateway.ruby-sdk-parameters-name-the-generated-gem.

Cause 6 of 10: ImportRestApi accepts an OpenAPI 3 request authorizer whose authorizerResultTtlInSeconds exceeds 3600.
AWS: refuses 400 BadRequestException with 'Errors found during import:\n\tUnable to create authorizer '<scheme name>': Authorizer result TTL outside allowable range. TTL must be between 0 and 3600 seconds.\n\tUnable to put method '<method>' on resource at path '<path>': Invalid authorizer ID specified. Setting the authorization type to CUSTOM or COGNITO_USER_POOLS requires a valid authorizer.' and leaves no REST API behind; the bound 0..3600 is the fixed rule, while the scheme name, method and path come from the document.
Emulator: the import is accepted, the API is created and warnings is None.
Why: an authorizer configured outside the allowed cache window is deployed instead of refused, and the import's error contract is missing.
Fix: the x-amazon-apigateway-authorizer validation in the ImportRestApi/PutRestApi document parser.
Traces: apigateway.openapi3-request-authorizer-ttl-past-3600-rejected-while-3600-imports.

Cause 7 of 10: a cache-enabled stage never serves a cached response.
AWS: with the stage cache enabled, repeated identical GETs are answered from the cache for the TTL — five consecutive GETs return one and the same body — until FlushStageCache or a cache-control header forces a refresh.
Emulator: the response never settles: five consecutive GETs within the TTL each reach the integration and return a fresh id, so the TTL-bypass behaviour under test cannot even be set up.
Why: caching is advertised on the stage but has no effect, so latency/consistency behaviour and any assertion about cache hits diverge.
Fix: the stage cache in the execute-api data plane (cache lookup keyed by cacheNamespace/cacheKeyParameters and its TTL).
Traces: apigateway.flush-caches-bypass-ttl.

Cause 8 of 10: the x-amz-apigw-id response header is a UUID, not API Gateway's trace token.
AWS: every execute-api answer carries x-amz-apigw-id as a short (~16-character) base64-style token, distinct from x-amzn-RequestId, and $context.requestId is the request id.
Emulator: emits a 36-character UUID in x-amz-apigw-id.
Why: tooling that parses the gateway trace id (support requests, log correlation, fixtures that assert its shape) sees a value of the wrong form and length. This is the header's format, not one run's value.
Fix: the trace-id generator in the execute-api response serializer.
Traces: apigateway.response-template-context-request-id-names-each-invoke.

Cause 9 of 10: execute-api DNS names are answered wrongly.
AWS: a name under <api-id>.execute-api.<region>.amazonaws.com for an API id that no endpoint serves does not exist — the resolver answers RCODE 3 (NXDOMAIN); an endpoint-specific private name is only answered once the VPC endpoint is associated, and a regional custom-domain CNAME resolves to the execute-api endpoint addresses.
Emulator: answers RCODE 2 (SERVFAIL) for the unused API id's name, and the endpoint-specific-name and regional-custom-domain-CNAME checks never complete within their budget.
Why: a resolver/client cannot distinguish 'no such API' from 'resolution broke'; SERVFAIL makes clients retry and makes negative DNS assertions fail.
Fix: the emulator's DNS responder for execute-api and custom-domain names — unknown names must be NXDOMAIN.
Traces: apigateway.private-api-default-name-resolves-to-execute-api-endpoint-addresses-in-the-vpc, apigateway.private-api-endpoint-specific-name-is-not-answered-until-the-endpoint-is-associated-rejected, apigateway.regional-custom-domain-cname-in-the-vpc-answers-the-execute-api-endpoint-addresses.

Cause 10 of 10: a CloudFormation-deployed TOKEN authorizer's identity-source enforcement never completes.
AWS: a stage fronted by an AWS::ApiGateway::Authorizer with IdentitySource method.request.header.Authorization refuses a request with no such header 401 and admits one that carries it, without the caller having to wait minutes.
Emulator: the check's process outlived its 60 s budget and was killed, so the stack-deployed authorizer never reached the point of refusing or admitting.
Why: the authorizer path either hangs or takes unboundedly long, so clients deploying an authorizer via CloudFormation get no answer.
Fix: the authorizer evaluation path in the execute-api data plane for CloudFormation-provisioned authorizers.
Traces: apigateway.deploy-authorizer-cfn-enforces-identity-source.

## Evidence
Cause 1: AssertionError: the refused test invoke logged ['[must be > 10 but got 10]'], expected ['[numeric instance is not strictly greater than the required minimum 10]']; '[20 is not multipleOf 6]' vs expected '[remainder of division is not zero (20 / 6)]'; '[oneOf failed, subschemas 0, 1 matched]' vs expected '[instance failed to match exactly one schema (matched 2 out of 2)]'.
Cause 2: AssertionError: escapeJavaScript of 'línea 1\nzwei "日" a/b' must render '{"esc": "l\\u00EDnea 1\\nzwei \\"\\u65E5\\" a\\/b"}'; got 200 '{"esc": "línea 1\\nzwei \\"日\\" a\\/b"}'. AssertionError: escapeJavaScript changes 'Zürich', so it must be refused 400; got 200 '{"name": "Zürich"}'. AssertionError: escapeJavaScript('café €\nend') must equal 'caf\u00E9 \u20AC\nend' with upper-case hex; the template routed (200, {'escaped': 'other'}).
Cause 3: AssertionError: overrides read back in the request template must route the MOCK to 200; got 500 '{"message": "Internal server error"}'. AssertionError: responseOverride.status set in the request template must reach the method response as 418; got 200 '{"lane": "mapped"}'. Third check: Check timed out after 60.0s.
Cause 4: AssertionError: the call was accepted where a refusal was expected: HTTPStatusCode 201, 'authorizationType': 'FOO'. AssertionError: expected UpdateMethod to be refused; it returned HTTPStatusCode 200, 'authorizationType': 'BAR'.
Cause 5: AssertionError: the gemspec names the gem [], expected ['stock_6f56dbe3']; AssertionError: the gemspec declares {}.
Cause 6: AssertionError: the import was accepted as API 'sim2real-behav-apigw-ttl-...' with warnings None; expected BadRequestException whose message is 'Errors found during import:\n\tUnable to create authorizer ...TTL must be between 0 and 3600 seconds.\n\tUnable to put method ...'.
Cause 7: AssertionError: the cache never settled on one response for 5 consecutive GETs within 1s; last ids ['650dfce6-...'].
Cause 8: AssertionError: the first x-amz-apigw-id is not a 16-char base64 token: 36 chars, '57f746cf-6388-4abb-b45c-7385db73b57a'.
Cause 9: AssertionError: RCODE 2 for an unused API id's name before any endpoint exists, expected 3; two further checks: Check timed out after 60.0s.
Cause 10: Error: the check timed out: its process outlived its 60s budget and was killed.

## Steps to Reproduce
Cause 1: create a REST API with a body validator and a model using exclusiveMinimum / multipleOf / oneOf; TestInvokeMethod with a body that violates it and read the returned log.
Cause 2: put a MOCK integration whose request template and response template run $util.escapeJavaScript over a value containing non-ASCII characters and a line break; invoke the deployed stage.
Cause 3: in a MOCK integration's request template, set $context.requestOverride.header.X and $context.responseOverride.status=418, then read the override back in the same template; invoke the stage.
Cause 4: PutMethod(..., authorizationType='FOO'); then on a valid method UpdateMethod with op=replace path=/authorizationType value='BAR'.
Cause 5: deploy a stage, GetSdk(sdkType='ruby', parameters={'service.name': '<name>'}), unzip and read the .gemspec.
Cause 6: ImportRestApi with an OpenAPI 3 document whose x-amazon-apigateway-authorizer sets authorizerResultTtlInSeconds=3601.
Cause 7: enable the stage cache, issue five identical GETs inside the TTL and compare the bodies.
Cause 8: invoke any deployed stage and read the x-amz-apigw-id response header.
Cause 9: resolve <unused-api-id>.execute-api.<region>.amazonaws.com and inspect the RCODE.
Cause 10: deploy a CloudFormation stack with AWS::ApiGateway::Authorizer (Type TOKEN, IdentitySource method.request.header.Authorization) and invoke the stage with and without the header.
