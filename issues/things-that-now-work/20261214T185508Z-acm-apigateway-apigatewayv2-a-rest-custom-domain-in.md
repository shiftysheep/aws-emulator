Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping
Issue-Key: acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping|_rules_live#21|Timeout|time.sleep(backoff)
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 3ae91e7f9591c368cb9830e75272e852e0215773

# acm__apigateway__apigatewayv2: a REST custom domain in ROUTING_RULE_THEN_BASE_PATH_MAPPING mode never serves a routing-rule request — the header-priority check reaches no verdict inside the whole 60 s budget

> _Note: this issue was identified against the code base at commit `3ae91e7f9591c368cb9830e75272e852e0215773`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRoutingRule

## Description
Cause 1 of 1: after the control plane accepts a REGIONAL REST custom domain with routingMode=ROUTING_RULE_THEN_BASE_PATH_MAPPING, a base path mapping and two apigatewayv2 routing rules, no request sent to the domain is ever answered 200, so the check consumes the entire replay budget and grades nothing.

Why this is not already covered: open issue issues/things-that-do-not-work/20261213T015153Z-acm-apigateway-apigatewayv2-2-net-new-causes-a.md names this very check in its Issue-Trace-Ids, but its replay key is a PublishedUrlRejected at the FIRST dial ('d-usssj8aw6b.execute-api.us-west-2.localhost' was not a host the emulator serves) — i.e. its cause 1 is the published regionalDomainName — and the replay report did not mark this check OWNED. In this replay the dial is no longer refused that way (a sibling check of the same replay reached a 200 through a REST custom domain), so the failure has moved downstream of the published host and is a distinct, net-new cause: the routing-rule data plane itself never answers. Open issue 20261212T034528Z-acm-apigateway-apigatewayv2-cloudformati-acm-apigateway-apigatewayv2-cloudformation-the-cfn-declared-apigatewayv2.md describes the same hang for the CloudFormation-declared RoutingRule estate (a different service token and check) and likewise does not carry this check's key.

