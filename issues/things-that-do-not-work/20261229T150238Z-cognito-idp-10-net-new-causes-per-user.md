Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.change-password-sixth-request-in-an-hour-rejected cognito-idp.confirm-sign-up-sixteenth-request-in-an-hour-rejected cognito-idp.resend-confirmation-code-sixth-request-in-an-hour-rejected cognito-idp.acr-configuration-on-the-lite-tier-rejected cognito-idp.acr-level-name-repeating-another-levels-default-rejected cognito-idp.custom-acr-level-name-reaches-the-acr-claim-of-a-password-sign-in cognito-idp.add-custom-attributes-fiftieth-accepted-and-fifty-first-rejected cognito-idp.create-user-pool-define-auth-challenge-arn-length-bounds-rejected cognito-idp.create-user-pool-email-from-length-bound-rejected cognito-idp.eums-sms-region-omitted-reads-back-as-the-user-pool-region cognito-idp.eums-sms-region-other-than-the-user-pool-region-rejected cognito-idp.lite-tier-passwordless-first-factor-rejected cognito-idp.update-user-pool-reserved-tag-key-rejected-after-dropping-the-omitted-tags
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.change-password-sixth-request-in-an-hour-rejected|run#11|AssertionError|assert changed == _HOURLY_CHANGES, (
Issue-Key: cognito-idp.confirm-sign-up-sixteenth-request-in-an-hour-rejected|run#13|AssertionError|assert answers[_HOURLY:] == [_CAPPED], f"request {_HOURLY + 1} answered {answers[_HOURLY:]!r}"
Issue-Key: cognito-idp.resend-confirmation-code-sixth-request-in-an-hour-rejected|run#13|AssertionError|assert accepted == [("EMAIL", "email")] * _HOURLY_RESENDS, (
Issue-Key: cognito-idp.acr-configuration-on-the-lite-tier-rejected|run#4|AssertionError|raise AssertionError(f"UpdateUserPool accepted ACR names on a Lite pool: {answer!r}")
Issue-Key: cognito-idp.acr-level-name-repeating-another-levels-default-rejected|_refusal#3|AssertionError|raise AssertionError(f"CreateUserPool accepted the request and returned a pool: {made!r}")
Issue-Key: cognito-idp.custom-acr-level-name-reaches-the-acr-claim-of-a-password-sign-in|run#19|AssertionError|assert access_acr == _LEVEL_ONE_NAME, (
Issue-Key: cognito-idp.add-custom-attributes-fiftieth-accepted-and-fifty-first-rejected|run#9|AssertionError|assert crossing == _OVER_LIMIT, f"adding two to 49 answered {crossing!r}"
Issue-Key: cognito-idp.create-user-pool-define-auth-challenge-arn-length-bounds-rejected|_refusal#8|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {result!r}")
Issue-Key: cognito-idp.create-user-pool-email-from-length-bound-rejected|run#12|AssertionError|assert (code, msg) == ("InvalidParameterException", "Provided From email address is invalid"), (
Issue-Key: cognito-idp.eums-sms-region-omitted-reads-back-as-the-user-pool-region|run#12|AssertionError|assert answered == filled, (
Issue-Key: cognito-idp.eums-sms-region-other-than-the-user-pool-region-rejected|run#11|AssertionError|assert re.fullmatch(r"[a-z]{2}(-[a-z]+)+-[0-9]", allowed), (
Issue-Key: cognito-idp.lite-tier-passwordless-first-factor-rejected|run#7|AssertionError|assert got == ("FeatureUnavailableInTierException", _LITE_BLOCKER), (
Issue-Key: cognito-idp.update-user-pool-reserved-tag-key-rejected-after-dropping-the-omitted-tags|run#12|AssertionError|assert kept == {"sim2real": CHECK}, (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# cognito-idp: 10 net-new causes — per-user hourly attempt caps are not enforced, ACR configuration is neither validated nor reported, and CreateUserPool/UpdateUserPool input bounds and tag semantics diverge

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPool

## Description
Ten distinct root causes in the cognito-idp emulator, each grounded in failing behavioral checks of this suite. They are numbered; each must be closed before this issue is submitted.

