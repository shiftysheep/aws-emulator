Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.deploy-authorizer-cfn-enforces-identity-source
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 33a9ed97950760e770d68ec3d83231a02929dd6d

# apigateway: a CloudFormation-provisioned TOKEN authorizer over a PutMethod-added CUSTOM method still reaches no verdict — TestInvokeMethod's authorizer bypass and the deployed stage's 401/403/200 are never answered inside the 60 s budget

> _Note: this issue was identified against the code base at commit `33a9ed97950760e770d68ec3d83231a02929dd6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeMethod

## Description
Cause 1 of 1: a REST API whose TOKEN authorizer is created by CloudFormation, with the CUSTOM-authorized method attached afterwards by PutMethod and redeployed, produces no answer at all — the check process outlives its 60 s budget and is killed before any assertion is reached.

This failing check is NOT marked ALREADY FILED and NOT marked OWNED in this replay report, so it is filed per the sweep rule rather than skipped. The following open reports describe the same scenario and carry the same check id, and this one should be closed together with them once the single gate is found: 20261217T025532Z-apigateway-a-deployed-rest-stage-whose-method-is.md, 20261218T082822Z-apigateway-the-cloudformation-provisioned-token-authorizer-stage-check.md, 20261218T161702Z-apigateway-a-cloudformation-provisioned-token-authorizer-over-a.md, 20261218T192159Z-apigateway-a-cloudformation-created-token-authorizer-gating-a.md, 20261219T021239Z-apigateway-a-cloudformation-created-token-authorizer-gating-a-d17dc4.md, 20261219T032023Z-apigateway-a-cloudformation-created-token-authorizer-gating-a-e274e2.md, 20261219T083309Z-apigateway-the-cloudformation-provisioned-token-authorizer-stage-scenario.md and 20261219T135437Z-apigateway-a-cloudformation-provisioned-token-authorizer-over-a-e0f48e.md. Related but about the Allow leg of a CLI-wired authorizer rather than this check: 20261027T030000Z-apigateway-a-token-lambda-authorizer-allow-decision-is-never-obtained.md, which records an authorizer-backed method on a deployed stage answering 500 AUTHORIZER_CONFIGURATION_ERROR — consistent with a poll that never reaches 200/401/403.

AWS: the control-plane legs are modelled and all succeed on real AWS — Smithy (com.amazonaws.apigateway#BackplaneControlService): PutMethod PUT /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod} -> 201, authorizationType required and authorizerId optional; CreateDeployment POST /restapis/{restApiId}/deployments -> 201; TestInvokeMethod POST /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod} -> 200 with output members status:Integer, body:String, headers, multiValueHeaders, log:String, latency:Long, errors BadRequestException(400)/NotFoundException(404)/TooManyRequestsException(429)/UnauthorizedException(401). The execute-api data plane is not in the Smithy model, so for the invoke legs this is recorded behavior only. AWS's behaviour as the recording pins it: TestInvokeMethod BYPASSES a custom authorizer — it answers status 200 with the integration-response body both with and without the identity-source header; the deployed stage enforces the authorizer end to end — HTTP 401 with body {"message": "Unauthorized"} when the identitySource header is absent, HTTP 403 with body {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"} when the authorizer function returns Effect=Deny, and HTTP 200 with the integration-response body when it returns Effect=Allow. In both refusal bodies that text is FIXED text with no variable part, and the key casing is part of the requirement (lower-case "message" on the 401, capitalised "Message" on the 403); only the 200 body is variable, being whatever the method's integration response template in the request produces.

Emulator: nothing is answered. The replay reports 'the check timed out: its process outlived its 60s budget and was killed'. No assertion was reached, so there is no status or body to diff — the divergence is the absence of any answer. The stage-invoke helper returns as soon as it observes 200, 401 or 403, so the emulator served none of those three statuses for the authorizer-protected method inside that window. Hypothesis (neither the model nor the recording states which leg stalls): either the CloudFormation stack never settles at CREATE_COMPLETE, or the deployed stage answers something outside {200, 401, 403} (for example a 5xx authorizer-configuration error) for a CUSTOM-authorized method, so the retry loop burns the whole budget.

Why: a client relying on AWS's behaviour gets no answer at all where AWS answers in seconds, and three distinct behaviours are unobservable — that TestInvokeMethod ignores a custom authorizer, that a missing identity-source header is a 401 Unauthorized, and that an authorizer Deny is a 403 carrying the explicit-deny message. A hang is worse than a wrong status: the caller cannot classify the failure, cannot retry meaningfully and cannot fall back, so any application fronted by a CFN-provisioned TOKEN authorizer cannot be exercised past its front door.

Fix: the execute-api invoke path's custom (TOKEN) authorizer gate in the apigateway service crate's deployed-stage invoke handler, together with TestInvokeMethod's authorizer-bypass path in that operation's handler; and, if the stall is in provisioning rather than invoke, CloudFormation's AWS::ApiGateway::Authorizer / AWS::ApiGateway::Deployment / AWS::ApiGateway::Stage resource handling so the stack reaches CREATE_COMPLETE. Whichever leg stalls, the deployed stage must answer one of 200/401/403 rather than leaving the caller polling.

Traces: apigateway.deploy-authorizer-cfn-enforces-identity-source.

## Evidence
Check apigateway.deploy-authorizer-cfn-enforces-identity-source (service heading: ### apigateway)
  Verdict: mismatch
  Error: the check timed out: its process outlived its 60s budget and was killed
  No assertion was reached, so there is no status or body to compare: the divergence is the absence of any answer.

Expected (real AWS, after the CFN stack deploy plus the PutMethod/PutIntegration redeploy):
  - TestInvokeMethod GET /echo, no headers -> status 200, body {"message": "authorized"} (custom authorizer bypassed)
  - TestInvokeMethod GET /echo, Authorization: <allowed token> -> status 200, body {"message": "authorized"}
  - GET <stage invoke url>/echo, no Authorization header -> HTTP 401, body {"message": "Unauthorized"} (fixed text)
  - GET <stage invoke url>/echo, wrong token -> HTTP 403, body {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"} (fixed text)
  - GET <stage invoke url>/echo, allowed token -> HTTP 200, body produced by the integration response template

Actual (emulator): none of the five. The process is killed at the 60 s cap. The invoke helper only returns once it observes 200, 401 or 403, so the emulator served none of those statuses in that window; the 200 bodies, the 401 body and the 403 body are all unobservable.

Fixed vs variable parts of the quoted messages: "Unauthorized" and "User is not authorized to access this resource with an explicit deny in an identity-based policy" are fixed text with no request- or state-derived values, and the key casing ("message" on the 401, "Message" on the 403) is part of the requirement. The 200 body is the only part taken from the request (the integration response template). Host, port, generated api/authorizer/stack ids and latencies in the recording are per-run values and are not requirements.

## Steps to Reproduce
1. CreateStack (Capabilities=[CAPABILITY_IAM]) with a template containing: an IAM role trusting lambda.amazonaws.com with AWSLambdaBasicExecutionRole; a python3.12 Lambda whose handler returns an IAM policy document with Effect=Allow when event['authorizationToken'] equals the expected token and Effect=Deny otherwise, Resource=event['methodArn']; AWS::ApiGateway::RestApi; AWS::ApiGateway::Resource PathPart=echo under the root resource; AWS::ApiGateway::Authorizer Type=TOKEN, IdentitySource=method.request.header.Authorization, AuthorizerResultTtlInSeconds=0, AuthorizerUri=arn:aws:apigateway:<region>:lambda:path/2015-03-31/functions/<fnArn>/invocations; AWS::Lambda::Permission Action=lambda:InvokeFunction Principal=apigateway.amazonaws.com SourceArn=arn:aws:execute-api:<region>:<account>:<apiId>/authorizers/<authorizerId>; a placeholder unauthenticated root GET MOCK method; AWS::ApiGateway::Deployment (DependsOn the root method and the permission); AWS::ApiGateway::Stage. Wait for CREATE_COMPLETE and read the RestApiId / ResourceId / AuthorizerId / StageName outputs.
2. PutMethod restApiId=<api> resourceId=<echo> httpMethod=GET authorizationType=CUSTOM authorizerId=<authorizerId>.
3. PutIntegration type=MOCK requestTemplates={'application/json': '{"statusCode": 200}'}; PutMethodResponse statusCode=200; PutIntegrationResponse statusCode=200 responseTemplates={'application/json': '{"message": "authorized"}'}.
4. CreateDeployment restApiId=<api> stageName=<stage>.
5. TestInvokeMethod GET on the echo resource, once with no headers and once with headers={'Authorization': '<allowed token>'} -> AWS: status 200 and the integration-response body both times (the custom authorizer is bypassed).
6. GET <stage invoke url>/echo three times — with no Authorization header, with a wrong token, and with the allowed token -> AWS: HTTP 401 {"message": "Unauthorized"}, HTTP 403 {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"}, and HTTP 200 with the integration body. The emulator answers none of these; the check is killed at its 60 s budget with no verdict.
