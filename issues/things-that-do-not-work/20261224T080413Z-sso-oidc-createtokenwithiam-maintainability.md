Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 81c4496c5b7615eddd6635c0ba46e239e1b8f9c2

# The "downscoping never widens" rule is written twice (token exchange and refresh rotation), so the two copies can drift

_Filed: 2026-12-24T08:04:13Z_
_Operation: CreateTokenWithIAM | Class: maintainability_

> _Note: this issue was identified against the code base at commit `81c4496c5b7615eddd6635c0ba46e239e1b8f9c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

One rule — "an empty granted set restricts nothing; otherwise every requested scope must already be carried by the grant being spent" — is implemented twice in this crate, once in the token-exchange arm of `CreateTokenWithIAM` against the subject token's scopes and once in `rotate_refresh_token` against the refresh grant's scopes. The two copies are character-for-character the same predicate over different fields, each with its own restatement of the "empty restricts nothing" caveat, so a later correction to one (for example, case folding or trimming of scope strings) silently leaves the other behind. Collapsing them onto one helper beside `OidcClient::allows_scope`, which states the same rule for a registration, changes no response: both call sites keep returning their own refusal (`invalid_scope()` / `RefreshFailure::ScopeTooBroad`).

## Evidence

Copy 1 — src/ops/create_token_with_iam.rs:629-638:
```
                // Downscoping only: the exchanged token carries no scope the
                // subject token was not granted. A subject token carrying no scope
                // restricts nothing, as a registration naming no scope does.
                let widened = !subject.scopes.is_empty()
                    && requested_scopes
                        .iter()
                        .any(|scope| !subject.scopes.contains(scope));
                if widened {
                    return Err(invalid_scope());
                }
```
Copy 2 — src/state.rs:1144-1155:
```
        // RFC 6749 §6: a refreshed token's scope is no broader than the grant it
        // was issued from. A grant carrying no scope restricts nothing, matching
        // how a registration naming no scope restricts nothing.
        let scopes = match requested_scopes {
            Some(requested) => {
                let widened = !grant.scopes.is_empty()
                    && requested
                        .iter()
                        .any(|scope| !grant.scopes.contains(scope));
                if widened {
                    return Err(RefreshFailure::ScopeTooBroad);
                }
```
The third statement of the same rule, for a registration — src/state.rs:384-386:
```
    pub fn allows_scope(&self, scope: &str) -> bool {
        self.scopes.is_empty() || self.scopes.iter().any(|named| named == scope)
    }
```
Tests that pin both copies' behaviour and must stay unchanged: tests/all/create_token_with_iam.rs:564-621 `a_scope_broader_than_the_grant_is_refused` (rows for both the exchange and the refresh grant) and tests/all/device_authorization_flow.rs:1452-1544 `a_refresh_cannot_widen_the_scope_it_was_granted`.

## Steps to Reproduce

1. Read src/ops/create_token_with_iam.rs:629-638 and src/state.rs:1144-1155 side by side: the same predicate over `subject.scopes` and `grant.scopes`.
2. Change the scope comparison in one copy (e.g. compare case-insensitively) and run the suite: only that copy's rows in tests/all/create_token_with_iam.rs:564-621 change behaviour, the other grant keeps the old rule.
