Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.user-attribute-verification-flow cognito-idp.confirm-forgot-password-to-a-remembered-password-refused cognito-idp.forgot-password-user-migration-trigger-without-invoke-grant-rejected cognito-idp.select-challenge-answer-naming-no-sign-in-factor-rejected cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-identity-provider|UpdateUserAttributes|InvalidLambdaResponseException
Issue-Key: cognito-idp.confirm-forgot-password-to-a-remembered-password-refused|run#37|Timeout|time.sleep(min(2 ** attempt, 10))
Issue-Key: cognito-idp.forgot-password-user-migration-trigger-without-invoke-grant-rejected|run#30|AssertionError|assert (arrived["UserStatus"], attrs.get("email")) == ("CONFIRMED", _INBOX), (
Issue-Key: cognito-idp.select-challenge-answer-naming-no-sign-in-factor-rejected|run#15|AssertionError|assert got == (
Issue-Key: cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified|_totp#8|Timeout|time.sleep(30 - time.time() % 30 + 0.5) # fixed-wait: one use per 30 s TOTP step
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: acb467a105dae11a16caddae6cffe5ca41632815

# cognito-idp: 4 net-new causes — UpdateUserAttributes is refused InvalidLambdaResponseException for a V1_0 CustomEmailSender, a ForgotPassword-migrated user reads RESET_REQUIRED, the SELECT_CHALLENGE refusal lists only the pool's first factors, and the TOTP-replacement flow never reaches a verdict

