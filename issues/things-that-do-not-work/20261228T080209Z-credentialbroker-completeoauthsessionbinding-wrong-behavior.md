Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: a4043d756a13e30e9b35fe1d01a67444c597a20b

# A consent-granted token is cached provider-wide, so the next StartOAuthSession hands one end user's token to another caller

_Filed: 2026-12-28T08:02:09Z_
_Operation: CompleteOAuthSessionBinding | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a4043d756a13e30e9b35fe1d01a67444c597a20b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When a consent session is bound, `CompleteOAuthSessionBinding` writes the token it obtained for THAT end user into the crate's shared token cache under a key that carries only the provider, the grant and the requested scopes/audiences/resources — nothing identifying the session or the end user whose consent produced it. `StartOAuthSession` reads exactly that key as its "a valid token is already available" shortcut, so once one end user has completed consent for a provider, the NEXT StartOAuthSession call for the same provider and scopes is answered with that end user's access token (`sessionStatus: COMPLETED`, no `sessionUri`, no consent prompt) instead of starting a session of its own.

This is the exact outcome the crate's own documentation says cannot happen. `TokenCacheKey`'s doc in `state.rs` states the invariant — "A token an end user's consent granted is held on that session rather than looked up here, so no two consents of one provider can resolve to one token" — and the binding handler repeats it at the very line that breaks it ("so one provider's two consents never resolve to one token"), which is only true of `GetOAuthToken`'s session-keyed read path and not of the `StartOAuthSession` read the same comment points at. `GetOAuthToken`'s consent branch writes the same provider-wide entry (get_o_auth_token.rs:359), so a forced refresh of one session's token also replaces what the next caller's start call will be handed.

The crate's own test suite works around the behaviour rather than covering it: the two-consent test has to start both sessions before binding either, with a comment explaining why.

## Evidence

The invariant the crate states — src/state.rs:349-356:
```
/// The scopes, audiences and resource indicators are all part of the key because a token
/// issued for one of them does not stand in for another: a cached token is returned "instead
/// of requesting a new one" only for the same request. A token an end user's consent granted
/// is held on that session rather than looked up here, so no two consents of one provider can
/// resolve to one token.
pub struct TokenCacheKey {
    pub credential_provider_arn: String,
    pub grant_type: String,
```
(the key's members are only `credential_provider_arn`, `grant_type`, `scopes`, `audiences`, `resources` — src/state.rs:358-368 — so nothing in it names the session or the end user.)

The write that breaks it — src/ops/complete_o_auth_session_binding.rs:232-242:
```
        // Held for the StartOAuthSession shortcut the model documents ("when a valid token is
        // already available, this returns it directly and no consent is needed"), under what
        // it was obtained for. A later token request naming THIS session is answered from the
        // session itself, so one provider's two consents never resolve to one token.
        store.cache_token(
            TokenCacheKey::new(&provider_arn, CONSENT_GRANT, &scopes, &audiences, &resources),
            CachedToken {
                access_token,
                expires_at,
            },
        );
```
The read that hands it to the next caller — src/ops/start_o_auth_session.rs:214-220 and :256-263:
```
        let cache_key = TokenCacheKey::new(
            &input.credential_provider_arn,
            CONSENT_GRANT,
            &scopes,
            &audiences,
            &resources,
        );
...
        if let Some(cached) = store.cached_token(&cache_key, now) {
            let available = StartOAuthSessionOutput {
                authorization_url: None,
                session_uri: None,
                session_status: Some(crate::state::SessionState::Completed.as_str().to_string()),
                access_token: Some(cached.access_token.clone()),
```
The same provider-wide entry is rewritten by the other consent path — src/ops/get_o_auth_token.rs:359-365 (`store.cache_token(cache_key.clone(), CachedToken { access_token: access_token.clone(), expires_at })`), reached for the AUTHORIZATION_CODE branch too because `cache_key` is built from `what_it_was_obtained_for` at src/ops/get_o_auth_token.rs:325-331.

Test coverage: tests/all/token_cache.rs:384-389 avoids the collision instead of asserting it — "Both are started BEFORE either is bound, since a start made while a valid token is held returns that token instead of beginning a session." tests/all/token_cache.rs:488-559 (`start_returns_a_held_token_instead_of_starting_a_session`) exercises the shortcut only from the same caller/scopes, so no test distinguishes a token the caller's own consent granted from another consent's token, and none pins the cross-session hand-back.

## Steps to Reproduce

1. Create a pool and an OAuth credential provider whose allowedGrantTypes includes AUTHORIZATION_CODE; wait for READY.
2. POST /StartOAuthSession with that provider and scopes ["openid","profile"] — note sessionUri A (sessionStatus IN_PROGRESS).
3. POST /CompleteOAuthSessionBinding with sessionUri A — 200; the token obtained for end user A is now in the cache under (provider, AUTHORIZATION_CODE, [openid, profile], [], []).
4. POST /oauth2/token with grantType AUTHORIZATION_CODE and sessionUri A to read end user A's token value.
5. POST /StartOAuthSession again with the same provider and the same scopes (a second end user's consent flow): it answers 200 with sessionStatus COMPLETED, no sessionUri, no authorizationUrl and accessToken equal to end user A's token — no session is recorded (session_count is unchanged) and the second end user is never prompted.
6. Compare with src/state.rs:352-356, which states that a token an end user's consent granted is held on that session "so no two consents of one provider can resolve to one token".
