Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__lambda.sign-up-closed-pre-sign-up-gate-rejected-ahead-of-the-password-policy cognito-idp__lambda.sign-up-with-a-nonconforming-password-runs-the-pre-sign-up-trigger-before-it-is-rejected cognito-idp__lambda.sign-up-of-a-taken-username-reaches-the-pre-sign-up-trigger-before-it-is-rejected cognito-idp__lambda.sign-up-pre-sign-up-veto-rejected-ahead-of-the-taken-username cognito-idp__lambda.sign-up-user-confirmed-follows-each-pre-sign-up-trigger-decision cognito-idp__lambda.get-client-token-on-a-pool-without-a-domain-runs-the-v3-pre-token-trigger
Issue-Key: cognito-idp__lambda.sign-up-closed-pre-sign-up-gate-rejected-ahead-of-the-password-policy|run#20|AssertionError|assert got == _GATE_REFUSAL, (
Issue-Key: cognito-idp__lambda.sign-up-with-a-nonconforming-password-runs-the-pre-sign-up-trigger-before-it-is-rejected|run#17|AssertionError|assert both == ("UserLambdaValidationException", f"PreSignUp failed with error {_VETO}."), (
Issue-Key: cognito-idp__lambda.sign-up-of-a-taken-username-reaches-the-pre-sign-up-trigger-before-it-is-rejected|run#20|AssertionError|assert both == ("UserLambdaValidationException",
Issue-Key: cognito-idp__lambda.sign-up-pre-sign-up-veto-rejected-ahead-of-the-taken-username|run#26|AssertionError|assert got == _VETO, (
Issue-Key: cognito-idp__lambda.sign-up-user-confirmed-follows-each-pre-sign-up-trigger-decision|_denial#19|AssertionError|raise AssertionError(f"expected the request to be refused, it returned {out!r}")
Issue-Key: cognito-idp__lambda.get-client-token-on-a-pool-without-a-domain-runs-the-v3-pre-token-trigger|run#25|AssertionError|assert seen == expected, f"the scoped token carries {seen!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp__lambda: SignUp runs its own validation before the PreSignUp trigger, and the V3 PreTokenGeneration trigger does not shape client-credentials tokens (2 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
Two net-new root causes in the user-pool Lambda trigger ordering/claims.

Cause 1 of 2: the PreSignUp trigger runs after (or instead of) SignUp's own validation.
AWS: SignUp invokes the PreSignUp trigger FIRST; its verdict decides the request before the password policy and the username-uniqueness check are applied. So a sign-up whose password violates the policy AND whose PreSignUp trigger vetoes is refused with UserLambdaValidationException 'PreSignUp failed with error <the trigger's error message>.' — not InvalidPasswordException; a sign-up for a username already taken likewise reaches the trigger and is refused with the trigger's UserLambdaValidationException rather than UsernameExistsException; and the trigger's autoConfirmUser/autoVerify response decides SignUp's UserConfirmed (Smithy: SignUp errors include UserLambdaValidationException, InvalidPasswordException and UsernameExistsException — all 400, so only the order distinguishes them). The fixed text is 'PreSignUp failed with error ' + the trigger's own message + '.'
Emulator: SignUp refuses first with its own validation and the trigger never decides: a short password with the gate closed gives ('InvalidPasswordException', 'Password did not conform with policy: Password not long enough'), a nonconforming password gives ('InvalidPasswordException', 'Password did not conform with policy: Password must have uppercase characters'), and a taken username gives ('UsernameExistsException', 'User already exists') — all where the trigger's UserLambdaValidationException is required. A request the trigger must refuse instead returns 200 with {'UserConfirmed': False, 'UserSub': ..., 'Session': ...}.
Why: a client that gates registration in PreSignUp (closed registration, reserved nicknames, allow-lists) has its gate bypassed or reported as the wrong error class, and auto-confirm/auto-verify decisions made by the trigger are ignored — users land unconfirmed.
Fix: the SignUp handler's ordering — invoke PreSignUp before password-policy and username-uniqueness validation, and apply its autoConfirmUser/autoVerify response to the result. (Open issue 20261025T022656Z-cognito-idp-lambda-presignup-auto-confirm-is-ignored.md describes auto-confirm being ignored; it does not carry these ordering checks.)
Traces: cognito-idp__lambda.sign-up-closed-pre-sign-up-gate-rejected-ahead-of-the-password-policy, cognito-idp__lambda.sign-up-with-a-nonconforming-password-runs-the-pre-sign-up-trigger-before-it-is-rejected, cognito-idp__lambda.sign-up-of-a-taken-username-reaches-the-pre-sign-up-trigger-before-it-is-rejected, cognito-idp__lambda.sign-up-pre-sign-up-veto-rejected-ahead-of-the-taken-username, cognito-idp__lambda.sign-up-user-confirmed-follows-each-pre-sign-up-trigger-decision.

Cause 2 of 2: a client-credentials token is minted without running the V3 PreTokenGeneration trigger.
AWS: for a machine-to-machine token the V3 PreTokenGeneration trigger (TokenGeneration_ClientCredentials) runs and its claimsAndScopeOverrideDetails are stamped into the access token, so the token carries the claims the trigger added alongside token_use/client_id/scope.
Emulator: the token carries only the base claims — the trigger's added claims are all absent (None), i.e. the trigger is not invoked or its override is discarded for this trigger source.
Why: a client that enriches M2M tokens (caller, source, job identifiers) gets tokens without those claims, so authorization downstream of the token fails or silently falls back.
Fix: the client-token/client_credentials mint path — invoke the V3 PreTokenGeneration trigger with triggerSource TokenGeneration_ClientCredentials and apply its claim/scope overrides.
Traces: cognito-idp__lambda.get-client-token-on-a-pool-without-a-domain-runs-the-v3-pre-token-trigger.

## Evidence
Cause 1: 'short password with the gate closed gave (InvalidPasswordException, Password did not conform with policy: Password not long enough), expected the trigger's refusal (UserLambdaValidationException, PreSignUp failed with error registrations are closed.)'; 'a taken username with a vetoed nickname gave (UsernameExistsException, User already exists), expected (UserLambdaValidationException, PreSignUp failed with error that nickname is reserved.)'; 'SignUp of a taken username should reach the refusing trigger first, got (UsernameExistsException, User already exists)'; 'a nonconforming password should still reach the vetoing trigger first, got (InvalidPasswordException, Password did not conform with policy: Password must have uppercase characters)'; 'expected the request to be refused, it returned {UserConfirmed: False, UserSub: ..., Session: ...}'. Cause 2: 'the scoped token carries {..., m2m_source: None, m2m_caller: None, m2m_scopes: None, m2m_job: None}, expected {..., m2m_source: TokenGeneration_ClientCredentials, m2m_caller: <clientId>, m2m_scopes: <resource-server scope>, m2m_job: <value from the trigger>}'.

## Steps to Reproduce
1. Create a pool whose PreSignUp trigger refuses with a message (e.g. 'registrations are closed.'), with a password policy and an existing user. 2. SignUp with a policy-violating password, and SignUp with a taken username — each returns the emulator's own error instead of UserLambdaValidationException 'PreSignUp failed with error <message>.' 3. Point the trigger at a function returning autoConfirmUser and observe UserConfirmed does not follow it. 4. Create a resource server and a client-credentials client on a pool with NO domain, configure a V3 PreTokenGeneration trigger adding claims, mint a client token and decode it — the trigger's claims are absent.