> _Note: this issue was identified against the code base at commit `acb467a105dae11a16caddae6cffe5ca41632815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUserAttributes

## Description
Four net-new root causes in service cognito-idp. Each must be closed before this issue is submitted.

Cause 1 of 4: a V1_0 CustomEmailSender trigger that returns no payload is validated as a trigger reply, so the self-service code-delivery operations behind it are refused (2 checks: cognito-idp.user-attribute-verification-flow, cognito-idp.confirm-forgot-password-to-a-remembered-password-refused).
AWS: Smithy models UpdateUserAttributes with errors including InvalidLambdaResponseException (client, httpError 400) and output CodeDeliveryDetailsList, and LambdaConfigType.CustomEmailSender -> CustomEmailLambdaVersionConfigType {LambdaVersion @required, LambdaArn @required} with the sibling KMSKeyID. Beyond the model this is recorded behavior only: the custom SENDER triggers are delivery triggers — Cognito hands the function the event and does not consume a response body from it, so a handler that completes without returning a value (an `async (event) => { ... }` with no return, i.e. an empty/null invocation payload) leaves the calling operation unaffected: UpdateUserAttributes answers 200 with CodeDeliveryDetailsList and ForgotPassword answers 200 with CodeDeliveryDetails, with the sender invoked once (triggerSource CustomEmailSender_UpdateUserAttribute / CustomEmailSender_ForgotPassword). InvalidLambdaResponseException is for triggers whose reply Cognito actually reads.
Emulator: UpdateUserAttributes on such a pool is refused HTTP 400, error code `InvalidLambdaResponseException`, message `Invalid lambda function output : Invalid JSON` — the whole message is fixed text for this class and the wording itself is AWS's; the defect is that the refusal is raised at all for a sender trigger. On the ForgotPassword leg the same class of refusal starves the flow: that check retries ForgotPassword on UserLambdaValidationException/InvalidLambdaResponseException/KMSException with backoff and never obtains a delivery, so it reaches no verdict inside its 60 s budget and no CustomEmailSender_ForgotPassword code is ever produced. The open issue 20261222T100416Z-cognito-idp-kms-lambda-sqs-every-customemailsender-customsmssender.md records the identical refusal for SignUp, AdminCreateUser and GetUserAttributeVerificationCode and names UpdateUserAttributes/ForgotPassword only inside its Fix prose; it carries neither of these two checks' replay keys (its trace ids are all cognito-idp__kms__lambda__sqs checks), so these operations are not covered by it.
Why: a client that configures the documented custom sender — the only supported way to take over Cognito's code delivery — cannot change an email address or start a password reset at all. The call fails with a trigger-response error the client cannot act on, because its function is not required to return anything, and the attribute-verification and password-recovery lifecycles are dead at their first call.
Fix: the cognito-idp crate's user-pool trigger invoker, specifically the response handling of the custom-sender dispatch used by the UpdateUserAttributes and ForgotPassword handlers. A CustomEmailSender/CustomSMSSender V1_0 invocation must not have its response parsed or validated as a trigger reply: an empty or null invocation payload is a successful delivery and the calling operation must answer its normal 2xx.
Traces: cognito-idp.user-attribute-verification-flow (explicit refusal on UpdateUserAttributes), cognito-idp.confirm-forgot-password-to-a-remembered-password-refused (no reset code ever delivered; the check is cut off at its 60 s budget).

Cause 2 of 4: a user created by the UserMigration trigger during ForgotPassword reads as RESET_REQUIRED instead of CONFIRMED (1 check: cognito-idp.forgot-password-user-migration-trigger-without-invoke-grant-rejected).
AWS: Smithy models AdminGetUser output UserStatus -> UserStatusType (enum: UNCONFIRMED, CONFIRMED, ARCHIVED, COMPROMISED, UNKNOWN, RESET_REQUIRED, FORCE_CHANGE_PASSWORD, EXTERNAL_PROVIDER) and ForgotPassword with the UserMigration trigger errors (UserNotFoundException 404, UserLambdaValidationException 400). Beyond that, recorded behavior only: once the trigger may be invoked, ForgotPassword migrates the unknown username — it answers 200 with CodeDeliveryDetails {Destination: 's***@s***', DeliveryMedium: 'EMAIL', AttributeName: 'email'} and the profile AdminGetUser then returns carries the attributes the trigger's response.userAttributes supplied AND UserStatus CONFIRMED. (Everything before this in the check matches: the ungranted invoke is refused UserNotFoundException with 'Exception migrating user in app client <clientId>', and the unknown user still reads 'User does not exist.')
Emulator: after the grant, the migration runs and the email attribute is stored (success@simulator.amazonses.com arrives as the trigger supplied it) but AdminGetUser reports UserStatus 'RESET_REQUIRED'.
Why: a client that gates sign-in or onboarding on UserStatus sees a migrated account as one still owing a reset, so the migrated user is funnelled into a second recovery round the service never asked for; code that treats RESET_REQUIRED as 'not usable yet' locks the user out after a successful migration.
Fix: the ForgotPassword handler's UserMigration path — the status it writes when it creates the migrated profile (the user-record state), which must be CONFIRMED for a ForgotPassword-driven migration.
Traces: cognito-idp.forgot-password-user-migration-trigger-without-invoke-grant-rejected.

Cause 3 of 4: the SELECT_CHALLENGE refusal message lists the pool's allowed first factors instead of the challenge answers the service supports (1 check: cognito-idp.select-challenge-answer-naming-no-sign-in-factor-rejected).
AWS: Smithy models RespondToAuthChallenge with ChallengeName -> ChallengeNameType and InvalidParameterException (client, httpError 400); ChallengeNameType carries PASSWORD, PASSWORD_SRP, SMS_OTP, EMAIL_OTP, WEB_AUTHN and SOFTWARE_TOKEN_MFA among its values. Recorded behavior for the message: answering SELECT_CHALLENGE with an ANSWER that is no sign-in factor at all is refused 400 InvalidParameterException with `The selected challenge must be one of the supported challenges. [PASSWORD, PASSWORD_SRP, SMS_OTP, EMAIL_OTP, WEB_AUTHN, SOFTWARE_TOKEN_MFA]` — the sentence and the bracketed list are fixed text (the list is the service-supported SELECT_CHALLENGE answers in that order, not the pool's configuration); no part of it is taken from the request.
Emulator: the same call is refused with the right code, InvalidParameterException, but the message `The selected challenge must be one of the supported challenges. [PASSWORD, PASSWORD_SRP]` — the bracket is filled from the pool's Policies.SignInPolicy.AllowedFirstAuthFactors (here ['PASSWORD']) rather than the fixed service list, so SMS_OTP, EMAIL_OTP, WEB_AUTHN and SOFTWARE_TOKEN_MFA are missing. The fixed issue 20261216T215422Z-cognito-idp-auth-challenge-refusals-use-the-wrong.md reworked SELECT_CHALLENGE refusal text but left this list derived from the pool; the call is refused exactly as AWS refuses it, only the wording diverges.
Why: the message is the documented contract a client surfaces or matches on; a list narrowed to the pool's first factors tells an integrator that WEB_AUTHN/SOFTWARE_TOKEN_MFA are not selectable answers at all, which is false, and breaks any assertion on the refusal text.
Fix: the RespondToAuthChallenge handler's SELECT_CHALLENGE validation — the message must carry the fixed, service-wide list of selectable answers.
Traces: cognito-idp.select-challenge-answer-naming-no-sign-in-factor-rejected.

Cause 4 of 4: the TOTP-replacement flow never reaches a verdict — the check is cut off at its 60 s budget (1 check: cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified).
AWS: Smithy models AssociateSoftwareToken (output SecretCode), VerifySoftwareToken (output Status) and RespondToAuthChallenge with CodeMismatchException (client, httpError 400). Recorded behavior: a second AssociateSoftwareToken for an already-enrolled user returns a NEW SecretCode, VerifySoftwareToken of a code from that secret answers Status SUCCESS and replaces the enrolled authenticator, after which a code from the replaced secret is refused at the SOFTWARE_TOKEN_MFA challenge with CodeMismatchException 'Invalid code received for user' while the new secret's code completes sign-in.
Emulator: the flow does not get that far — the check is killed with 'Check timed out after 60.0s', so no verdict on the replacement is observable. Note for the fixer: this check also spends fixed waits on TOTP step boundaries (one 30 s step per code, four codes), so part of the elapsed time is the check's own pacing; confirm against the replay whether one of AssociateSoftwareToken / VerifySoftwareToken / AdminRespondToAuthChallenge is also slow to answer on the second (replacement) association. This is the only cause in this bundle whose emulator-side behavior is not directly visible in a response.
Why: a user who re-enrols an authenticator cannot be shown to have replaced the old one; if the replacement never completes, the old authenticator keeps signing in and the new one does not.
Fix: the AssociateSoftwareToken / VerifySoftwareToken handlers and the SOFTWARE_TOKEN_MFA challenge path (the user's software-token state), on the re-association case.
Traces: cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified.

## Evidence
Cause 1 — cognito-idp.user-attribute-verification-flow:
```
File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.errorfactory.InvalidLambdaResponseException: An error occurred (InvalidLambdaResponseException) when calling the UpdateUserAttributes operation: Invalid lambda function output : Invalid JSON
```
Expected: HTTP 200 from UpdateUserAttributes with CodeDeliveryDetailsList, the CustomEmailSender invoked once with triggerSource CustomEmailSender_UpdateUserAttribute, and its empty return value ignored.
Actual: HTTP 400, code InvalidLambdaResponseException, message "Invalid lambda function output : Invalid JSON" (entirely fixed text — no generated name, id or timestamp belongs to it). The harness trigger is a Node.js 22 ESM handler that forwards the event to SQS and returns nothing.
Same cause, cognito-idp.confirm-forgot-password-to-a-remembered-password-refused:
```
Error: Check timed out after 60.0s
```
That check's ForgotPassword call is wrapped in a retry that only swallows UserLambdaValidationException / InvalidLambdaResponseException / KMSException and then waits for a CustomEmailSender_ForgotPassword delivery on SQS; neither a 200 nor a code is ever produced, so the PasswordHistoryPolicyViolationException leg is never reached.

Cause 2 — cognito-idp.forgot-password-user-migration-trigger-without-invoke-grant-rejected:
```
File "check_cognito_idp_forgot_password_user_migration_trigger_without_invoke_grant_rejected.py", line 191, in run
    assert (arrived["UserStatus"], attrs.get("email")) == ("CONFIRMED", _INBOX), (
AssertionError: the migrated user reads as 'RESET_REQUIRED' with email 'success@simulator.amazonses.com'
```
Expected: AdminGetUser on the migrated username reports UserStatus CONFIRMED with the trigger-supplied email.
Actual: UserStatus RESET_REQUIRED (the email attribute is correct).
Not part of the requirement: the generated pool id, app-client id, role/function names.

Cause 3 — cognito-idp.select-challenge-answer-naming-no-sign-in-factor-rejected:
```
File "check_cognito_idp_select_challenge_answer_naming_no_sign_in_factor_rejected.py", line 80, in run
    assert got == (
AssertionError: answering SELECT_CHALLENGE with 'SECURITY_QUESTION' gave ('InvalidParameterException', 'The selected challenge must be one of the supported challenges. [PASSWORD, PASSWORD_SRP]')
```
Expected: 400 InvalidParameterException "The selected challenge must be one of the supported challenges. [PASSWORD, PASSWORD_SRP, SMS_OTP, EMAIL_OTP, WEB_AUTHN, SOFTWARE_TOKEN_MFA]" — sentence and bracketed list both fixed text.
Actual: the same code with the list narrowed to the pool's AllowedFirstAuthFactors ([PASSWORD, PASSWORD_SRP]).

Cause 4 — cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified:
```
Error: Check timed out after 60.0s
```
Expected: the second AssociateSoftwareToken returns a new SecretCode, VerifySoftwareToken answers Status SUCCESS, the replaced secret's code is refused CodeMismatchException "Invalid code received for user" at the SOFTWARE_TOKEN_MFA challenge, and the new secret's code issues tokens for that user.
Actual: no verdict — the flow does not complete inside the check's budget.

## Steps to Reproduce
Cause 1:
1. kms:CreateKey (SYMMETRIC_DEFAULT) allowing cognito-idp.amazonaws.com kms:Encrypt/kms:CreateGrant; sqs:CreateQueue; a Lambda whose handler forwards the event to SQS and RETURNS NOTHING; lambda:AddPermission for cognito-idp.amazonaws.com with the pool ARN.
2. cognito-idp:CreateUserPool with LambdaConfig={CustomEmailSender:{LambdaVersion:'V1_0',LambdaArn:<fn>},KMSKeyID:<key>} and AutoVerifiedAttributes=['email']; CreateUserPoolClient; create and sign in a user.
3. UpdateUserAttributes(AccessToken=<token>, UserAttributes=[{Name:'email',Value:<new>}]).
   Expect: HTTP 200 with CodeDeliveryDetailsList and one sender invocation.
   Observe: HTTP 400 InvalidLambdaResponseException "Invalid lambda function output : Invalid JSON".
4. On the same pool call ForgotPassword(ClientId, Username) — expect 200 with CodeDeliveryDetails and a CustomEmailSender_ForgotPassword delivery; observe no delivery and no 2xx.

Cause 2:
1. Create a Lambda returning response.userAttributes {email, email_verified:'true'} and messageAction SUPPRESS for triggerSource UserMigration_ForgotPassword; CreateUserPool with LambdaConfig={UserMigration:<fn>}; CreateUserPoolClient.
2. lambda:AddPermission(Principal='cognito-idp.amazonaws.com', SourceArn=<pool arn>), then ForgotPassword(ClientId, Username=<a username the pool does not hold>).
3. AdminGetUser(UserPoolId, Username=<same>).
   Expect: UserStatus CONFIRMED with the trigger-supplied email.
   Observe: UserStatus RESET_REQUIRED.

Cause 3:
1. CreateUserPool(UserPoolTier='ESSENTIALS', Policies={SignInPolicy:{AllowedFirstAuthFactors:['PASSWORD']}}); CreateUserPoolClient(ExplicitAuthFlows=['ALLOW_USER_AUTH','ALLOW_REFRESH_TOKEN_AUTH']); create a user with a permanent password.
2. InitiateAuth(AuthFlow='USER_AUTH', AuthParameters={USERNAME}) -> SELECT_CHALLENGE; RespondToAuthChallenge(ChallengeName='SELECT_CHALLENGE', ChallengeResponses={USERNAME, ANSWER:'SECURITY_QUESTION'}).
   Expect: 400 InvalidParameterException with the fixed six-entry supported-challenge list.
   Observe: the list reduced to the pool's allowed first factors.

Cause 4:
1. CreateUserPool; SetUserPoolMfaConfig(MfaConfiguration='OPTIONAL', SoftwareTokenMfaConfiguration={Enabled:true}); CreateUserPoolClient(ALLOW_ADMIN_USER_PASSWORD_AUTH); create a user with a permanent password and sign in.
2. AssociateSoftwareToken -> VerifySoftwareToken(valid TOTP) -> SetUserMFAPreference(SoftwareTokenMfaSettings={Enabled:true,PreferredMfa:true}).
3. AssociateSoftwareToken again -> VerifySoftwareToken with a code from the NEW secret; then AdminInitiateAuth and answer SOFTWARE_TOKEN_MFA with a code from the OLD secret (expect CodeMismatchException "Invalid code received for user") and then with a code from the new secret (expect tokens).
   Observe: the flow does not complete — the check is cut off at 60 s with no verdict.
4. Replay the five check ids in trace_ids to confirm a fix.