Cause 1 of 10 — the per-user hourly request caps are not enforced on ChangePassword, ConfirmSignUp and ResendConfirmationCode.
AWS: these operations are capped per user per hour (ChangePassword and ResendConfirmationCode at 5, ConfirmSignUp at 15; Cognito quotas). The request past the cap is refused with LimitExceededException (modeled on these operations, client, httpError 400) and the fixed message "Attempt limit exceeded, please try after some time."; a different user in the same pool is still served, and the capped user's own state is unchanged (it still signs in, stays CONFIRMED).
Emulator: no cap exists. Six ChangePassword calls in a row all succeed and no refusal ever comes; six ResendConfirmationCode calls all deliver an EMAIL code; the sixteenth ConfirmSignUp keeps answering the ordinary ('NotAuthorizedException', 'User cannot be confirmed. Current status is CONFIRMED') instead of the cap.
Why: a client that exercises Cognito's documented throttling — backoff on LimitExceededException, user-facing "try again later" — never sees it, so retry storms are not reproduced and limit handling is untested.
Fix: a per-user, per-operation hourly counter in the state behind these three handlers (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/), refusing with LimitExceededException once the cap is passed.
Traces: cognito-idp.change-password-sixth-request-in-an-hour-rejected, cognito-idp.confirm-sign-up-sixteenth-request-in-an-hour-rejected, cognito-idp.resend-confirmation-code-sixth-request-in-an-hour-rejected.

Cause 2 of 10 — AcrConfiguration is accepted on a LITE-tier pool.
AWS: step-up authentication (ACR level naming) is not in the LITE feature plan, so UpdateUserPool carrying AcrConfiguration with UserPoolTier=LITE is refused with FeatureUnavailableInTierException (modeled, httpError 403) and the message "The following features need to be disabled for the LITE pricing tier configured: Step-Up Authentication" — fixed text whose only variable part is the tier name; the pool keeps its tier and its previous ACR names, and the same AcrConfiguration is accepted on ESSENTIALS.
Emulator: the UpdateUserPool call answers HTTP 200 with an empty body, accepting ACR names on a Lite pool.
Why: a client that relies on feature-plan gating sees a configuration AWS would reject take effect, so tier-dependent behavior cannot be reproduced.
Fix: the tier/feature gate in the UpdateUserPool handler's validation of AcrConfiguration.
Traces: cognito-idp.acr-configuration-on-the-lite-tier-rejected.

