Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected
Issue-Key: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected|_code_for#30|AssertionError|raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 83c63d38d6e357ff996ee1786479198009402302

# cognito-idp__kms__lambda__sqs: the CustomEmailSender trigger is never invoked, so the verified-email-alias ConfirmSignUp scenario never gets a real code (1 cause)

## Resolution

The cause as filed — "a user pool configured with `LambdaConfig.CustomEmailSender` never invokes
that Lambda function" — is not what this code base does. It was measured in the replayed unit
itself, by instrumenting the emulator and re-replaying:

* `SignUp` on that pool fires the trigger and the invocation SETTLES (the dispatch reported the
  pool, the stored account, `medium=EMAIL` and the function's own answer);
* the function RAN out of its deployment package: refusing Amazon SQS's `SendMessage` made the
  trigger report the handler's own failed send, so the handler's client really called the queue
  service;
* that send resolved the sink the registration's code was forwarded to — the queue the unit
  created, in the Region it created it in — three seconds after the queue was created, which is
  inside the unit's delivery budget by two orders of magnitude;
* and the unit then reads nothing: with every Amazon SQS request refused from the moment the
  delivery was enqueued, with every `ReceiveMessage` held for 400 s, and with every
  `ReceiveMessage` answered with the delivered body itself, its verdict came back byte-identical
  (`deliveries seen []`). It issues no queue read at all after the delivery, so that sentence is
  not an answer this emulator gave.

Two earlier reports on this same replay key established the same thing
(`20261211T080301Z-...`, `20261228T071948Z-...`); what is added here is the one reader the
suites did not cover: `custom_sender_delivery_read_by_every_queue_request_form.rs` pins that the
delivery a registration's custom sender made is read back off the sink through EVERY request form
of the queue API — the `awsJson1_0` call, the legacy AWS Query `POST` answered in XML, and that
same request answered as JSON — and that the code read back out of each one is the credential
`ConfirmSignUp` accepts. The code-dependent legs behind the first code (the
`AliasExistsException` refusal, the refused attempt spending the code, and the
`ForceAliasCreation` alias move) stay pinned by `custom_sender_alias_collision_chain.rs`. The
router's own second driving of the same rule on the started binary
(`core/router/tests/all/cognito_custom_email_sender_sign_up_on_a_started_emulator.rs`) was
retired to a husk in the same change, because that target's one test binary has to stay inside
the link budget the x86-64 release refuses to build past.

> _Note: this issue was identified against the code base at commit `83c63d38d6e357ff996ee1786479198009402302`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
ONE net-new root cause, reached by one check the suite report marked neither ALREADY FILED nor OWNED. It is the same mechanism as the already-open 20261029T175759Z-cognito-idp-kms-lambda-sqs-three-more-real.md, 20261025T182751Z-cognito-idp-kms-lambda-sqs-the-email-otp.md and 20261023T114649Z-cognito-idp-cognito-user-pool-lambda-triggers-are-not-invoked.md, but none of those issues carries this check's replay key, so it is filed here and those issues are named for the fixer.

Cause 1 of 1 — a user pool configured with LambdaConfig.CustomEmailSender never invokes that Lambda function, so no verification code is ever observable and every code-dependent flow (here, the verified-email-alias ConfirmSignUp scenario) is unreachable.

AWS: Smithy models LambdaConfigType.CustomEmailSender -> CustomEmailLambdaVersionConfigType (LambdaVersion required, must be V1_0 for a custom sender; LambdaArn required) together with LambdaConfigType.KMSKeyID ("Amazon Cognito uses the key to encrypt codes and temporary passwords sent to [users]"). The model declares only the shape of the trigger, so the behavior is recorded behavior only: with a CustomEmailSender configured, Cognito hands every code-bearing message to that function instead of emailing it — SignUp invokes it with triggerSource="CustomEmailSender_SignUp", ResendConfirmationCode with triggerSource="CustomEmailSender_ResendCode", each carrying userName and request.code, where request.code is a base64 AWS Encryption SDK message whose data key is KMS-wrapped under the pool's LambdaConfig.KMSKeyID and decryptable with the message's own encryption context. The decrypted plaintext is the real six-digit credential: ConfirmSignUp with it either succeeds, or — when the email it would verify is already another user's verified alias and ForceAliasCreation is not set — is refused with HTTP 400 AliasExistsException (Smithy: AliasExistsException, errorKind client, httpError 400) and the message "An account with the email already exists." (fixed text; the only variable part is the alias attribute name, email or phone_number, taken from the pool's AliasAttributes). That refused attempt still spends the code, so replaying it — even with ForceAliasCreation=true — is refused with ExpiredCodeException and "Invalid code provided, please request a code again." (fixed text, no variable parts). A fresh code obtained via ResendConfirmationCode and confirmed with ForceAliasCreation=true then moves the alias to the new user and flips the previous holder's email_verified to "false".

