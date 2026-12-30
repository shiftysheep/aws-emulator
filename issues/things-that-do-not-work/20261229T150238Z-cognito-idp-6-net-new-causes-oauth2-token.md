Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.oauth2-client-credentials-grant-on-a-code-flow-client-rejected cognito-idp.oauth2-client-credentials-scope-outside-the-clients-allowed-scopes-rejected cognito-idp.oauth2-token-endpoint-answers-a-browser-origin-with-cors cognito-idp.admin-only-recovery-password-reset-rejected-while-sign-up-codes-still-deliver cognito-idp.confirm-forgot-password-post-confirmation-malformed-output-rejected cognito-idp.initiate-auth-user-password-auth-without-auth-parameters-rejected cognito-idp.preferred-username-schema-entry-without-a-data-type-is-a-required-string
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.oauth2-client-credentials-grant-on-a-code-flow-client-rejected|run#27|AssertionError|assert (status, body) == (400, {"error": "invalid_grant"}), (
Issue-Key: cognito-idp.oauth2-client-credentials-scope-outside-the-clients-allowed-scopes-rejected|run#27|AssertionError|assert answer == refused, (
Issue-Key: cognito-idp.oauth2-token-endpoint-answers-a-browser-origin-with-cors|run#19|AssertionError|assert granted_cors == ECHOED, (
Issue-Key: cognito-idp.admin-only-recovery-password-reset-rejected-while-sign-up-codes-still-deliver|run#18|AssertionError|assert got == ("NotAuthorizedException",
Issue-Key: cognito-idp.confirm-forgot-password-post-confirmation-malformed-output-rejected|run#47|AssertionError|assert refused == _BAD_OUTPUT, f"ConfirmForgotPassword under a malformed trigger answer gave {refused!r}"
Issue-Key: cognito-idp.initiate-auth-user-password-auth-without-auth-parameters-rejected|run#11|AssertionError|assert omitted == ("InvalidParameterException",
Issue-Key: cognito-idp.preferred-username-schema-entry-without-a-data-type-is-a-required-string|run#10|AssertionError|assert got == ("InvalidParameterException",
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# cognito-idp: 6 net-new causes — /oauth2/token refusals use the wrong OAuth error codes and incomplete CORS headers, and four refusal messages diverge from Cognito's wording

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
Six distinct root causes in the cognito-idp emulator, each grounded in a failing behavioral check of this suite. They are numbered; each must be closed before this issue is submitted. The open issue 20261226T183401Z-cognito-idp-3-net-new-causes-oauth2-token.md covers the token endpoint's missing Content-Type and the userInfo WWW-Authenticate challenge — not the error codes or the CORS headers below.

Cause 1 of 6 — the token endpoint answers client_credentials refusals with the wrong OAuth error code.
AWS: /oauth2/token refuses a client_credentials grant from an app client whose AllowedOAuthFlows does not include it, and a client_credentials request asking for a scope outside the client's AllowedOAuthScopes, with HTTP 400 and the JSON body {"error": "invalid_grant"} in both cases, and issues no token.
Emulator: the first answers HTTP 400 {"error": "unauthorized_client"} and the second HTTP 400 {"error": "invalid_scope"}.
Why: an OAuth client branches on the error code (re-request a narrower scope, re-register the client, stop retrying); the wrong code sends a conforming client down the wrong recovery path.
Fix: the error-code mapping of the /oauth2/token grant and scope checks in the hosted-UI/OAuth2 endpoint handler of the cognito-idp service.
Traces: cognito-idp.oauth2-client-credentials-grant-on-a-code-flow-client-rejected, cognito-idp.oauth2-client-credentials-scope-outside-the-clients-allowed-scopes-rejected.

Cause 2 of 6 — /oauth2/token answers a browser origin with incomplete CORS headers.
AWS: a cross-origin token request — granted or refused — echoes the caller's origin in Access-Control-Allow-Origin, sets Access-Control-Allow-Credentials: true and Vary: Access-Control-Request-Headers; the OPTIONS preflight answers HTTP 200 with those plus Access-Control-Allow-Methods: POST, Access-Control-Allow-Headers echoing the requested headers and Access-Control-Max-Age: 1800.
Emulator: the granted cross-origin answer carries only access-control-allow-origin (the origin is echoed); access-control-allow-credentials and the vary header are missing.
Why: a browser drops a credentialed cross-origin token response that does not carry Allow-Credentials, so a single-page app cannot complete the grant at all, and a cache keyed without Vary serves the wrong response.
Fix: the CORS header set emitted by the /oauth2/token handler (and its preflight) in the hosted-UI endpoint layer.
Traces: cognito-idp.oauth2-token-endpoint-answers-a-browser-origin-with-cors.

Cause 3 of 6 — AdminResetUserPassword under admin_only recovery carries ForgotPassword's message.
AWS: in a pool whose AccountRecoverySetting is admin_only, ForgotPassword is NotAuthorizedException "Contact administrator to reset password." while AdminResetUserPassword is NotAuthorizedException with the distinct fixed message "This userpool does not have password recovery mechanism, the administrator must set a new password."; the user is left CONFIRMED and its existing password still signs in.
Emulator: AdminResetUserPassword answers ('NotAuthorizedException', 'Contact administrator to reset password.') — the end-user message is returned to the administrator call.
Why: an administrator tool shows end-user guidance ("contact administrator") to the administrator, and a client that keys on the message cannot distinguish the two refusals.
Fix: the admin_only branch of the AdminResetUserPassword handler's recovery-setting check.
Traces: cognito-idp.admin-only-recovery-password-reset-rejected-while-sign-up-codes-still-deliver.

