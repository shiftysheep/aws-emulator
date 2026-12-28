Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 0c042f8f1b8a1a5931e81783ebcc2cec55f71017

# CompleteOAuthSessionBinding mints and caches an AUTHORIZATION_CODE token without the allows_grant check both siblings apply

_Filed: 2026-12-27T19:14:06Z_
_Operation: CompleteOAuthSessionBinding | Class: validation_

> _Note: this issue was identified against the code base at commit `0c042f8f1b8a1a5931e81783ebcc2cec55f71017`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CompleteOAuthSessionBinding` resolves the session's provider through the same helper its siblings use (`provider_registry::resolved_provider`) and then mints a token with `grant_type: CONSENT_GRANT` and caches it under `TokenCacheKey::new(provider_arn, CONSENT_GRANT, ...)` — without ever asking whether that provider allows the AUTHORIZATION_CODE grant. Both sibling handlers in this crate ask exactly that question of exactly that record before they vend anything: `StartOAuthSession` refuses with ValidationException/GRANT_TYPE_NOT_ALLOWED when the provider does not allow the consent grant, and `GetOAuthToken` refuses the named grant the same way. The provider's `allowedGrantTypes` is mutable on the owning plane (UpdateCredentialProvider replaces `providerConfigurationInput`), so a provider that allowed AUTHORIZATION_CODE when a session was started can stop allowing it before the binding call arrives. The binding then succeeds, writes an access token onto the session and inserts it into the token cache under a grant the provider no longer allows — a token that neither `GetOAuthToken` (refused: GRANT_TYPE_NOT_ALLOWED) nor `StartOAuthSession` (refused on the same check, before its cache shortcut) will ever hand back, so the write is both inconsistent with the siblings and unreachable.

## Evidence

Sibling 1 — src/ops/start_o_auth_session.rs:228-239:
```
        // Consent is the AUTHORIZATION_CODE grant, so a provider that does not allow that
        // grant has no consent flow to start: "the grant type you name must be one the
        // provider allows".
        if !provider.allows_grant(CONSENT_GRANT) {
            return Err(validation_exception(
                crate::state::grant_type_not_allowed_message(
                    CONSENT_GRANT,
                    &provider.allowed_grant_types,
                ),
                crate::state::GRANT_TYPE_NOT_ALLOWED,
            ));
        }
```
Sibling 2 — src/ops/get_o_auth_token.rs:231-239:
```
        if !provider.allows_grant(&input.grant_type) {
            return Err(validation_exception(
                crate::state::grant_type_not_allowed_message(...),
                crate::state::GRANT_TYPE_NOT_ALLOWED,
            ));
        }
```
This handler — src/ops/complete_o_auth_session_binding.rs:201-220 — resolves the same record and mints straight away, with no `allows_grant` anywhere in the file:
```
        let Some(provider) =
            crate::state::provider_registry::resolved_provider(&*self.engine, &provider_arn, now)
        else {
            return Err(provider_not_found(&provider_arn));
        };
        let sequence = store.next_sequence();
        let expires_at = crate::state::instant_after(now, provider.cached_token_lifetime());
        let access_token = crate::state::mint_access_token(
            &provider,
            &crate::state::TokenGrant {
                grant_type: CONSENT_GRANT,
```
and caches it at src/ops/complete_o_auth_session_binding.rs:236-242 under `TokenCacheKey::new(&provider_arn, CONSENT_GRANT, ...)`.

The grant list the check reads is mutable on the owning plane: services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/src/ops/update_credential_provider.rs:187-221 replaces the provider's `provider_configuration` (which is where `allowedGrantTypes` lives — src/state/provider_registry.rs:106 `allowed_grant_types: oauth.allowed_grant_types.iter().cloned().collect()`).

Test coverage: no test in tests/all covers a provider whose grant list changes between the start and the binding (grep for UpdateCredentialProvider / allowedGrantTypes in tests/all matches only tests/all/control_plane_created_providers.rs:300 and :447, both create-time lists), so no existing test pins the current behaviour.

## Steps to Reproduce

1. Create a pool and an OAuth credential provider whose `allowedGrantTypes` contains AUTHORIZATION_CODE; wait for READY.
2. POST /StartOAuthSession for that provider and keep the returned `sessionUri` (status IN_PROGRESS).
3. Call UpdateCredentialProvider on the control plane with an `oauthConfiguration` whose `allowedGrantTypes` is `["CLIENT_CREDENTIALS"]`.
4. POST /CompleteOAuthSessionBinding with the stored `sessionUri`: it answers 200, the session is COMPLETED and a token is minted and cached under `(provider, AUTHORIZATION_CODE, ...)`.
5. POST /oauth2/token with `grantType: AUTHORIZATION_CODE` and that `sessionUri`, and POST /StartOAuthSession again: both are refused with ValidationException/GRANT_TYPE_NOT_ALLOWED by the sibling check the binding skipped, so the token the binding minted can never be retrieved.
