Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: bbb502f5670ebb2359be8eadd4d34882c30e1304

# Registration expiry (clientSecretExpiresAt) is not applied when resolving clientId

_Filed: 2026-12-28T03:30:56Z_
_Operation: CreateTokenWithIAM | Class: validation_

> _Note: this issue was identified against the code base at commit `bbb502f5670ebb2359be8eadd4d34882c30e1304`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other operation that resolves a registration applies its expiry: `CreateToken` and `StartDeviceAuthorization` go through `authenticate_client`, which refuses with `ClientAuthFailure::SecretExpired` once `clientSecretExpiresAt` has passed. `CreateTokenWithIAM` resolves the same registration with a bare `store.clients.get(&input.client_id)` and applies no expiry at all, although the model states that at that instant "the clientId and clientSecret will become invalid". Because the reclaim that drops expired registrations (`purge_expired_clients`) is only ever called from `RegisterClient`, the outcome of an identical request depends on whether some unrelated caller happened to register a client in the meantime: with no intervening RegisterClient the rotation succeeds and keeps minting fresh 8-hour refresh grants for a registration whose clientId is invalid; after any RegisterClient the same request is refused as an invalid grant because the reclaim has removed the record.

## Evidence

Model — smithy_query(query="doc", shape="com.amazonaws.ssooidc#RegisterClientResponse", member="clientSecretExpiresAt"): "Indicates the time at which the clientId and clientSecret will become invalid."
Sibling applies the expiry — services/.../src/state.rs:783-785: "if epoch_seconds(now) >= client.client_secret_expires_at {\n    return Err(ClientAuthFailure::SecretExpired);\n}", reached from services/.../src/ops/create_token.rs:387 ("store.authenticate_client(&input.client_id, &input.client_secret, now)") and services/.../src/ops/start_device_authorization.rs:236-237.
This handler skips it — services/.../src/ops/create_token_with_iam.rs:551: "let Some(client) = store.clients.get(&input.client_id).cloned() else {" — and `rotate_refresh_token` checks only the grant (services/.../src/state.rs:1213-1225: owner and `grant.is_expired(now)`), so nothing on the path reads `client_secret_expires_at`. `grep -rn 'authenticate_client|purge_expired_clients' src` shows the expiry check is reachable from create_token.rs and start_device_authorization.rs only, and the reclaim only from services/.../src/ops/register_client.rs:356 ("store.purge_expired_clients(now);").
The crate's own test shows both halves: it forces expiry by setting "client.client_secret_expires_at = 0;" (tests/all/create_token_with_iam.rs:848) and then needs an unrelated "RegisterClient" call to bring the reclaim about ("// Any registration brings the reclaim about; nothing of this call names a token.", tests/all/create_token_with_iam.rs:851-854).

## Steps to Reproduce

1. RegisterClient, run the device flow through CreateToken and keep the refreshToken it returns.
2. Force the registration past its advertised expiry the way the crate's own test does: `state.lock().clients.get_mut(&client_id).unwrap().client_secret_expires_at = 0;` (equivalently, rotate the chain through CreateTokenWithIAM every few hours until 90 days have passed).
3. POST /token with {clientId, clientSecret, grantType: refresh_token, refreshToken} — refused HTTP 401 InvalidClientException (SecretExpired), as expected for an invalid clientId.
4. POST /token?aws_iam=t with {clientId, grantType: refresh_token, refreshToken} — Observed: HTTP 200, a new access token and a new refresh grant are minted for the registration whose clientId the model says is invalid.
5. Now call RegisterClient once (any registration) and repeat the previous step: the same request is now refused, so the answer depends on an unrelated caller rather than on the request.
