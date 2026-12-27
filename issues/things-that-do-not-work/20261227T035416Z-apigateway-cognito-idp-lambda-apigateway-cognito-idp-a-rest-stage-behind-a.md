Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: fe5a500cc3855836513f38ce4327f027b84593e9

# apigateway/cognito-idp: a REST stage behind a COGNITO_USER_POOLS authorizer never answers a request that omits the identity token, so the gateway-vs-backend distinction is unobservable

> _Note: this issue was identified against the code base at commit `fe5a500cc3855836513f38ce4327f027b84593e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeAuthorizer

## Description
Cause 1 of 1: a deployed REST method guarded by a COGNITO_USER_POOLS authorizer never answers a request sent without the configured identity source, so the check cannot establish that the refusal happens at the gateway and that the backend function is not invoked.

AWS: recorded behavior only — the model carries no statement about the data-plane refusal. The recording shows a REST API whose method has an AuthorizationType of COGNITO_USER_POOLS and an identity source header: a request that omits that header is refused by the gateway itself with 401 and the body {"message":"Unauthorized"}, and the integration's Lambda function is never invoked, so the function's log group contains no "BACKEND-INVOKED <marker>" line. The whole exchange completes inside the check's 60-second budget.

Emulator: the check is answered by nothing — the replay reports only "Error: Check timed out after 60.0s". No status, no body and no log observation were obtained, so neither the gateway refusal nor the absence of a backend invocation can be read. Hypothesis: the deployed stage's invoke address does not answer at all for a method carrying a Cognito authorizer, so the request hangs rather than being refused; the replay gives no stack frame, so the stalled leg is not isolated. This is the emulator's own failure to answer, not a runner fault: the check needs no tool, no live account and no account-specific value, only the address the emulator itself published.

Why: this is the one observable that separates "refused at the gateway" from "refused in the response after the backend already ran". A client — or a security review — relying on a Cognito authorizer to keep unauthenticated traffic off the integration gets no answer at all and cannot tell which of the two happened; a request that AWS refuses in milliseconds instead hangs until the caller's own timeout.

Fix: the API Gateway data-plane front door that dispatches a deployed REST stage — a method whose AuthorizationType is COGNITO_USER_POOLS must evaluate the identity source and answer 401 {"message":"Unauthorized"} without invoking the integration, instead of leaving the request unanswered.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Expected: HTTP 401 with body {"message":"Unauthorized"} from the deployed stage's invoke URL when the Cognito authorizer's identity-source header is omitted, and no "BACKEND-INVOKED <marker>" entry in the integration function's log group (the single observable that distinguishes a gateway refusal from a post-invocation refusal).

Actual (replay): Error: Check timed out after 60.0s — the check produced no status, no body and no log observation at all. The suite lists this failure under ### apigateway__cognito-idp__lambda (42/43 passed, 1 failed) and marks it neither ALREADY FILED nor OWNED.

## Steps to Reproduce
1. Create a Cognito user pool and a REST API whose method is integrated (AWS_PROXY) with a Lambda function that prints "BACKEND-INVOKED <marker>" and returns 200.
2. Create a COGNITO_USER_POOLS authorizer on that API naming the pool, with an identity source header, and attach it to the method.
3. Deploy the API to a stage.
4. Send a request to the deployed stage's invoke URL for that method WITHOUT the identity-source header.
5. Expect 401 with body {"message":"Unauthorized"} promptly, and expect the function's log group to hold no "BACKEND-INVOKED" line. Observed: the request never completes and the check's 60-second budget expires.