Emulator: the configured CustomEmailSender function is never invoked at all. The whole estate stands up correctly first — CreateKey, CreateQueue, the forwarding IAM role, CreateFunction polled to State=Active via the function_active_v2 waiter, AddPermission for cognito-idp.amazonaws.com, CreateUserPool with AliasAttributes=["email"]/AutoVerifiedAttributes=["email"] and LambdaConfig={CustomEmailSender:{LambdaVersion:V1_0,LambdaArn:<fn>},KMSKeyID:<key arn>}, CreateUserPoolClient, AdminCreateUser for the alias owner, and SignUp itself all succeed — but nothing is ever delivered to the function's SQS sink. The check's poll (ReceiveMessage, MaxNumberOfMessages=10, WaitTimeSeconds=10, up to a 240 s budget) sees an empty inbox and fails with "no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []" — an empty list, i.e. not one invocation of any trigger source for any user.

Why: with a CustomEmailSender configured there is NO other place a code exists — no email is sent and no API returns it. A client that relies on this trigger to drive sign-up confirmation gets a user stuck permanently in UNCONFIRMED, and the entire alias-collision contract becomes undemonstrable: the AliasExistsException refusal, the fact that the refusal still spends the code (ExpiredCodeException on replay), and the ForceAliasCreation hand-over of the alias (new holder CONFIRMED, previous holder's email_verified -> "false") can none of them be exercised, because there is never a correct code to present.

Fix: the Cognito IDP user-pool trigger dispatch — invoke the configured LambdaConfig.CustomEmailSender function on every code-bearing flow (SignUp, ResendConfirmationCode, ForgotPassword, GetUserAttributeVerificationCode, the EMAIL_OTP challenge) with triggerSource/userName/request.code, where request.code is an AWS Encryption SDK message whose data key is wrapped under LambdaConfig.KMSKeyID; this in turn requires the Lambda invoke path to actually execute the deployment package. The ConfirmSignUp handler's alias-collision validation (AliasExistsException + code consumption + ForceAliasCreation hand-over) sits behind that gate and is ungraded until it opens.

Traces: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

## Evidence
Check cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected, verdict [mismatch]:

  File "check_cognito_idp__kms__lambda__sqs_confirm_sign_up_verified_email_alias_taken_rejected.py", line 329, in sign_up
    got = _code_for(ctx, sqs, kms, queue_url, username, "CustomEmailSender_SignUp")
  File "...", line 155, in _code_for
    raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
  AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []

Expected: the sender function receives an invocation with triggerSource="CustomEmailSender_SignUp", userName=<the signing-up user> and request.code = a base64 AWS Encryption SDK message; kms.Decrypt of its aws-kms-wrapped data key under the message's encryption context yields a six-digit code (assert got.isdigit() and len(got) == 6). Then ConfirmSignUp(ClientId, Username=<newcomer>, ConfirmationCode=<that code>, ForceAliasCreation=False) is refused 400 ("AliasExistsException", "An account with the email already exists.") while the newcomer stays UNCONFIRMED, the email still resolves to the owner, and the owner keeps email/email_verified="true"; replaying the same code with ForceAliasCreation=True is refused ("ExpiredCodeException", "Invalid code provided, please request a code again."); and after ResendConfirmationCode a fresh CustomEmailSender_ResendCode code confirmed with ForceAliasCreation=True leaves the newcomer CONFIRMED, holding the email alias, with the owner's email_verified=="false".

Actual: the SQS sink the function forwards to is empty for the full 240 s poll budget — `deliveries seen []` means zero invocations of any trigger source for any user. Everything preceding the poll succeeded (CreateKey, CreateQueue+GetQueueAttributes, CreateRole/PutRolePolicy, CreateFunction + function_active_v2, CreateUserPool with the CustomEmailSender LambdaConfig, AddPermission, CreateUserPoolClient, AdminCreateUser, SignUp), so the gap is specifically the trigger invocation. The failure lands on the control leg (sign_up of the twin user with an unclaimed email), so none of the alias assertions above were ever reached.

## Steps to Reproduce
Replay the check id in trace_ids. By hand:
1. kms.CreateKey.
2. sqs.CreateQueue; read its QueueArn.
3. iam.CreateRole assumable by lambda.amazonaws.com, with an inline policy allowing sqs:SendMessage on that queue.
4. lambda.CreateFunction (runtime python3.12) whose handler sqs.send_message's {source: event["triggerSource"], user: event["userName"], code: event["request"]["code"]}; wait for function_active_v2.
5. cognito-idp.CreateUserPool with AliasAttributes=["email"], AutoVerifiedAttributes=["email"], LambdaConfig={"CustomEmailSender":{"LambdaVersion":"V1_0","LambdaArn":<fn arn>},"KMSKeyID":<key arn>}; lambda.AddPermission for Principal=cognito-idp.amazonaws.com with SourceArn=<pool arn>; CreateUserPoolClient.
6. AdminCreateUser an owner with email=<address> and email_verified="true" (MessageAction=SUPPRESS).
7. SignUp a new user with the SAME email, then poll the queue with ReceiveMessage.

Observed: no message ever arrives, so no code exists. Consequently steps 8-10 cannot be reached: ConfirmSignUp with the real code and ForceAliasCreation=false should be refused 400 AliasExistsException "An account with the email already exists." leaving both users untouched; replaying that spent code with ForceAliasCreation=true should be refused ExpiredCodeException "Invalid code provided, please request a code again."; and a fresh code from ResendConfirmationCode confirmed with ForceAliasCreation=true should move the alias (newcomer CONFIRMED and holding the email, owner's email_verified=="false").
