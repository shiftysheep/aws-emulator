Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: d37f9ca1166d6739bf30be428c885b399646ac6b

# The mint-expiry-and-cache rule for an obtained token is implemented twice, in GetOAuthToken and CompleteOAuthSessionBinding

_Filed: 2026-12-27T18:48:33Z_
_Operation: GetOAuthToken | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d37f9ca1166d6739bf30be428c885b399646ac6b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The complete rule for "the broker obtained a token" — draw the store's sequence, stamp the expiry as `instant_after(now, provider.cached_token_lifetime())`, mint the token through `mint_access_token` with a `TokenGrant` for the consent grant, write it onto the session, and hold it in the token cache under `TokenCacheKey::new(provider_arn, AUTHORIZATION_CODE, scopes, audiences, resources)` — exists in two places in this crate: the `CompleteOAuthSessionBinding` handler and the `GetOAuthToken` handler's consent branch. The two copies compute the same five things from the same inputs, so a change to any one of them (the expiry rule, what the grant carries, or what the token is cached under) has to be made twice and the copies can drift — one call then vends a token the other would have minted differently for the same session. Consolidating the sequence into one helper in `crate::state` leaves every response and every existing test unchanged.

## Evidence

Copy 1 — src/ops/complete_o_auth_session_binding.rs:206-242:
```
        let sequence = store.next_sequence();
        let expires_at = crate::state::instant_after(now, provider.cached_token_lifetime());
        let access_token = crate::state::mint_access_token(
            &provider,
            &crate::state::TokenGrant {
                grant_type: CONSENT_GRANT,
                subject: &input.session_uri,
                scopes: &scopes,
                audiences: &audiences,
                resources: &resources,
            },
            now,
            expires_at,
            sequence,
        );
 ...
        session.access_token = Some(access_token.clone());
        session.expires_at = Some(expires_at);
        store.cache_token(
            TokenCacheKey::new(&provider_arn, CONSENT_GRANT, &scopes, &audiences, &resources),
            CachedToken { access_token, expires_at },
        );
```

Copy 2 — src/ops/get_o_auth_token.rs:325-375:
```
        let cache_key = TokenCacheKey::new(
            &provider.arn,
            &input.grant_type,
            &what_it_was_obtained_for.scopes,
            &what_it_was_obtained_for.audiences,
            &what_it_was_obtained_for.resources,
        );
 ...
        let sequence = store.next_sequence();
        let expires_at = crate::state::instant_after(now, provider.cached_token_lifetime());
        let access_token = crate::state::mint_access_token(
            &provider,
            &crate::state::TokenGrant { grant_type: &input.grant_type, subject: ..., scopes: ..., audiences: ..., resources: ... },
            now,
            expires_at,
            sequence,
        );
        store.cache_token(cache_key.clone(), CachedToken { access_token: access_token.clone(), expires_at });
 ...
            session.access_token = Some(access_token);
            session.expires_at = Some(expires_at);
```

Tests that cover both copies and must stay unchanged: tests/all/token_cache.rs:374 `a_consent_token_belongs_to_the_session_whose_consent_granted_it`, tests/all/token_cache.rs:488 `start_returns_a_held_token_instead_of_starting_a_session`, tests/all/token_cache.rs:122 `a_vended_token_carries_claims_computed_from_the_request_and_state`, tests/all/consent_flow.rs:808 `a_started_session_is_stored_bound_and_then_vends_its_token`.

## Steps to Reproduce

1. Read src/ops/complete_o_auth_session_binding.rs:206-242 and src/ops/get_o_auth_token.rs:325-375 side by side.
2. Observe the identical sequence: next_sequence -> instant_after(now, provider.cached_token_lifetime()) -> mint_access_token(TokenGrant{...}) -> write onto the session -> cache_token(TokenCacheKey::new(...)).
3. Change the expiry rule or the grant's claims in one copy and note that the other keeps the old rule, so the same session vends differently depending on which operation obtained its token.
