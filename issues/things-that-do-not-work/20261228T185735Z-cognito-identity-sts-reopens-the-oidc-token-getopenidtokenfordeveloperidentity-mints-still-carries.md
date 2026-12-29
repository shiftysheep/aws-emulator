Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role
Issue-Key: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role|run#26|AssertionError|assert claims.get("iss") == f"https://{assumed['Provider']}", (
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 4e0169dbcbac84ac0342c23f1c71c097d03aa6bd

# REOPENS: the OIDC token GetOpenIdTokenForDeveloperIdentity mints still carries iss = the emulator's own serving authority (https://<host>:<port>) instead of the constant https://cognito-identity.amazonaws.com

> _Note: this issue was identified against the code base at commit `4e0169dbcbac84ac0342c23f1c71c097d03aa6bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdTokenForDeveloperIdentity

## Description
REOPENS 20261227T105455Z-cognito-identity-sts-cognito-identity-the-oidc-token-minted-by-getopenidtokenfordeveloperidentity.md (and, before it, 20261222T141738Z-cognito-identity-sts-cognito-identity-the-oidc-token-getopenidtokenfordeveloperidentity-mints-carries.md): both are marked fixed and both claimed to make GetOpenIdTokenForDeveloperIdentity stamp the constant Cognito Identity issuer into the minted token, but the replay still shows the serving endpoint in the `iss` claim. This is not described as a new defect — it is the same cause, still open after those fixes.

Cause 1 of 1: the `iss` claim of the OIDC token GetOpenIdTokenForDeveloperIdentity returns is derived from the authority the emulator is reached on, not from Cognito Identity's fixed federated-provider identity.
Failing check: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role

AWS: Smithy (com.amazonaws.cognitoidentity): GetOpenIdTokenForDeveloperIdentity{IdentityPoolId required @length 1..55 @pattern ^[\w-]+:[0-9a-f-]+$, IdentityId @length 1..55, Logins required (LoginsMap @length 0..10), PrincipalTags @length 0..50, TokenDuration @range 1..86400} -> GetOpenIdTokenForDeveloperIdentityResponse{IdentityId, Token -> OIDCToken @sensitive}; errors DeveloperUserAlreadyRegisteredException 400, InvalidParameterException 400, NotAuthorizedException 403, ResourceConflictException 409, ResourceNotFoundException 404, TooManyRequestsException 429. The model types Token as an opaque @sensitive string and declares no claim structure, so the claim contract is recorded behavior only: the recording shows a 3-segment compact JWS whose payload `iss` is the Cognito Identity federated-provider URL — the fixed text "https://cognito-identity.amazonaws.com", with no path, query or fragment and nothing derived from the request, the pool or the serving host. That is the same provider string STS reports back as AssumeRoleWithWebIdentity's `Provider` output member, and the same string that appears as the trust policy's Principal.Federated value and as the `cognito-identity.amazonaws.com:aud` / `:amr` condition-key prefix, which is exactly why issuer and Provider must agree. GetOpenIdToken mints the same token class and carries the same issuer.

Emulator: the payload's `iss` is the bare listener authority the client dialed — observed `https://127.0.0.1:41419` in this replay (the host and port are per-run values and are NOT part of the requirement; the defect is that any part of `iss` comes from the serving endpoint, and that the first host label is an IP literal rather than the `cognito-identity` service label). Everything else in the token and the federation is right: aud = the identity pool id, sub = the IdentityId, amr contains "authenticated", and STS answers SubjectFromWebIdentityToken = the IdentityId, Audience = the pool id and Provider = "cognito-identity.amazonaws.com" — so the token and the STS response disagree about who issued the token.

Why: a relying party that verifies a Cognito OpenID token checks `iss` against https://cognito-identity.amazonaws.com and discovers signing keys by resolving the OIDC discovery document under that issuer; with the emulator's bind address in the claim, every such verification fails and no key material can be discovered. A client that correlates the token it holds with the `Provider` STS returned sees two different issuers for one federation, and anything that routes or caches on the issuer (multi-provider identity brokers, token caches keyed by issuer) mis-routes or refuses the token. Federation through a `cognito-identity.amazonaws.com` Federated trust principal cannot be modelled faithfully.

Fix: the OIDC token claim construction shared by the GetOpenIdTokenForDeveloperIdentity and GetOpenIdToken handlers in the cognito-identity service — it must emit the fixed service issuer rather than reading the inbound request's Host/authority or the server's bind address. Note that the sibling open issue 20261222T153306Z-cognito-identity-2-net-new-root-causes-oidc.md records the same endpoint-derived `iss` for the cognito-identity-only checks; it does not carry this check's replay key, which is why this check is filed here.

Traces: cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role.

## Evidence
Replay of simparity-behavioral-aws-v1, check cognito-identity__sts.developer-token-unsigned-request-refused-signed-token-assumes-role (service pass rate cognito-identity__sts 13/14, verdict: mismatch):

  File "check_cognito_identity__sts_developer_token_unsigned_request_refused_signed_token_assumes_role.py", line 143, in run
    assert claims.get("iss") == f"https://{assumed['Provider']}", (
  AssertionError: STS provider 'cognito-identity.amazonaws.com' does not match token issuer 'https://127.0.0.1:41419'

Expected: claims["iss"] == "https://cognito-identity.amazonaws.com" — entirely fixed text, equal to "https://" + the `Provider` member STS returned from AssumeRoleWithWebIdentity; no path/query/fragment, no host label taken from the serving endpoint or the region.
Actual:   claims["iss"] == "https://127.0.0.1:41419" — the emulator's own listening host:port. The 127.0.0.1 and 41419 are per-run values that fill nothing in the template; the divergence is that the authority is the inbound request's own rather than the constant provider name.

All other assertions in the same check passed: the unsigned GetOpenIdTokenForDeveloperIdentity was refused MissingAuthenticationTokenException / "Missing Authentication Token", LookupDeveloperIdentity answered NotAuthorizedException / "You do not have access to this identity" for the unlinked user, the minted token's aud/sub/amr matched the pool id, the IdentityId and "authenticated", and STS returned SubjectFromWebIdentityToken = the IdentityId, Audience = the pool id and Provider = "cognito-identity.amazonaws.com".

Prior fixed issues that claimed this cause and left it diverging: 20261227T105455Z-cognito-identity-sts-cognito-identity-the-oidc-token-minted-by-getopenidtokenfordeveloperidentity.md and 20261222T141738Z-cognito-identity-sts-cognito-identity-the-oidc-token-getopenidtokenfordeveloperidentity-mints-carries.md (the latter carries this very check id in its Issue-Trace-Ids).

## Steps to Reproduce
1. CreateIdentityPool with AllowUnauthenticatedIdentities=false and a DeveloperProviderName (e.g. login.<unique>).
2. CreateRole with a trust policy whose Principal.Federated is cognito-identity.amazonaws.com, Action sts:AssumeRoleWithWebIdentity, and conditions StringEquals {cognito-identity.amazonaws.com:aud: <pool id>} and ForAnyValue:StringLike {cognito-identity.amazonaws.com:amr: authenticated}.
3. Call GetOpenIdTokenForDeveloperIdentity with IdentityPoolId = that pool and Logins = {<developer provider name>: <user id>}.
4. Base64url-decode the second segment of the returned Token and read the `iss` claim.
5. Call sts:AssumeRoleWithWebIdentity with that token and the role ARN and read the response's `Provider` member.
6. Observe iss == "https://<emulator host>:<port>" while Provider == "cognito-identity.amazonaws.com"; AWS returns iss == "https://cognito-identity.amazonaws.com", so "https://" + Provider equals iss.
