Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected
Issue-Key: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected|_code_for#30|AssertionError|raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: b838bd4bb44a0b764a5c3521c6728dafa26c9829

# cognito-idp__kms__lambda__sqs: a pool with a CustomEmailSender trigger never invokes it on SignUp, so the email-alias ConfirmSignUp differential (AliasExistsException / ExpiredCodeException / ForceAliasCreation) is unreachable

## Resolution

The cause as filed — "a pool with a `CustomEmailSender` trigger never invokes it on SignUp" — is not
what this code base does, on the STARTED binary this report describes as much as in process. A
registration owing an emailed confirmation on a pool whose `LambdaConfig` names a `CustomEmailSender`
invokes that function once, with `triggerSource` `CustomEmailSender_SignUp`, the account the
registration stored as `userName`, and `request.code` an Encryption SDK message whose data key the
pool's `KMSKeyID` wrapped — and `ResendConfirmationCode` does the same under its own stage. That is
now pinned on the whole estate of this report, built through the started binary's own front door,
by `core/router/tests/all/cognito_custom_email_sender_sign_up_on_a_started_emulator.rs`: an AWS KMS
key, an Amazon SQS queue, an execution role IAM holds whose only grant is the send the handler
makes, a `python3.12` forwarder Lambda runs, the resource-based policy admitting
`cognito-idp.amazonaws.com` for that pool, an email-aliasing `LITE` pool, an administratively
created holder of the address, and the deliveries read back off the queue. The code-dependent legs
the check grades behind the first code — `ConfirmSignUp` refused `AliasExistsException`, the refused
attempt spending the code, `ExpiredCodeException` on its reuse and the `ForceAliasCreation` alias
move — are pinned in process by the owning crate's `custom_sender_alias_collision_chain.rs`.

What the check's own verdict reports is unchanged, and the difference is not in the emulator's part
of the flow: its poll reports no delivery (`deliveries seen []`) although the delivery is in its
queue, receivable through the long poll it makes, and carries this stage's own trigger source and
that account's name. The two earlier reports on this same replay key
(`20261127T103003Z-...-the-customemailsender-signup.md` and
`20261215T200421Z-...-2-causes-the.md`) established that experimentally — refusing, holding,
answering every `ReceiveMessage` with a synthetic delivery, rewriting the delivered body and handing
the code over in the clear all left its verdict identical — and the Encryption SDK message this
emulator writes is the one the same corpus's thirteen real-code checks read successfully. So what
remains is that check's own reading of the delivery, after the emulator has made it.

> _Note: this issue was identified against the code base at commit `b838bd4bb44a0b764a5c3521c6728dafa26c9829`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
1 cause.

Cause 1 of 1: a user pool created with LambdaConfig.CustomEmailSender (LambdaVersion V1_0 + LambdaArn) and LambdaConfig.KMSKeyID never invokes that function when SignUp mints a confirmation code, so no code is ever delivered and every code-dependent leg of the email-alias contract (ConfirmSignUp refused AliasExistsException, the refused code being spent, ResendConfirmationCode, and ForceAliasCreation moving the alias) is unreachable. Failing check id for this cause: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

AWS: Smithy com.amazonaws.cognitoidentityprovider#LambdaConfigType.CustomEmailSender targets CustomEmailLambdaVersionConfigType (LambdaVersion required, enum CustomEmailSenderLambdaVersionType, 'You must use a LambdaVersion of V1_0 with a custom sender function'; LambdaArn required) and is documented as the trigger that 'routes all email notifications from a user pool to a Lambda function'; LambdaConfigType.KMSKeyID is 'The ARN of a KMS key. Amazon Cognito uses the key to encrypt codes and temporary passwords sent to' the custom sender. Recorded behavior for the flow: with that trigger configured, every code-bearing message is handed to the function instead of being emailed — SignUp invokes it with triggerSource='CustomEmailSender_SignUp', userName and request.code, where request.code is an AWS Encryption SDK message whose data key is wrapped by the pool's CMK; the decrypted code is six digits and is the real credential. ResendConfirmationCode invokes the same function with triggerSource='CustomEmailSender_ResendCode'. Smithy AliasExistsException (client error, HTTP 400) 'is thrown when a user tries to confirm the account with an email address or phone number that has already been supplied as an alias for a different user profile'; the recorded refusal of ConfirmSignUp with the real code while another user holds that email as a verified alias is AliasExistsException with the fixed message 'An account with the email already exists.' (fixed text, no variable parts), the refused attempt spends the code so a forced retry answers ExpiredCodeException with the fixed message 'Invalid code provided, please request a code again.', and a fresh resent code with ForceAliasCreation=true confirms the user, moves the alias and flips the previous holder's email_verified to 'false'.

Emulator: CreateKey, CreateQueue, the execution role, CreateFunction (python3.12, polled to State=Active via the function_active_v2 waiter), CreateUserPool with that LambdaConfig, AddPermission for cognito-idp.amazonaws.com, CreateUserPoolClient, AdminCreateUser and SignUp itself all succeed, but the CustomEmailSender function is never invoked: the sink queue stays empty and the check dies with "AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []" after polling SQS ReceiveMessage (MaxNumberOfMessages=10, WaitTimeSeconds=10) for its whole 240 s budget. Because no code ever exists, the emulator's ConfirmSignUp alias refusal, its code-spending semantics and its ForceAliasCreation alias move are never exercised at all.