Cause 4 of 6 — a malformed PostConfirmation trigger answer is reported as a username mismatch.
AWS: when the trigger returns an unrecognisable payload, ConfirmForgotPassword is refused with InvalidLambdaResponseException and the fixed message "Unrecognizable lambda output".
Emulator: the refusal is InvalidLambdaResponseException with "Invalid user name. User name in Lambda mismatches the actual username." — the wrong diagnosis for a payload that is simply not parseable.
Why: an operator debugging a trigger is pointed at the username instead of the malformed response shape.
Fix: the trigger-response validation branch in the ConfirmForgotPassword handler's PostConfirmation invocation.
Traces: cognito-idp.confirm-forgot-password-post-confirmation-malformed-output-rejected.

Cause 5 of 6 — InitiateAuth does not distinguish a missing AuthParameters map from an empty one.
AWS: InitiateAuth USER_PASSWORD_AUTH with AuthParameters omitted is InvalidParameterException "1 validation error detected: Value at 'authParameters' failed to satisfy constraint: Member must not be null"; with AuthParameters={} it is InvalidParameterException "Missing required parameter auth parameters."; only a map missing a single key names that key.
Emulator: the omitted map answers InvalidParameterException "Missing required parameter USERNAME" — a per-key message for a request where the whole member is absent.
Why: a client validating its request shape is told a key is missing when the container itself was never sent, so the fix it derives is wrong.
Fix: the request-shape validation ahead of per-key checks in the InitiateAuth handler.
Traces: cognito-idp.initiate-auth-user-password-auth-without-auth-parameters-rejected.

Cause 6 of 6 — the required-attribute refusal names the attribute without Cognito's system prefix.
AWS: in a pool whose Schema declares preferred_username Required (stored as a required mutable String when AttributeDataType is omitted), SignUp without it is InvalidParameterException "Attributes did not conform to the schema: aws:cognito:system.preferred_username: The attribute aws:cognito:system.preferred_username is required" — fixed text whose variable part is the prefixed attribute name — and no user is created.
Emulator: the message reads "Attributes did not conform to the schema: preferred_username: The attribute is required", dropping the aws:cognito:system. prefix and shortening the sentence.
Why: a client parsing the message to identify the offending attribute (the prefix distinguishes a system attribute from a custom one) extracts the wrong name.
Fix: the schema-conformance message built by the SignUp handler's required-attribute check.
Traces: cognito-idp.preferred-username-schema-entry-without-a-data-type-is-a-required-string

## Evidence
Cause 1: "a client_credentials grant from the code-flow client answered HTTP 400 {'error': 'unauthorized_client'}, expected 400 invalid_grant and no token"; "the reader asking for the writer's scope answered (400, {'error': 'invalid_scope'}), expected (400, {'error': 'invalid_grant'})".
Cause 2: "the granted cross-origin answer carried CORS headers {'access-control-allow-origin': 'https://app.example.com'}" — expected {'access-control-allow-origin': <origin>, 'access-control-allow-credentials': 'true', 'vary': 'Access-Control-Request-Headers'}.
Cause 3: "AdminResetUserPassword under admin_only answered ('NotAuthorizedException', 'Contact administrator to reset password.')"; expected ('NotAuthorizedException', 'This userpool does not have password recovery mechanism, the administrator must set a new password.').
Cause 4: "ConfirmForgotPassword under a malformed trigger answer gave ('InvalidLambdaResponseException', 'Invalid user name. User name in Lambda mismatches the actual username.')"; expected ('InvalidLambdaResponseException', 'Unrecognizable lambda output').
Cause 5: "USER_PASSWORD_AUTH with no AuthParameters answered ('InvalidParameterException', 'Missing required parameter USERNAME')"; expected ('InvalidParameterException', \"1 validation error detected: Value at 'authParameters' failed to satisfy constraint: Member must not be null\").
Cause 6: "SignUp without the required preferred_username answered ('InvalidParameterException', 'Attributes did not conform to the schema: preferred_username: The attribute is required')"; expected the aws:cognito:system.preferred_username wording.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1: create an app client with AllowedOAuthFlows=['code'] and POST grant_type=client_credentials to /oauth2/token; separately create two client_credentials clients with different resource-server scopes and ask one for the other's scope.
3. Cause 2: POST a client_credentials grant to /oauth2/token with an Origin header, and send the matching OPTIONS preflight; inspect the access-control-* and vary response headers.
4. Cause 3: create a pool with AccountRecoverySetting admin_only and call AdminResetUserPassword for a confirmed user.
5. Cause 4: attach a PostConfirmation trigger returning an unparseable payload and call ConfirmForgotPassword.
6. Cause 5: call InitiateAuth with AuthFlow=USER_PASSWORD_AUTH and no AuthParameters member, then with AuthParameters={}.
7. Cause 6: create a pool with Schema=[{'Name': 'preferred_username', 'Required': True, 'Mutable': True}] and call SignUp with UserAttributes=[].
