Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateStage|4xx->4xx|$.message
Issue-Key: apigateway|CreateStage|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateStage|4xx->4xx|status
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|$.message
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|status
Issue-Key: apigateway|CreateRoute|4xx->2xx|$.message
Issue-Key: apigateway|CreateRoute|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateRoute|4xx->2xx|status
Issue-Key: apigateway|CreateDomainName|4xx->2xx|$.message
Issue-Key: apigateway|CreateDomainName|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateDomainName|4xx->2xx|status
Issue-Key: apigateway|GetStages|2xx->2xx|$.items[*].routeSettings.GET /items
Issue-Key: apigateway|GetStages|2xx->2xx|$.items[*].stageName
Issue-Key: apigateway|GetAuthorizers|2xx->2xx|$.items[*]
Issue-Key: apigateway|GetRoutes|2xx->2xx|$.items[*]
Issue-Key: apigateway|GetRoutes|2xx->2xx|$.items[*].routeId
Issue-Key: apigateway|GetRoutes|2xx->2xx|$.items[*].routeKey
Issue-Key: apigateway|GetDomainName|4xx->2xx|$.message
Issue-Key: apigateway|GetDomainName|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|GetDomainName|4xx->2xx|status
Issue-Related: 20261216T192029Z-apigateway-stage-variable-and-tag-limits-are-not.md
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# apigateway stage, authorizer, route and domain create validation is missing, so refused configurations persist (10 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Across CreateStage, CreateAuthorizer, CreateRoute and CreateDomainName the emulator performs none of the semantic checks AWS performs, so every invalid configuration in this fixture is created (201) and then enumerated by the matching read. Ten causes.

Cause 1 of 10: CreateStage accepts routeSettings keyed on a route that does not exist.
AWS: 404 NotFoundException with message 'Unable to find Route by key GET /nosuch within the provided RouteSettings' — fixed text 'Unable to find Route by key ' ... ' within the provided RouteSettings' with the route key taken from the request — plus an x-amzn-errortype header; nothing is created.
Emulator: answers 201 and creates the stage.
Why: a typo'd route key in routeSettings silently produces a stage whose throttles apply to nothing.
Fix: CreateStage's routeSettings validation against the API's routes.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#4.

Cause 2 of 10: CreateStage does not validate the access-log destination.
AWS: 400 BadRequestException with message "Access log destination must only contain characters a-z, A-Z, 0-9, '_', '-', '/', '.': '<destination>'" — the character list is fixed text and the quoted destination comes from the request.
Emulator: answers 409 ConflictException 'Stage already exists' (x-amzn-errortype ConflictException) — the wrong status, error code and message, and only because cause 1 had already created a stage of that name.
Why: a client with a malformed accessLogSettings.destinationArn is told its stage already exists instead of what is wrong with the request.
Fix: CreateStage's accessLogSettings validation, which must run before the name-conflict check.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#5.

Cause 3 of 10: CreateAuthorizer accepts caching with no identity source.
AWS: Smithy models AuthorizerResultTtlInSeconds in 0..3600 and IdentitySource as required; when the TTL is greater than 0 and identitySource is empty, CreateAuthorizer answers 400 BadRequestException with message 'Identity source must be set if authorizer caching is enabled (TTL is greater than 0)' (fixed text in full) plus x-amzn-errortype.
Emulator: answers 201. The same cluster covers the fixture's other refused authorizer forms (payload format version / enableSimpleResponses combinations) at task#7, task#8 and task#9.
Why: an authorizer that cannot cache is accepted, so the client never corrects the configuration.
Fix: CreateAuthorizer's cross-member validation.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#6.

Cause 4 of 10: CreateRoute accepts authorizationScopes on an authorization type that does not support them.
AWS: 400 BadRequestException with message 'Invalid Route authorization type specified. Authorization Scopes are only valid for COGNITO_USER_POOLS and JWT authorization types' (fixed text in full) plus x-amzn-errortype.
Emulator: answers 201 and creates the route.
Why: scopes are stored but can never be evaluated, and the client's misconfiguration is hidden.
Fix: CreateRoute's authorizationScopes/authorizationType validation.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#10.