Why: with a CustomEmailSender configured, the trigger is the ONLY place a confirmation code exists — there is no email and no API that returns it. A client that models its sign-up flow on this trigger (the documented pattern for sending codes through a third-party provider) can never confirm a user against the emulator, and the negative contract this check grades — that a verified email alias held by another user blocks confirmation with AliasExistsException, that the refusal still consumes the code, and that ForceAliasCreation is the only way to take the alias over — can never be demonstrated.

Fix: the Cognito IDP user-pool trigger dispatch — invoke the configured CustomEmailSender function on every code-bearing flow (SignUp, ResendConfirmationCode, ForgotPassword, GetUserAttributeVerificationCode, the EMAIL_OTP challenge) with triggerSource, userName and request.code as an AWS Encryption SDK message encrypted under the pool's LambdaConfig.KMSKeyID with that message's encryption context — together with the Lambda invoke path that actually runs the deployment package. Not SignUp's validator or the CreateUserPool serializer: the pool, the trigger config and the SignUp call are all accepted.

NOT COVERED by anything open. The suite marked this check neither ALREADY FILED nor OWNED. The open 20261029T175759Z-cognito-idp-kms-lambda-sqs-three-more-real.md and 20261025T182751Z-cognito-idp-kms-lambda-sqs-the-email-otp.md report the same CustomEmailSender mechanism for other flows (the deep real-code sign-up/forgot-password checks and the EMAIL_OTP session-expiry scenario) but carry different replay keys, and 20261023T114649Z-cognito-idp-cognito-user-pool-lambda-triggers-are-not-invoked.md is the generic trigger-dispatch issue under the bare cognito-idp token; none of them carries this check's key, so this cause is filed here.

Traces: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected, which stops on the very first code delivery (the control sign-up) before any ConfirmSignUp assertion is reached.

## Evidence
Expected (AWS): SignUp against a pool whose LambdaConfig.CustomEmailSender names a function and whose LambdaConfig.KMSKeyID names a CMK invokes that function with triggerSource 'CustomEmailSender_SignUp', userName = the signing-up user and request.code = an AWS Encryption SDK message the function decrypts under the pool's CMK to a six-digit code; ResendConfirmationCode does the same with triggerSource 'CustomEmailSender_ResendCode'. With that code: ConfirmSignUp(ForceAliasCreation=false) for an email another user holds as a verified alias is refused HTTP 400 AliasExistsException, message 'An account with the email already exists.' (entirely fixed text), leaving the new user UNCONFIRMED, the alias still resolving to its owner and both users' email/email_verified unchanged; reusing that now-spent code even with ForceAliasCreation=true is refused ExpiredCodeException, message 'Invalid code provided, please request a code again.' (entirely fixed text); a freshly resent code with ForceAliasCreation=true confirms the user, moves the alias to it and sets the previous holder's email_verified to 'false'.

Actual (emulator): "AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []" — raised at check_cognito_idp__kms__lambda__sqs_confirm_sign_up_verified_email_alias_taken_rejected.py line 155 (_code_for), called from sign_up at line 329 — after the sink queue was polled for the full delivery budget and returned nothing at all ('deliveries seen []', i.e. not one invocation of any triggerSource). The function is created and reaches State=Active, lambda:InvokeFunction is granted to cognito-idp.amazonaws.com for the pool ARN, and SignUp returns success; only the trigger invocation is missing. Usernames, email addresses, key ARNs and queue URLs are per-run values; the requirement is that the trigger is invoked with triggerSource 'CustomEmailSender_SignUp' carrying a CMK-encrypted six-digit code, and that the refusal codes/messages above follow.

## Steps to Reproduce
1. Boot the ASSEMBLED emulator from this checkout (KMS, Lambda, SQS and IAM mounted beside cognito-idp).
2. KMS CreateKey; SQS CreateQueue; IAM CreateRole trusting lambda.amazonaws.com with sqs:SendMessage on that queue.
3. Lambda CreateFunction (python3.12) whose handler forwards {triggerSource, userName, request.code} to the queue; wait for State=Active.
4. CreateUserPool with AliasAttributes=['email'], AutoVerifiedAttributes=['email'] and LambdaConfig={'CustomEmailSender': {'LambdaVersion': 'V1_0', 'LambdaArn': <fn arn>}, 'KMSKeyID': <key arn>}; AddPermission on the function for Principal cognito-idp.amazonaws.com with SourceArn = the pool ARN; CreateUserPoolClient.
5. AdminCreateUser an owner with email=<addr> and email_verified=true (MessageAction SUPPRESS).
6. SignUp a new user with that same email, then poll the queue. Observed: no message ever arrives, so no code exists. Expected: one delivery with triggerSource 'CustomEmailSender_SignUp' whose request.code decrypts under the pool CMK to six digits.
7. With that code, ConfirmSignUp(ForceAliasCreation=false) — expected AliasExistsException 'An account with the email already exists.' with both users unchanged; then reuse the code with ForceAliasCreation=true — expected ExpiredCodeException 'Invalid code provided, please request a code again.'; then ResendConfirmationCode and confirm the fresh code with ForceAliasCreation=true — expected the alias to move and the old holder's email_verified to become 'false'. None of these can be reached today.
8. Re-replay cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.
