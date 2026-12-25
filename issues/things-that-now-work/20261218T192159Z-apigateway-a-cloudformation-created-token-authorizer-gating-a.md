Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.deploy-authorizer-cfn-enforces-identity-source
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 7cb282f2dffe42e55b8610ca6f4a379d83d772f6

# apigateway: a CloudFormation-created TOKEN authorizer gating a PutMethod-added CUSTOM method yields no answer — the stage never serves 401/403/200 and the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `7cb282f2dffe42e55b8610ca6f4a379d83d772f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeMethod

## Description
NOTE on already-open reports: 20261218T161702Z-apigateway-a-cloudformation-provisioned-token-authorizer-over-a.md and 20261218T082822Z-apigateway-the-cloudformation-provisioned-token-authorizer-stage-check.md both carry this same check id in their Issue-Trace-Ids and describe the same no-verdict behaviour, but the current replay report did NOT mark this failure as owned by either of them, so it is re-filed here grounded in this replay. If those reports are still open, close all of them together — it is one recorded unit and one root cause, not three.

Cause 1 of 1: a REST API whose TOKEN Lambda authorizer was created by CloudFormation, with the method under test attached afterwards by PutMethod (authorizationType=CUSTOM, authorizerId = the CFN-created authorizer) and then redeployed, produces no observable answer at all — neither from TestInvokeMethod nor from the deployed stage's invoke URL — within the check's entire 60 s budget. The process is killed before a single assertion is reached. Failing check: apigateway.deploy-authorizer-cfn-enforces-identity-source.

