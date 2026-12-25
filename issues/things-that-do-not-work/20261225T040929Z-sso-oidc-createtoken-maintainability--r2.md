Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 95b0710a84d679846c6c7a1bfcf540afdb4b1551

# The "requested scopes empty means keep the grant's own scopes" selection is spelled four times across this crate

_Filed: 2026-12-25T04:09:29Z_
_Operation: CreateToken | Class: maintainability_

> _Note: this issue was identified against the code base at commit `95b0710a84d679846c6c7a1bfcf540afdb4b1551`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate deliberately states the scope COMPARISON once (`st::scopes_within_grant`, "the one statement of that rule for every set a token this service issues can be bounded by"), but the companion SELECTION — an empty `scope` request keeps the scopes of whatever grant is being spent, a non-empty one takes the requested set — is re-implemented verbatim in four places: `CreateToken`'s device-code arm, `CreateTokenWithIAM`'s token-exchange arm, `CreateTokenWithIAM`'s JWT-bearer arm, and `rotate_refresh_token` in the state module. Four copies of one branch can drift independently, so a change to how an empty request is read would have to be made four times. A single helper beside `scopes_within_grant` would collapse them with no change to any response or any existing test.

## Evidence

Copy 1 — `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/ops/create_token.rs:441-445`:
```
                let scopes = if requested_scopes.is_empty() {
                    client.scopes.clone()
                } else {
                    requested_scopes
                };
```
Copy 2 — `src/ops/create_token_with_iam.rs:635-639`:
```
                let scopes = if requested_scopes.is_empty() {
                    subject.scopes.clone()
                } else {
                    requested_scopes.clone()
                };
```
Copy 3 — `src/ops/create_token_with_iam.rs:729-739`:
```
        let requested = input.scope.clone().unwrap_or_default();
        let granted = if requested.is_empty() {
            authorized
        } else {
            ...
            requested
        };
```
Copy 4 — `src/state.rs:1130-1138`:
```
        let scopes = match requested_scopes {
            Some(requested) => {
                if !scopes_within_grant(&grant.scopes, &requested) {
                    return Err(RefreshFailure::ScopeTooBroad);
                }
                requested
            }
            None => grant.scopes.clone(),
        };
```
The single-statement intent the comparison already follows — `src/state.rs:400-405`: "This is the one statement of that rule for every set a token this service issues can be bounded by — the registration's `scopes`, the subject token's, the refresh grant's, the application's — so how scopes are compared is settled in a single place instead of once per grant."

Test coverage that must stay green and unchanged: `tests/all/scope_downscoping_rule.rs`, `tests/all/create_token_with_iam.rs`, `tests/all/device_authorization_flow.rs`.

## Steps to Reproduce

1. grep -n 'requested_scopes.is_empty()\|requested.is_empty()' services/service-com-amazonaws-ssooidc-awsssooidcservice/src — three handler copies.
2. Read src/state.rs:1130-1138 for the fourth copy inside rotate_refresh_token.
3. Compare with src/state.rs:400-405, where the crate states that the comparison half of the rule is deliberately written once.
