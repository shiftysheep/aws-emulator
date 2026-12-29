Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 4af530aac95e74a467046df38b14b57bab4c77b0

# StartOAuthSession accepts a plaintext http sessionBindingUrl on a non-loopback host, which the model says must be https

_Filed: 2026-12-29T02:46:26Z_
_Operation: StartOAuthSession | Class: validation_

> _Note: this issue was identified against the code base at commit `4af530aac95e74a467046df38b14b57bab4c77b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SessionBindingUrl`'s own model documentation states the scheme rule the `@pattern` deliberately does not express: https is required except on a loopback host, where http is also accepted. The `@pattern` the framework enforces is `^https?://(\[[0-9A-Fa-f:]+\]|[^\s:/?#\[\]]+)(:[0-9]+)?(/[^\s]*)?$`, which admits `http://` for ANY host, so the rule can only be applied by the handler — and the handler never looks at the scheme.

`StartOAuthSession` validates `sessionBindingUrl` in exactly one way: it compares the value against the provider's registered list (`provider.allows_session_binding_url`), and a provider stored with an empty list "constrains nothing" (state.rs:197-205). So `sessionBindingUrl: "http://attacker.example.com/cb"` — a plaintext return URL on a routable host, which the model says must be rejected — is accepted with 200, a consent session is minted and stored for it, and an `authorizationUrl` is handed back. Nothing anywhere in `src/` inspects the URL's scheme: the only occurrences of a scheme in the crate are the composition of the emulator's own `authorizationUrl` (consent_page.rs:46-52) and the Secrets Manager endpoint (provider_registry.rs:263).

This is not an un-attempted dimension of the member: the handler already has a refusal branch for this very member, with the crate's own `SESSION_BINDING_URL_NOT_ALLOWED` reason on the modelled `ValidationException` — the documented scheme half of the rule is simply not checked there.

## Evidence

Model text that states the rule — smithy_query(query="doc", shape="SessionBindingUrl"):
"A return URL on your own domain that the end user's browser is sent to once they finish granting consent. Register the URLs a provider accepts when you create or update it; a request that starts a consent session must then name one of them.

Must use https, except for a loopback host (localhost, 127.0.0.0/8, or [::1]), where http is also accepted. A port is optional and is matched exactly, so a client listening on a loopback port must register that port."

The constraint the framework does enforce admits http for any host — services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/ops/start_o_auth_session.rs:69-72:
```
//! * `sessionBindingUrl` (SessionBindingUrl, len 1..2048, pattern
//!   ^https?://(\[[0-9A-Fa-f:]+\]|[^\s:/?#\[\]]+)(:[0-9]+)?(/[^\s]*)?$) **required** — The
//!   URL the end user's browser is returned to once they have responded to the consent
//!   prompt. Must match one of the session-binding URLs allowed on the provider.
```

The only check the handler makes on the member — src/ops/start_o_auth_session.rs:240-250:
```
        // `sessionBindingUrl` "must match one of the session-binding URLs allowed on the
        // provider".
        if !provider.allows_session_binding_url(&input.session_binding_url) {
            return Err(validation_exception(
                crate::state::session_binding_url_not_allowed_message(
```
and that check is vacuous for a provider with no registered URLs — src/state.rs:197-205:
```
    /// Whether `url` is a session-binding URL this provider allows. A provider with none
    /// configured constrains nothing; one with a list admits exactly that list.
    pub fn allows_session_binding_url(&self, url: &str) -> bool {
        self.allowed_session_binding_urls.is_empty()
```

No scheme check exists: grep of `services/service-com-amazonaws-credentialbroker-awstesseradataplane/src` for `scheme|http://|https` returns only provider_registry.rs:263 (the Secrets Manager endpoint) and service/consent_page.rs:43-52 (composing this emulator's own `authorizationUrl`).

Test coverage: the suite exercises only the loopback EXCEPTION, never a non-loopback plaintext URL — tests/all/consent_flow.rs:810:
```
            binding_url: "http://127.0.0.1:8080/return",
```
Every other row uses `https://example.com/...` (consent_flow.rs:800, 820). tests/all/token_cache.rs:669 ("a grant or binding url the provider disallows is refused") only covers the registered-list half, so adding the scheme refusal leaves existing assertions untouched.

## Steps to Reproduce

1. Create a pool and an OAuth credential provider that allows AUTHORIZATION_CODE and registers no allowedSessionBindingUrls (or registers the plaintext URL below); wait for READY.
2. POST /StartOAuthSession with {"credentialProviderArn": <arn>, "sessionBindingUrl": "http://attacker.example.com/cb", "scopes": ["openid"]}.
3. Observe HTTP 200 with an authorizationUrl and a sessionUri; the session is stored with session_binding_url = "http://attacker.example.com/cb" (read it back via state::service_state(..).lock().session(&session_uri)).
4. Compare with the SessionBindingUrl documentation: "Must use https, except for a loopback host (localhost, 127.0.0.0/8, or [::1]), where http is also accepted" — a plaintext URL on a routable host had to be refused with the modelled ValidationException, not accepted.
5. Repeat with "http://127.0.0.1:8080/return": this one is the documented exception and must keep succeeding (tests/all/consent_flow.rs:810 depends on it).
