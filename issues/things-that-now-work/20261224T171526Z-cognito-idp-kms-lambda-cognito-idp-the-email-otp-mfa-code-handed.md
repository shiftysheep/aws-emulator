Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda.admin-password-email-mfa-wrong-code-rejected-sender-code-signs-in
Issue-Key: cognito-idp__kms__lambda.admin-password-email-mfa-wrong-code-rejected-sender-code-signs-in|challenge#59|AssertionError|assert re.fullmatch(r"\d{6}", code), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 433b5970e2188f7e1dfda4306b23a4fcace33c9a

# cognito-idp: the EMAIL_OTP MFA code handed to the CustomEmailSender trigger is 8 digits instead of AWS's 6

> _Note: this issue was identified against the code base at commit `433b5970e2188f7e1dfda4306b23a4fcace33c9a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminInitiateAuth

## Description
Cause 1 of 1: the email-MFA (EMAIL_OTP) one-time code that the user pool generates for a sign-in challenge is the wrong length.

AWS: a user pool with MfaConfiguration=ON and EmailMfaConfiguration, whose user has EmailMfaSettings Enabled/PreferredMfa, answers ADMIN_USER_PASSWORD_AUTH with ChallengeName=EMAIL_OTP and CODE_DELIVERY_DELIVERY_MEDIUM=EMAIL, and generates a SIX-DIGIT numeric code, i.e. it matches ^[0-9]{6}$. That code is the value Cognito substitutes for the {####} placeholder of the message template and the value it hands to a CustomEmailSender_Authentication trigger as request.code (encrypted under the pool's LambdaConfig.KMSKeyID). Smithy: EmailMfaConfigType.Message — "The message must contain the {####} placeholder. In the message, Amazon Cognito replaces this placeholder with the code." The model does not state the code's length, so for the length itself this is recorded behavior only: the recording shows a 6-digit numeric code in every email-MFA challenge, and the same 6-digit shape is what AWS's message templates and sign-in UX are built around.

Emulator: the code delivered for the challenge is 8 characters long (all digits). Replay detail: "AssertionError: the email MFA code is 8 characters, digits=True; expected 6 digits". Decryption of request.code under the pool's KMSKeyID succeeded and the wrapping key matched, so this is purely the generated code's length, not the envelope (the envelope defect is a separate, already-open item, 20261215T200421Z-cognito-idp-kms-lambda-sqs-2-causes-the.md, which does not cover this).

Why: a client built against AWS — a message template rendering {####} into a fixed six-box entry form, a test that pattern-matches ^\d{6}$ on the delivered code, or any human flow that expects to type six digits — reads or accepts only six of the eight digits and can never answer the challenge correctly. The divergence also makes the whole EMAIL_OTP scenario unverifiable: the check stopped at the first challenge, so the wrong-code refusal (CodeMismatchException / "Invalid code or auth state for the user." / HTTP 400) and the subsequent successful AdminRespondToAuthChallenge token issuance were never exercised behind it.

Fix: the email-MFA code generator in cognito-idp's authentication/challenge path — the component that mints the EMAIL_OTP secret when AdminInitiateAuth (and InitiateAuth) raises the EMAIL_OTP challenge, and that feeds both the {####} substitution and the CustomEmailSender request.code. It must emit exactly six decimal digits.

Traces: cognito-idp__kms__lambda.admin-password-email-mfa-wrong-code-rejected-sender-code-signs-in.

## Evidence
Expected (AWS): AdminInitiateAuth(AuthFlow=ADMIN_USER_PASSWORD_AUTH) on an EMAIL_OTP-preferring user returns ChallengeName=EMAIL_OTP with CODE_DELIVERY_DELIVERY_MEDIUM=EMAIL, and the CustomEmailSender_Authentication trigger event carries type=customEmailSenderRequestV1 with request.code decrypting (under the pool's LambdaConfig KMSKeyID) to a 6-digit numeric string matching ^[0-9]{6}$.

Actual (emulator): the decrypted request.code is 8 characters, all digits. Replay message: "AssertionError: the email MFA code is 8 characters, digits=True; expected 6 digits" (check file line 473, inside challenge("first")). The wrapping key equalled the pool's KMSKeyID and the trigger event's pool/type fields matched, so only the code's length diverged. Nothing after the first challenge was reached.

Note on values: the length requirement (6) and the character class (decimal digits) are the requirement; the particular code value in any one run is a per-run secret and is not.

## Steps to Reproduce
1. CreateUserPool with UserPoolTier=ESSENTIALS, EmailConfiguration EmailSendingAccount=DEVELOPER, and LambdaConfig {CustomEmailSender: {LambdaVersion: V1_0, LambdaArn: <fn>}, KMSKeyID: <kms key arn>}; grant cognito-idp.amazonaws.com lambda:InvokeFunction on <fn>.
2. SetUserPoolMfaConfig with MfaConfiguration=ON and EmailMfaConfiguration {Message: "Your sign-in code is {####}", Subject: "Sign-in code"}.
3. CreateUserPoolClient with ExplicitAuthFlows ALLOW_ADMIN_USER_PASSWORD_AUTH; AdminCreateUser (email + email_verified=true), AdminSetUserPassword(Permanent=true), AdminSetUserMFAPreference EmailMfaSettings {Enabled:true, PreferredMfa:true}.
4. Call AdminInitiateAuth with AuthFlow=ADMIN_USER_PASSWORD_AUTH and the user's USERNAME/PASSWORD. Observe ChallengeName=EMAIL_OTP.
5. Read the CustomEmailSender_Authentication event from the function's log, decrypt request.code with the pool's KMS key, and measure it: the emulator yields 8 digits where AWS yields 6.
