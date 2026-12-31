Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.websocket-template-edit-served-only-after-a-new-deployment
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.websocket-template-edit-served-only-after-a-new-deployment|_poll_rev#19|AssertionError|assert time.monotonic() < deadline and len(seen) < 90, (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 18b73bc8ab2a15f401cc780f55dd2ab06d1eb303

# apigatewayv2: a WebSocket stage never becomes observably settled on a redeployed integration-response template — the CreateDeployment/GetDeployment lifecycle burns the whole check budget before 8 consecutive frames can be read

> _Note: this issue was identified against the code base at commit `18b73bc8ab2a15f401cc780f55dd2ab06d1eb303`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Cause 1 of 1 — a WebSocket API's deployment lifecycle is so slow to go terminal that a redeployed `$default` integration-response template can never be observed as *settled* on the stage, even though the template content the emulator finally serves is correct. Failing check id: apigatewayv2.websocket-template-edit-served-only-after-a-new-deployment.

AWS: Smithy (com-amazonaws-apigatewayv2-apigatewayv2) models CreateDeployment as POST /v2/apis/{ApiId}/deployments -> 201 with `deploymentStatus` (enum DeploymentStatus) and GetDeployment as GET /v2/apis/{ApiId}/deployments/{DeploymentId} -> 200 with the same member; UpdateIntegrationResponse is PATCH /v2/apis/{ApiId}/integrations/{IntegrationId}/integrationresponses/{IntegrationResponseId} -> 200 echoing `responseTemplates`. The model states nothing about how long a deployment takes to leave PENDING, nor how long a new deployment takes to reach a stage's data plane — recorded behavior only: on real AWS a WebSocket CreateDeployment leaves PENDING for DEPLOYED within a few seconds, and the stage then answers the new `$default` response template steadily, so a client that polls a route can read the new revision on many consecutive frames well inside a normal check budget. The replayed check encodes exactly that expectation: it requires 8 consecutive frames carrying the new revision (_SETTLED = 8), polled one per second.

Emulator: the emulator does serve the edited revision — the beta route answered the new revision on every frame it was asked — but the check's wall-clock budget was already exhausted by the time it reached the first poll, so only 6 frames could be read and the run aborted with `AssertionError: beta never settled on revision '2'; it answered ['2', '2', '2', '2', '2', '2']`. The poll deadline is `start + max(5.0, min(120.0, ctx.time_left() - 90.0))`; six 1-second iterations firing the assertion means the deadline collapsed to its 5-second floor, i.e. fewer than ~95 seconds of budget remained when the first poll began. Everything before that poll is emulator work: CreateApi, four CreateRoute/CreateIntegration/CreateIntegrationResponse/CreateRouteResponse rounds, CreateStage, two CreateDeployment calls each polled with GetDeployment every 2 s for up to 90 s while `DeploymentStatus` reads PENDING, the signed `$connect` upgrade retried while the stage warms, and two initial `_rev` frames. The emulator consumed that budget, so the divergence is in how long the deployment goes to a terminal `DeploymentStatus` and how long the stage takes to admit the signed upgrade and serve frames — not in the template content.

Why: a client that redeploys a WebSocket API and then waits for the new integration-response template to take effect cannot tell 'deployed and serving' from 'still rolling out'. Against real AWS, `GetDeployment` flips to DEPLOYED promptly and the stage answers the new template on back-to-back frames; against the emulator the same wait budget expires first, so convergence-style code (poll-until-stable, deploy-then-assert, CI gates with a per-step timeout) times out and reports a redeploy that actually succeeded as a failure. It also makes the check's second half unreachable: the negative control (an *undeployed* alpha edit must keep answering the old revision) and the final redeploy are never exercised, so the emulator's 'an edit is served only after a new deployment' guarantee is untested here.

Fix: the apigatewayv2 CreateDeployment/GetDeployment handler and the deployment state it writes — a deployment must reach its terminal `DeploymentStatus` without a long PENDING hold — together with the WebSocket stage front door's warm-up path, which must accept the signed `$connect` upgrade and begin serving the current deployment's integration-response templates without the repeated retry cycle the check's `_open` back-off absorbs. No open issue covers this: the nearest apigatewayv2 deployment-snapshot issues (20261101T041930Z-apigatewayv2-3-net-new-root-causes-the-http.md and 20261202T105452Z-apigatewayv2-2-net-new-causes-the-disableexecuteapiendpoint-404.md) are about the non-autoDeploy stage serving a stale snapshot, not about the lifecycle's latency, and neither carries this check's replay key.

