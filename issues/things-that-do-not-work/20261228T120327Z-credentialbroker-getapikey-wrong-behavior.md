Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 21081d09de49de154a47c0293f07d6c4d80ffc37

# GetApiKey tells a keyless API_KEY provider's caller that the provider "is not an API key credential provider"

_Filed: 2026-12-28T12:03:27Z_
_Operation: GetApiKey | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `21081d09de49de154a47c0293f07d6c4d80ffc37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetApiKey` collapses two different states of a resolved provider into one refusal and words that refusal as if only one of them could reach it.

The handler reads the key off a provider of kind `ApiKey` and falls into `api_key_not_found(..)` when either (a) the provider is of another kind (OAuth), or (b) the provider IS an `API_KEY` provider whose configuration names no secret at all. Case (b) is a state this crate's own provider projection documents and deliberately produces — `provider_registry.rs` says such a provider "resolves and holds no key, so the call that wanted the key is refused as the KEY being absent rather than as the provider being absent — the provider is there". Yet the refusal the handler answers for it states the opposite: `api_key_not_found_message` renders "Credential provider {arn} is not an API key credential provider.", an assertion about stored state that is false for case (b) — the control plane holds that record with provider type `API_KEY` — and the handler's own comment at the call site repeats the same false claim ("it is a provider of another kind"). The model's input doc classifies the same way ("The provider must be an API key provider and must be READY"): a keyless `API_KEY` provider satisfies both halves of that sentence and is still told it is not an API key provider, which points a client at the wrong fix (change the provider type) instead of the real one (give the provider a secret).

This is NOT the already-filed GetApiKey/error-response gap (20261227T184833Z), which is about the HTTP *status* chosen when a referenced secret cannot be read; this one is about the body computed for a provider that resolves as an API key provider holding nothing. The status (404) and every existing assertion stay as they are — no test reads this message.

## Evidence

Side 1 — the crate states that a keyless API_KEY provider is refused about the KEY, not about the provider — services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/state/provider_registry.rs:72-77:
```
/// One control-plane provider record as this plane reads it.
///
/// A provider is resolved whatever its configuration holds: an `API_KEY` provider whose
/// configuration names no secret resolves and holds no key, so the call that wanted the key
/// is refused as the KEY being absent rather than as the provider being absent — the provider
/// is there, and the plane that owns it reports it `READY`.
```
and it really does resolve with `kind: ProviderKind::ApiKey` and no key — provider_registry.rs:82-93: `Configuration::apiKeyConfiguration(api_key) => { let held = api_key.api_key_secret_output.as_ref(); CredentialProvider { arn: …, kind: ProviderKind::ApiKey, … api_key: held.map(|held| ApiKeySecret { … }) …`.

Side 2 — the refusal that breaks it — src/ops/get_api_key.rs:166-176:
```
        let held = (provider.kind == crate::state::ProviderKind::ApiKey)
            .then(|| provider.api_key.clone())
            .flatten();
        let Some(secret) = held else {
            // The provider exists but holds no API key — it is a provider of another kind — so
            // there is no key to retrieve for it.
            return Err(api_key_not_found(&input.credential_provider_arn));
        };
```
and the sentence it answers — src/state.rs:709-716:
```
/// How a provider that exists but holds no API key is reported to `GetApiKey`, which
/// retrieves "the API key held by an API key credential provider": there is no such key to
/// find on a provider of another kind.
pub fn api_key_not_found_message(credential_provider_arn: &str) -> String {
    format!(
        "Credential provider {credential_provider_arn} is not an API key credential provider."
    )
}
```
(the handler's `api_key_not_found` doc repeats the same classification — src/ops/get_api_key.rs:217-219: "A provider that exists but is not an API key provider: there is no key held for it to retrieve".)

The model classifies the same way — GetApiKeyRequest$credentialProviderArn (mirrored at src/ops/get_api_key.rs:51-52): "Amazon Resource Name of the credential provider to obtain the key from. The provider must be an API key provider and must be READY." — so a provider the owning plane holds as `API_KEY` and reports `READY` is exactly what the message denies it is.

The case is already built by the fixture and reaches that branch — tests/all/consent_flow.rs:390-398:
```
    /// Hold an API key provider under the ARN `arn` whose configuration names no secret at
    /// all — a provider the owning plane holds and reports `READY`, with no key behind it.
    pub(crate) fn hold_keyless_api_key_provider(&self, arn: String) {
        let configuration =
            control::ops::types::CredentialProviderConfigurationOutput::apiKeyConfiguration(
                control::ops::types::ApiKeyCredentialProviderConfigurationOutput {
                    api_key_secret_output: None,
```
Test coverage: tests/all/api_key.rs:219-262 drives exactly this provider ("An API key provider whose configuration names no secret at all: the provider IS held, so the refusal is about the key and not about the provider", api_key.rs:221-222) but asserts only `status == 404`, `error_code() == "ResourceNotFoundException"`, `resourceId == arn` and that no `apiKey` is carried — the message is unpinned, so wording the refusal about the absent key leaves every existing assertion and every response status unchanged.

## Steps to Reproduce

1. On the control plane, create a credential-provider pool and an API_KEY credential provider whose apiKeyConfiguration references no secret (the fixture's `hold_keyless_api_key_provider`); wait until the owning plane reports it READY.
2. POST /GetApiKey with that provider's ARN.
3. Observe HTTP 404 ResourceNotFoundException with message "Credential provider <arn> is not an API key credential provider." — although the control plane holds the record with provider type API_KEY and reports it READY.
4. Compare with src/state/provider_registry.rs:74-77, which states that this exact record resolves and that "the call that wanted the key is refused as the KEY being absent rather than as the provider being absent — the provider is there", and with the fixture comment at tests/all/api_key.rs:221-222 ("the provider IS held, so the refusal is about the key and not about the provider").
5. Repeat with an OAuth provider (consent_provider()): the same message is answered, so a client cannot tell the two states apart from the body either.