Cause 3 of 10 — a duplicate ACR value across levels is accepted at CreateUserPool.
AWS: AcrConfigurationType is a map keyed Level1..Level4 whose values name the four fixed ACR levels. Naming Level2 with the value another level already holds (e.g. Level1's default) is refused with InvalidParameterException and the fixed message "AcrConfiguration values must be unique across all levels.", and no pool is created; a value no other level holds is accepted and read back by DescribeUserPool.
Emulator: CreateUserPool accepts the duplicate and returns a UserPool.
Why: a client can create pools whose ACR levels are ambiguous, which AWS forbids, and the refused create leaves a stray pool in the account.
Fix: uniqueness validation of AcrConfiguration values in the CreateUserPool handler.
Traces: cognito-idp.acr-level-name-repeating-another-levels-default-rejected.

Cause 4 of 10 — the acr claim is missing from issued tokens.
AWS: per the AcrConfigurationType doc, "Amazon Cognito reports the name of the level that a user meets in the acr token claim" — a password-only sign-in on a pool whose Level1 carries a custom name yields an access token whose acr claim is that custom level name.
Emulator: the access token's acr claim is absent (None).
Why: a relying party that authorizes on the acr claim (step-up authentication) cannot distinguish assurance levels at all.
Fix: the claim assembly of the token minting path, which must stamp acr from the pool's AcrConfiguration for the level the sign-in met.
Traces: cognito-idp.custom-acr-level-name-reaches-the-acr-claim-of-a-password-sign-in.

Cause 5 of 10 — the custom-attribute limit refusal carries the wrong message.
AWS: a pool holds at most 50 custom attributes; AddCustomAttributes that would pass the limit is refused with InvalidParameterException and the fixed message "Cannot have more than 50 custom attributes defined in schema" (the limit is the only value in it, and it is not the pool id).
Emulator: the refusal is InvalidParameterException with "User pool <pool-id> holds at most 50 custom attributes." — different wording, and it names the pool id, which AWS's message does not.
Why: a client matching the documented message (or surfacing it to users) does not recognise the limit refusal.
Fix: the message emitted by the limit check in the AddCustomAttributes handler.
Traces: cognito-idp.add-custom-attributes-fiftieth-accepted-and-fifty-first-rejected.

Cause 6 of 10 — LambdaConfig trigger ARNs are not length-validated at CreateUserPool.
AWS: a Lambda trigger ARN member is bounded 20..2048 characters. A value of 19 characters is refused with InvalidParameterException and the message "1 validation error detected: Value '<value>' at 'lambdaConfig.defineAuthChallenge' failed to satisfy constraint: Member must have length greater than or equal to 20" (and, over the maximum, "... less than or equal to 2048") — fixed text whose variable parts are the sent value, the member path and the bound; no pool is created. At exactly 20 characters the length holds and the ARN's Region is judged instead: InvalidParameterException "Cross-region lambda functions are not supported".
Emulator: CreateUserPool with LambdaConfig {"DefineAuthChallenge": "arn:aws:lambda:x:1:f"} is accepted and returns a UserPool that stores the value.
Why: malformed trigger ARNs are persisted and no validation error is surfaced, so a client never learns its trigger wiring is unusable.
Fix: length and Region validation of LambdaConfig members in the CreateUserPool handler's validation.
Traces: cognito-idp.create-user-pool-define-auth-challenge-arn-length-bounds-rejected.

Cause 7 of 10 — EmailConfiguration.From is not length-validated at CreateUserPool.
AWS: the From member is bounded at 131072 characters. Over the bound the refusal is InvalidParameterException "1 validation error detected: Value '<value>' at 'emailConfiguration.from' failed to satisfy constraint: Member must have length less than or equal to 131072"; exactly at the bound the length holds and the address is judged — InvalidParameterException "Provided From email address is invalid"; only a well-formed address under COGNITO_DEFAULT yields "Cannot configure From email address for default email configuration".
Emulator: a 131073-character From is refused with InvalidParameterException "Cannot configure From email address for default email configuration" — the sending-account rule is applied before (and instead of) the length constraint, so the length violation is never reported.
Why: a client validating its own input against the documented constraint messages cannot tell an over-long value from a misconfigured sender.
Fix: ordering and presence of the length check ahead of the sending-account rule in the CreateUserPool handler's EmailConfiguration validation.
Traces: cognito-idp.create-user-pool-email-from-length-bound-rejected.

Cause 8 of 10 — SmsConfiguration.EumsSms.Region is neither defaulted to the pool's Region nor enforced.
AWS: per EumsSmsConfigurationType.Region, "If you omit this parameter, Amazon Cognito uses the same Region as your user pool. You can also set this parameter to your user pool's Region explicitly. Amazon Cognito rejects any other value with an InvalidParameterException." So CreateUserPool with EumsSms lacking Region answers (and DescribeUserPool, and a later UpdateUserPool that omits it, read back) the configuration with Region = the pool's own Region; any other Region is refused with InvalidParameterException and the message "Invalid eumsRegion. Allowed EUMS region for <pool region> is <allowed region>" — fixed text with the pool's Region and the allowed Region as its variable parts — leaving the stored configuration unchanged and creating no pool.
Emulator: the created pool answers EumsSms with only CallerArn and ExternalId (Region absent/None) and stores Region as the empty string, so the default never happens and the foreign-Region refusal is never reachable.
Why: a client reading back its SMS configuration cannot see which Region End User Messaging will be called in, and a wrong Region is silently accepted.
Fix: EumsSms normalisation (default Region to the pool's Region) and its Region check in the CreateUserPool/UpdateUserPool handlers and the pool state they write.
Traces: cognito-idp.eums-sms-region-omitted-reads-back-as-the-user-pool-region, cognito-idp.eums-sms-region-other-than-the-user-pool-region-rejected.

Cause 9 of 10 — the LITE-tier refusal for a passwordless first auth factor names the wrong feature.
AWS: creating a LITE pool whose SignInPolicy.AllowedFirstAuthFactors contains EMAIL_OTP is refused with FeatureUnavailableInTierException and the message "The following features need to be disabled for the LITE pricing tier configured: Passwordless Sign-In" (and the same text under TierChangeNotAllowedException on a downgrade) — fixed text whose variable parts are the tier name and the feature name.
Emulator: the refusal carries the right code but the message names "Choice Based Authentication" instead of "Passwordless Sign-In".
Why: the message tells an operator to disable a feature other than the one that actually blocks the tier, so the refusal is not actionable.
Fix: the feature-name mapping used when building the FeatureUnavailableInTierException/TierChangeNotAllowedException message in the CreateUserPool/UpdateUserPool tier checks.
Traces: cognito-idp.lite-tier-passwordless-first-factor-rejected.

Cause 10 of 10 — a refused UpdateUserPool with a reserved tag key leaves the omitted tags in place.
AWS: UserPoolTags on UpdateUserPool replaces the tag set whole, and the keys the new set omits are already removed even when the request is then refused for carrying an aws: key: the refusal is InvalidParameterException "Caller is an end user and not allowed to mutate system tags" and ListTagsForResource/DescribeUserPool afterwards read only the keys both sets share.
Emulator: after the refused update the pool still reads the full previous tag set (the key the new set omitted is still there).
Why: a client cannot reproduce Cognito's tag-replacement semantics; tags it believes are gone are still attached, which matters for tag-based access control and cost allocation.
Fix: ordering of the tag replacement and the system-tag refusal in the UpdateUserPool handler and the tag state it writes.
Traces: cognito-idp.update-user-pool-reserved-tag-key-rejected-after-dropping-the-omitted-tags

## Evidence
Cause 1: "6 password change(s) were accepted before the refusal None"; "before the refusal 6 resend(s) were served, by [('EMAIL','email') x6]; the refusal was None"; "request 16 answered [('NotAuthorizedException','User cannot be confirmed. Current status is CONFIRMED')]" — expected ('LimitExceededException','Attempt limit exceeded, please try after some time.').
Cause 2: "UpdateUserPool accepted ACR names on a Lite pool: {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}"; expected FeatureUnavailableInTierException with "The following features need to be disabled for the LITE pricing tier configured: Step-Up Authentication".
Cause 3: "CreateUserPool accepted the request and returned a pool: {'UserPool': {'Id': 'us-west-2_…', …}}"; expected ('InvalidParameterException','AcrConfiguration values must be unique across all levels.').
Cause 4: "access token acr was None, expected 'urn:example:assurance:password-only'".
Cause 5: "adding two to 49 answered ('InvalidParameterException','User pool us-west-2_498bb7498 holds at most 50 custom attributes.')"; expected ('InvalidParameterException','Cannot have more than 50 custom attributes defined in schema').
Cause 6: "the request was expected to be refused but succeeded: {'UserPool': {… 'LambdaConfig': {'DefineAuthChallenge': 'arn:aws:lambda:x:1:f'} …}}".
Cause 7: "a 131072-char From gave 'InvalidParameterException': 'Cannot configure From email address for default email configuration'" (the over-bound value was judged by the sending-account rule, not the length constraint).
Cause 8: "CreateUserPool answered EumsSms keys ['CallerArn','ExternalId'] with Region None, expected the pool's Region 'us-west-2'" and "a pool created without an EumsSms Region stores Region '', not a Region name".
Cause 9: "a LITE pool allowing EMAIL_OTP returned ('FeatureUnavailableInTierException','The following features need to be disabled for the LITE pricing tier configured: Choice Based Authentication')".
Cause 10: "after the refused update the tags read {'sim2real': '…', 'stage': 'first'}, expected only the key both sets share".

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1: call ChangePassword six times for one user within an hour (and ResendConfirmationCode six times, ConfirmSignUp sixteen times) with retries disabled.
3. Cause 2: create an ESSENTIALS pool with AcrConfiguration, then UpdateUserPool with UserPoolTier=LITE and AcrConfiguration.
4. Cause 3: CreateUserPool with UserPoolTier=ESSENTIALS and AcrConfiguration={'Level2': {'AcrValue': 'urn:cognito:loa:1'}}.
5. Cause 4: give Level1 a custom AcrValue, sign in with a password and decode the access token's acr claim.
6. Cause 5: AddCustomAttributes taking a pool from 49 to 51 custom attributes.
7. Cause 6: CreateUserPool with LambdaConfig {'DefineAuthChallenge': 'arn:aws:lambda::1:f'} (19 chars) and with a 2049-char ARN, with client-side parameter validation off.
8. Cause 7: CreateUserPool with EmailConfiguration {'EmailSendingAccount': 'COGNITO_DEFAULT', 'From': <131073-char value>}.
9. Cause 8: CreateUserPool with SmsConfiguration={'EumsSms': {'CallerArn': <role>, 'ExternalId': <id>}} and DescribeUserPool; then UpdateUserPool with EumsSms Region set to another Region.
10. Cause 9: CreateUserPool with UserPoolTier=LITE and SignInPolicy.AllowedFirstAuthFactors=['PASSWORD','EMAIL_OTP'].
11. Cause 10: create a pool with two tags, then UpdateUserPool with UserPoolTags that drops one key and adds 'aws:owner', then read ListTagsForResource.
