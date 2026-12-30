Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.websocket-mock-reply-renders-the-request-context apigatewayv2.websocket-stage-variable-update-reaches-replies-without-a-deployment apigatewayv2.websocket-template-edit-served-only-after-a-new-deployment apigatewayv2.websocket-api-starts-without-routes-until-each-predefined-key-is-created
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2|CreateDeployment|BadRequestException
Issue-Key: apigatewayv2.websocket-api-starts-without-routes-until-each-predefined-key-is-created|run#9|AssertionError|assert got == want, f"deploying the API with no routes answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# apigatewayv2 CreateDeployment: a WEBSOCKET $connect route with no integration target is wrongly rejected, and the no-routes refusal is worded wrongly (2 causes)

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Two net-new root causes in the apigatewayv2 CreateDeployment handler. Both must be closed before this issue is submitted.

--- Cause 1 of 2: CreateDeployment refuses a WEBSOCKET API whose $connect route carries only an authorization and no integration target ---
AWS: Smithy: CreateDeployment (POST /v2/apis/{ApiId}/deployments, 201) -> DeploymentId/DeploymentStatus; modeled error BadRequestException (httpError 400). Recorded behavior: on a WEBSOCKET API a `$connect` route created with `AuthorizationType=AWS_IAM` and NO `Target` is a legal route - no integration runs at the handshake, only the authorization is evaluated - so CreateDeployment succeeds, returns a deployment id, and the deployment settles from PENDING to DEPLOYED. A route target is required only for routes that actually dispatch a message (here the `whoami` route, which does carry `Target=integrations/<id>`).
Emulator: CreateDeployment is refused HTTP 400 BadRequestException `A route target (typically an Integration) must be defined for route <route-id> with key $connect` (observed with the emulator's own route id `t1iw09q`). The target requirement is applied to `$connect` as well, so the API can never be deployed.
Why: the whole authorization-only `$connect` pattern - the documented way to gate a WebSocket handshake with AWS_IAM or an authorizer without running an integration - cannot be deployed at all. Three behavioral checks fail on this single CreateDeployment call before they reach any of the behavior they test (MOCK response-template rendering of $context, stage-variable propagation, and the deployment-gated visibility of a template edit).
Fix: the CreateDeployment handler's pre-deployment route validation in the apigatewayv2 service - exempt `$connect` (and the other predefined keys that carry no dispatch) from the route-target requirement for WEBSOCKET APIs.
Traces: apigatewayv2.websocket-mock-reply-renders-the-request-context, apigatewayv2.websocket-stage-variable-update-reaches-replies-without-a-deployment, apigatewayv2.websocket-template-edit-served-only-after-a-new-deployment.

--- Cause 2 of 2: the no-routes CreateDeployment refusal carries the wrong message ---
AWS: Smithy: CreateDeployment error BadRequestException (400). Recorded behavior: deploying a WEBSOCKET API that has no routes at all is refused 400 BadRequestException with the message `At least one route is required before deploying the Api.` - entirely fixed text, carrying no request or state values.
Emulator: the same call is refused 400 BadRequestException with `Unable to deploy API because no valid routes exist in this API`. The status and error code match; the message text does not.
Why: a client that matches on the refusal text (log assertions, user-facing error surfacing, retry/branch logic keyed to the message) sees a sentence AWS never emits. An error message is part of the contract.
Fix: the refusal message emitted by the CreateDeployment handler's empty-route-set check in the apigatewayv2 service.
Traces: apigatewayv2.websocket-api-starts-without-routes-until-each-predefined-key-is-created.

## Evidence
Cause 1 - after CreateApi(ProtocolType=WEBSOCKET), CreateRoute(RouteKey='$connect', AuthorizationType='AWS_IAM') with no Target, a MOCK integration + integration response, CreateRoute(RouteKey='whoami', Target='integrations/<id>') + route response, and CreateStage: CreateDeployment is expected to return 201 with a DeploymentId that settles to DEPLOYED. Observed: botocore.errorfactory.BadRequestException - "An error occurred (BadRequestException) when calling the CreateDeployment operation: A route target (typically an Integration) must be defined for route t1iw09q with key $connect" (the route id is the emulator's own generated value; the defect is that $connect is required to have a target at all). All three checks abort here.

Cause 2 - expected ('BadRequestException', 'At least one route is required before deploying the Api.'); got ('BadRequestException', 'Unable to deploy API because no valid routes exist in this API').

## Steps to Reproduce
1. Cause 1: CreateApi(Name=..., ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action'); CreateRoute(ApiId, RouteKey='$connect', AuthorizationType='AWS_IAM') with no Target; CreateIntegration(IntegrationType='MOCK', RequestTemplates={'$default': '{"statusCode": 200}'}, TemplateSelectionExpression='\\$default'); CreateIntegrationResponse(IntegrationResponseKey='$default', ResponseTemplates={'$default': <template>}); CreateRoute(RouteKey='whoami', Target='integrations/<integration-id>', RouteResponseSelectionExpression='$default'); CreateRouteResponse(RouteResponseKey='$default'); CreateStage(StageName=<stage>); CreateDeployment(ApiId, StageName=<stage>). Expect 201 and a deployment that reaches DEPLOYED; observe 400 BadRequestException naming $connect.
2. Cause 2: CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action') and immediately CreateDeployment(ApiId) with no routes created. Expect 400 BadRequestException 'At least one route is required before deploying the Api.'; observe the message 'Unable to deploy API because no valid routes exist in this API'.
