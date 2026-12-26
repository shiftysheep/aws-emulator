Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping
Issue-Key: acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping|_refusal#19|AssertionError|raise AssertionError("the call was accepted, expected a refusal")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 123e86687669bad9946b7b2f41cf597e1a2a0564

# acm__apigateway__apigatewayv2: CreateRoutingRule accepts an InvokeApi action naming an HTTP API on a ROUTING_RULE_THEN_BASE_PATH_MAPPING domain instead of refusing it 400 BadRequestException

> _Note: this issue was identified against the code base at commit `123e86687669bad9946b7b2f41cf597e1a2a0564`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRoutingRule

## Description
One net-new root cause, grounded in the failing behavioral check acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping.

=== Cause 1 of 1: the routing-rule target's API protocol type is never validated, so a rule to an HTTP API is accepted ===
AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json): CreateRoutingRule POST /v2/domainnames/{DomainName}/routingrules, success code 201, required members Actions -> __listOfRoutingRuleAction, Conditions -> __listOfRoutingRuleCondition and Priority -> RoutingRulePriority @range 1..1000000; modeled errors BadRequestException (client, httpError 400), ConflictException (409), NotFoundException (404), TooManyRequestsException (429). Recorded behavior for the rule: routing rules only route to REST (v1) APIs, so a CreateRoutingRule on a custom domain whose routingMode is ROUTING_RULE_THEN_BASE_PATH_MAPPING whose Actions[].InvokeApi.ApiId resolves to an API with ProtocolType HTTP (or WEBSOCKET) is refused 400 BadRequestException with the message "Invalid API protocol type. Only the REST protocol type is supported." — the whole sentence is fixed text for this error class and interpolates NOTHING from the request (no ApiId, no domain name, no protocol name). The refusal is state-dependent on the TARGET, not on the request shape: the byte-identical call naming a deployed REST API at another Priority succeeds 201, and after the refusal ListRoutingRules on the domain still holds only the REST rule.
The same check also asserts the sibling refusal on CreateApiMapping POST /v2/domainnames/{DomainName}/apimappings (same modeled error set) for an HTTP API on a RoutingRules-mode domain — 400 BadRequestException "Currently, APIs with a protocol type of HTTP or WEBSOCKET cannot be associated to domains that have a routingMode that uses RoutingRules." (again entirely fixed text) — but the check never reaches that leg because it aborts on the CreateRoutingRule divergence above; a fixer should close the protocol gate on both entry points so the whole check can run.
Emulator: CreateRoutingRule(DomainName=<ROUTING_RULE_THEN_BASE_PATH_MAPPING domain>, Priority=20, Conditions=[{MatchHeaders:{AnyOf:[{Header:'x-version', ValueGlob:'beta*'}]}}], Actions=[{InvokeApi:{ApiId:<HTTP API id>, Stage:'live'}}]) SUCCEEDS — the call is accepted and a rule is created (AssertionError: "the call was accepted, expected a refusal" raised from the check's _refusal helper). No BadRequestException is raised, so the target API's ProtocolType is never consulted when the rule is stored.
Why: a client relying on AWS's behavior configures a domain the emulator reports as valid and AWS refuses. The rule the emulator persists can never route anything (an HTTP API is not a legal routing-rule target), so the misconfiguration surfaces as an unexplained data-plane failure locally and as a 400 at create time in AWS; a caller that branches on BadRequestException with this text never sees the refusal, and the negative class (domain must hold only the REST rule) cannot be exercised at all.
Fix: target validation in the CreateRoutingRule handler of the apigatewayv2 crate — resolve Actions[].InvokeApi.ApiId against existing APIs and refuse with BadRequestException when the resolved API's ProtocolType is not REST, before the rule is stored; the equivalent gate belongs in the CreateApiMapping handler for a domain whose routingMode uses RoutingRules.
Traces: acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping.

Related open issue that does NOT cover this cause and does not carry this check's replay key: 20261027T053233Z-apigatewayv2-9-net-new-root-causes-api-mapping.md — its causes 4 and 5 are CreateRoutingRule's duplicate-Priority guard and its unresolvable-ApiId guard under the apigatewayv2 service token; neither is the protocol-type gate on a resolvable HTTP API, and the HTTP-API refusal wording above appears nowhere in it. 20261214T185508Z-acm-apigateway-apigatewayv2-a-rest-custom-domain-in.md concerns the data plane of a ROUTING_RULE_THEN_BASE_PATH_MAPPING domain (header-priority routing never served), not this control-plane refusal.

## Evidence
Check acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping [mismatch]:
  File "check_acm__apigateway__apigatewayv2_routing_rule_domain_refuses_http_api_rule_and_mapping.py", line 172, in run
    got = _refusal(lambda: rule_to(http_id, 20))
  File "...", line 122, in _refusal
    raise AssertionError("the call was accepted, expected a refusal")
  AssertionError: the call was accepted, expected a refusal

Expected (AWS): CreateRoutingRule naming an HTTP API -> HTTP 400 BadRequestException, Error.Code 'BadRequestException', Error.Message 'Invalid API protocol type. Only the REST protocol type is supported.' (entire sentence is fixed text; no variable parts), no rule created, ListRoutingRules still == [(10, <rest api id>)].
Actual (emulator): the CreateRoutingRule call returns success (201 with a RoutingRuleId) for Actions=[{InvokeApi:{ApiId:<HTTP ProtocolType api>, Stage:'live'}}], Priority=20, on a domain created with routingMode='ROUTING_RULE_THEN_BASE_PATH_MAPPING'.

Positive controls in the same check that PASSED before the divergence: CreateDomainName echoes routingMode='ROUTING_RULE_THEN_BASE_PATH_MAPPING'; the identical routing rule to the deployed REGIONAL REST API at Priority=10 is accepted; CreateApiMapping(ApiMappingKey='r') to the REST API is accepted. So only the protocol-type gate on the rule target is missing.

Not reached because the check aborts here (asserted by the same check, listed for the fixer): CreateApiMapping(DomainName=<same domain>, ApiId=<HTTP api>, Stage='live', ApiMappingKey='h') -> expected 400 BadRequestException 'Currently, APIs with a protocol type of HTTP or WEBSOCKET cannot be associated to domains that have a routingMode that uses RoutingRules.'

## Steps to Reproduce
Boot the emulator from this checkout and point an SDK at it (region/account per the environment).
1. apigateway: CreateRestApi(endpointConfiguration={'types': ['REGIONAL']}), add GET /x with a MOCK integration and CreateDeployment(stageName='live').
2. apigatewayv2: CreateApi(Name=..., ProtocolType='HTTP') and CreateStage(StageName='live') -> note <http api id>.
3. acm: ImportCertificate a self-signed RSA-2048 cert/key for '<name>.example.com'.
4. apigateway: CreateDomainName(domainName='<name>.example.com', regionalCertificateArn=<that arn>, securityPolicy='TLS_1_2', endpointConfiguration={'types': ['REGIONAL']}, routingMode='ROUTING_RULE_THEN_BASE_PATH_MAPPING') and confirm the response echoes routingMode.
5. apigatewayv2: CreateRoutingRule(DomainName=<domain>, Priority=10, Conditions=[{'MatchHeaders': {'AnyOf': [{'Header': 'x-version', 'ValueGlob': 'beta*'}]}}], Actions=[{'InvokeApi': {'ApiId': <rest api id>, 'Stage': 'live'}}]) -> 201 (positive control), and CreateApiMapping(DomainName=<domain>, ApiId=<rest api id>, Stage='live', ApiMappingKey='r') -> 201.
6. apigatewayv2: CreateRoutingRule(DomainName=<domain>, Priority=20, same Conditions, Actions=[{'InvokeApi': {'ApiId': <http api id>, 'Stage': 'live'}}]) -> EXPECT 400 BadRequestException 'Invalid API protocol type. Only the REST protocol type is supported.'; the emulator returns 201 instead.
7. apigatewayv2: CreateApiMapping(DomainName=<domain>, ApiId=<http api id>, Stage='live', ApiMappingKey='h') -> EXPECT 400 BadRequestException 'Currently, APIs with a protocol type of HTTP or WEBSOCKET cannot be associated to domains that have a routingMode that uses RoutingRules.'
8. ListRoutingRules(DomainName=<domain>) must hold only the Priority 10 REST rule and GetApiMappings only the key 'r' mapping.
9. Re-replay acm__apigateway__apigatewayv2.routing-rule-domain-refuses-http-api-rule-and-mapping to confirm.
