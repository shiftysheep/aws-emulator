Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__cognito-idp__iam.user-pool-access-token-rejected-where-its-id-token-vends-the-authenticated-role
Issue-Key: cognito-identity__cognito-idp__iam.user-pool-access-token-rejected-where-its-id-token-vends-the-authenticated-role|run#27|AssertionError|assert refused == _ACCESS_TOKEN_REFUSAL, f"GetId with the access token gave {refused!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 483bb73379c9231ed28f439219ba0a8d98f8d2c7

# cognito-identity__cognito-idp__iam: GetId/GetCredentialsForIdentity refuse a user-pool ACCESS token with the not-an-OIDC-token message instead of AWS's missing-claim message

> _Note: this issue was identified against the code base at commit `483bb73379c9231ed28f439219ba0a8d98f8d2c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetId

## Description
REOPENS 20261216T215422Z-cognito-identity-cognito-idp-iam-getid-accepts-a.md: its fix left the call refused. That fixed issue claimed GetId would stop accepting a user-pool access token where only the pool's ID token vends the authenticated role. GetId now does refuse the access token, but with the wrong refusal message, so the check it was filed from still fails. This is the residue of that fix, not a new defect.

Cause 1 of 1: the access-token refusal of GetId (and of GetCredentialsForIdentity on the same path) carries the wrong error message.
AWS: Smithy (com.amazonaws.cognitoidentity) models NotAuthorizedException on both GetId and GetCredentialsForIdentity with httpError 403; the model states no refusal text, so the message is recorded behavior only. A user-pool ACCESS token is a well-formed OIDC JWT that carries token_use=access and no `aud` claim (it names its app client in `client_id`), so AWS refuses it in Logins with NotAuthorizedException and the message `Invalid login token. Missing a required claim: aud`. Fixed text: `Invalid login token. Missing a required claim: `; the trailing token is a VALUE — the name of the required claim absent from the submitted JWT (`aud` for an access token) — read from the request's token and not a constant of one recording.
Emulator: both GetId and GetCredentialsForIdentity refuse with the correct code NotAuthorizedException but the message `Invalid login token. Not a valid OpenId Connect identity token.`, which is AWS's wording for a Logins value that is not an OIDC token at all.
Why: the refusal no longer identifies why the token was rejected. A caller that passed an access token where an ID token belongs is told its token is not an OIDC identity token, so it looks for a malformed or truncated token rather than the wrong token class; the distinction between the two token classes of one sign-in — the whole point of this path — is not communicated. Clients and tests that match AWS's refusal text diverge.
Fix: the shared Logins validation behind the GetId and GetCredentialsForIdentity handlers for cognito-idp providers — classify the rejection by the missing required claim and emit the missing-claim message with that claim name interpolated, instead of the generic not-an-OIDC-token text.
Traces: cognito-identity__cognito-idp__iam.user-pool-access-token-rejected-where-its-id-token-vends-the-authenticated-role.

## Evidence
Check cognito-identity__cognito-idp__iam.user-pool-access-token-rejected-where-its-id-token-vends-the-authenticated-role, assertion at line 174:
  assert refused == ("NotAuthorizedException", "Invalid login token. Missing a required claim: aud")
Actual (code, message) from the emulator:
  ('NotAuthorizedException', 'Invalid login token. Not a valid OpenId Connect identity token.')
The check first proves the token classes differ (id_claims.token_use == 'id' with aud == <clientId>; access_claims.token_use == 'access' with no aud, same iss), so the request genuinely presents a valid OIDC JWT missing only `aud`. The code and the 403 refusal match AWS; only the message diverges. The check asserts the same (code, message) pair again for GetCredentialsForIdentity with the access token, so the same wording defect blocks that leg too.

## Steps to Reproduce
1. CreateUserPool + CreateUserPoolClient with ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH]; AdminCreateUser, AdminSetUserPassword(Permanent=true), AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) to get IdToken and AccessToken.
2. CreateIdentityPool with AllowUnauthenticatedIdentities=false and CognitoIdentityProviders=[{ProviderName: <iss host/path of the tokens>, ClientId: <clientId>}].
3. CreateRole trusting Federated cognito-identity.amazonaws.com with StringEquals cognito-identity.amazonaws.com:aud = <identityPoolId> and ForAnyValue:StringLike amr = authenticated; SetIdentityPoolRoles(Roles={'authenticated': <roleArn>}).
4. Call GetId(IdentityPoolId=<pool>, AccountId=<account>, Logins={<provider>: <AccessToken>}) — observe NotAuthorizedException 'Invalid login token. Not a valid OpenId Connect identity token.' where AWS answers 'Invalid login token. Missing a required claim: aud'.
5. Obtain an identity with the IdToken, then call GetCredentialsForIdentity(IdentityId=..., Logins={<provider>: <AccessToken>}) — observe the same wrong message.
