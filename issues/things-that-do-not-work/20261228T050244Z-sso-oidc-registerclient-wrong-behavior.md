Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 0cb2906b3679b65aaeab676af2859a978b33445e

# The expired-registration reclaim keeps ANY identity-bound access token, so a token of a purged registration survives while the refresh grant minted beside it is dropped

_Filed: 2026-12-28T05:02:44Z_
_Operation: RegisterClient | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0cb2906b3679b65aaeab676af2859a978b33445e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`purge_expired_clients` is documented to reclaim an expired registration "together with the device authorizations, tokens and refresh grants that belonged to it", with ONE carve-out it spells out: a token minted for an APPLICATION rather than for a registration, because its `client_id` "names no registration this store holds". The code implements that carve-out as `token.identity.is_some()`, which is far wider than the stated rule: EVERY identity-bound access token is kept, including one minted for a registration.

Such a token exists on a path this crate already serves: `CreateTokenWithIAM`'s token-exchange arm requires the `clientId` to name a registration this store holds and carries the subject token's identity over to the token it mints, so a token exchanged from an identity-bound subject token is a registration's token with `identity: Some(..)`. When that registration's `clientSecret` expires, the sweep deletes the registration but keeps the access token — a credential the doc says is reclaimed with the registration, and which stays spendable (for instance as the `subjectToken` of a further exchange) for the rest of its own hour.

Worse, the sweep splits a pair minted by one call: the same exchange can mint a refresh grant beside that access token (`requestedTokenType: …:refresh_token`), and `RefreshGrant` carries `identity` too, but the refresh retain has no identity carve-out — so the access token is kept and its refresh grant is removed in the same pass.

## Evidence

The documented rule and its one carve-out — services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state.rs:811-823:
```
    /// Reclaims every registration whose `clientSecret` has expired, together with
    /// the device authorizations, tokens and refresh grants that belonged to it:
    /// once the registration is gone nothing can authenticate for those records,
    /// so leaving them resident would be growth nothing could ever reclaim.
    ///
    /// A token minted for an APPLICATION rather than for a registration is none of this
    /// sweep's business: the token the JWT-bearer exchange mints carries the application
    /// ARN it was issued to as its [`IssuedToken::client_id`] ... which names no registration this store
    /// holds ...
```
The code keys the carve-out on the identity instead, and treats the two record kinds inconsistently — src/state.rs:831-835:
```
        self.access_tokens.retain(|_, token| {
            token.identity.is_some() || live_clients.contains_key(&token.client_id)
        });
        self.refresh_tokens
            .retain(|_, grant| live_clients.contains_key(&grant.client_id));
```
A registration's token CAN be identity-bound: the exchange requires the `clientId` to be a registration — src/ops/create_token_with_iam.rs:551: `let Some(client) = store.clients.get(&input.client_id).cloned() else {` — and carries the subject's identity over — src/ops/create_token_with_iam.rs:679-697: `let with_refresh_token = requested_token_type == st::TOKEN_TYPE_URI_REFRESH_TOKEN;` … `identity: subject.identity.clone(),` — while the refresh grant minted beside it also carries it — src/state.rs:1024-1041 (`identity: token.identity.clone(),`).

The crate's own test states the rule and omits exactly this case — tests/all/create_token_with_iam.rs:808-814:
```
/// RULE: the reclaim that follows an expired client registration takes the records OF that
/// registration, so a token minted for an APPLICATION — which no `clientSecret`
/// authenticates for, and which carries the identity it is bound to instead — is kept for
/// its own lifetime ...
///
/// The rows span what the rule generalises over: whose token it is (a live registration's,
/// an expired registration's, an application's), and so whether the reclaim may take it.
```
its three rows are a live registration's token, an expired registration's (plain) token and an application's identity-bound token (tests/all/create_token_with_iam.rs:861-877) — no row is an expired registration's IDENTITY-BOUND token, the case the predicate gets wrong.

The sweep is reached from one handler only — src/ops/register_client.rs:356: `store.purge_expired_clients(now);` (`grep -n 'purge_expired_clients' src` finds this single call site).

## Steps to Reproduce

1. Mint an identity-bound token for an application the way the crate's test does: `state.lock().issue_identity_bound_token(&application_arn, REGION, vec![], identity, now)` (tests/all/create_token_with_iam.rs:827-837).
2. RegisterClient a client R, then POST /token?aws_iam=t with `{clientId: R, grantType: urn:ietf:params:oauth:grant-type:token-exchange, subjectToken: <that identity-bound token>, requestedTokenType: urn:ietf:params:oauth:token-type:refresh_token}` — HTTP 200 mints an access token U (client_id = R, identity = Some) and a refresh grant beside it.
3. Force R past its advertised expiry as the crate's test does: `state.lock().clients.get_mut(&R).unwrap().client_secret_expires_at = 0;`.
4. Call RegisterClient once (any registration) to bring the reclaim about.
5. Read the store: R is gone and U's refresh grant is gone, but U itself is still in `access_tokens` — a token of the purged registration that the doc at src/state.rs:811-814 says is reclaimed with it. U is still spendable, e.g. as the `subjectToken` of another POST /token?aws_iam=t exchange.
