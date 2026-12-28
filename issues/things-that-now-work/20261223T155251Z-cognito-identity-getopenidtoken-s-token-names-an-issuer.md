Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks|run#13|PublishedUrlRejected|discovery = _get_json(ctx, ctx.endpoint_url(issuer) + "/.well-known/openid-configuration")
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 674f05cf7a1c1d62a5e359175552ea5022173540

# cognito-identity: GetOpenIdToken's token names an issuer the emulator does not serve, and no OIDC discovery document or JWKS is published under it

> _Note: this issue was identified against the code base at commit `674f05cf7a1c1d62a5e359175552ea5022173540`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdToken

## Description
One net-new root cause in cognito-identity's OpenID token minting: the issuer the minted token advertises is not an address the emulator answers on, and the emulator publishes no OIDC metadata under it, so the token's RS512 signature can never be verified against the issuer's keys.

Cause 1 of 1: GetOpenIdToken mints a compact JWS whose `iss` claim is the Cognito Identity federated-provider URL, but the emulator serves nothing at that issuer — neither `<iss>/.well-known/openid-configuration` nor the `jwks_uri` that document must name — and the host it announces is not one of the emulator's own hosts, so a relying party that resolves the issuer leaves the emulator entirely. Failing check: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks.

AWS: GetOpenIdToken returns {IdentityId, Token}, Token targeting OIDCToken and marked @sensitive (Smithy: com.amazonaws.cognitoidentity#GetOpenIdToken, input IdentityId required @length 1..55 @pattern ^[\w-]+:[0-9a-f-]+$ and Logins LoginsMap 0..10; errors ExternalServiceException 400, InvalidParameterException 400, NotAuthorizedException 403, ResourceConflictException 409, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500). The model declares no claim structure, so the claim set and the issuer's published metadata are recorded behavior only: the token is a compact JWS signed RS512 with a `kid` header, carrying aud = the identity pool id, sub = the IdentityId and amr containing "unauthenticated" for a guest identity, and an `iss` claim over https. AWS's Cognito Identity issuer resolves: an OIDC discovery document is served at `<iss>/.well-known/openid-configuration` whose `issuer` member equals the token's `iss` claim verbatim and whose `jwks_uri` member points at a JWKS, and that JWKS contains a key with `kty` RSA and the `kid` of the token's header, against which the RS512 signature of `<header>.<payload>` verifies (and fails to verify once any claim is altered). An emulator must therefore announce an issuer it itself serves and publish those two documents under it; the specific host and port are per-environment values and are not the requirement.

Emulator: the `iss` claim is `https://cognito-identity.amazonaws.com` — a host the emulator does not serve and is not reached on. Resolving the issuer from inside the replay is refused outright: `simparity.published.PublishedUrlRejected: endpoint_url was given https://cognito-identity.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The claims that precede the resolution all matched (header alg RS512 with a kid present, aud = pool id, sub = IdentityId, amr containing "unauthenticated", iss scheme https), so the single divergence is that the announced issuer is not served and carries no discovery document or JWKS: there is no `/.well-known/openid-configuration` and no published key set, so the token's `kid` cannot be resolved to a key and the signature cannot be checked at all.

Why: a client that trusts a Cognito OpenID token verifies it exactly as the check does — read `iss`, fetch the discovery document under it, fetch `jwks_uri`, find the key whose `kid` matches the token header, verify RS512, and re-verify that a tampered payload does NOT verify. Against the emulator every one of those steps fails at the first fetch: the issuer host either does not resolve or is an address outside the emulator, so no key material is discoverable, no signature can be validated, and a tampered token cannot be distinguished from a genuine one. OIDC relying parties, API-gateway JWT authorizers and identity brokers configured against the pool's issuer all break, and any library that caches JWKS per issuer silently points at the real AWS endpoint or at nothing.

Fix: belongs in the cognito-identity token-minting handler for GetOpenIdToken (and GetOpenIdTokenForDeveloperIdentity, which mints the same token class) plus the emulator's published-endpoint/listener wiring: the `iss` claim must name an address the emulator actually answers on (its own host, or a per-resource listener registered for the issuer name), and that address must serve an OIDC discovery document whose `issuer` member equals the `iss` claim and whose `jwks_uri` resolves to a JWKS containing the RSA key whose `kid` is in the token header and whose public modulus/exponent verify the token's RS512 signature. Note that open issue 20261222T141738Z-cognito-identity-sts-cognito-identity-the-oidc-token-getopenidtokenfordeveloperidentity-mints-carries.md asks for the constant provider `iss`; neither it nor that constant covers this cause — the two must be reconciled so that whatever issuer is announced is one the emulator serves metadata under, and neither issue carries this check id. Open issue 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md records the analogous unserved-domain/openid-configuration gap for cognito-idp, a different service.

Traces: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks.

## Evidence
Replay of simparity-behavioral-aws-v1, check cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks (service cognito-identity, 315/331):

  File "context.py", line 740, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_url was given https://cognito-identity.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:40767/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

The failure is raised at check line 3537 of the replayed source, `discovery = _get_json(ctx, ctx.endpoint_url(issuer) + "/.well-known/openid-configuration")`, i.e. on the first attempt to resolve the issuer the emulator itself put in the token.

Expected (AWS): the token's `iss` is an https issuer that serves an OIDC discovery document at `<iss>/.well-known/openid-configuration`; that document's `issuer` member equals the token's `iss` claim; its `jwks_uri` serves a JWKS containing a key with `kty` == "RSA" and `kid` == the token header's `kid`; the RS512 PKCS#1 v1.5 signature over `<header>.<payload>` verifies under that key, and does not verify once the `sub` claim is replaced.
Actual (emulator): `iss` == "https://cognito-identity.amazonaws.com", a host the emulator neither serves nor is reached on (the per-run bind address in the refusal message, 127.0.0.1:40767, is an environment value, not the requirement). No discovery document and no JWKS are published for the issuer, so the `kid` resolves to no key and the signature is unverifiable.

Everything the check asserted before that point passed: GetOpenIdToken answered for the identity it was asked about, the token header carried alg == "RS512" and a non-empty `kid`, the claims carried aud == the identity pool id, sub == the IdentityId and amr containing "unauthenticated", and `iss` used the https scheme.

Smithy (com.amazonaws.cognitoidentity#GetOpenIdToken): input {IdentityId required @length 1..55 @pattern ^[\w-]+:[0-9a-f-]+$, Logins LoginsMap @length 0..10} -> output {IdentityId, Token: OIDCToken @sensitive}; errors ExternalServiceException 400, InvalidParameterException 400, NotAuthorizedException 403, ResourceConflictException 409, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500. The claim set and the issuer's published metadata are recorded behavior only.

## Steps to Reproduce
1. CreateIdentityPool with AllowUnauthenticatedIdentities=true, AllowClassicFlow=true and IdentityPoolTags={"sim2real": "openid-token"}.
2. GetId against that pool to obtain a guest IdentityId.
3. GetOpenIdToken with that IdentityId; split the returned Token on '.' and base64url-decode the header and payload.
4. Observe header alg == "RS512" with a `kid`, and claims aud == the pool id, sub == the IdentityId, amr containing "unauthenticated" (all correct), and read the `iss` claim.
5. Try to fetch `<iss>/.well-known/openid-configuration` as a customer of the emulator. Observe that `iss` is https://cognito-identity.amazonaws.com — not an address the emulator serves — so the fetch is refused/unroutable (the harness raises PublishedUrlRejected: "its host is not one of the emulator's own hosts"); no discovery document and no JWKS are published under the issuer.
6. Against AWS, that fetch returns a discovery document whose `issuer` equals the token's `iss` and whose `jwks_uri` serves a JWKS holding the RSA key for the token's `kid`, under which the RS512 signature over `<header>.<payload>` verifies and a token with an altered `sub` does not.
(check id: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks)