Cause 5 of 10: CreateDomainName accepts an EDGE endpoint type.
AWS: Smithy EndpointType is the enum [REGIONAL, EDGE], but ApiGatewayV2 supports only REGIONAL and answers 400 BadRequestException with message 'EDGE endpoint type is not supported for APIGatewayV2 domainName' (fixed text in full) plus x-amzn-errortype.
Emulator: answers 201 and creates the domain name.
Why: a client gets an edge-optimised v2 domain that AWS would never create.
Fix: CreateDomainName's domainNameConfigurations validation.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#11.

Cause 6 of 10: GetStages lists the stage the refused creates produced.
AWS: $.items holds only the accepted stage, with routeSettings {'GET /items': {throttlingBurstLimit, throttlingRateLimit}}.
Emulator: $.items[0] is the stage from cause 1/2 (its stageName and missing routeSettings diverge) and the accepted stage is pushed to $.items[1].
Fix: resolved with causes 1 and 2.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#13.

Cause 7 of 10: GetAuthorizers lists three authorizers AWS refused.
AWS: an empty items list at this point in the fixture.
Emulator: three extra authorizers, including one with identitySource [] and authorizerResultTtlInSeconds 1 (cause 3) and two with diverging payload-format/enableSimpleResponses combinations.
Fix: resolved with cause 3.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#14.

Cause 8 of 10: the second GetAuthorizers likewise lists an authorizer AWS refused.
AWS: no items.
Emulator: one extra REQUEST authorizer.
Fix: resolved with cause 3.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#15.

Cause 9 of 10: GetRoutes lists the scoped route AWS refused.
AWS: $.items holds only the accepted route (routeKey 'GET /items').
Emulator: $.items[0] is the refused scoped route ('GET /scoped') and the accepted route is at $.items[1].
Fix: resolved with cause 4.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#16.

Cause 10 of 10: GetDomainName resolves the domain AWS refused.
AWS: 404 NotFoundException with message 'Invalid domain name identifier specified' (fixed text; no variable part) plus x-amzn-errortype.
Emulator: answers 200 with the domain body.
Fix: resolved with cause 5.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#17.

## Evidence
Cause 1: expected 404 + $.message 'Unable to find Route by key GET /nosuch within the provided RouteSettings' + x-amzn-errortype; got 201 with none of them.
Cause 2: expected 400 + $.message "Access log destination must only contain characters a-z, A-Z, 0-9, '_', '-', '/', '.': 'deliverystream/amazon-apigateway-<stage>'"; got 409 + $.message 'Stage already exists' + x-amzn-errortype 'ConflictException'.
Cause 3: expected 400 + $.message 'Identity source must be set if authorizer caching is enabled (TTL is greater than 0)'; got 201. Cluster also covers task#7, task#8 and task#9.
Cause 4: expected 400 + $.message 'Invalid Route authorization type specified. Authorization Scopes are only valid for COGNITO_USER_POOLS and JWT authorization types'; got 201.
Cause 5: expected 400 + $.message 'EDGE endpoint type is not supported for APIGatewayV2 domainName'; got 201.
Cause 6: $.items[0].stageName expected the accepted stage, got the refused one; $.items[0].routeSettings['GET /items'] missing; $.items[1] extra.
Cause 7: $.items[0], $.items[1], $.items[2] all extra authorizers.
Cause 8: $.items[0] extra authorizer.
Cause 9: $.items[0].routeKey expected 'GET /items', got 'GET /scoped'; $.items[1] extra.
Cause 10: expected 404 + $.message 'Invalid domain name identifier specified'; got 200.

## Steps to Reproduce
Replay fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing end to end. task#4 (CreateStage with routeSettings for 'GET /nosuch') answers 201 instead of 404; task#5 (CreateStage with a bad access-log destination) answers 409 'Stage already exists' instead of 400; task#6 (CreateAuthorizer, TTL>0 and no identitySource) answers 201 instead of 400; task#10 (CreateRoute with authorizationScopes on a non-JWT type) answers 201 instead of 400; task#11 (CreateDomainName with EDGE) answers 201 instead of 400; then the reads task#13 (GetStages), task#14/task#15 (GetAuthorizers), task#16 (GetRoutes) and task#17 (GetDomainName) all serve the resources those refused calls created.
