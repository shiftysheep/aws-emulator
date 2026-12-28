Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks|run#13|PublishedUrlRejected|discovery = _get_json(ctx, ctx.endpoint_url(issuer) + "/.well-known/openid-configuration")
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: a9c2f4f95c437fd63e428e52e52e346d7e7660c7

# cognito-identity GetOpenIdToken: the minted token's iss claim names cognito-identity.amazonaws.com, an address the emulator does not serve, so its OIDC discovery document and JWKS are unreachable and the RS512 signature cannot be verified

> _Note: this issue was identified against the code base at commit `a9c2f4f95c437fd63e428e52e52e346d7e7660c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdToken

## Description
One root cause.

Cause 1 of 1: the OpenID token GetOpenIdToken mints carries an `iss` claim pointing at the real AWS issuer host instead of the host the emulator is reached on, and that issuer's OpenID discovery document / JWKS are therefore not retrievable from the emulator, so no relying party can verify the token's signature. Failing check: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks.

AWS: GetOpenIdToken (Smithy: GetOpenIdTokenInput.IdentityId @required, @length 1..55, @pattern ^[\w-]+:[0-9a-f-]+$; output GetOpenIdTokenResponse{IdentityId, Token:OIDCToken @sensitive}; errors ExternalServiceException/InvalidParameterException 400, NotAuthorizedException 403, ResourceConflictException 409, ResourceNotFoundException 404, TooManyRequestsException 429, InternalErrorException 500) returns a compact JWS for the identity. Real AWS signs it RS512 with a `kid` header, sets `aud` to the identity pool id, `sub` to the IdentityId and `amr` to the login classes ("unauthenticated" for an unauthenticated identity), and — this is the part that matters here — publishes, at the authority named by the token's own `iss` claim, an OpenID discovery document at `<iss>/.well-known/openid-configuration` whose `issuer` equals that `iss` and whose `jwks_uri` serves a JWKS containing an RSA key with the token's `kid`, under which the RS512 signature over `<header>.<claims>` verifies (and does NOT verify once a claim such as `sub` is altered). The invariant AWS guarantees is: the issuer a token names is an authority the token's verifier can actually fetch keys from. The Smithy model says nothing further about the token's contents — issuer reachability and key publication are recorded/documented behavior only (https://docs.aws.amazon.com/cognito/latest/developerguide/authentication-flow.html).

Emulator: the token the emulator mints names `https://cognito-identity.amazonaws.com` as its issuer — the upstream AWS hostname, not an authority this emulator answers on. Resolving that issuer to fetch `<iss>/.well-known/openid-configuration` is refused outright: `simparity.published.PublishedUrlRejected: endpoint_url was given https://cognito-identity.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://<emulator host>:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The emulator therefore announced an address other than the one it is reached on; the discovery document and the JWKS are never served, so the published-key lookup for the token's `kid` and the RS512 verification can never be performed.

Why: a client relying on AWS's behavior treats the `iss` claim as the place to discover verification keys — that is the whole point of handing out an OpenID token. Every consumer that validates the token (a third-party relying party, an OIDC library, an IAM OIDC provider configured from the issuer, an STS AssumeRoleWithWebIdentity-style verifier) resolves `iss` -> `/.well-known/openid-configuration` -> `jwks_uri` -> key by `kid`. Against this emulator that chain either leaves the emulator's address space entirely (reaching out to the real cognito-identity.amazonaws.com, or failing closed in a sandbox) or fails to resolve at all, so the token is unverifiable and any federation flow built on it cannot be exercised. The token's signature being correct is unobservable because the key under which it was signed is never published.

Fix: belongs in the GetOpenIdToken handler's token-minting path (the issuer/`iss` claim it stamps and the `kid` it signs with) together with the service's OIDC discovery/JWKS endpoints. The issuer stamped into the token must be an authority the emulator itself serves, and the emulator must answer `GET <iss>/.well-known/openid-configuration` with a document whose `issuer` is byte-identical to the token's `iss` claim and whose `jwks_uri` is likewise an address on the emulator, and answer that `jwks_uri` with a JWKS containing an `{"kty":"RSA","alg":"RS512","kid":<the token's kid>,"n":...,"e":...}` entry whose modulus/exponent are the actual signing key, so that the RS512 PKCS#1 v1.5 signature over `<header>.<claims>` verifies and fails over any altered claim set. No status code or error code changes are needed: GetOpenIdToken itself answered 200 with a well-formed RS512 token; only the issuer it advertises and the documents served at that issuer are wrong/absent.

Traces: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks.

## Evidence
Check: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks (verdict: mismatch).

Sequence: CreateIdentityPool(AllowUnauthenticatedIdentities=true, AllowClassicFlow=true) -> GetId -> GetOpenIdToken(IdentityId=<id>). The returned Token's header (alg=RS512, kid present) and claims (aud=<pool id>, sub=<identity id>, amr contains "unauthenticated", iss starting with https://) are accepted; the check then resolves the token's own `iss` to fetch the issuer's discovery document.

Expected: `GET <iss>/.well-known/openid-configuration` returns 200 with `issuer` == the token's `iss`, and `GET <jwks_uri>` returns a JWKS holding an RSA/RS512 key whose `kid` equals the token header's `kid`; the token's signature verifies against that key over `<header>.<claims>`, and does not verify once `sub` is replaced.

Actual: the iss claim is `https://cognito-identity.amazonaws.com`, which is not an authority this emulator serves, and the fetch is refused before any request is made:

  File "context.py", line 740, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(...)
  simparity.published.PublishedUrlRejected: endpoint_url was given https://cognito-identity.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

(The 127.0.0.1:<port> authority is this run's listener and is not itself a requirement — the requirement is that the issuer the token advertises is whatever authority the emulator is reached on.) Consequently the discovery document, the jwks_uri, the kid lookup and the RS512 verification were never reachable.

## Steps to Reproduce
1. Boot the emulator and point a cognito-identity client at it.
2. CreateIdentityPool(IdentityPoolName=<unique>, AllowUnauthenticatedIdentities=true, AllowClassicFlow=true, IdentityPoolTags={"sim2real":"openid-token"}) and keep IdentityPoolId.
3. GetId(IdentityPoolId=<pool>) and keep IdentityId.
4. GetOpenIdToken(IdentityId=<identity>). Base64url-decode the Token's header and claims: note alg=RS512, a kid, aud=<pool>, sub=<identity>, amr=["unauthenticated"], and iss.
5. Observe iss == https://cognito-identity.amazonaws.com — not an authority the emulator serves.
6. Attempt GET <iss>/.well-known/openid-configuration against the emulator: the address is not one the emulator answers on, so the discovery document (and the jwks_uri it should name) cannot be fetched and the token's RS512 signature cannot be verified against any published key.
