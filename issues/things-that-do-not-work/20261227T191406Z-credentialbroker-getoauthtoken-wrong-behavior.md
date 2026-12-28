Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 0c042f8f1b8a1a5931e81783ebcc2cec55f71017

# GetOAuthToken mints TOKEN_EXCHANGE (and JWT_AUTHORIZATION_GRANT) tokens as plain workload tokens

_Filed: 2026-12-27T19:14:06Z_
_Operation: GetOAuthToken | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0c042f8f1b8a1a5931e81783ebcc2cec55f71017`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler splits the four modelled grants into exactly two cases: AUTHORIZATION_CODE, which is served from a consent session, and "every other grant", which is minted with `subject = provider.arn` — the workload itself. The model distinguishes three of them: CLIENT_CREDENTIALS is the grant that "returns a token representing the workload itself", while TOKEN_EXCHANGE "returns a token that preserves the identity of the caller the workload is acting for" and JWT_AUTHORIZATION_GRANT is the Entra spelling of the same on-behalf-of delegation. The handler's own in-line comment states the conflation outright ("Every other grant's token represents the workload itself"), and the result is that a TOKEN_EXCHANGE call and a CLIENT_CREDENTIALS call on the same provider mint tokens whose claim sets differ only in the `grant_type` string: the `sub` claim of a delegated token is the provider ARN, so nothing in the emulator's output distinguishes a token that preserves a delegated identity from one that represents the workload.

The second half of the same defect is that the handler consults no stored user token for these grants at all, even though the model declares the refusal for that condition: `AccessDeniedReason$SUBJECT_TOKEN_MISSING` is documented as "No stored user token is available to exchange for the requested target. The end user must complete the consent flow for this provider before a token can be issued", and `GetOAuthToken` declares `AccessDeniedException`. A TOKEN_EXCHANGE call against a provider for which no consent session has ever been completed is answered 200 with a freshly minted token instead. The machinery to look a stored user token up is already in this handler — it is exactly what the AUTHORIZATION_CODE branch does with `store.session(...)` / `session.valid_token_at(now)` a few lines above.

## Evidence

Smithy (smithy_query query="doc" shape="GetOAuthToken"), mirrored verbatim into the handler at src/ops/get_o_auth_token.rs:51-53:
```
//! CLIENT_CREDENTIALS returns a token representing the workload itself; TOKEN_EXCHANGE
//! returns a token that preserves the identity of the caller the workload is acting for;
//! AUTHORIZATION_CODE returns a token representing an end user who granted consent, ...
```
and src/ops/get_o_auth_token.rs:56-59: "Entra implements on-behalf-of delegation with the RFC 7523 JWT bearer grant (urn:ietf:params:oauth:grant-type:jwt-bearer), where other authorization servers use RFC 8693 token exchange."

The handler does the opposite — src/ops/get_o_auth_token.rs:306-318:
```
        } else {
            (
                ObtainedFor {
                    // Every other grant's token represents the workload itself, which the
                    // provider the broker authenticates as is what names.
                    subject: provider.arn.clone(),
```
That `subject` is what becomes the token's `sub` claim (src/state.rs:617: `claims.insert("sub".to_string(), grant.subject.to_string().into());`).

The modelled refusal the handler never reaches — smithy_query query="shape" shape="AccessDeniedReason", member SUBJECT_TOKEN_MISSING: "No stored user token is available to exchange for the requested target. The end user must complete the consent flow for this provider before a token can be issued"; `GetOAuthToken` declares `AccessDeniedException (HTTP 403)` (OPERATIONS.md:46).

Test coverage: tests/all/token_cache.rs:174-184 pins the conflation — the row "a token exchanged for another audience" expects `subject: workload_provider()`, the same subject as the CLIENT_CREDENTIALS row at tests/all/token_cache.rs:162-173, asserted at tests/all/token_cache.rs:218-222 ("the token must name whom it represents"). tests/all/control_plane_created_providers.rs:379-410 only exercises TOKEN_EXCHANGE against a provider that does NOT allow it, so no test covers an allowed TOKEN_EXCHANGE other than the row above.

## Steps to Reproduce

1. Create a pool and an OAuth credential provider on the control plane whose `allowedGrantTypes` contains both CLIENT_CREDENTIALS and TOKEN_EXCHANGE; wait for READY.
2. POST /oauth2/token with `{credentialProviderArn, grantType: "CLIENT_CREDENTIALS"}` and base64url-decode the second segment of `accessToken`: `sub` is the provider ARN.
3. POST /oauth2/token with `{credentialProviderArn, grantType: "TOKEN_EXCHANGE"}` (no consent session ever completed for that provider) and decode the token: it answers 200 and `sub` is the same provider ARN, so the delegated token is indistinguishable from the workload token apart from the `grant_type` claim.
4. Compare with the model sentence quoted above, which reserves "a token representing the workload itself" for CLIENT_CREDENTIALS, and with `AccessDeniedReason$SUBJECT_TOKEN_MISSING`, which documents the refusal for an exchange with no stored user token.
