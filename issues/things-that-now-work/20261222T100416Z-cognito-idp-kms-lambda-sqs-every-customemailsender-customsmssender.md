Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda__sqs.custom-sms-sender-delivers-temp-password-without-sns-configuration cognito-idp__kms__lambda__sqs.custom-sms-sender-wrong-temp-password-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-email-otp-session-expiry-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-email-otp-wrong-code-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-code-reuse-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-confirm cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-wrong-code-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-reissued-reset-code-invalidates-first-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-resent-signup-code-invalidates-first-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-confirm cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-wrong-code-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-verify-email-wrong-code-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-verify-updated-email cognito-idp__kms__lambda__sqs.get-user-reports-email-verified-after-sender-delivered-code-is-submitted cognito-idp__kms__lambda__sqs.verify-user-attribute-with-a-code-other-than-the-delivered-one-rejected cognito-idp__kms__lambda__sqs.verify-user-attribute-with-a-superseded-code-after-reissue-rejected
Issue-Key: cognito-identity-provider|AdminCreateUser|InvalidLambdaResponseException
Issue-Key: cognito-identity-provider|SignUp|InvalidLambdaResponseException
Issue-Key: cognito-identity-provider|GetUserAttributeVerificationCode|InvalidLambdaResponseException
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 97aa4c0809c183c2dbcae0e0960eadc5c76c4aa7

# cognito-idp__kms__lambda__sqs: every CustomEmailSender/CustomSMSSender flow is now REFUSED — SignUp, AdminCreateUser and GetUserAttributeVerificationCode answer 400 InvalidLambdaResponseException "Invalid lambda function output : Invalid JSON" for a V1_0 custom-sender trigger whose response AWS does not consume

> _Note: this issue was identified against the code base at commit `97aa4c0809c183c2dbcae0e0960eadc5c76c4aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
REOPENS 20261216T085513Z-cognito-idp-4-net-new-causes-the-hosted-974b5f.md: its fix left the call refused. That issue's Cause 2 was the CustomEmailSender code-sealing path (request.code was not a decryptable AWS Encryption SDK message); it is resolved, and on this replay the same path no longer produces a bad ciphertext — it produces no 2xx at all. The operations that drive a custom sender are now refused outright, so every flow behind the trigger is dead at its first call. (The resolved siblings 20261206T170621Z-cognito-idp-kms-lambda-sqs-signup-on-a.md and 20261211T080301Z-cognito-idp-kms-lambda-sqs-the-customemailsender-trigger.md touched the same SignUp dispatch.)

Cause 1 of 1: a V1_0 custom-sender trigger that returns no payload is treated as an invalid trigger response, and the calling operation is refused (16 checks: see trace_ids).

AWS: Smithy (com.amazonaws.cognitoidentityprovider) models LambdaConfigType.CustomEmailSender -> CustomEmailLambdaVersionConfigType and LambdaConfigType.CustomSMSSender -> CustomSMSLambdaVersionConfigType, each {LambdaVersion @required (enum; "You must use a LambdaVersion of V1_0 with a custom sender function"), LambdaArn @required @length 20..2048}, with the sibling LambdaConfigType.KMSKeyID the key "Amazon Cognito uses ... to encrypt codes and temporary passwords". InvalidLambdaResponseException is modeled as a client error with httpError 400 ("thrown when Amazon Cognito encounters an invalid Lambda response"). Beyond the model this is recorded behavior only: the custom SENDER triggers are delivery triggers — Cognito hands the function the event ({triggerSource, userPoolId, userName, request:{type, code, userAttributes, clientMetadata}}) and does NOT consume a response body from it. A sender function that completes without returning a value (the ordinary Node.js `export const handler = async (event) => { ... }` with no `return`, whose Lambda invocation payload is empty/`null`) leaves the calling operation unaffected: SignUp answers 200 with CodeDeliveryDetails, AdminCreateUser answers 200 with the User, GetUserAttributeVerificationCode answers 200 with CodeDeliveryDetails. The InvalidLambdaResponseException class exists for triggers whose RESPONSE Cognito does read (PreSignUp, PreTokenGeneration, VerifyAuthChallengeResponse, ...), not for the V1_0 custom senders.

Emulator: the moment a pool declares LambdaConfig.CustomEmailSender/CustomSMSSender with KMSKeyID, the operation that would deliver a code is refused with HTTP 400, error code `InvalidLambdaResponseException`, message `Invalid lambda function output : Invalid JSON` — the whole message is fixed text for this error class, it carries no request- or state-derived part, and the wording itself is genuine AWS wording; the defect is that the refusal is raised AT ALL for a sender trigger. The refusal is raised from three operations in this suite: SignUp (13 checks), AdminCreateUser (2 checks: the CustomSMSSender temp-password flows) and GetUserAttributeVerificationCode (3 checks). Nothing downstream is reached — no code is delivered, no user is created or confirmed. The same harness trigger function (a Node.js 22 ESM handler that decrypts request.code, forwards the result to SQS and returns nothing) ran to completion against this emulator on earlier replays — the then-recorded symptom was a DOWNSTREAM decryption failure forwarded from inside the function, i.e. the trigger was invoked and the operation still succeeded — so the refusal is new behavior on an unchanged trigger contract.

Why: a client that configures the documented custom sender (the only supported way to take over Cognito's code delivery) can no longer sign a user up, admin-create a user, or request an attribute-verification code at all: every one of those calls fails 400 with a trigger-response error the client cannot act on, because its function is not required to return anything. Where the previous defect produced an unreadable code behind a 200, this produces no user lifecycle whatsoever — sign-up/confirm, ForgotPassword/ConfirmForgotPassword, ResendConfirmationCode, EMAIL_OTP authentication, attribute verification and admin-created temporary passwords are all unreachable.

Fix: the cognito-idp crate's user-pool trigger invoker — the response handling of the custom-sender dispatch used by the SignUp, AdminCreateUser and GetUserAttributeVerificationCode handlers (and the sibling code-delivery paths: ResendConfirmationCode, ForgotPassword, UpdateUserAttributes, the EMAIL_OTP challenge). A CustomEmailSender/CustomSMSSender V1_0 invocation must not have its response parsed or validated as a trigger reply: an empty or `null` invocation payload is a successful delivery, and the calling operation must answer its normal 2xx. InvalidLambdaResponseException must stay confined to the triggers whose reply Cognito actually reads.

Traces: the 16 check ids in trace_ids. Note: the open issue 20261215T200421Z-cognito-idp-kms-lambda-sqs-2-causes-the.md lists 13 of these check ids but describes the OLDER symptom (a 200 whose request.code body frame failed GCM authentication, and a SignUp that invoked no trigger at all); it carries none of these checks' current replay keys and does not cover this refusal. The report marked only confirm-sign-up-verified-email-alias-taken-rejected as owned by it.

## Evidence
Representative (cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-confirm; byte-identical on the other 12 SignUp checks):
```
File "context.py", line 123, in wrapper
  return func(*args, **kwargs)
