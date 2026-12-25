Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected cognito-idp__kms__lambda__sqs.custom-sms-sender-delivers-temp-password-without-sns-configuration cognito-idp__kms__lambda__sqs.custom-sms-sender-wrong-temp-password-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-email-otp-session-expiry-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-email-otp-wrong-code-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-code-reuse-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-confirm cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-wrong-code-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-reissued-reset-code-invalidates-first-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-resent-signup-code-invalidates-first-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-confirm cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-wrong-code-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-verify-email-wrong-code-rejected cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-verify-updated-email
Issue-Key: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected|_code_for#30|AssertionError|raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
Issue-Key: cognito-idp__kms__lambda__sqs.custom-sms-sender-delivers-temp-password-without-sns-configuration|next_code#11|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.custom-sms-sender-wrong-temp-password-rejected|next_code#7|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-email-otp-session-expiry-rejected|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-email-otp-wrong-code-rejected|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-code-reuse-rejected|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-confirm|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-wrong-code-rejected|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-reissued-reset-code-invalidates-first-rejected|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-resent-signup-code-invalidates-first-rejected|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-confirm|next_code#7|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-wrong-code-rejected|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-verify-email-wrong-code-rejected|next_code#7|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-verify-updated-email|next_code#7|AssertionError|assert m.get("ok") is True, (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: cbc07e05d72ff6acd76ee32847f259ce393ba69e

# cognito-idp__kms__lambda__sqs: 2 causes — the CustomEmailSender/CustomSMSSender request.code is not a decryptable AWS Encryption SDK message (body frame fails GCM authentication), and SignUp on an alias pool delivers no CustomEmailSender_SignUp invocation at all

## Resolution

Cause 1 (13 checks) is resolved: the message a custom sender's `request.code` carries is the
published layout of the algorithm suite its own header declares, and the 13 replay keys of this
report all pass. Nothing in this change touched that writer.

Cause 2 (1 check) is not what this code base does: a registration owing an emailed confirmation on
a pool whose `LambdaConfig` names a `CustomEmailSender` hands its code to that function with
`triggerSource` `CustomEmailSender_SignUp` — on an email-aliasing pool, on the cheapest feature
plan, and at an address an administratively created user already holds as its verified alias — and
the code it carries is the credential `ConfirmSignUp` acts on. Nothing in the delivery path reads a
pool's alias attributes or its feature plan: the medium of the message decides the sender and the
pool's `LambdaConfig` decides the function. That is now pinned twice:

* `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/custom_sender_sign_up_delivery_estates.rs`,
  a table over the pool estates a registration can be made in;
* `core/router/tests/all/cognito_custom_email_sender_sign_up_on_a_started_emulator.rs`, the whole
  estate of this report on the STARTED binary — a key, a queue, an execution role IAM holds, a
  `python3.12` forwarder deployed on a managed runtime, the resource-based policy admitting
  Cognito's principal for that pool, and the delivery read back off the queue.

The remaining difference is in that check's own reading of the delivered message, after the
emulator's part of the flow — the conclusion the earlier report on this same replay key
(`20261127T103003Z-cognito-idp-kms-lambda-sqs-the-customemailsender-signup.md`) reached
experimentally: refusing, holding, answering every `ReceiveMessage` with a synthetic delivery,
rewriting the delivered body and handing the code over in the clear all left its verdict identical.

