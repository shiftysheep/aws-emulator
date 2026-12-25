Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: 63705d524dc7028843fa12953e9adb42af1afd9a

# The expiry computation is written out three times in state.rs

_Filed: 2026-12-24T17:39:32Z_
_Operation: CreateToken | Class: maintainability_

> _Note: this issue was identified against the code base at commit `63705d524dc7028843fa12953e9adb42af1afd9a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`expires_at`/`is_expired` — "the instant this record stops being usable" plus `now >= expires_at()` — is implemented three separate times in this crate's state module, once per record type (`DeviceAuthorization`, `IssuedToken`, `RefreshGrant`). The three bodies are character-for-character the same computation, including the `i32 -> u64` saturation (`self.expires_in.max(0)`) and the `unwrap_or(0)` fallback; only the name of the start-instant field differs (`created_at` vs `issued_at`). Three copies of one rule can drift: a fix to the saturation or to the inclusive/exclusive boundary in one copy leaves the other two behind, and every caller in both token handlers reads one of them (`create_token.rs:398`, `create_token_with_iam.rs:613`, `state.rs:845`, `state.rs:874-876`, `state.rs:1151`). Factoring the computation into one helper (or one trait over `(start, expires_in)`) leaves every response and every existing test unchanged.

## Evidence

Copy 1 — `services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state.rs:451-461`:
```
impl DeviceAuthorization {
    /// The instant this authorization stops being usable.
    pub fn expires_at(&self) -> SystemTime {
        self.created_at + Duration::from_secs(u64::try_from(self.expires_in.max(0)).unwrap_or(0))
    }

    /// Whether the authorization's lifetime has run out at `now`.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now >= self.expires_at()
    }
}
```
Copy 2 — `src/state.rs:554-564`:
```
impl IssuedToken {
    /// The instant this token stops being usable.
    pub fn expires_at(&self) -> SystemTime {
        self.issued_at + Duration::from_secs(u64::try_from(self.expires_in.max(0)).unwrap_or(0))
    }

    /// Whether the token's lifetime has run out at `now`.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now >= self.expires_at()
    }
}
```
Copy 3 — `src/state.rs:588-598`:
```
impl RefreshGrant {
    /// The instant this refresh token stops being usable.
    pub fn expires_at(&self) -> SystemTime {
        self.issued_at + Duration::from_secs(u64::try_from(self.expires_in.max(0)).unwrap_or(0))
    }

    /// Whether the refresh token's own lifetime has run out at `now`.
    pub fn is_expired(&self, now: SystemTime) -> bool {
        now >= self.expires_at()
    }
}
```
Existing tests that cover all three copies end to end: `tests/all/device_authorization_flow.rs:1082` (`a_device_authorization_past_its_lifetime_is_an_invalid_grant`), `tests/all/create_token_with_iam.rs:718` (`a_grant_past_its_lifetime_is_refused_as_expired`, which ages both an access token and a refresh grant past their lifetimes) and `tests/all/device_authorization_flow.rs:1452-1457` (the refresh-scope rule, which exercises the live-grant path).

## Steps to Reproduce

1. Open services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state.rs.
2. Compare the `expires_at`/`is_expired` bodies at lines 451-461, 554-564 and 588-598: the three are the same computation over a different start-instant field.
3. Change the saturation or the boundary in one of them and note that the other two keep the old rule.
