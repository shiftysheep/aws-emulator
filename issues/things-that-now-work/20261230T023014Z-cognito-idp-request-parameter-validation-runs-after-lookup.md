Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-acr-traj-forgot-password-without-app-client
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-acr-traj-forgot-password-without-app-client cognito-idp-create-user-pool-sms-mfa-message-length-bounds create-user-pool-attribute-update-verification-enum create-user-pool-customer-key-arn-checked-by-lookup
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.__type
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.message
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|CreateUserPool|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 0da5ee3097a0158f8b7f642fe10b10cacb311e5a

# cognito-idp: request parameter validation runs after lookup and renders patterns wrongly

> _Note: this issue was identified against the code base at commit `0da5ee3097a0158f8b7f642fe10b10cacb311e5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ForgotPassword

## Description
Two distinct causes in the cognito-idp emulator, both in how modeled input constraints are enforced and reported. They are numbered; each must be closed before this issue is submitted.

Cause 1 of 2 — a ClientId that violates its modeled pattern is answered by the resource lookup instead of by validation.
AWS: Cognito validates the request's modeled constraints BEFORE any resource lookup. ForgotPassword.ClientId is @required with @length 1..128 and @pattern ^[\w+]+$ (Smithy: ClientIdType), so a value containing a character outside [\w+] — e.g. a user-pool id such as the one passed here, whose '-' is not in the class — is refused with HTTP 400, __type InvalidParameterException and the message "1 validation error detected: Value '<value>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+]+". Fixed text: "<N> validation error(s) detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"; variable parts are the rejected value taken from the request, the lowerCamel member path ('clientId') and the member's pattern. The x-amzn-errortype header names the error shape. Smithy: ForgotPassword models InvalidParameterException (client, httpError 400) and ResourceNotFoundException (client, httpError 404).
Emulator: answers HTTP 400 with __type 'ResourceNotFoundException', message 'Username/client id combination not found.' and x-amzn-errortype 'ResourceNotFoundException:' — the constraint is never checked and the request falls through to a client/user lookup. Secondary divergence in the same response: the emulator serves ResourceNotFoundException with status 400, while the model classifies that shape httpError 404.
Why: clients branch on __type. One that distinguishes 'you sent a malformed client id' (a bug to fix in the caller) from 'this client does not exist' (an environment/configuration problem) is told the wrong one, retries a request that can never succeed, and never learns which member it got wrong; SDK-level error classes (InvalidParameterException vs ResourceNotFoundException) are also wrong, as is the HTTP status class for the shape served.
Fix: the ForgotPassword handler's input validation — modeled length/pattern constraints must be evaluated, and the InvalidParameterException raised, before the app-client/user lookup; and the status mapping for ResourceNotFoundException.
Traces: cognito-idp-acr-traj-forgot-password-without-app-client#task#4.

Cause 2 of 2 — the constraint-violation message renders the member's pattern in the wrong form.
AWS: when a pattern-constrained user-pool message member is rejected, the pattern quoted in the validation message is the service-side pattern, which is anchored with (?s).* around the required token — "Member must satisfy regular expression pattern: (?s).*\{####\}(?s).*". Smithy: CreateUserPool.SmsAuthenticationMessage -> SmsVerificationMessageType, @length 6..140, @pattern \{####\} (the same shape backs SmsVerificationMessage and the UpdateUserPool members). The emulator already reports the right error shape, the right count, the right member path and the right length clause; only the pattern rendering diverges, and the multiple violations are correctly reported in one "2 validation errors detected: ...; ..." message. Fixed text is the per-violation clause; variable parts are the sent value, the member path and the pattern/limit.
Emulator: emits "Member must satisfy regular expression pattern: \{####\}" — the bare modeled pattern, without the (?s).* wrappers AWS reports.
Why: a client that matches or surfaces the documented constraint message (input-validation UIs, IaC error mapping, test assertions on the refusal text) does not recognise the refusal, and the pattern it shows the user is not the one the service applied.
Fix: the validation-message builder shared by the CreateUserPool/UpdateUserPool handlers — the pattern substituted into the 'must satisfy regular expression pattern' clause must be the service-side form for these message members.
Traces: cognito-idp-create-user-pool-sms-mfa-message-length-bounds#task#2, and the same cluster's create-user-pool-attribute-update-verification-enum#task#1, create-user-pool-attribute-update-verification-enum#task#2 and create-user-pool-customer-key-arn-checked-by-lookup#task#2.

## Evidence
Cause 1 — ForgotPassword, cognito-idp-acr-traj-forgot-password-without-app-client#task#4 (400 -> 400):
  $.__type: expected 'InvalidParameterException', got 'ResourceNotFoundException'
  $.message: expected "1 validation error detected: Value 'us-west-2_38c2e448d' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+]+", got 'Username/client id combination not found.'
  $headers.x-amzn-errortype: expected the error shape name, got 'ResourceNotFoundException:'
  (The quoted value is the recording's pool id — in the message template it is simply the ClientId the request sent.)

Cause 2 — CreateUserPool, cognito-idp-create-user-pool-sms-mfa-message-length-bounds#task#2 (400 -> 400), 4 recorded steps in this cluster:
  $.message: expected "2 validation errors detected: Value '{###}' at 'smsAuthenticationMessage' failed to satisfy constraint: Member must have length greater than or equal to 6; Value '{###}' at 'smsAuthenticationMessage' failed to satisfy constraint: Member must satisfy regular expression pattern: (?s).*\{####\}(?s).*",
  got the same message ending in "... regular expression pattern: \{####\}".

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay cognito-idp-acr-traj-forgot-password-without-app-client step task#4 — ForgotPassword with ClientId set to a value containing a character outside [\w+] (the pool id) and client-side parameter validation off. Expect HTTP 400 with __type InvalidParameterException and the '1 validation error detected: ... at 'clientId' ... regular expression pattern: [\w+]+' message.
3. Cause 2: replay cognito-idp-create-user-pool-sms-mfa-message-length-bounds step task#2 — CreateUserPool with SmsAuthenticationMessage='{###}' (too short and missing the {####} placeholder) — and compare the pattern quoted in the second validation clause.
4. The same cause-2 message is produced by create-user-pool-attribute-update-verification-enum steps task#1/task#2 and create-user-pool-customer-key-arn-checked-by-lookup step task#2.