> _Note: this issue was identified against the code base at commit `cbc07e05d72ff6acd76ee32847f259ce393ba69e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
Two net-new root causes in the user pool custom-sender code-delivery path. Both block every "real code" flow in this service: the check never obtains the verification code/temporary password Cognito encrypted for the trigger, so none of the downstream refusal/acceptance assertions is ever reached.

Cause 1 of 2: request.code is delivered as an Encryption SDK message whose body frame does not authenticate (13 checks).
AWS: Smithy model LambdaConfigType.KMSKeyID — "The ARN of an KMS key. Amazon Cognito uses the key to encrypt codes and temporary passwords sent to" the custom sender triggers; LambdaConfigType.CustomEmailSender / CustomSMSSender target CustomEmailLambdaVersionConfigType / CustomSMSLambdaVersionConfigType with required LambdaVersion=V1_0. Beyond the model this is recorded behavior only: AWS puts into request.code a base64 AWS Encryption SDK (ESDK) message whose data key is wrapped by the pool's KMSKeyID, and the documented client contract is that decrypting that message with the Encryption SDK (or an equivalent ESDK reader) yields the plaintext code/temporary password. A conforming reader parses the header, decrypts the aws-kms EDK with kms:Decrypt under the header's encryption context, derives the message key (HKDF with the suite's digest), authenticates the header, and then AES-GCM-decrypts each body frame with AAD = messageId || "AWSKMSEncryptionClient Final Frame"/"AWSKMSEncryptionClient Frame" || be32(sequence) || be64(contentLength).
Emulator: the trigger IS invoked and request.code IS a parseable ESDK message — the reader accepts the version and algorithm suite, finds the aws-kms EDK, KMS Decrypt succeeds, the derived key authenticates the HEADER (and the v2 key commitment, where used) — and then the BODY frame fails authentication. Every one of the 13 checks reports, from the trigger's own decryption attempt forwarded to SQS as ok=false: "the CustomEmailSender trigger could not decrypt request.code: 'Error: Unsupported state or unable to authenticate data\n    at cipherFailure (node:internal/crypto:254:24)\n ... at gcmDecrypt (file:///var/task/index.mjs:32:41)\n    at decryptCode (file:///var/task/index.mjs:107:105)'" (the CustomSMSSender checks report the identical failure with "the CustomSMSSender trigger could not decrypt request.code"). Because the header authenticates under the same derived key, the EDK wrapping, suite id, message id and key derivation are consistent; the divergence is confined to how the body frame is produced — its IV, ciphertext/tag framing, sequence numbering, final-frame marker (0xFFFFFFFF) or the per-frame AAD (label, be32 sequence, be64 content length) does not match the ESDK frame format that the authenticated header declares.
Why: a client that implements the documented CustomEmailSender/CustomSMSSender contract — decrypt request.code with the Encryption SDK under the pool's KMS key — cannot read any code the emulator issues. Sign-up confirmation, ForgotPassword/ConfirmForgotPassword, ResendConfirmationCode, GetUserAttributeVerificationCode/VerifyUserAttribute, EMAIL_OTP authentication and AdminCreateUser temporary passwords all become unusable: the application never learns the code it must hand back, so no user can be confirmed, no password reset and no OTP answered, even though the API calls themselves return 200.
Fix: the user-pool code-delivery component that builds the ESDK message for the custom-sender trigger payload (the Cognito IdP trigger invoker's request.code encryption/serializer), specifically the body-frame writer and its per-frame AAD construction — the header writer is already consistent with the key derivation.
Traces (examples): cognito-idp__kms__lambda__sqs.custom-sms-sender-delivers-temp-password-without-sns-configuration, cognito-idp__kms__lambda__sqs.custom-sms-sender-wrong-temp-password-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-email-otp-session-expiry-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-email-otp-wrong-code-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-code-reuse-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-confirm, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-forgot-password-wrong-code-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-reissued-reset-code-invalidates-first-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-resent-signup-code-invalidates-first-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-confirm, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-signup-wrong-code-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-verify-email-wrong-code-rejected, cognito-idp__kms__lambda__sqs.deep-cognito-idp-1-real-code-verify-updated-email.
Note: the open issues 20261025T182751Z-cognito-idp-kms-lambda-sqs-the-email-otp.md, 20261029T175759Z-cognito-idp-kms-lambda-sqs-three-more-real.md and 20261025T062108Z-cognito-idp-two-causes-verifyuserattribute-answers-501-notimplemented.md describe the OLDER symptom (the trigger not being invoked at all) and do not cover this one: here the trigger runs and the ciphertext it receives is the defect.

Cause 2 of 2: SignUp on a pool with AliasAttributes=[email] produces no CustomEmailSender_SignUp invocation at all (1 check).
AWS: recorded behavior only for the invocation itself (the Smithy model binds the trigger through LambdaConfigType.CustomEmailSender, which is a pool property, not an operation input): SignUp on a pool whose LambdaConfig names a CustomEmailSender invokes that function once with triggerSource "CustomEmailSender_SignUp", userName = the signed-up user, and request.code set to the encrypted confirmation code, before SignUp's 200 reaches the client.
Emulator: SignUp returns 200 but the sender function is never invoked — the forwarding Lambda (python3.12, which simply relays event["triggerSource"], event["userName"] and event["request"]["code"] to SQS and therefore cannot swallow a failure) sends nothing at all over a 240 s window: "AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []". Zero deliveries, so unlike Cause 1 the payload never exists. Hypothesis: SignUp on a pool configured with AliasAttributes/AutoVerifiedAttributes=[email] takes a code-delivery path that skips the custom-sender dispatch (the other checks in this service, on pools without AliasAttributes, do reach the trigger).
Why: an application whose only channel for the confirmation code is its CustomEmailSender function can never confirm a user on an alias-attribute pool — the code is generated but never leaves the service, so ConfirmSignUp can never be called with a real code and every alias-collision/ForceAliasCreation behavior is unreachable.
Why it is not new: the resolved issue 20261211T080301Z-cognito-idp-kms-lambda-sqs-the-customemailsender-trigger.md claimed to fix exactly this check; after that fix the trigger is still not invoked for this flow, so the scenario still gets no code.
Fix: the SignUp handler's verification-code delivery path for pools with AliasAttributes/AutoVerifiedAttributes — it must dispatch the CustomEmailSender trigger (triggerSource CustomEmailSender_SignUp) the same way the non-alias pools' path does.
Traces: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

## Evidence
Cause 1 (representative, deep-cognito-idp-1-real-code-signup-confirm; identical on the other 12):
  Expected: the trigger decrypts request.code and forwards ok=true with a 6-digit code (8 digits for EMAIL_OTP, a temporary password for CustomSMSSender_AdminCreateUser), encrypted under the pool's LambdaConfig.KMSKeyID.
  Actual: the trigger forwards ok=false with errorName 'Error: Unsupported state or unable to authenticate data\n    at cipherFailure (node:internal/crypto:254:24)\n    at <anonymous> (node:internal/crypto:354:29)\n    at <anonymous> (node:internal/crypto:393:52)\n    at gcmDecrypt (file:///var/task/index.mjs:32:41)\n    at decryptCode (file:///var/task/index.mjs:107:105)'. The stack reaches gcmDecrypt from the body-frame call site in decryptCode, i.e. AFTER the header-auth gcmDecrypt call on the same derived key returned successfully and AFTER the aws-kms EDK was decrypted by KMS, so the failing GCM operation is the message's final body frame, not the header and not the key.
  Variable parts of that message (the node:internal line numbers, the /var/task/index.mjs offsets) are the harness trigger's own; the requirement is only that body-frame decryption succeed.

Cause 2 (confirm-sign-up-verified-email-alias-taken-rejected):
  Expected: within seconds of sign_up(), one SQS message with source="CustomEmailSender_SignUp", user=<the signed-up username>, code=<base64 ESDK message>.
  Actual: no message whatsoever for 240 s — AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []. The deliveries list is empty, so the trigger was not invoked for any user or any trigger source on that pool.

## Steps to Reproduce
Cause 1:
1. kms.CreateKey; sqs.CreateQueue; create an IAM role allowing lambda.amazonaws.com to assume it with kms:Decrypt and sqs:SendMessage.
2. lambda.CreateFunction with a Node.js handler that reads event.request.code, parses it as an AWS Encryption SDK message, decrypts the aws-kms EDK via kms.Decrypt with the header's encryption context, derives the message key with HKDF, authenticates the header, then AES-GCM-decrypts the body frames, and forwards the outcome to the queue.
3. cognito-idp.CreateUserPool with LambdaConfig={CustomEmailSender:{LambdaVersion:V1_0, LambdaArn:<fn>}, KMSKeyID:<key arn>}; lambda.AddPermission for cognito-idp.amazonaws.com; CreateUserPoolClient.
4. SignUp a user (or ForgotPassword / ResendConfirmationCode / AdminCreateUser with a CustomSMSSender, or InitiateAuth USER_AUTH with PREFERRED_CHALLENGE=EMAIL_OTP).
5. Receive the forwarded message: the trigger reports the body frame failed GCM authentication instead of yielding the code.

Cause 2:
1. Same estate, but CreateUserPool with AliasAttributes=["email"], AutoVerifiedAttributes=["email"], UserPoolTier=LITE and a python3.12 sender that relays triggerSource/userName/request.code to SQS verbatim.
2. AdminCreateUser an owner with MessageAction=SUPPRESS, then SignUp a second user with an email attribute.
3. Poll the queue for up to 240 s: no CustomEmailSender_SignUp delivery ever arrives.
