Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected
Issue-Key: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected|_code_for#30|AssertionError|raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 97574e064f45676bcebdba23214ebaf81581537d

# cognito-idp__kms__lambda__sqs: SignUp on a pool with a CustomEmailSender trigger answers 200 but never invokes the trigger, so no confirmation code is ever delivered and the alias-collision scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `97574e064f45676bcebdba23214ebaf81581537d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
One net-new root cause, grounded in the single failing check the suite lists under `### cognito-idp__kms__lambda__sqs` that this run marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: a user pool configured with LambdaConfig.CustomEmailSender (V1_0) + KMSKeyID accepts SignUp with HTTP 200, but the custom email-sender Lambda is never invoked — no `CustomEmailSender_SignUp` event ever reaches the function, so no confirmation code is produced and every leg that needs the real code is unreachable. Failing check: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

AWS: Smithy (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice) models LambdaConfigType.CustomEmailSender -> CustomEmailLambdaVersionConfigType {LambdaVersion @required enum ("You must use a LambdaVersion of V1_0 with a custom sender function"), LambdaArn @required @length 20..2048}, with the sibling LambdaConfigType.KMSKeyID documented as the key "Amazon Cognito uses ... to encrypt codes and temporary passwords sent to" the sender, and LambdaConfigType itself as "A collection of user pool Lambda triggers. Amazon Cognito invokes triggers at several possible stages of user pool operations." The model names the configuration but not the dispatch, so the delivery contract is recorded behavior only: when a pool declares CustomEmailSender, every operation that would email a code routes that delivery to the function instead — SignUp answers 200 with CodeDeliveryDetails and invokes the function exactly once with {triggerSource: "CustomEmailSender_SignUp", userPoolId, userName, request: {type, code, userAttributes, clientMetadata}}, where `code` is an AWS Encryption SDK message the pool's KMS key wraps and whose plaintext is the 6-digit confirmation code; ResendConfirmationCode does the same with triggerSource "CustomEmailSender_ResendCode". The function's return value is not consumed. That invocation is the ONLY way a client can obtain the code for a custom-sender pool.

Emulator: CreateUserPool with that LambdaConfig is accepted, AddPermission for cognito-idp.amazonaws.com on the function is accepted, and SignUp answers 200 — but nothing is ever delivered to the sender function. The harness's sender (python3.12, forwarding {source: event["triggerSource"], user: event["userName"], code: event["request"]["code"]} to a queue it owns) reports NOT ONE delivery: the check polls the queue for the whole 240 s delivery budget and fails with `no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []`. The empty list is the point — the trigger is not invoked at all, as opposed to being invoked with a bad payload.

