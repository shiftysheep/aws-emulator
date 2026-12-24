Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.deploy-authorizer-cfn-enforces-identity-source
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: a9ddd7b8ee7d7cae2f6d6a1459e19b721fd006f1

# apigateway: the CloudFormation-provisioned TOKEN-authorizer stage check reaches no verdict — deploy-authorizer-cfn-enforces-identity-source is killed at the 60 s budget

> _Note: this issue was identified against the code base at commit `a9ddd7b8ee7d7cae2f6d6a1459e19b721fd006f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Cause 1 of 1: a REST API whose TOKEN authorizer was created by CloudFormation, with a method added afterwards by PutMethod, never produces an answer on either TestInvokeMethod or the deployed stage inside the check's whole 60 s budget — the check process is killed with no assertion result at all.
AWS: recorded behavior only (the execute-api data plane is not in the Smithy model; the control-plane calls the scenario uses — CreateDeployment, PutMethod/PutIntegration/PutMethodResponse/PutIntegrationResponse, TestInvokeMethod — are all modeled and all answer 200/201). The recording shows: a CFN stack creates the RestApi, a /echo Resource, a TOKEN Authorizer (IdentitySource=method.request.header.Authorization, AuthorizerResultTtlInSeconds=0) over a Lambda function, a Lambda::Permission for apigateway.amazonaws.com, a placeholder root MOCK method, a Deployment and a Stage; the test then attaches GET /echo with authorizationType=CUSTOM + that authorizerId and a MOCK integration, and redeploys. Against real AWS, TestInvokeMethod BYPASSES the custom authorizer and answers status 200 with the integration-response body both with and without the identity-source header, while the deployed stage enforces it end to end: 401 with body {"message": "Unauthorized"} when the Authorization header is absent, 403 with body {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"} when the authorizer function returns Deny, and 200 with the integration body when it returns Allow. All three bodies are fixed text; only the integration-response template content is taken from the request.
Emulator: no verdict is produced at all — 'the check timed out: its process outlived its 60s budget and was killed'. Nothing after the stack deploy is observable, so the status, body and the TestInvokeMethod bypass can none of them be compared. Hypothesis (neither the model nor the recording states which leg stalls): the scenario spends its budget either waiting for the CloudFormation stack to reach CREATE_COMPLETE, or in the stage-invoke retry loop, which keeps polling because the deployed stage answers something outside {200, 401, 403} for an authorizer-protected method. The open report 20261027T030000Z-apigateway-a-token-lambda-authorizer-allow-decision-is-never-obtained.md records that an authorizer-backed method on the deployed stage answers 500 AUTHORIZER_CONFIGURATION_ERROR instead of an Allow, which is consistent with a poll that never reaches 200/401/403; that report is about the Allow leg of a CLI-wired authorizer and does not carry this check, so this is filed separately and should be closed together with it only if the same gate turns out to be the cause here.
Why: a client gets no answer in a usable time where AWS answers within seconds, and the three behaviours this scenario pins — TestInvokeMethod bypassing a custom authorizer, the 401 Unauthorized for a missing identity source, and the 403 explicit-deny body — are all unobservable. An application fronted by a CFN-provisioned TOKEN authorizer cannot be exercised past its front door, and a hang is worse than a wrong status: a caller cannot even classify the failure.
Fix: the execute-api invoke path's authorizer gate in the apigateway crate (services/service-com-amazonaws-apigateway-backplanecontrolservice, the deployed-stage invoke service) together with TestInvokeMethod's authorizer-bypass path, and — if the stall is in the deploy rather than the invoke — CloudFormation's AWS::ApiGateway::Authorizer/Deployment/Stage provisioning so the stack settles. Whatever the leg, the stage must answer one of 200/401/403 rather than leaving the caller polling.
Traces: apigateway.deploy-authorizer-cfn-enforces-identity-source.

## Evidence
Check apigateway.deploy-authorizer-cfn-enforces-identity-source
  Error: the check timed out: its process outlived its 60s budget and was killed
  No assertion was reached, so there is no status/body to compare: the divergence is the absence of any answer.
Expected (real AWS, after the CFN stack and the redeploy):
  - TestInvokeMethod GET /echo with no headers -> status 200, body {"message": "authorized"} (the custom authorizer is bypassed)
  - TestInvokeMethod GET /echo with Authorization: <allowed token> -> status 200, body {"message": "authorized"}
  - GET <stage-url>/echo with no Authorization header -> 401, body {"message": "Unauthorized"}
  - GET <stage-url>/echo with a wrong token -> 403, body {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"}
  - GET <stage-url>/echo with the allowed token -> 200, body {"message": "authorized"}
Actual: none of the five — the check is killed at 60 s; the stage-invoke helper only returns once it sees 200, 401 or 403, so the emulator served none of those in that window.

## Resolution

Cause 1 of 1 — FIXED, and the check passes on replay.

The stall was never in the invoke leg: the api's records, the authorizer's invocation and each of
the five answers are served. `TestInvokeMethod` answers `200` with the integration-response body
with and without the identity-source header, and the deployed stage answers
`401 {"message":"Unauthorized"}` for a request carrying nothing at the declared identity source,
`403 {"Message":"User is not authorized to access this resource with an explicit deny in an
identity-based policy"}` for a returned document that denies the invoked method, and `200` with the
integration body for one that allows it. What outlived the budget was the scenario's TEARDOWN —
`DeleteStack` stopping on the first conflict the owning service reported — which was fixed for the
sibling report of this same trace,
`issues/things-that-now-work/20261219T083309Z-apigateway-the-cloudformation-provisioned-token-authorizer-stage-scenario.md`,
by re-asking the owning service about a record something else still holds.

This change adds the coverage that half of the rule was missing: the deployed stage's answer over
the FORM the document a `TOKEN` authorizer returns can take, and over the ways a request fails to
present an identity at all. `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_authorizer_answers_every_returned_policy_form.rs`
drives one `CUSTOM`-authorized method with caching disabled through nine rows — an allow of the
invoked method's own ARN, of the stage's wildcard and of every resource; a deny in each of those
forms and one standing beside an allow of the same method; the declared header left out and the
declared header present but empty — and through `TestInvokeMethod` presenting a value the authorizer
denies, which the simulation answers `200` because it does not apply the gate. The sibling suite
`stage_authorizer_gates_a_method_attached_after_the_deployment.rs` covers the other dimension (when
the gated method was attached, and its verb, path and stage); its wiring is shared with the new
suite rather than copied.

## Steps to Reproduce
1. CreateStack with a template containing: an IAM role trusting lambda.amazonaws.com with AWSLambdaBasicExecutionRole; a python3.12 Lambda whose handler returns an IAM policy with Effect=Allow when event['authorizationToken'] equals the expected token and Deny otherwise; AWS::ApiGateway::RestApi; AWS::ApiGateway::Resource PathPart=echo; AWS::ApiGateway::Authorizer Type=TOKEN IdentitySource=method.request.header.Authorization AuthorizerUri=arn:aws:apigateway:<region>:lambda:path/2015-03-31/functions/<fnArn>/invocations AuthorizerResultTtlInSeconds=0; AWS::Lambda::Permission for apigateway.amazonaws.com scoped to <apiId>/authorizers/<authorizerId>; a placeholder root GET MOCK method; AWS::ApiGateway::Deployment; AWS::ApiGateway::Stage StageName=sim2real. Capabilities=CAPABILITY_IAM. Wait for CREATE_COMPLETE and read the RestApiId/ResourceId/AuthorizerId/StageName outputs.
2. PutMethod restApiId=<api> resourceId=<echo> httpMethod=GET authorizationType=CUSTOM authorizerId=<authorizerId>.
3. PutIntegration type=MOCK requestTemplates={'application/json':'{"statusCode": 200}'}; PutMethodResponse statusCode=200; PutIntegrationResponse statusCode=200 responseTemplates={'application/json':'{"message": "authorized"}'}.
4. CreateDeployment restApiId=<api> stageName=sim2real.
5. TestInvokeMethod GET on the echo resource, with and without an Authorization header -> AWS: status 200 and the integration body both times.
6. GET <stage invoke url>/echo with no header, with a wrong token, and with the allowed token -> AWS: 401, 403 and 200 with the bodies above. The emulator answers none of these within the 60 s check budget.
