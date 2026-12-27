Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: 9d5618b4b294e33c939a4367621edf0d87532c6f

# The offline-token minting rule is written seven times across this crate's suites, four of them byte-identical

_Filed: 2026-12-22T22:23:24Z_
_Operation: RegisterSubscriptionProvider | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9d5618b4b294e33c939a4367621edf0d87532c6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "what makes a secret value the Red Hat OFFLINE token a registration is accepted for" — a JWT whose payload carries `typ: "Offline"`, the SSO issuer and `scope: "offline_access"`, optionally merged with a row's `exp`/`nbf` window claims — is implemented once per suite in SEVEN of this crate's test files, four of which carry a byte-identical `unix_seconds` + `offline_token(window)` pair and six of which re-declare the same `SSO_ISSUER` literal.

The crate already states where a token primitive shared by several suites lives: `tests/all/harness.rs` holds `base64url`, `jwt`, `token_header`, `SIGNATURE_SEGMENT`, `wait_for_token_validation` and `TOKEN_REFUSAL_MESSAGE`, and it says so in its own words for the analogous case (`denial_message`: "Held HERE rather than per suite because it is one refusal of one surface"). The offline-token payload and the NumericDate conversion are exactly the same kind of value — one credential form of one provider, asserted by several suites — yet each suite carries its own copy, so a change to the form this service accepts (the claim name, the issuer, the NumericDate rendering) has to be made in seven places and the copies can drift apart silently.

The fix is a move, not a behaviour change: lift `unix_seconds`, `SSO_ISSUER` and an `offline_token(window)` beside `jwt`/`token_header` in `tests/all/harness.rs` and have the seven suites call it. Every response and every existing test stays exactly as it is.

## Evidence

Four byte-identical copies of the same two helpers:

- `tests/all/provider_token_window.rs:66`–`87`:
```
fn unix_seconds(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or_default()
}
...
fn offline_token(window: &Value) -> String {
    let mut payload = json!({
        "typ": "Offline",
        "iss": SSO_ISSUER,
        "scope": "offline_access",
    });
    for (claim, value) in window.as_object().expect("a row's window claims are a JSON object") {
        payload[claim] = value.clone();
    }
    jwt(&token_header(), &payload, false)
}
```
- `tests/all/provider_token_not_before.rs:52`–`72` — the same two functions, character for character.
- `tests/all/provider_credential_rotation.rs:44`–`66` — the same two functions.
- `tests/all/stored_token_verdict_agrees_with_status.rs:41`–`63` — the same two functions.

The same payload inlined in three more suites:
- `tests/all/credential_lookup_region.rs:46`–`56`: `fn offline_token() -> String { jwt(&token_header(), &json!({ "typ": "Offline", "iss": "https://sso.example-provider.com/auth/realms/external", "scope": "offline_access", }), false) }`
- `tests/all/one_in_process_client_construction.rs:42`–`52` — the same body.
- `tests/all/provider_credential_validation.rs:82`–`84` — the same three claims.

The duplicated constant: `const SSO_ISSUER: &str = "https://sso.example-provider.com/auth/realms/external";` at `tests/all/provider_token_window.rs:42`, `tests/all/provider_token_not_before.rs:33`, `tests/all/provider_credential_rotation.rs:40`, `tests/all/stored_token_verdict_agrees_with_status.rs:37`, `tests/all/provider_credential_validation.rs:44`.

The home the crate already names for such a primitive — `tests/all/harness.rs:93` `pub fn base64url(..)`, `:110` `pub fn jwt(header: &Value, payload: &Value, pad: bool) -> String`, `:127` `pub fn token_header() -> Value`, `:139` `pub fn wait_for_token_validation()` — and the reason it states for keeping one copy there, at `tests/all/harness.rs:69`–`71`: "Held HERE rather than per suite because it is one refusal of one surface: every operation of this service that is handed a resource ARN states it, so the suites ... compare against the same one sentence."

The form these copies encode is the handler's single rule, at `src/ops/register_subscription_provider.rs:556`–`561` (`const TOKEN_TYPE_CLAIM: &str = "typ";` / `const OFFLINE_TOKEN_TYPE: &str = "Offline";`) and `:591` `fn offline_token_check(credential: &str, now: SystemTime) -> CredentialCheck`.

Test coverage that must stay unchanged: `tests/all/provider_token_window.rs`, `tests/all/provider_token_not_before.rs`, `tests/all/provider_credential_rotation.rs`, `tests/all/stored_token_verdict_agrees_with_status.rs`, `tests/all/provider_credential_validation.rs`, `tests/all/credential_lookup_region.rs`, `tests/all/one_in_process_client_construction.rs`.

## Steps to Reproduce

1. Open `tests/all/provider_token_window.rs` and read lines 42 and 66-87 (the `SSO_ISSUER` constant plus `unix_seconds` and `offline_token`).
2. Open `tests/all/provider_token_not_before.rs` lines 33 and 52-72, `tests/all/provider_credential_rotation.rs` lines 40 and 44-66, and `tests/all/stored_token_verdict_agrees_with_status.rs` lines 37 and 41-63 — the same constant and the same two function bodies.
3. Open `tests/all/credential_lookup_region.rs:46`, `tests/all/one_in_process_client_construction.rs:42` and `tests/all/provider_credential_validation.rs:80` — the same `typ`/`iss`/`scope` payload inlined a third form of the same rule.
4. Open `tests/all/harness.rs` lines 93, 110, 127 and 139: the shared token primitives (`base64url`, `jwt`, `token_header`, `wait_for_token_validation`) every one of those copies already calls, i.e. the module the offline-token form belongs in, and read lines 69-71 for the crate's own statement of why such a value is held there rather than per suite.
