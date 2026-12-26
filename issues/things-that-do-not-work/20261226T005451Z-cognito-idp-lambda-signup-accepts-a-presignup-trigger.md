Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__lambda.sign-up-user-confirmed-follows-each-pre-sign-up-trigger-decision
Issue-Key: cognito-idp__lambda.sign-up-user-confirmed-follows-each-pre-sign-up-trigger-decision|_denial#19|AssertionError|raise AssertionError(f"expected the request to be refused, it returned {out!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd

# cognito-idp__lambda: SignUp accepts a PreSignUp trigger reply that sets autoVerifyEmail without autoConfirmUser — it answers 200 and creates an UNCONFIRMED user instead of refusing 400 InvalidLambdaResponseException

> _Note: this issue was identified against the code base at commit `f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
1 net-new root cause (Cause 1 of 1) in Cognito's validation of the PreSignUp Lambda trigger's response. Failing check id: cognito-idp__lambda.sign-up-user-confirmed-follows-each-pre-sign-up-trigger-decision.

AWS: Cognito validates the PreSignUp trigger's returned `response` object before it commits the sign-up, and the combination response.autoVerifyEmail=true with response.autoConfirmUser=false is an illegal reply: an email cannot be auto-verified on a user who is not being auto-confirmed. SignUp is refused with HTTP 400 and error code InvalidLambdaResponseException — a modeled error of SignUp in the Cognito Identity Provider Smithy model (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice: SignUp errors include InvalidLambdaResponseException, errorKind client, httpError 400, alongside UserLambdaValidationException and UnexpectedLambdaException) — carrying the fixed message 'Phone or email cannot be auto verified, when user is not being auto confirmed.' The message has no variable parts. The refusal is pre-commit: no user is created, so a subsequent AdminGetUser for that username answers 400 UserNotFoundException 'User does not exist.' (fixed text).

Emulator: the same SignUp returns HTTP 200 with a successful SignUpResponse — UserConfirmed=false, a minted UserSub and a Session token — and the user is created. No error code is produced at all, so the illegal trigger reply is silently reinterpreted as a plain unconfirmed sign-up. The check's earlier legs pass: autoConfirmUser=true + autoVerifyEmail=true correctly yields UserConfirmed=true, CONFIRMED and email_verified 'true', so the trigger is being invoked and its reply is being read — only this one cross-field rule over the reply is missing.

Why: a client whose PreSignUp trigger has this bug gets a user pool that silently diverges from AWS — on AWS the sign-up is rejected and nothing is written, on the emulator a user exists in UNCONFIRMED state with email_verified set from a reply AWS would have refused. Any application that treats InvalidLambdaResponseException as the signal that its trigger is misconfigured never sees it, and the residue (an orphan UNCONFIRMED user that AWS would never have created) changes the outcome of every later AdminGetUser, ConfirmSignUp and UsernameExists path.

Fix: the SignUp handler's PreSignUp trigger-response validation in the Cognito Identity Provider service crate — the cross-field rule over the trigger reply's response.autoConfirmUser / response.autoVerifyEmail (and the matching autoVerifyPhone) that must raise InvalidLambdaResponseException with the fixed message above, before any user record is written.

## Evidence
Check: cognito-idp__lambda.sign-up-user-confirmed-follows-each-pre-sign-up-trigger-decision [mismatch]

Request: cognito-idp:SignUp(ClientId=<app client>, Username=<new username>, Password=<password>, UserAttributes=[{'Name':'email','Value':'success@simulator.amazonses.com'}], ClientMetadata={'confirm':'no','verify':'yes'}) against a pool whose LambdaConfig.PreSignUp names a function that sets response.autoConfirmUser = (clientMetadata.confirm == 'yes') and response.autoVerifyEmail = (clientMetadata.verify == 'yes').

Expected (AWS, and modeled): HTTP 400, Error.Code 'InvalidLambdaResponseException', Error.Message 'Phone or email cannot be auto verified, when user is not being auto confirmed.'; then AdminGetUser(UserPoolId, Username) -> 'UserNotFoundException' / 'User does not exist.' because no user was created.

Actual (emulator): HTTP 200 and a SignUpResponse.
  AssertionError: expected the request to be refused, it returned {'UserConfirmed': False, 'UserSub': '<uuid>', 'Session': '<opaque session>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  (The UserSub uuid, the Session blob and the request id are per-run values and are not part of the requirement; the divergence is the 200 with a success body where a 400 InvalidLambdaResponseException is required, and the user record it leaves behind.)

Control legs that pass in the same check, showing the trigger is wired and its reply is read: autoConfirmUser=true + autoVerifyEmail=true -> UserConfirmed=true, AdminGetUser UserStatus 'CONFIRMED' with email_verified 'true'.

## Steps to Reproduce
1. iam:CreateRole trusting lambda.amazonaws.com; lambda:CreateFunction (python3.13) whose handler sets event['response']['autoConfirmUser'] = (clientMetadata.get('confirm') == 'yes') and event['response']['autoVerifyEmail'] = (clientMetadata.get('verify') == 'yes'), returning the event.
2. cognito-idp:CreateUserPool with LambdaConfig={'PreSignUp': <function arn>}; lambda:AddPermission for principal cognito-idp.amazonaws.com with SourceArn of the pool; cognito-idp:CreateUserPoolClient with ExplicitAuthFlows ALLOW_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH.
3. cognito-idp:SignUp with ClientMetadata={'confirm':'no','verify':'yes'} for a fresh username.
   Expected: HTTP 400 InvalidLambdaResponseException 'Phone or email cannot be auto verified, when user is not being auto confirmed.'
   Actual: HTTP 200 with UserConfirmed=false, a UserSub and a Session.
4. cognito-idp:AdminGetUser(UserPoolId, same Username).
   Expected: 400 UserNotFoundException 'User does not exist.'
   Actual: the user exists (created by the step AWS refuses).