Traces: apigatewayv2.websocket-template-edit-served-only-after-a-new-deployment (check_apigatewayv2_websocket_template_edit_served_only_after_a_new_deployment.py, run at line 205 -> _poll_rev at line 131).

## Evidence
Expected (AWS): after `UpdateIntegrationResponse` changes the beta route's `$default` ResponseTemplates and a new `CreateDeployment` reaches DEPLOYED, the stage answers the new revision on at least 8 consecutive frames within the check's poll window; `GetDeployment` leaves `DeploymentStatus` = PENDING for seconds, not for the 90 s cap, and the whole preamble (CreateApi, routes, integrations, integration responses, route responses, CreateStage, two deployments, the signed upgrade) leaves the check well over ~95 s of budget when the first poll starts.

Actual (emulator): the check aborts in `_poll_rev` with
  AssertionError: beta never settled on revision '2'; it answered ['2', '2', '2', '2', '2', '2']
Only 6 of the required 8 consecutive frames could be read before the poll deadline. The frames themselves are CORRECT — every one carried the new revision — so the emulator serves the redeployed template; what diverges is the time the preamble takes. The deadline is computed as `start + max(5.0, min(120.0, ctx.time_left() - 90.0))`, so six 1-second iterations tripping it pins `ctx.time_left()` at <= ~95 s on arrival, meaning the emulator's API/route/integration creation plus the two `CreateDeployment` -> `GetDeployment` PENDING polls (2 s interval, 90 s cap each) plus the signed `$connect` upgrade retry back-off consumed nearly the entire budget. Consequences: the alpha negative control (`over <window> s without a deployment alpha answered revisions [...]`) and the closing redeploy/`_poll_rev(alpha, '2')` are never reached.

Note on scope: no status code, error code or error message diverges here — every modeled call succeeded and `get_integration_response` read the edit back correctly. The divergence is the deployment lifecycle's time-to-terminal and the stage's time-to-serve, which is the emulator's own behavior, not a runner defect: no tool was missing, no TLS or name resolution failed, and no account-specific or per-run value is asserted on.

## Steps to Reproduce
1. CreateApi with ProtocolType=WEBSOCKET and RouteSelectionExpression=$request.body.action.
2. CreateRoute RouteKey=$connect with AuthorizationType=AWS_IAM.
3. For each of two route keys (alpha, beta): CreateIntegration (IntegrationType=MOCK, RequestTemplates {"$default": '{"statusCode": 200}'}, TemplateSelectionExpression="\\$default"), CreateIntegrationResponse (IntegrationResponseKey=$default, TemplateSelectionExpression="\\$default", ResponseTemplates {"$default": '{"route": "<route>", "rev": "1"}'}), CreateRoute targeting integrations/<IntegrationId> with RouteResponseSelectionExpression=$default, and CreateRouteResponse RouteResponseKey=$default.
4. CreateStage StageName=revs, then CreateDeployment and poll GetDeployment until DeploymentStatus leaves PENDING — time this: it must go terminal in seconds, not hold PENDING toward the 90 s cap.
5. Open a SigV4-signed (execute-api) WebSocket upgrade to the stage URL — time the warm-up retries.
6. Send {"action": "alpha"} and {"action": "beta"}; both replies must carry rev "1".
7. UpdateIntegrationResponse on beta's integration response with ResponseTemplates {"$default": '{"route": "beta", "rev": "2"}'}, then CreateDeployment again and wait for it to go terminal.
8. Poll {"action": "beta"} once per second. Expected: 8 consecutive replies carrying rev "2" inside the poll window. Observed: the replies do carry "2", but only 6 are read before the window — collapsed to its 5 s floor because the preceding steps consumed the budget — expires and the check aborts.
9. Confirm the knock-on: steps 7-8 never let the check reach the alpha negative control (an edit with NO new deployment must keep answering rev "1") or the closing redeploy.