AWS: the control-plane calls this scenario makes are all modeled and all answer 2xx — Smithy: TestInvokeMethod POST /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}, http code 200, output members status/body/headers/multiValueHeaders/log/latency, errors BadRequestException(400)/NotFoundException(404)/TooManyRequestsException(429)/UnauthorizedException(401); PutMethod PUT /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod} code 201 with required authorizationType and optional authorizerId; CreateDeployment POST /restapis/{restApiId}/deployments code 201. The execute-api data plane is NOT in the Smithy model, so for the invoke legs this is recorded behavior only. The recording shows: (a) TestInvokeMethod BYPASSES a CUSTOM authorizer — it answers status 200 with the integration-response body both when the identity-source header is absent and when it carries the accepted token; (b) the DEPLOYED stage enforces the authorizer end to end — with no Authorization header it answers 401 with body {"message": "Unauthorized"}; when the authorizer function returns Effect=Deny it answers 403 with body {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"}; when it returns Effect=Allow it answers 200 with the integration response. In both refusal bodies the ENTIRE text is fixed — no part of it is taken from the request, the api id, the authorizer id or any state; only the 200 body is the caller's own integration-response template content. All five answers arrive within seconds on real AWS. Reference: https://docs.aws.amazon.com/apigateway/latest/developerguide/apigateway-use-lambda-authorizer.html

Emulator: nothing is answered. The replay reports 'the check timed out: its process outlived its 60s budget and was killed', with no assertion result, so none of the five expected outcomes can be compared — the divergence is the ABSENCE of any answer. The stage-invoke helper in the check returns only once it observes one of 200/401/403, so within that window the emulator served none of those three statuses for the authorizer-protected method. Hypothesis (neither the model nor the recording states which leg stalls): the budget is spent either waiting for the CloudFormation stack carrying RestApi/Resource/Authorizer/Lambda::Permission/Deployment/Stage to settle, or in the stage-invoke poll because the authorizer-protected method answers a status outside {200, 401, 403}. The open report 20261027T030000Z-apigateway-a-token-lambda-authorizer-allow-decision-is-never-obtained.md records an authorizer-backed method answering 500 AUTHORIZER_CONFIGURATION_ERROR on the Allow leg, which is consistent with a poll that never reaches 200/401/403; that report is about a CLI-wired authorizer and does not carry this check.

Why: a client fronted by a CFN-provisioned TOKEN Lambda authorizer cannot get past its front door. A hang is worse than a wrong status — the caller cannot classify the failure or retry on a meaningful code, and three contract behaviours it depends on (TestInvokeMethod bypassing a CUSTOM authorizer, the 401 Unauthorized when the identity source is missing, and the explicit-deny 403 body) are entirely unobservable, so any pipeline validating an authorizer against the emulator stalls instead of passing or failing.

Fix: the execute-api invoke path's custom-authorizer gate in the apigateway crate (services/service-com-amazonaws-apigateway-backplanecontrolservice, the deployed-stage invoke service) together with TestInvokeMethod's authorizer-bypass path; and, if the stall is in provisioning rather than invoke, CloudFormation's AWS::ApiGateway::Authorizer / AWS::ApiGateway::Deployment / AWS::ApiGateway::Stage handlers so the stack settles. Whichever leg stalls, the deployed stage must promptly answer one of 200/401/403 rather than leaving the caller polling, and TestInvokeMethod must answer 200 with the integration body regardless of the identity-source header.

Traces: apigateway.deploy-authorizer-cfn-enforces-identity-source.

## Evidence
Failing check (behavioral suite, service heading ### apigateway):
  [mismatch] apigateway.deploy-authorizer-cfn-enforces-identity-source
  Error: the check timed out: its process outlived its 60s budget and was killed
  No assertion was reached, so there is no status/body pair to diff: the divergence is that nothing was answered.

Expected (real AWS, after the CFN stack create and the redeploy):
  - TestInvokeMethod GET on the /echo resource, no headers              -> status 200, body {"message": "authorized"} (CUSTOM authorizer bypassed)
  - TestInvokeMethod GET with Authorization: <accepted token>           -> status 200, body {"message": "authorized"}
  - GET <stage-invoke-url>/echo with no Authorization header            -> 401, body {"message": "Unauthorized"} (text entirely fixed)
  - GET <stage-invoke-url>/echo with a non-accepted token (authorizer Deny) -> 403, body {"Message": "User is not authorized to access this resource with an explicit deny in an identity-based policy"} (text entirely fixed)
  - GET <stage-invoke-url>/echo with the accepted token (authorizer Allow)  -> 200, body = the integration-response template content

Actual (emulator): none of the five. The check process is killed at the 60 s budget; the stage-invoke helper returns only on 200, 401 or 403, so the emulator served none of those within that window.

## Steps to Reproduce
1. CreateStack (Capabilities=CAPABILITY_IAM) with a template containing: an IAM role trusting lambda.amazonaws.com with AWSLambdaBasicExecutionRole; a python3.12 Lambda whose handler returns an IAM policy document with Effect=Allow when event['authorizationToken'] equals the accepted token and Effect=Deny otherwise, Resource=event['methodArn']; AWS::ApiGateway::RestApi; AWS::ApiGateway::Resource PathPart=echo under the root resource; AWS::ApiGateway::Authorizer Type=TOKEN, IdentitySource=method.request.header.Authorization, AuthorizerUri=arn:aws:apigateway:<region>:lambda:path/2015-03-31/functions/<fnArn>/invocations, AuthorizerResultTtlInSeconds=0; AWS::Lambda::Permission Action=lambda:InvokeFunction Principal=apigateway.amazonaws.com scoped to <apiId>/authorizers/<authorizerId>; a placeholder root GET MOCK method with AuthorizationType=NONE; AWS::ApiGateway::Deployment; AWS::ApiGateway::Stage. Wait for CREATE_COMPLETE and read the RestApiId/ResourceId/AuthorizerId/StageName outputs.
2. PutMethod restApiId=<api> resourceId=<echo> httpMethod=GET authorizationType=CUSTOM authorizerId=<authorizerId>.
3. PutIntegration type=MOCK requestTemplates={'application/json':'{"statusCode": 200}'}; PutMethodResponse statusCode=200; PutIntegrationResponse statusCode=200 responseTemplates={'application/json':'{"message": "authorized"}'}.
4. CreateDeployment restApiId=<api> stageName=<stage>.
5. TestInvokeMethod GET on the echo resource, once with no headers and once with Authorization: <accepted token>. AWS: status 200 and the integration body both times.
6. GET <stage invoke url>/echo three times — no header, a non-accepted token, the accepted token. AWS: 401 / 403 / 200 with the bodies listed in Evidence, within seconds. The emulator answers none of them inside the 60 s check budget.