AWS: Smithy (apigatewayv2) CreateRoutingRule POST /v2/domainnames/{DomainName}/routingrules with Priority, Conditions (MatchHeaders.AnyOf[{Header, ValueGlob}] / MatchBasePaths) and Actions (InvokeApi{ApiId, Stage}); apigateway CreateDomainName carries routingMode (ROUTING_RULE_THEN_BASE_PATH_MAPPING). Beyond the model this is recorded behavior (references: https://docs.aws.amazon.com/apigateway/latest/developerguide/rest-api-routing-rules.html and https://docs.aws.amazon.com/apigateway/latest/developerguide/rest-api-routing-mode.html): once the rules exist and the domain is AVAILABLE, a GET /x to the domain is answered 200 by the stage the matching rule names — the lowest Priority number wins when two rules match, the header NAME matches case-insensitively, the ValueGlob matches case-sensitively, and a request no rule matches falls through to the base path mapping's API.

Emulator: every control-plane leg is accepted (CreateDomainName echoes routingMode=ROUTING_RULE_THEN_BASE_PATH_MAPPING, the '(none)' base path mapping and both CreateRoutingRule calls succeed, the domain reaches domainNameStatus=AVAILABLE), and then no request to the published regionalDomainName is ever answered 200: the check is killed by the harness with 'Check timed out after 60.0s' having produced no verdict. Hypothesis (the run reports only the budget kill, not a line): the hang is in the bounded read-until-served loop that asks GET /x with {'x-version': 'alpha'} and {'x-version': 'beta'} and waits for a 200 (its own budget is 900 s, far past the 60 s harness cap) — either the routing-rule dispatcher is not wired into the custom-domain front door at all, or the front door accepts the connection and never completes an HTTP response.

Why: routing rules are the supported way to put several REST APIs behind one production domain. A client that creates them exactly as on AWS sees a control plane that reports success and a data plane that answers nothing: requests hang rather than being answered or refused, so a caller cannot tell a misconfiguration from an emulator gap and no timeout/retry logic ported from AWS behaves the same. Nothing about priority ordering, header-name case-insensitivity or the base-path fallback can be observed.

Fix: the custom-domain data plane for apigateway domains whose routingMode uses routing rules — the front door serving the published regionalDomainName must evaluate the domain's routing rules (ascending Priority, case-insensitive header name, case-sensitive ValueGlob) and invoke the named ApiId/Stage, fall back to the base path mapping when no rule matches, and always complete an HTTP response rather than leaving the connection open.

Blocked assertions of this check (ungraded; re-replay rather than assume they pass): x-version 'beta' (both rules match) -> the Priority 100 API; 'alpha', 'X-VERSION: gamma' and 'Beta' -> the Priority 200 glob '*a' API; 'bet' and no header -> the base path mapping's API; and ListRoutingRules holding exactly the two rules with priorities 100 and 200.

Traces: acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping (mismatch).

## Evidence
Check acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping [mismatch]:

  Error: Check timed out after 60.0s

Expected (AWS): with routingMode='ROUTING_RULE_THEN_BASE_PATH_MAPPING', a '(none)' base path mapping to the fallback API and rules (Priority 100, x-version glob 'beta*' -> API 'beta'; Priority 200, x-version glob '*a' -> API 'suffix'), each GET /x to the custom domain is answered 200 with the mock body naming the API the gateway selected: 'beta' -> beta, 'alpha' -> suffix, 'X-VERSION: gamma' -> suffix, 'Beta' -> suffix, 'bet' -> fallback, no header -> fallback.
Actual (emulator): no GET /x to the domain is ever answered 200; the check produces no verdict and is killed at the 60 s harness budget. The control-plane legs preceding the first dial all succeed (CreateDomainName echoing the routing mode, CreateBasePathMapping, two CreateRoutingRule calls, GetDomainName reaching AVAILABLE).

The previous replay of this same check died immediately at the first dial with simparity.published.PublishedUrlRejected on a 'd-<id>.execute-api.<region>.localhost' regionalDomainName (open issue 20261213T015153Z, cause 1); it now consumes the whole budget instead, so the dial is no longer refused up front and the failure sits in the data plane behind it. Host, port and generated ids are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, point the SDKs at it, and replay the check id in trace_ids.
2. Create three REGIONAL REST APIs ('fallback', 'beta', 'suffix'), each with a MOCK GET /x returning 200 and body '{"api": "<label>"}', deployed to stage 'live'.
3. acm:ImportCertificate a self-signed RSA-2048 cert/key for <label>.example.com.
4. apigateway:CreateDomainName(domainName=<domain>, regionalCertificateArn=<arn>, securityPolicy='TLS_1_2', endpointConfiguration={types:[REGIONAL]}, routingMode='ROUTING_RULE_THEN_BASE_PATH_MAPPING') — the echoed routingMode assertion passes today.
5. apigateway:CreateBasePathMapping(domainName=<domain>, restApiId=<fallback>, stage='live').
6. apigatewayv2:CreateRoutingRule(DomainName=<domain>, Priority=100, Conditions=[{MatchHeaders:{AnyOf:[{Header:'x-version', ValueGlob:'beta*'}]}}], Actions=[{InvokeApi:{ApiId:<beta>, Stage:'live'}}]) and the same with Priority=200, ValueGlob='*a', ApiId=<suffix>.
7. Poll GetDomainName to domainNameStatus='AVAILABLE' and take regionalDomainName.
8. Open TLS to that host with SNI/Host = <domain> and send 'GET /x' with header x-version: alpha, then beta. EXPECT each to be answered 200 with the selected API's body. Observed: no 200 ever arrives; the scenario is killed at the harness budget with no verdict.
9. With the data plane answering, grade the full matrix in the description and ListRoutingRules holding exactly the Priority 100 and Priority 200 rules.
