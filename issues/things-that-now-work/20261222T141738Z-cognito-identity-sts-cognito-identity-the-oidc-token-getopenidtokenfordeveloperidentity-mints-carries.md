Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role
Issue-Key: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role|run#26|AssertionError|assert claims.get("iss") == f"https://{assumed['Provider']}", (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 6a0433c675c70730f2c543c97e418f4e8e47f93b

# cognito-identity: the OIDC token GetOpenIdTokenForDeveloperIdentity mints carries iss = the emulator's own endpoint (https://<host>:<port>) instead of https://cognito-identity.amazonaws.com

> _Note: this issue was identified against the code base at commit `6a0433c675c70730f2c543c97e418f4e8e47f93b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdTokenForDeveloperIdentity

## Description
One net-new root cause in cognito-identity's developer-authenticated-identity token minting.

Cause 1 of 1: the `iss` claim of the OIDC token returned by GetOpenIdTokenForDeveloperIdentity is built from the endpoint the emulator is reached on rather than from Cognito Identity's fixed federated-provider name.

AWS: GetOpenIdTokenForDeveloperIdentity returns {IdentityId, Token}, where Token is an OIDCToken (Smithy: com.amazonaws.cognitoidentity#GetOpenIdTokenForDeveloperIdentity, output member Token -> OIDCToken, @sensitive; the model declares no claim structure, so the claim set is recorded behavior only). The compact JWT it returns is issued by the Cognito Identity federated provider, so its `iss` claim is the constant `https://cognito-identity.amazonaws.com` — the same provider string STS reports back in AssumeRoleWithWebIdentity's `Provider` output member, and the same string that appears as the `Principal.Federated` value and the `cognito-identity.amazonaws.com:aud` / `:amr` condition-key prefix of the role trust policy that accepts the token. The claim's whole value is fixed text; nothing in it is derived from the request, the pool or the serving host.

Emulator: the minted token's `iss` claim is `https://<serving host>:<serving port>` — in the replay `https://127.0.0.1:42403`, i.e. the address:port the emulator is listening on. The identity-bearing claims around it are correct (aud = the identity pool id, sub = the IdentityId, amr contains "authenticated"), and STS's AssumeRoleWithWebIdentity correctly answers Provider = `cognito-identity.amazonaws.com`, so the token and the STS response disagree about who issued the token. The specific host and port are per-environment values and are not the requirement; the defect is that `iss` is derived from the serving endpoint at all instead of being the constant provider name.

Why: a relying party that verifies a Cognito OpenID token checks its issuer against `https://cognito-identity.amazonaws.com` (and discovers signing keys by resolving the OIDC discovery document under `iss`); with the emulator's bind address in that claim, every such verification fails and no key material can be discovered. A client that correlates the token it holds with the `Provider` STS returned sees two different issuers for the same federation, and any code that routes on the issuer (multi-provider identity brokers, token caches keyed by issuer) mis-routes or refuses the token.

Fix: the token-claims construction in the GetOpenIdTokenForDeveloperIdentity handler — and in GetOpenIdToken, which mints the same token class — must set `iss` to the constant Cognito Identity provider URL rather than reading the request's Host header or the server's bind address. Neighbouring open issue 20261125T095227Z-cognito-identity-cognito-idp-the-id-token-admininitiateauth.md records the same endpoint-derived `iss` defect for cognito-idp's AdminInitiateAuth ID token, and 20261217T030716Z-cognito-identity-7-net-new-developer-identity-root.md covers other claims of this very token (PrincipalTags, amr), but neither carries this check id and the replay does not mark this check owned.

Traces: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role.

## Evidence
Replay of simparity-behavioral-aws-v1, check cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role (cognito-identity__sts 13/14):

  AssertionError: STS provider 'cognito-identity.amazonaws.com' does not match token issuer 'https://127.0.0.1:42403'

raised at check line 143: `assert claims.get("iss") == f"https://{assumed['Provider']}"`.

The check creates an identity pool with a DeveloperProviderName, mints a token with GetOpenIdTokenForDeveloperIdentity, base64url-decodes the JWT payload and compares its `iss` claim with `https://` + the `Provider` member STS returned from AssumeRoleWithWebIdentity.

Expected: claims["iss"] == "https://cognito-identity.amazonaws.com" (fixed text; equal to "https://" + the STS AssumeRoleWithWebIdentity Provider value).
Actual:   claims["iss"] == "https://127.0.0.1:42403" — the emulator's own listening host:port (per-run value; the requirement is that no part of `iss` comes from the serving endpoint).

Everything else in the same check passed: the unsigned request was refused MissingAuthenticationTokenException/"Missing Authentication Token", the token's aud/sub/amr matched the pool id, the IdentityId and "authenticated", STS returned SubjectFromWebIdentityToken = the IdentityId, Audience = the pool id and Provider = "cognito-identity.amazonaws.com", and the vended session signed as the assumed role user.

Smithy (com.amazonaws.cognitoidentity): GetOpenIdTokenForDeveloperIdentity{IdentityPoolId required (1..55, ^[\w-]+:[0-9a-f-]+$), IdentityId (1..55), Logins required (LoginsMap 0..10), PrincipalTags (0..50), TokenDuration 1..86400} -> {IdentityId, Token: OIDCToken @sensitive}; errors DeveloperUserAlreadyRegisteredException 400, InvalidParameterException 400, NotAuthorizedException 403, ResourceConflictException 409, ResourceNotFoundException 404, TooManyRequestsException 429. The token's claim set, including `iss`, is recorded behavior only.

## Steps to Reproduce
1. CreateIdentityPool with AllowUnauthenticatedIdentities=false and a DeveloperProviderName (e.g. login.example-dev).
2. CreateRole with a trust policy whose Principal.Federated is cognito-identity.amazonaws.com, Action sts:AssumeRoleWithWebIdentity, and conditions on cognito-identity.amazonaws.com:aud = the pool id and cognito-identity.amazonaws.com:amr containing "authenticated".
3. Call GetOpenIdTokenForDeveloperIdentity with IdentityPoolId = the pool and Logins = {<developer provider name>: <some user id>}.
4. Base64url-decode the second segment of the returned Token and read its `iss` claim.
5. Call sts:AssumeRoleWithWebIdentity with that token and the role ARN, and read the `Provider` member of the response.
6. Observe iss == "https://127.0.0.1:<port>" (the emulator's serving endpoint) while Provider == "cognito-identity.amazonaws.com"; AWS returns iss == "https://cognito-identity.amazonaws.com", so the two agree.
(check id: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role)
