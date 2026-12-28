Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role
Issue-Key: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role|run#26|AssertionError|assert claims.get("iss") == f"https://{assumed['Provider']}", (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: e40f87bab851e92a6cad911eb654bbd688c48bf0

# cognito-identity: the OIDC token minted by GetOpenIdTokenForDeveloperIdentity carries iss = the emulator's own serving endpoint instead of the constant https://cognito-identity.amazonaws.com

> _Note: this issue was identified against the code base at commit `e40f87bab851e92a6cad911eb654bbd688c48bf0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdTokenForDeveloperIdentity

## Description
One net-new root cause in cognito-identity's developer-authenticated token minting, reached through the GetOpenIdTokenForDeveloperIdentity -> sts:AssumeRoleWithWebIdentity federation path.

Cause 1 of 1: the `iss` claim of the compact JWT returned by GetOpenIdTokenForDeveloperIdentity is built from the host:port the emulator is being reached on, instead of from Cognito Identity's fixed federated-provider identity.
Failing check ids: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role

AWS: Smithy (com.amazonaws.cognitoidentity): GetOpenIdTokenForDeveloperIdentity{IdentityPoolId required @length 1..55 @pattern ^[\w-]+:[0-9a-f-]+$, IdentityId @length 1..55, Logins required (LoginsMap @length 0..10), PrincipalTags @length 0..50, TokenDuration @range 1..86400} -> GetOpenIdTokenForDeveloperIdentityResponse{IdentityId, Token -> OIDCToken @sensitive}; errors DeveloperUserAlreadyRegisteredException 400, InvalidParameterException 400, NotAuthorizedException 403, ResourceConflictException 409, ResourceNotFoundException 404, TooManyRequestsException 429. The model types Token as an opaque @sensitive string and declares no claim structure, so the claim contract is recorded behavior only: the token is issued by the Cognito Identity federated provider, so its `iss` claim is the constant text `https://cognito-identity.amazonaws.com` — the very same provider string that STS echoes back as the `Provider` output member of AssumeRoleWithWebIdentity, that appears as `Principal.Federated` in the accepting role trust policy, and that prefixes the `cognito-identity.amazonaws.com:aud` / `:amr` condition keys. The whole value is fixed text; no part of it is derived from the request, the identity pool, the region or the serving host.

Emulator: the payload's `iss` is the bare authority the client dialled — `https://<host>:<port>` (the replay observed `https://127.0.0.1:39585`; the host and port are per-run values and are NOT part of the requirement — the defect is that `iss` is derived from the serving endpoint at all). The rest of the token is correct: aud = the identity pool id, sub = the returned IdentityId, amr contains "authenticated", and STS correctly answers SubjectFromWebIdentityToken = the IdentityId, Audience = the pool id and Provider = `cognito-identity.amazonaws.com`. So the token and the STS response disagree about who issued the token.

Why: a relying party verifies a Cognito OpenID token by checking `iss` against `https://cognito-identity.amazonaws.com` and by resolving the OIDC discovery document under that issuer to find signing keys. With the emulator's bind address in the claim, every such verification fails and no key material can be discovered; a client that correlates the token it holds against STS's `Provider` sees two different issuers for one federation, and any broker or token cache that routes on issuer mis-routes or refuses the token. The token also stops being portable: it encodes the caller's dial address.

Fix: the OIDC token claim construction behind the GetOpenIdTokenForDeveloperIdentity handler (shared with GetOpenIdToken, which mints the same token class) must set `iss` from the service's fixed Cognito Identity provider identity rather than from the inbound request's Host header / the server's bind address.

Traces: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role.

Related open issues (the replay did NOT mark this check owned by any of them, so it is filed here; a fixer should fold this into them if it is already closing them): 20261222T141738Z-cognito-identity-sts-cognito-identity-the-oidc-token-getopenidtokenfordeveloperidentity-mints-carries.md records this same check id and symptom, and 20261222T153306Z-cognito-identity-2-net-new-root-causes-oidc.md records the same endpoint-derived `iss` defect from the cognito-identity-only checks; 20261125T095227Z-cognito-identity-cognito-idp-the-id-token-admininitiateauth.md and 20261224T170155Z-cognito-identity-the-id-token-minted-for-a--r2.md record the sibling defect in cognito-idp ID tokens.

## Evidence
Replay of simparity-behavioral-aws-v1, service heading cognito-identity__sts (13/14 passed), check developer-token-unsigned-request-refused-signed-token-assumes-role:

  File "check_cognito_identity__sts_developer_token_unsigned_request_refused_signed_token_assumes_role.py", line 143, in run
    assert claims.get("iss") == f"https://{assumed['Provider']}", (
  AssertionError: STS provider 'cognito-identity.amazonaws.com' does not match token issuer 'https://127.0.0.1:39585'

Expected: claims["iss"] == "https://cognito-identity.amazonaws.com" — fixed text, equal to "https://" + the Provider member STS returned from AssumeRoleWithWebIdentity.
Actual:   claims["iss"] == "https://127.0.0.1:39585" — the emulator's own listening host:port. The host and port are per-run values; the requirement being violated is that no part of `iss` comes from the serving endpoint and that its text is the constant provider URL.

Everything else in the same check passed, which localises the defect to the `iss` claim alone:
  - the unsigned GetOpenIdTokenForDeveloperIdentity was refused with MissingAuthenticationTokenException / "Missing Authentication Token";
  - LookupDeveloperIdentity for the unlinked user answered NotAuthorizedException / "You do not have access to this identity";
  - the minted token's aud == the identity pool id, sub == the returned IdentityId, and amr contained "authenticated";
  - STS returned SubjectFromWebIdentityToken == the IdentityId, Audience == the pool id and Provider == "cognito-identity.amazonaws.com".

## Steps to Reproduce
1. CreateIdentityPool with AllowUnauthenticatedIdentities=false and a DeveloperProviderName (e.g. login.example-dev).
2. CreateRole with a trust policy whose Principal.Federated is cognito-identity.amazonaws.com, Action sts:AssumeRoleWithWebIdentity, Condition StringEquals cognito-identity.amazonaws.com:aud = the pool id and ForAnyValue:StringLike cognito-identity.amazonaws.com:amr = authenticated.
3. Call GetOpenIdTokenForDeveloperIdentity(IdentityPoolId=<pool>, Logins={<developerProviderName>: <user id>}).
4. Base64url-decode the second segment of the returned Token and read its `iss` claim.
5. Call sts:AssumeRoleWithWebIdentity with that token and the role ARN and read the response's `Provider` member.
6. Observe iss == "https://<emulator host>:<port>" while Provider == "cognito-identity.amazonaws.com". On AWS iss == "https://cognito-identity.amazonaws.com", so the two agree.
