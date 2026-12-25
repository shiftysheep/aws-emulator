Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted
Issue-Key: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted|_settled#21|Timeout|last = _get(ctx, url)
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5f5b88748cc2de2378ec2f69dc8f95f87089086e

# apigatewayv2__iam__lambda: the HTTP API Lambda-authorizer credentials-role scenario reaches no verdict — it is consumed by the whole 60 s budget (1 cause)

> _Note: this issue was identified against the code base at commit `5f5b88748cc2de2378ec2f69dc8f95f87089086e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api data plane behind a REQUEST Lambda authorizer with CredentialsArn)

## Description
One net-new root cause (Cause 1 of 1). The check is not marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 1 — a route behind a REQUEST Lambda authorizer that carries an AuthorizerCredentialsArn never produces a response, so neither the trusted nor the untrusted outcome is observable.
AWS: recorded behavior only. API Gateway assumes the authorizer's AuthorizerCredentialsArn role to invoke the authorizer function: when that role is trusted to invoke the function the authorizer returns {"isAuthorized": true} and the route answers 200 with the backend's body; when the grant is withdrawn (the role may no longer invoke the function) the authorizer invocation fails and the route answers 500 {"message":"Internal Server Error"} — it is never silently admitted. Both legs answer within seconds of the stage auto-deploying.
Emulator: the check is cut off with `Check timed out after 60.0s`; no status, body or header of either leg is ever observed, so the credentials-role gate cannot be graded at all.
Why: a client cannot tell whether API Gateway enforces the authorizer's credentials role. The scenario distinguishes "authorizer invoked through a trusted role" (200) from "invocation refused" (500); with no response at all, a caller hangs and a security-relevant difference is invisible.
Fix: the execute-api HTTP data plane's authorizer invocation path — the component that resolves a REQUEST authorizer's AuthorizerCredentialsArn, assumes it, invokes the authorizer function and maps the invocation outcome onto the route's response — and the stage/endpoint binding that must make the route answer at all.
Related but NOT covering: open issue 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md owns two other checks under this heading (the invoke address published for an HTTP API); the replay reports this check as unowned.
Traces: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 402/446 passed (90.1%). Service heading `### apigatewayv2__iam__lambda`: 2/5 (40%), 3 failed; the other two failures are reported OWNED by 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md and are excluded here.

[mismatch] apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted
  Error: Check timed out after 60.0s

The check creates one python3.12 function that acts as both authorizer (returning {"isAuthorized": True} for an event with type REQUEST) and backend (returning a 200 proxy envelope with body "admitted"), an HTTP API with a REQUEST authorizer carrying an AuthorizerCredentialsArn, and then drives the route with and without the role's invoke grant.
Expected (AWS, per the recording): 200 "admitted" while the credentials role may invoke the authorizer, and 500 {"message":"Internal Server Error"} once it may not.
Actual (emulator): no response the check accepts inside 60 s — the scenario produces no status at all.

## Steps to Reproduce
1. Build and boot the emulator, then replay apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted.

By hand:
1. Create a Lambda function that returns {"isAuthorized": true} for an event whose `type` is REQUEST and a {"statusCode": 200, "body": "admitted"} proxy envelope otherwise.
2. Create an IAM role API Gateway may assume, and grant it lambda:InvokeFunction on that function.
3. apigatewayv2.create_api(ProtocolType="HTTP"); create_authorizer(AuthorizerType="REQUEST", AuthorizerPayloadFormatVersion="2.0", EnableSimpleResponses=True, AuthorizerUri=<function>, AuthorizerCredentialsArn=<role arn>); bind a route to an AWS_PROXY integration on the same function with that authorizer; create the $default stage with AutoDeploy=true.
4. GET the route on the API's invoke URL.
   Expected: 200 "admitted". Actual: no response inside the budget.
5. Remove the role's invoke grant and repeat.
   Expected: 500 {"message":"Internal Server Error"}. Actual: no response inside the budget.