File "client.py", line 1100, in _make_api_call
  raise error_class(parsed_response, operation_name)
botocore.errorfactory.InvalidLambdaResponseException: An error occurred (InvalidLambdaResponseException) when calling the SignUp operation: Invalid lambda function output : Invalid JSON
```
Same refusal from AdminCreateUser (custom-sms-sender-delivers-temp-password-without-sns-configuration, custom-sms-sender-wrong-temp-password-rejected):
```
botocore.errorfactory.InvalidLambdaResponseException: An error occurred (InvalidLambdaResponseException) when calling the AdminCreateUser operation: Invalid lambda function output : Invalid JSON
```
Same refusal from GetUserAttributeVerificationCode (get-user-reports-email-verified-after-sender-delivered-code-is-submitted, verify-user-attribute-with-a-code-other-than-the-delivered-one-rejected, verify-user-attribute-with-a-superseded-code-after-reissue-rejected):
```
botocore.errorfactory.InvalidLambdaResponseException: An error occurred (InvalidLambdaResponseException) when calling the GetUserAttributeVerificationCode operation: Invalid lambda function output : Invalid JSON
```
Expected: HTTP 200. SignUp -> {UserConfirmed:false, UserSub, CodeDeliveryDetails}; AdminCreateUser -> {User:{...}}; GetUserAttributeVerificationCode -> {CodeDeliveryDetails}, with the configured sender function invoked once (triggerSource CustomEmailSender_SignUp / CustomSMSSender_AdminCreateUser / CustomEmailSender_UpdateUserAttribute as applicable) and its empty return value ignored.
Actual: HTTP 400, code InvalidLambdaResponseException, message "Invalid lambda function output : Invalid JSON" (entirely fixed text — no generated name, id or timestamp is part of it). The trigger function used by every one of these checks is a Node.js 22 ESM handler (`index.mjs`, `export const handler = async (event) => { ...; await sqs.send(...); }`) with NO return statement, i.e. an invocation payload of `null`/empty — which is what AWS accepts for a V1_0 sender.
Not part of the requirement: the generated pool/client/user/queue/function names, the key ARN and the request ids in each response.

## Steps to Reproduce
1. kms:CreateKey (SYMMETRIC_DEFAULT) with a policy allowing the account root kms:* and cognito-idp.amazonaws.com kms:Encrypt/kms:CreateGrant.
2. sqs:CreateQueue; iam:CreateRole trusted by lambda.amazonaws.com with inline Allow of kms:Decrypt on the key and sqs:SendMessage on the queue.
3. lambda:CreateFunction (Runtime nodejs22.x, Handler index.handler, a zip containing index.mjs) whose handler is `export const handler = async (event) => { await sqs.send(new SendMessageCommand({QueueUrl: process.env.Q, MessageBody: JSON.stringify(event)})); };` — note it returns nothing. Wait for State=Active.
4. cognito-idp:CreateUserPool with LambdaConfig={CustomEmailSender:{LambdaVersion:'V1_0', LambdaArn:<fn>}, KMSKeyID:<key arn>} and AutoVerifiedAttributes=['email']; lambda:AddPermission(Principal='cognito-idp.amazonaws.com', SourceArn=<pool arn>); CreateUserPoolClient.
5. cognito-idp:SignUp(ClientId=<client>, Username=<u>, Password=..., UserAttributes=[{Name:'email',Value:<addr>}]).
   Expect: HTTP 200 with CodeDeliveryDetails, and one invocation of the sender function.
   Observe: HTTP 400 InvalidLambdaResponseException "Invalid lambda function output : Invalid JSON".
6. Repeat with a CustomSMSSender pool and AdminCreateUser, and with GetUserAttributeVerificationCode(AccessToken, AttributeName='email') on a signed-in user — both are refused identically.
7. Replay the 16 check ids in trace_ids to confirm a fix.
