Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__cognito-idp.get-id-with-a-user-pool-access-token-rejected
Issue-Key: cognito-identity__cognito-idp.get-id-with-a-user-pool-access-token-rejected|run#19|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 483bb73379c9231ed28f439219ba0a8d98f8d2c7

# cognito-identity__cognito-idp: GetId's refusal of a user-pool ACCESS token in Logins uses the not-an-OIDC-token message instead of AWS's missing-claim message

> _Note: this issue was identified against the code base at commit `483bb73379c9231ed28f439219ba0a8d98f8d2c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetId

## Description
One net-new root cause in how GetId words its refusal of a user-pool access token presented as the Logins value for a `cognito-idp.<region>.amazonaws.com/<poolId>` provider. The open issue 20261216T215422Z-cognito-identity-cognito-idp-getid-accepts-logins-it.md describes GetId ACCEPTING that token (200 + IdentityId); that is no longer what the replay shows — GetId now refuses, so this is a distinct, net-new cause about the refusal's wording, not a restatement of that issue.

Cause 1 of 1: the access-token refusal carries the wrong error message.
AWS: Smithy (com.amazonaws.cognitoidentity) models GetId error NotAuthorizedException with httpError 403; the model does not state refusal text, so the message is recorded behavior only. AWS classifies this refusal by the claim the presented JWT lacks: a user-pool ACCESS token parses as a well-formed OIDC JWT but carries no `aud` claim (it names its app client in `client_id`), so GetId answers NotAuthorizedException with `Invalid login token. Missing a required claim: aud`. Fixed text: `Invalid login token. Missing a required claim: ` — the trailing token is a VALUE, the name of the required claim the submitted JWT is missing (here `aud`), taken from the request's token, not a literal of one run.
Emulator: GetId refuses with the right code, NotAuthorizedException, but the message `Invalid login token. Not a valid OpenId Connect identity token.` — AWS's wording for a Logins value that is not an OIDC token at all, which this token is not: it is a valid OIDC JWT that is merely missing a claim.
Why: a client that branches on the refusal text — or a developer reading it — is told the token is not an OIDC identity token, when the real fault is that an access token was passed where an ID token belongs. The missing-claim message names the actual defect (`aud`) and is what lets a caller correct the call; the emulator's text sends them to look for a malformed/garbled token instead. Any test asserting AWS's refusal text fails against the emulator.
Fix: the GetId handler's Logins validation for cognito-idp providers — the branch that rejects a non-ID token must classify by the missing required claim and emit the missing-claim message with the claim name interpolated, rather than falling through to the generic not-an-OIDC-token text.
Traces: cognito-identity__cognito-idp.get-id-with-a-user-pool-access-token-rejected.

## Evidence
Check cognito-identity__cognito-idp.get-id-with-a-user-pool-access-token-rejected, assertion at line 110:
  assert got == ("NotAuthorizedException", "Invalid login token. Missing a required claim: aud")
Actual (code, message) from the emulator:
  ('NotAuthorizedException', 'Invalid login token. Not a valid OpenId Connect identity token.')
The error code (NotAuthorizedException) and the fact of refusal match AWS; only the message diverges. The check's own control legs pass: GetUser accepts the same access token for the user pool itself, and the ID token of the same sign-in yields exactly one identity listing [cognito-idp.<region>.amazonaws.com/<poolId>].

## Steps to Reproduce
1. CreateUserPool, then CreateUserPoolClient with ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH] and GenerateSecret=false.
2. CreateIdentityPool with AllowUnauthenticatedIdentities=false and CognitoIdentityProviders=[{ProviderName: 'cognito-idp.<region>.amazonaws.com/<poolId>', ClientId: <clientId>}].
3. AdminCreateUser + AdminSetUserPassword(Permanent=true), then AdminInitiateAuth with ADMIN_USER_PASSWORD_AUTH to obtain AuthenticationResult.
4. Call GetId(IdentityPoolId=<identityPool>, Logins={'cognito-idp.<region>.amazonaws.com/<poolId>': AuthenticationResult.AccessToken}).
5. Observe NotAuthorizedException with message 'Invalid login token. Not a valid OpenId Connect identity token.' where AWS answers 'Invalid login token. Missing a required claim: aud'.