Why: for a pool that takes over code delivery with a custom sender (the documented way to deliver codes through a client's own channel), no confirmation code ever exists. A client can sign a user up but can never confirm one, never resend a code, never run ForgotPassword/ConfirmForgotPassword or EMAIL_OTP — the entire user lifecycle behind a code is dead, while SignUp's 200 with CodeDeliveryDetails claims a code was sent. It also makes the graded contract of this check unobservable: ConfirmSignUp refusing an email another user holds as a verified alias (AliasExistsException "An account with the email already exists."), that refusal spending the code (ExpiredCodeException "Invalid code provided, please request a code again."), and ForceAliasCreation moving the alias on a resent code are all behind the first code.

Fix: the cognito-idp crate's user-pool trigger dispatch for the custom senders — the code-delivery path of the SignUp handler (and its siblings ResendConfirmationCode, ForgotPassword, GetUserAttributeVerificationCode, UpdateUserAttributes and the EMAIL_OTP challenge) must, when the pool's LambdaConfig declares CustomEmailSender V1_0, invoke the configured LambdaArn once with the CustomEmailSender_<source> event, sealing the generated code under the pool's KMSKeyID as an AWS Encryption SDK message, and ignore the function's return value.

Related, not covering: the resolved issues 20261127T103003Z-cognito-idp-kms-lambda-sqs-the-customemailsender-signup.md, 20261206T170621Z-cognito-idp-kms-lambda-sqs-signup-on-a.md and 20261211T080301Z-cognito-idp-kms-lambda-sqs-the-customemailsender-trigger.md describe this same non-invocation for this same check and are marked fixed; the most recent resolved issue in that chain, 20261222T100416Z-cognito-idp-kms-lambda-sqs-every-customemailsender-customsmssender.md, reported the follow-on state in which SignUp was REFUSED 400 InvalidLambdaResponseException — that refusal is gone on this replay (SignUp answers 200), so this is not a reopened refusal; the trigger is simply never dispatched again. The open issues 20261025T182751Z-cognito-idp-kms-lambda-sqs-the-email-otp.md and 20261029T175759Z-cognito-idp-kms-lambda-sqs-three-more-real.md describe the same non-invocation for OTHER checks and carry none of this check's replay keys.

Traces: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

## Evidence
[mismatch] cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected
```
File "check_cognito_idp__kms__lambda__sqs_confirm_sign_up_verified_email_alias_taken_rejected.py", line 329, in sign_up
  got = _code_for(ctx, sqs, kms, queue_url, username, "CustomEmailSender_SignUp")
File "check_cognito_idp__kms__lambda__sqs_confirm_sign_up_verified_email_alias_taken_rejected.py", line 155, in _code_for
  raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []
```

Everything before that matched: kms:CreateKey, sqs:CreateQueue + GetQueueAttributes(QueueArn), iam:CreateRole + PutRolePolicy(sqs:SendMessage), lambda:CreateFunction reaching Active, lambda:AddPermission(Principal cognito-idp.amazonaws.com, SourceArn=<pool arn>), cognito-idp:CreateUserPool with LambdaConfig={CustomEmailSender:{LambdaVersion:'V1_0', LambdaArn:<fn>}, KMSKeyID:<key arn>}, AliasAttributes=['email'], AutoVerifiedAttributes=['email'], CreateUserPoolClient, AdminCreateUser(MessageAction='SUPPRESS') for the alias owner, and SignUp itself (HTTP 200).

Expected at the failing point: exactly one invocation of the configured sender function with triggerSource `CustomEmailSender_SignUp`, userName = the signing-up user and request.code = an AWS Encryption SDK message wrapping the 6-digit code under the pool's KMS key — the harness decrypts it and asserts `got.isdigit() and len(got) == 6`.
Actual: the sender's forwarding queue stays EMPTY for the whole 240 s budget — `deliveries seen []`, i.e. the function was never invoked once, for either the twin control user or the newcomer.

Consequently unverified: ConfirmSignUp(ForceAliasCreation=False) with the real code while the email is another user's verified alias -> AliasExistsException "An account with the email already exists." with both users unchanged; reuse of that spent code -> ExpiredCodeException "Invalid code provided, please request a code again."; ResendConfirmationCode -> a `CustomEmailSender_ResendCode` delivery; ConfirmSignUp(ForceAliasCreation=True) moving the alias and setting the previous holder's email_verified to "false".

Not part of the requirement: the generated pool/client/user/queue/function/key names and the request ids.

## Steps to Reproduce
1. kms:CreateKey (symmetric default).
2. sqs:CreateQueue <codes>; read its QueueArn.
3. iam:CreateRole trusting lambda.amazonaws.com; PutRolePolicy allowing sqs:SendMessage on <codes>.
4. lambda:CreateFunction (Runtime python3.12, Handler sender.handler, Environment CODE_QUEUE=<codes url>) whose handler forwards {"source": event["triggerSource"], "user": event["userName"], "code": event["request"].get("code")} to CODE_QUEUE and returns the event; wait for Active.
5. cognito-idp:CreateUserPool(UserPoolTier='LITE', AliasAttributes=['email'], AutoVerifiedAttributes=['email'], LambdaConfig={CustomEmailSender:{LambdaVersion:'V1_0', LambdaArn:<fn arn>}, KMSKeyID:<key arn>}); lambda:AddPermission(Principal='cognito-idp.amazonaws.com', SourceArn=<pool arn>); CreateUserPoolClient.
6. cognito-idp:SignUp(ClientId=<client>, Username=<u>, Password=<p>, UserAttributes=[{Name:'email', Value:<addr>}]).
   Expected: HTTP 200 AND one invocation of the sender with triggerSource 'CustomEmailSender_SignUp' whose request.code decrypts (under the pool's KMS key) to a 6-digit code.
   Observed: HTTP 200, but ReceiveMessage on <codes> returns nothing for 240 s — the trigger is never invoked.
7. Re-replay cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected to confirm a fix; it then also grades the AliasExistsException refusal, the spent-code ExpiredCodeException and the ForceAliasCreation alias move.
