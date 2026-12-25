Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateStage|4xx->2xx|$.message
Issue-Key: apigateway|CreateStage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateStage|4xx->2xx|status
Issue-Key: apigateway|GetStages|2xx->2xx|$.items[*]
Issue-Related: 20261216T192029Z-apigateway-stage-authorizer-route-and-domain-create-validation.md
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 58f65fdf847d5cf69a44845303e9a3022944e26e

# apigateway CreateStage accepts routeSettings naming a nonexistent route, and GetStages then lists the stage AWS never created (2 causes)

> _Note: this issue was identified against the code base at commit `58f65fdf847d5cf69a44845303e9a3022944e26e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStage

## Description
The ApiGatewayV2 CreateStage handler does not resolve the keys of the request's routeSettings map against the routes of the API being staged, so a stage whose throttles name a route that does not exist is created instead of refused, and the stage it should never have created is then enumerated by GetStages. Two causes.

NOTE ON RELATED WORK: the open issue 20261216T192029Z-apigateway-stage-authorizer-route-and-domain-create-validation.md describes the same two failures as its causes 1 and 6, but the replay report does not report either cluster as owned by it (owned_by is empty for both), so neither carries a replay key a fixer would re-run. Both are filed here with their own bindings; a fix landing in that issue closes these as well.

Cause 1 of 2: CreateStage does not validate routeSettings keys against the API's routes.
AWS: Smithy models CreateStage.RouteSettings as RouteSettingsMap (jsonName routeSettings) keyed by route key, with NotFoundException (httpError 404) among the operation's modeled errors (BadRequestException 400, ConflictException 409, NotFoundException 404, TooManyRequestsException 429); the success code is 201. When a routeSettings key names a route the API does not have, AWS refuses the create with 404 NotFoundException and the message 'Unable to find Route by key <routeKey> within the provided RouteSettings' - the fixed text is 'Unable to find Route by key ' ... ' within the provided RouteSettings' and the only variable part is the offending route key taken verbatim from the request's routeSettings key (in this recording 'GET /nosuch'). The response also carries an x-amzn-errortype header, and nothing is created.
Emulator: answers 201 and creates the stage; the body carries no $.message and the response carries no x-amzn-errortype header.
Why: a client that mistypes a route key in routeSettings believes its throttling and metrics settings were applied, when in fact they bind to no route at all; the misconfiguration is never surfaced and the stage's throttles are silently inert.
Fix: CreateStage's request validation in the apigatewayv2 control-plane handler - routeSettings keys must be resolved against the API's routes before the stage is inserted into state, and the create must fail with the modeled NotFoundException rather than succeed.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#4.

Cause 2 of 2: GetStages enumerates the stage the refused CreateStage produced.
AWS: Smithy models GetStages output Items as __listOfStage (jsonName items), status 200. At this point in the recording the API has exactly one stage - the one accepted earlier - so $.items has a single element whose stageName is the accepted stage and whose routeSettings contains the entry for the route that does exist ('GET /items' -> {throttlingBurstLimit, throttlingRateLimit}).
Emulator: $.items has two elements. $.items[0] is the stage created by the refused call of cause 1 (wrong stageName, and no routeSettings entry for the real route), and the accepted stage is pushed down to $.items[1].
Why: a client listing stages sees a stage AWS would never have created, in the wrong list position, so any index- or first-element-based read of the stage list resolves to the wrong stage and reports throttling settings that do not exist on it.
Fix: resolved together with cause 1 - the state write CreateStage performs for the refused request is what GetStages is reading back; no separate GetStages change is required once the create is refused.
Traces: apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing#task#13.

## Evidence
Cause 1 (fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing, step task#4, CreateStage): expected status 404 with $.message 'Unable to find Route by key GET /nosuch within the provided RouteSettings' and an x-amzn-errortype header; got status 201 with $.message missing and x-amzn-errortype missing. Divergence key service=apigateway|CreateStage|status=404->201|keys=$.message,$headers.x-amzn-errortype,status.

Cause 2 (same fixture, step task#13, GetStages): expected status 200; got 200 but with a diverging body - $.items[0].stageName value_mismatch (expected the accepted stage name, got the stage name from the refused create), $.items[0].routeSettings['GET /items'] missing (expected {'throttlingBurstLimit': 10, 'throttlingRateLimit': 5.0}), and $.items[1] extra (the accepted stage, which AWS serves as the only item). Divergence key service=apigateway|GetStages|status=200->200|keys=$.items[0].routeSettings.GET /items,$.items[0].stageName,$.items[1].

Stage names, created/lastUpdated timestamps and request ids in the recording are per-run values and are not part of the requirement; the 404 status, the NotFoundException error code, the message template and the single-item stage list are.

## Steps to Reproduce
1. Replay the wire fixture apigatewayv2-stage-authorizer-route-and-domain-invalid-settings-refused-and-create-nothing against the emulator.
2. At step task#4 the fixture issues POST /v2/apis/{apiId}/stages (CreateStage) with a routeSettings map keyed 'GET /nosuch', a route key the API does not have. Observe the emulator answers 201 and returns a created stage, where AWS answers 404 NotFoundException with message 'Unable to find Route by key GET /nosuch within the provided RouteSettings' plus an x-amzn-errortype header and creates nothing.
3. Continue to step task#13, GET /v2/apis/{apiId}/stages (GetStages). Observe $.items contains two stages - the one the refused task#4 created at index 0 and the legitimately accepted stage at index 1 - where AWS returns only the accepted stage, with its routeSettings entry for 'GET /items'.
