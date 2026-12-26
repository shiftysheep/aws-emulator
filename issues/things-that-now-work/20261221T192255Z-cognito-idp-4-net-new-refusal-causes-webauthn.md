Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.mfa-config-and-threat-protection-tier-rejected-combinations cognito-idp.user-auth-sms-otp-wrong-code-rejected-while-the-delivered-code-signs-in cognito-idp.user-pool-with-prefix-domain-delete-refused-until-domain-deleted cognito-idp.select-challenge-password-srp-answer-rejected-after-client-drops-user-auth
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.mfa-config-and-threat-protection-tier-rejected-combinations|_refusal#21|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: cognito-idp.user-auth-sms-otp-wrong-code-rejected-while-the-delivered-code-signs-in|run#22|AssertionError|raise AssertionError("SMS_OTP was accepted as a first factor on a pool with no SmsConfiguration")
Issue-Key: cognito-idp.user-pool-with-prefix-domain-delete-refused-until-domain-deleted|_refusal#12|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: cognito-idp.select-challenge-password-srp-answer-rejected-after-client-drops-user-auth|run#19|AssertionError|assert got == want, f"PASSWORD_SRP answered after ALLOW_USER_AUTH was dropped: {got!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8872dbba5e892ba25e33e667f45d30d0b4642bb7

# cognito-idp: 4 net-new refusal causes — WebAuthn RelyingPartyId URL accepted, SMS_OTP first factor accepted without SmsConfiguration, DeleteUserPool deletes a pool that still holds a domain, and the SELECT_CHALLENGE-outside-USER_AUTH message is emulator prose

