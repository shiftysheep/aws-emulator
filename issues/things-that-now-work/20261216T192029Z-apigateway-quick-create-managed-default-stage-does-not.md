Issue-Source: trace-sweep-divergence
Issue-Trace: quick-create-managed-default-stage-survives-delete-and-takes-update
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: quick-create-managed-default-stage-survives-delete-and-takes-update
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.apiGatewayManaged
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.autoDeploy
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.createdDate
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.defaultRouteSettings
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.description
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.lastUpdatedDate
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.routeSettings
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.stageName
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.stageVariables
Issue-Key: apigateway|UpdateStage|2xx->4xx|$.tags
Issue-Key: apigateway|UpdateStage|2xx->4xx|status
Issue-Key: apigateway|GetStage|2xx->4xx|$.apiGatewayManaged
Issue-Key: apigateway|GetStage|2xx->4xx|$.autoDeploy
Issue-Related: 20261216T192029Z-apigateway-createapi-createstage-and-createintegration-refuse-valid-requests.md
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# apigateway quick-create managed $default stage does not survive a delete (2 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStage

## Description
An HTTP API created with a quick-create Target gets an apiGatewayManaged '$default' stage. AWS keeps that managed stage addressable after a DeleteStage and still applies an UpdateStage to it; the emulator loses it, so both the update and the read answer 404. Two causes.

Cause 1 of 2: UpdateStage on the managed '$default' stage answers 404 after the delete.
AWS: recorded behavior — UpdateStage answers 200 with stageName '$default', the caller's new description, defaultRouteSettings {detailedMetricsEnabled: false}, routeSettings {}, stageVariables {}, autoDeploy true, createdDate, lastUpdatedDate, tags {} and apiGatewayManaged true. (Smithy: UpdateStage's output carries ApiGatewayManaged and AutoDeploy; errors NotFoundException @httpError 404 / BadRequestException 400.)
Emulator: answers 404 and produces no stage body.
Why: a client that deletes and then reconfigures the managed default stage of a quick-create API — the normal way to change its description or settings — is told the stage does not exist, and the API is left with no invocable default stage.
Fix: the stage state's handling of apiGatewayManaged stages on DeleteStage (a managed '$default' must remain, or be re-materialised), plus UpdateStage's lookup for it.
Traces: quick-create-managed-default-stage-survives-delete-and-takes-update#task#3.

Cause 2 of 2: GetStage on the managed '$default' stage answers 404.
AWS: 200 with the same members, including apiGatewayManaged true and the description the update applied.
Emulator: 404.
Why: the stage cannot be read back at all, so nothing can confirm the API still has a default stage.
Fix: resolved with cause 1 — same state.
Traces: quick-create-managed-default-stage-survives-delete-and-takes-update#task#4.

## Evidence
Cause 1: expected status 200 with $.stageName '$default', $.description 'changed by the caller', $.defaultRouteSettings {'detailedMetricsEnabled': False}, $.routeSettings {}, $.stageVariables {}, $.autoDeploy true, $.tags {} and $.apiGatewayManaged true; got status 404 with every member missing.
Cause 2: the same expectation on GetStage; got status 404 with every member missing.

## Steps to Reproduce
Replay fixture quick-create-managed-default-stage-survives-delete-and-takes-update: create a quick-create HTTP API (Target set) so an apiGatewayManaged '$default' stage exists, delete that stage, then task#3 (UpdateStage '$default' with a new description) answers 404 instead of 200, and task#4 (GetStage '$default') answers 404 instead of 200.
