Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.op-contract-delete-user-pool-domain cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.op-contract-delete-user-pool-domain|run#14|AssertionError|assert message == "The domain is not configured for this user pool.", (
Issue-Key: cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint|_poll_endpoint#22|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: e6bfc274584265575f8fe5c1dc2a6674f760ee11

# cognito-idp: 2 net-new causes — the cross-pool DeleteUserPoolDomain refusal carries the absent-domain sentence, and the hosted-UI /oauth2/revoke endpoint never answers 401 invalid_client to a foreign app client

> _Note: this issue was identified against the code base at commit `e6bfc274584265575f8fe5c1dc2a6674f760ee11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteUserPoolDomain

## Description
Two net-new root causes in the cognito-idp surface, grounded in the two failing behavioral checks of the simparity-behavioral-aws-v1 replay that the report marks neither ALREADY FILED (stub-blocked) nor OWNED by an open issue (overall 1398/1454, emulator up and serving; cognito-idp 1063/1090). A fixer must close BOTH causes before submitting; each cause names its own failing check id.

=== Cause 1 of 2: DeleteUserPoolDomain refuses a LIVE domain held by another pool with the absent-domain sentence instead of the cross-pool one ===

AWS: Smithy — DeleteUserPoolDomain{Domain: DomainType @required @length 1..63 @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$, UserPoolId: UserPoolIdType @required @length 1..55 @pattern ^[\w-]+_[0-9a-zA-Z]+$} -> {} (empty output); modeled errors ConcurrentModificationException(400), InvalidParameterException(400), NotAuthorizedException(403), OperationNotEnabledException(400), ResourceNotFoundException(404), InternalErrorException(500). The message text is recorded behavior only — the model gives InvalidParameterException a free-form `message` member and says nothing about its wording. Recorded behavior distinguishes TWO refusals of this operation that share HTTP 400 and the error code InvalidParameterException, by their message alone:
  * the domain is LIVE but attached to a DIFFERENT pool than the UserPoolId named -> message `The domain is not configured for this user pool.`
  * the (Domain, UserPoolId) pair resolves to NO live domain — already deleted, never created, or a well-formed but unallocated prefix -> message `No such domain or user pool exists.`
Both sentences are entirely FIXED text for their error class: neither interpolates the domain prefix, the pool id or the Region, so there is no variable part to be filled from the request or from state. AWS answers ResourceNotFoundException for neither case.

Emulator: with a domain created on pool A and still ACTIVE there, DeleteUserPoolDomain(Domain=<that prefix>, UserPoolId=<pool B>) is refused with the right status (400) and the right code (InvalidParameterException) but the WRONG sentence — the absent-domain one: got `No such domain or user pool exists.`, expected `The domain is not configured for this user pool.`. The cross-pool branch is therefore not reachable from this operation at all. Note the open issue 20261224T205945Z-cognito-idp-2-net-new-causes-the-absent.md reports the MIRROR of this (its Cause 1: the absent-domain case answering the cross-pool sentence) from the wire corpus; the two sentences must be selected independently and correctly, not swapped — a fix that merely exchanges them closes one cause and opens the other.

Why: these two sentences are the only signal AWS gives a client about WHICH refusal it hit, because one status (400) and one code (InvalidParameterException) are shared by every parameter refusal of this operation. A client that reads `No such domain or user pool exists.` as 'already gone' — the idempotent-teardown idiom — swallows a genuine cross-pool misattribution: it believes the domain was removed when it is still live and still attached to the other pool, and the delete it thinks it completed never happened.

Fix: the refusal selection in the DeleteUserPoolDomain handler of the cognito-idp crate (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/delete_user_pool_domain.rs) — a request naming a LIVE domain whose owning pool is not the UserPoolId given must answer the not-configured-for-this-pool sentence, and the absent-domain sentence must stay reserved for a pair that resolves to no live domain.

Traces: cognito-idp.op-contract-delete-user-pool-domain.

=== Cause 2 of 2: the pool's published revocation_endpoint never answers 401 invalid_client to a POST /oauth2/revoke from an app client that does not own the token ===

AWS: recorded behavior only (the hosted-UI/OAuth2 endpoints are not modeled members; the closest modeled surface is the signed RevokeToken{Token @required, ClientId @required, ClientSecret?, RevokeAssociatedSessions?} -> {} with UnauthorizedException(401), InvalidParameterException(400), UnsupportedTokenTypeException(400)). Recorded behavior of the hosted revocation endpoint, as the Cognito 'Revoke endpoint' documentation states it: the pool's OpenID discovery document names revocation_endpoint = {pool domain}/oauth2/revoke; a form-encoded POST of token=<refresh token>&client_id=<a client that does NOT own that token> is refused with HTTP 401 and a JSON body whose `error` member is the fixed token `invalid_client`, and it revokes nothing (the token family keeps working); a POST naming the owning client answers HTTP 200 with an EMPTY body and invalidates the family. The status, the `invalid_client` code and the empty success body are the requirement; the domain prefix, host and port in any single run are per-run values and are not.

Emulator: the endpoint the emulator publishes as revocation_endpoint is now reached (the discovery document does name a URL ending in /oauth2/revoke — that assertion passes — and the host no longer leaves the endpoint under test, so no egress refusal occurs), but it never produces the 401 invalid_client for a foreign client_id. The check's readiness poll retries that POST every 2 s waiting for the 401 a live endpoint gives, obtains none, and the check is killed at the suite's 60 s cap with no verdict reached — so neither the wrong-client refusal, the subsequent 200-with-empty-body revoke, nor the NotAuthorizedException/`Access Token has been revoked` reads that follow it are ever observed. Every call the check makes before the poll is an ordinary fast control-plane call, so the budget is consumed by that poll alone. Related OPEN issue 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md lists this same check id, but its replay keys are the EgressRefused form (`<domain>.auth.<region>.amazoncognito.com` announced instead of a served address); that refusal no longer occurs, the replay report leaves this cluster unowned, and what remains is the endpoint's own answer — so it is filed here.

Why: a client cannot revoke a refresh token against this emulator and cannot tell an unauthorized client from an authorized one. Either the endpoint is silently unrouted — in which case the whole documented revocation path of a user pool is unusable — or it answers something other than 401 for a client that does not own the token, which is the overly-permissive case: a caller holding any client_id of the pool could revoke another client's token and never be told it was refused.

Fix: the hosted-UI/OAuth2 routing and handler for POST /oauth2/revoke in the cognito-idp crate — the route the pool's discovery document advertises must answer, it must authenticate the presenting app client against the token's own client, refuse a foreign one with HTTP 401 and the JSON body {"error":"invalid_client"} while revoking nothing, and answer an authorized revoke with HTTP 200 and an empty body.

Traces: cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint.

## Evidence
Both causes come from one replay of the behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator up and serving, bootstrap_signal=false; 1398/1454 checks passed, 51 mismatched, 5 errored; service cognito-idp 1063/1090). Neither failing check is marked ALREADY FILED (stub-blocked) or OWNED in the report.

Cause 1 — cognito-idp.op-contract-delete-user-pool-domain (verdict: mismatch):
```
File "check_cognito_idp_op_contract_delete_user_pool_domain.py", line 50, in run
    assert message == "The domain is not configured for this user pool.", (
AssertionError: cross-pool DeleteUserPoolDomain: message 'No such domain or user pool exists.'
```
The check had already confirmed, on the step before, that the domain is attached to pool A (DescribeUserPoolDomain(Domain=<prefix>).DomainDescription.UserPoolId == <poolA>), and the refusal's CODE assertion (code == "InvalidParameterException") passed first — so the status and error code are correct and only the message diverges.
Expected: HTTP 400, InvalidParameterException, message `The domain is not configured for this user pool.` (the whole sentence is fixed text for the live-domain/other-pool class; nothing in it comes from the request or from state).
Actual: HTTP 400, InvalidParameterException, message `No such domain or user pool exists.` (the fixed sentence belonging to the absent-domain class).

Cause 2 — cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint (verdict: mismatch):
```
Error: Check timed out after 60.0s
```
The check reaches its readiness/wrong-client leg only after the pool, two rotation-enabled app clients, the prefix domain, the user and a USER_PASSWORD_AUTH sign-in plus one GetTokensFromRefreshToken have all succeeded, and after `_hosted()` has asserted that the pool's `.well-known/openid-configuration` names a `revocation_endpoint` ending in `/oauth2/revoke` — all of which pass. It then loops `_poll_endpoint()`, POSTing `token=<rt0>&client_id=<the other client>` every 2 s and accepting only HTTP 401, until the suite's 60 s cap kills it.
Expected at that POST: HTTP 401 with a JSON body whose `error` is `invalid_client`, and the token family untouched (GetUser with the family's access token still answers 200 with the username); then POST with the OWNING client_id: HTTP 200 and an empty body; then GetTokensFromRefreshToken and GetUser on that family refused with NotAuthorizedException, GetUser's message exactly `Access Token has been revoked`.
Actual: no 401 is ever produced for the foreign client, so no verdict is reached; nothing downstream of that poll is exercised. The per-run domain prefix, listener host and port in the published endpoint are environment values and are not part of the requirement — the 401 status, the `invalid_client` code and the empty 200 body are.

## Steps to Reproduce
Cause 1 (check cognito-idp.op-contract-delete-user-pool-domain):
1. CreateUserPool twice (poolA, poolB), both with DeletionProtection=INACTIVE.
2. CreateUserPoolDomain(Domain=<lowercase prefix>, UserPoolId=<poolA>); confirm with DescribeUserPoolDomain(Domain=<prefix>) that DomainDescription.UserPoolId == <poolA> (the domain is LIVE on poolA).
3. Call DeleteUserPoolDomain(Domain=<prefix>, UserPoolId=<poolB>).
   Expect: HTTP 400, InvalidParameterException, message `The domain is not configured for this user pool.`
   Observe: HTTP 400, InvalidParameterException, message `No such domain or user pool exists.`
4. Confirm the rejected delete had no effect (DescribeUserPoolDomain still reports poolA), then check the other branch is not merely swapped: DeleteUserPoolDomain(Domain=<prefix>, UserPoolId=<poolA>) succeeds, and calling it a second time must answer HTTP 400 InvalidParameterException `No such domain or user pool exists.`
5. Re-replay cognito-idp.op-contract-delete-user-pool-domain.

Cause 2 (check cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint):
1. CreateUserPool; CreateUserPoolClient twice with ExplicitAuthFlows=[ALLOW_USER_PASSWORD_AUTH] and RefreshTokenRotation={Feature:ENABLED, RetryGracePeriodSeconds:0 / 60} — call them clientA and clientB.
2. CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>); GET {issuer}/.well-known/openid-configuration and read `revocation_endpoint` (it ends in /oauth2/revoke).
3. AdminCreateUser + AdminSetUserPassword(Permanent=true); InitiateAuth(USER_PASSWORD_AUTH) for a refresh token rt0; GetTokensFromRefreshToken(ClientId=clientA, RefreshToken=rt0) for rt1/at1.
4. POST the revocation_endpoint, Content-Type: application/x-www-form-urlencoded, body `token=<rt0>&client_id=<clientB>`.
   Expect: HTTP 401, body {"error":"invalid_client"}, and GetUser(AccessToken=at1) still answers 200 with the username.
   Observe: no 401 is returned at all — the POST is retried every 2 s without ever producing it, and the check is killed at the 60 s cap.
5. Then POST the same endpoint with `token=<rt0>&client_id=<clientA>`: expect HTTP 200 with an empty body, after which GetTokensFromRefreshToken(ClientId=clientA, RefreshToken=rt1) and GetUser(AccessToken=at1) are both refused NotAuthorizedException (GetUser message `Access Token has been revoked`), while a fresh sign-in on clientA still refreshes and still reads the user.
6. Re-replay cognito-idp.deep-cognito-idp-2-token-rotation-revoke-endpoint.