> _Note: this issue was identified against the code base at commit `8872dbba5e892ba25e33e667f45d30d0b4642bb7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetUserPoolMfaConfig

## Description
Four net-new behavioral root causes on cognito-idp, all on the refusal surface: three requests AWS refuses are answered 200, and one refusal carries emulator-authored message text. All four checks were previously grounded in the now-resolved issue 20261216T215422Z-cognito-idp-sign-in-and-pool-configuration-rules.md; that fix closed the first assertion each check makes (OFF+TOTP is now refused, ManagedLoginVersion=3 now normalises to 1), and each check now runs on and fails at a LATER, distinct rule. None of these are a call left refused that AWS accepts, so none is a REOPENS. The open issue 20261216T215422Z-cognito-idp-auth-challenge-refusals-use-the-wrong.md describes neighbouring auth-challenge message defects but does not carry cause 4's check.

Cause 1 of 4: SetUserPoolMfaConfig accepts a WebAuthnConfiguration.RelyingPartyId that is a URL rather than a domain.
AWS: the relying party is a bare registrable domain; a value carrying a scheme and path (anything outside the allowed character set for a relying-party id) is refused with HTTP 400 InvalidParameterException and the message "RelyingPartyId contains invalid characters" — that text is entirely fixed, with no variable part — and the pool's MFA configuration is left exactly as it was. Smithy: SetUserPoolMfaConfig errors include InvalidParameterException (errorKind client, httpError 400); input member WebAuthnConfiguration -> WebAuthnConfigurationType. The character rule itself is recorded behavior only.
Emulator: the call answers HTTP 200 and stores the URL, echoing WebAuthnConfiguration {'RelyingPartyId': '<the URL that was sent>', 'UserVerification': 'preferred', 'FactorConfiguration': 'SINGLE_FACTOR'} alongside MfaConfiguration 'OPTIONAL'.
Why: a client that registers passkeys against the pool gets a relying-party id that can never match a browser origin, and the misconfiguration surfaces only later as an unexplained WebAuthn failure instead of at configuration time; a test asserting the validation never sees it.
Fix: SetUserPoolMfaConfig's WebAuthnConfiguration validation (the relying-party id character check), in that operation's handler/validation.
Traces: cognito-idp.mfa-config-and-threat-protection-tier-rejected-combinations.

Cause 2 of 4: CreateUserPool accepts SMS_OTP as an allowed first auth factor on a pool with no SmsConfiguration.
AWS: SMS_OTP can only be an allowed first factor when the pool can actually deliver SMS. A CreateUserPool declaring Policies.SignInPolicy.AllowedFirstAuthFactors containing SMS_OTP while the request carries no SmsConfiguration is refused with HTTP 400 InvalidParameterException and the message "SMS_OTP can not be configured as AuthFactor as user pool is missing valid SMS configuration." (fixed text, no variable parts), and no pool is created. Smithy: CreateUserPool errors include InvalidParameterException (client, httpError 400); input members Policies -> UserPoolPolicyType and SmsConfiguration -> SmsConfigurationType. The same request with a valid SmsConfiguration (SnsCallerArn + ExternalId + SnsRegion) is accepted.
Emulator: CreateUserPool answers 200 and returns a pool id, so the SMS-less pool exists and SMS_OTP is advertised as a first factor.
Why: a caller relying on AWS to reject an undeliverable sign-in configuration ships a pool whose SMS_OTP factor can never deliver a code; sign-in then fails at runtime for every user instead of at pool-creation time.
Fix: CreateUserPool's cross-member validation of Policies.SignInPolicy.AllowedFirstAuthFactors against the pool's SmsConfiguration (and the same gate on UpdateUserPool).
Traces: cognito-idp.user-auth-sms-otp-wrong-code-rejected-while-the-delivered-code-signs-in.

Cause 3 of 4: DeleteUserPool deletes a user pool that still has a domain configured.
AWS: a pool holding a (prefix) domain refuses deletion until that domain is deleted — HTTP 400 InvalidParameterException with the message "User pool cannot be deleted. It has a domain configured that should be deleted first." (fixed text, no variable parts). The refused call changes nothing: DescribeUserPool still reads the pool back as itself and DescribeUserPoolDomain still reports the domain. Once DeleteUserPoolDomain has removed the domain, DeleteUserPool succeeds and DescribeUserPool then answers ResourceNotFoundException "User pool <poolId> does not exist." (fixed text around the pool id taken from the request). Smithy: DeleteUserPool errors include InvalidParameterException (client, httpError 400).
Emulator: DeleteUserPool answers HTTP 200 with an empty body while the pool's domain still describes, so the pool (and its still-registered domain) is destroyed.
Why: this is the guard that stops a caller from orphaning a hosted-UI domain; a client or an IaC teardown that relies on the refusal silently deletes a pool whose domain registration AWS would have kept, and it can never observe or test the documented ordering constraint.
Fix: DeleteUserPool's precondition check against the pool's domain state, in that operation's handler/state lookup.
Traces: cognito-idp.user-pool-with-prefix-domain-delete-refused-until-domain-deleted.

Cause 4 of 4: the SELECT_CHALLENGE-answered-outside-USER_AUTH refusal uses emulator-authored message text.
AWS: answering a SELECT_CHALLENGE session through an app client that no longer enables USER_AUTH is refused with HTTP 400 InvalidParameterException and the message "The SELECT_CHALLENGE challenge can only be used with the USER_AUTH AuthFlow." — fixed text naming the challenge and the auth flow, with no values drawn from the request. Smithy: RespondToAuthChallenge errors include InvalidParameterException (client, httpError 400); ChallengeName -> ChallengeNameType.
Emulator: the same call is refused InvalidParameterException with "USER_AUTH flow not enabled for this client" — right code, wrong wording (and it describes the client's flow list rather than the challenge's constraint).
Why: a client that matches on the message to distinguish 'this challenge is not usable with this flow' from other InvalidParameterException causes mis-routes the error; the text is a requirement of the error class.
Fix: the message emitted by the RespondToAuthChallenge SELECT_CHALLENGE path's re-check of the client's ExplicitAuthFlows.
Traces: cognito-idp.select-challenge-password-srp-answer-rejected-after-client-drops-user-auth.

## Evidence
Cause 1: AssertionError 'expected a refusal, but the call succeeded: {'SoftwareTokenMfaConfiguration': {'Enabled': True}, 'MfaConfiguration': 'OPTIONAL', 'WebAuthnConfiguration': {'RelyingPartyId': 'https://example.com/path', 'UserVerification': 'preferred', 'FactorConfiguration': 'SINGLE_FACTOR'}, ... HTTPStatusCode: 200 ...}'. Expected ('InvalidParameterException', 'RelyingPartyId contains invalid characters') with the MFA config unchanged from the baseline (RelyingPartyId 'example.com').
Cause 2: AssertionError 'SMS_OTP was accepted as a first factor on a pool with no SmsConfiguration'. Expected ('InvalidParameterException', 'SMS_OTP can not be configured as AuthFactor as user pool is missing valid SMS configuration.') for CreateUserPool(Policies={'SignInPolicy': {'AllowedFirstAuthFactors': ['PASSWORD', 'SMS_OTP']}}) with no SmsConfiguration.
Cause 3: AssertionError 'expected the call to be refused, but it succeeded: {'ResponseMetadata': {... 'HTTPStatusCode': 200, 'content-length': '2' ...}}' for DeleteUserPool while DescribeUserPoolDomain still reads the pool's prefix domain. Expected ('InvalidParameterException', 'User pool cannot be deleted. It has a domain configured that should be deleted first.', 400).
Cause 4: AssertionError 'PASSWORD_SRP answered after ALLOW_USER_AUTH was dropped: (\'InvalidParameterException\', \'USER_AUTH flow not enabled for this client\')'. Expected ('InvalidParameterException', 'The SELECT_CHALLENGE challenge can only be used with the USER_AUTH AuthFlow.').

## Steps to Reproduce
Cause 1: CreateUserPool(UserPoolTier='ESSENTIALS'); SetUserPoolMfaConfig(MfaConfiguration='OPTIONAL', SoftwareTokenMfaConfiguration={'Enabled': True}, WebAuthnConfiguration={'RelyingPartyId': 'example.com', 'UserVerification': 'preferred'}) as a baseline, then repeat with RelyingPartyId='https://example.com/path' — the emulator answers 200 instead of InvalidParameterException, and GetUserPoolMfaConfig shows the URL stored.
Cause 2: CreateUserPool(UserPoolTier='ESSENTIALS', Policies={'SignInPolicy': {'AllowedFirstAuthFactors': ['PASSWORD','SMS_OTP']}}) with NO SmsConfiguration — the emulator creates the pool; AWS refuses it. Re-issue the same request with SmsConfiguration={'SnsCallerArn': <role arn>, 'ExternalId': <id>, 'SnsRegion': <region>} to see the accepted neighbour.
Cause 3: CreateUserPool, then CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>, ManagedLoginVersion=1) and wait until DescribeUserPoolDomain reports it; call DeleteUserPool(UserPoolId=<pool>) — the emulator answers 200. AWS refuses with InvalidParameterException until DeleteUserPoolDomain has run.
Cause 4: Create a client with ALLOW_USER_AUTH, InitiateAuth(AuthFlow='USER_AUTH') to open a SELECT_CHALLENGE session, UpdateUserPoolClient to drop ALLOW_USER_AUTH, then RespondToAuthChallenge(ChallengeName='SELECT_CHALLENGE', ChallengeResponses={'USERNAME':..., 'ANSWER':'PASSWORD_SRP', 'SRP_A':...}) — compare the message with AWS's.
