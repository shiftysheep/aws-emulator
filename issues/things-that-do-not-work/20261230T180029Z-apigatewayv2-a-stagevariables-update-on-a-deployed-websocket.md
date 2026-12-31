Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.websocket-stage-variable-update-reaches-replies-without-a-deployment
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.websocket-stage-variable-update-reaches-replies-without-a-deployment|run#25|AssertionError|assert seen[-_SETTLED:] == ["cobalt"] * _SETTLED, (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 07d08a49f6a55313fc82799263c7fe9ec01050e4

# apigatewayv2: a StageVariables update on a deployed WEBSOCKET stage never reaches the live socket's MOCK response template — the stage keeps rendering the value it was created with

> _Note: this issue was identified against the code base at commit `07d08a49f6a55313fc82799263c7fe9ec01050e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStage

## Description
Cause 1 of 1: UpdateStage(StageVariables=...) on a deployed WEBSOCKET stage does not reach the data plane — the integration-response template of an already-open connection (and of the stage generally) goes on resolving $stageVariables.<name> to the value the stage was CREATED with.

AWS: Smithy (apigatewayv2) UpdateStage is PATCH /v2/apis/{ApiId}/stages/{StageName} and takes StageVariables (StageVariablesMap, jsonName stageVariables); the UpdateStageResponse echoes stageVariables, and DeploymentId is a separate, independent member of the same request/response. Stage variables are stage CONFIGURATION, not part of a deployment snapshot: changing them does not mint a deployment and does not require one. After UpdateStage changes a variable, a WEBSOCKET route's integration-response template that interpolates $stageVariables.<name> renders the NEW value — on connections already open at the time of the update as well as on connections opened afterwards — while GetStage keeps reporting the same DeploymentId and GetDeployments reports the same set of deployments as before the update. Propagation is gradual rather than instantaneous (the check tolerates a mix of old and new values before convergence), but it does converge on the new value with no CreateDeployment call at all.

Emulator: the new value never appears. On a WEBSOCKET API with a MOCK integration whose integration response template is {"tone": "$stageVariables.tone"}, a stage created with StageVariables={"tone": "amber"} and deployed renders tone='amber' correctly on the first frame; after UpdateStage(ApiId, StageName, StageVariables={"tone": "cobalt"}) every subsequent reply frame on the live socket still carries tone='amber' — six consecutive request/reply frames sampled one second apart, with no 'cobalt' among them and no mixture: AssertionError: the live socket never settled on the new value; it saw ['amber','amber','amber','amber','amber','amber']. Hypothesis (neither the model nor the recording states the mechanism): the WEBSOCKET front door resolves $stageVariables from a snapshot captured at deployment time or at connection-open time and never re-reads the stage's current variables, so the control-plane write lands in state but is invisible to the data plane.

Why: stage variables are the documented way to re-point a stage's behaviour (a backend endpoint, a feature flag, a tenant marker) without redeploying. A client that calls UpdateStage and reads the new value back from GetStage believes the change is live; here every WebSocket reply keeps rendering the old value, so a configuration change silently has no effect and the client has no signal that it did not take. Scoped MEDIUM rather than HIGH because the control-plane write itself is accepted and the stage's own deployment binding is untouched; the divergence is confined to the value the data plane renders.

Fix: the apigatewayv2 WEBSOCKET data-plane reply path — the component that resolves $stageVariables.* when rendering a route's integration-response template. It must read the stage's CURRENT StageVariables from state on each frame rather than from a deployment/connection-time snapshot, so an UpdateStage write is observable on open and new connections without a CreateDeployment. The accompanying control-plane invariants (GetStage still reports the same DeploymentId after the variables change, and GetDeployments reports no new deployment) belong to the UpdateStage handler and its stage state.

Note on grading: this check's settle predicate asks for 8 consecutive frames carrying the new value, and its own poll deadline floors at 5 s under the suite's 60 s per-check budget, so at most 6 frames are sampled; the grounded divergence is therefore the VALUE rendered (old on every sampled frame), not the sample count. A fixer should judge the fix by whether 'cobalt' is rendered at all on the live socket after UpdateStage.

Cross-reference: open issues 20261101T041930Z-apigatewayv2-3-net-new-root-causes-the-http.md and 20261202T105452Z-apigatewayv2-2-net-new-causes-the-disableexecuteapiendpoint-404.md describe the adjacent non-autoDeploy stage DEPLOYMENT snapshot (configuration that must NOT reach a pinned stage until it is deployed). That is the opposite contract from this one — stage variables must reach the stage WITHOUT a deployment — and the replay report does not mark this check as owned by either issue, so it is filed here and they are named for cross-reference only.

## Evidence
Check: apigatewayv2.websocket-stage-variable-update-reaches-replies-without-a-deployment [mismatch]

Setup (all control-plane calls succeeded): CreateApi ProtocolType=WEBSOCKET, RouteSelectionExpression=$request.body.action; CreateRoute $connect AuthorizationType=AWS_IAM; CreateIntegration IntegrationType=MOCK with RequestTemplates={"$default": "{\"statusCode\": 200}"}; CreateIntegrationResponse IntegrationResponseKey=$default with ResponseTemplates={"$default": "{\"tone\": \"$stageVariables.tone\"}"}; CreateRoute 'tone' targeting that integration with RouteResponseSelectionExpression=$default; CreateRouteResponse $default; CreateStage StageName='tones' StageVariables={"tone": "amber"}; CreateDeployment -> DeploymentStatus DEPLOYED and GetStage.DeploymentId equal to that deployment.

Expected (AWS): the signed socket's first {"action":"tone"} frame is answered {"tone":"amber"} (this part matches). After UpdateStage(ApiId, StageName='tones', StageVariables={"tone":"cobalt"}), the SAME open socket converges on replies carrying {"tone":"cobalt"} with no new deployment; a freshly opened socket answers {"tone":"cobalt"} immediately; GetStage reports StageVariables == {"tone": "cobalt"} with its DeploymentId unchanged; GetDeployments reports exactly the same deployment id set as before the update.

Actual (emulator): the open socket answered {"tone":"amber"} on all six sampled frames after the update — AssertionError: the live socket never settled on the new value; it saw ['amber', 'amber', 'amber', 'amber', 'amber', 'amber'] (check file line 200/352). No reply ever carried 'cobalt', so the fresh-socket, GetStage and GetDeployments assertions that follow were never reached.

## Steps to Reproduce
1. agw.create_api(Name=<unique>, ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action').
2. agw.create_route(ApiId, RouteKey='$connect', AuthorizationType='AWS_IAM').
3. agw.create_integration(ApiId, IntegrationType='MOCK', RequestTemplates={'$default': '{"statusCode": 200}'}, TemplateSelectionExpression='\\$default').
4. agw.create_integration_response(ApiId, IntegrationId, IntegrationResponseKey='$default', TemplateSelectionExpression='\\$default', ResponseTemplates={'$default': '{"tone": "$stageVariables.tone"}'}).
5. agw.create_route(ApiId, RouteKey='tone', Target='integrations/<IntegrationId>', RouteResponseSelectionExpression='$default') and agw.create_route_response(ApiId, RouteId, RouteResponseKey='$default').
6. agw.create_stage(ApiId, StageName='tones', StageVariables={'tone': 'amber'}); agw.create_deployment(ApiId, StageName='tones') and poll get_deployment until DeploymentStatus == 'DEPLOYED'.
7. Open a SigV4-signed (service execute-api) WebSocket upgrade to the stage URL; send {"action": "tone"} and confirm the reply is {"tone": "amber"}.
8. agw.update_stage(ApiId, StageName='tones', StageVariables={'tone': 'cobalt'}) — no CreateDeployment.
9. On the SAME open socket, send {"action": "tone"} repeatedly (1 s apart). Expected: the replies converge on {"tone": "cobalt"}. Observed: every reply is {"tone": "amber"}.
10. Open a NEW signed socket and send {"action": "tone"}: expected {"tone": "cobalt"}.
11. agw.get_stage(ApiId, StageName='tones'): StageVariables == {'tone': 'cobalt'} and DeploymentId unchanged; agw.get_deployments(ApiId) returns the same deployment id set as before step 8.
