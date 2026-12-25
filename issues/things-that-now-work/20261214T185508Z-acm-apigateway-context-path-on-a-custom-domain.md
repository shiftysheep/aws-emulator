Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime
Issue-Key: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime|run#21|AssertionError|assert json.loads(body) == {
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 3ae91e7f9591c368cb9830e75272e852e0215773

# acm__apigateway: $context.path on a custom-domain request is the rewritten execute-api path '/<stage>/<resource>' instead of the path the client sent to the custom domain

> _Note: this issue was identified against the code base at commit `3ae91e7f9591c368cb9830e75272e852e0215773`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBasePathMapping

## Description
Cause 1 of 1: a request served through a REGIONAL REST custom domain's EMPTY base path mapping resolves $context.path to the internal execute-api path (stage name prefixed) rather than to the request target the client actually sent to the custom domain.

Why this is not already covered: open issue issues/things-that-do-not-work/20261209T133528Z-acm-apigateway-2-causes-createdomainname-accepts-an-edge.md carries this service token and describes the custom domain's base-path routing as UNREACHABLE; in this replay the custom domain IS reached and answers 200 through the mapping, and the divergence is the value of one request-context variable in the served body. That issue does not carry this check's replay key and its cause 2 (unreachability) is a different defect; no open issue describes a wrong $context.path.

AWS: the apigateway Smithy model declares no shape for the request context, so this is recorded behavior plus the documented rule (API Gateway developer guide, '$context variables for data models, authorizers, mapping templates, and CloudWatch access logging': $context.path is 'The request path. For example, for a non-proxy request URL of https://{rest-api-id}.execute-api.{region}.amazonaws.com/{stage-name}/root/child, the $context.path value is /{stage-name}/root/child'). The value is therefore the path of the request AS RECEIVED on the host that served it. On a custom domain the stage is supplied by the base path mapping and is NOT part of the URL, so a GET /x through the '(none)' base path mapping resolves $context.path to '/x' (while $context.resourcePath is '/x', $context.stage is the mapped stage, $context.domainName is the custom domain and $context.domainPrefix is its first label). Recorded behavior for this scenario: the MOCK integration template renders {"api": "A", "domainName": "<custom domain>", "domainPrefix": "<first label>", "path": "/x", "resourcePath": "/x", "stage": "live"}.

Emulator: the same request is answered 200 with every other context variable correct but path carrying the stage segment — observed body '{"api": "A", "domainName": "sim2real-cd-8dc20e9be0e5.example.com", "domainPrefix": "sim2real-cd-8dc20e9be0e5", "path": "/live/x", "resourcePath": "/x", "stage": "live"}'. The fixed part of the divergence is the '/<stage>' prefix inserted into path; the domain label and the stage name 'live' are per-run values taken from the request and the mapping, not part of the requirement. Hypothesis: the custom-domain front door rewrites the request target onto the execute-api form '/{stage}/{resource}' before building the request context, and the context builder reads the rewritten target instead of the received one.

Why: $context.path reaches clients through mapping templates, Lambda proxy events (requestContext.path) and access-log formats. A client that builds links, routes, authorizes or analyses logs from it gets a path that does not exist on the custom domain ('/live/x' is not served through the '(none)' mapping, which maps '/x'), so behaviour that is correct on AWS diverges here, and a base path mapping with a non-empty base path becomes indistinguishable from the stage prefix.

Fix: the execute-api data-plane request-context builder for custom-domain requests (the component that resolves $context.path / requestContext.path alongside domainName, domainPrefix, resourcePath and stage) — path must be the request target as received on the custom domain, including any base path and excluding the stage segment the mapping supplies.

Blocked downstream assertions of this same check (ungraded; re-replay rather than assume they pass): base path 'v2' reaching API B at its /x resource with path '/v2/x'; an unmapped '/v3/x' answering 403 with x-amzn-ErrorType MissingAuthenticationTokenException and body {"message":"Missing Authentication Token"}; the execute-api twin reporting its own host as $context.domainName; and GetBasePathMappings listing exactly ('(none)', api A, live) and ('v2', api B, live).

Traces: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime (mismatch).

## Evidence
Check acm__apigateway.rest-custom-domain-base-path-routing-at-runtime [mismatch]:

  File "check_acm__apigateway_rest_custom_domain_base_path_routing_at_runtime.py", line 231, in run
    assert json.loads(body) == {
  AssertionError: the empty base path must reach API A with the custom name in $context, got '{"api": "A", "domainName": "sim2real-cd-8dc20e9be0e5.example.com", "domainPrefix": "sim2real-cd-8dc20e9be0e5", "path": "/live/x", "resourcePath": "/x", "stage": "live"}'

Expected (AWS): {"api": "A", "domainName": "<custom domain>", "domainPrefix": "<first label of the custom domain>", "path": "/x", "resourcePath": "/x", "stage": "live"} — the request sent to the custom domain was 'GET /x' with Host/SNI = the custom domain, mapped through the '(none)' base path mapping onto the 'live' stage.
Actual (emulator): identical except "path": "/live/x".

Already matching (do not regress): the request is served 200 through the custom domain; $context.domainName is the custom name (not the execute-api host), $context.domainPrefix is its first label, $context.resourcePath is '/x' and $context.stage is 'live'.

The generated domain label and the loopback host/port the domain is reached on are per-run values; the divergence is the '/<stage>' prefix inserted into $context.path.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, point the SDKs at it, and replay the check id in trace_ids.
2. apigateway:CreateRestApi(endpointConfiguration={types:[REGIONAL]}) twice (API A and API B). On each: GetResources for '/', CreateResource(pathPart='x'), PutMethod(GET, authorizationType='NONE'), PutIntegration(type=MOCK, requestTemplates={'application/json':'{"statusCode": 200}'}), PutMethodResponse(200), PutIntegrationResponse(200, responseTemplates={'application/json': '{"api": "<A|B>", "domainName": "$context.domainName", "domainPrefix": "$context.domainPrefix", "path": "$context.path", "resourcePath": "$context.resourcePath", "stage": "$context.stage"}'}), CreateDeployment(stageName='live').
3. acm:ImportCertificate a self-signed RSA-2048 cert/key for <label>.example.com.
4. apigateway:CreateDomainName(domainName=<label>.example.com, regionalCertificateArn=<that arn>, securityPolicy='TLS_1_2', endpointConfiguration={types:[REGIONAL]}).
5. CreateBasePathMapping(domainName=<domain>, restApiId=<API A>, stage='live') (empty base path) and CreateBasePathMapping(domainName=<domain>, basePath='v2', restApiId=<API B>, stage='live').
6. Poll GetDomainName until domainNameStatus == 'AVAILABLE' and take regionalDomainName.
7. Open TLS to that host with SNI and Host = <domain> and send 'GET /x HTTP/1.1'.
8. ASSERT the 200 body has "path": "/x". Observed: "path": "/live/x" (every other context member matches).
9. Repeat with 'GET /v2/x' (expect "api": "B", "path": "/v2/x", "resourcePath": "/x") and with 'GET /v3/x' (expect 403, x-amzn-ErrorType: MissingAuthenticationTokenException, body {"message":"Missing Authentication Token"}) — both currently ungraded.
