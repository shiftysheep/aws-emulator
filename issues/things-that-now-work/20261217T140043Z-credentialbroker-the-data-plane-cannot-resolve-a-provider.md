Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: credentialbroker.get-api-key-follows-referenced-secret-until-provider-deleted credentialbroker.get-oauth-token-client-credentials-caches-until-forced credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow
Issue-Shape-Id: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Key: credentialbroker|GetApiKey|ResourceNotFoundException
Issue-Key: credentialbroker|GetOAuthToken|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Trace-Services: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 07804ab69080caee43ef01ed3930b00bf10ecb9b

# credentialbroker: the data plane cannot resolve a provider the control plane created, and its provider not-found refusal is worded by the emulator

> _Note: this issue was identified against the code base at commit `07804ab69080caee43ef01ed3930b00bf10ecb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApiKey

## Description
TWO net-new causes on the credentialbroker data plane (com.amazonaws.credentialbroker#AWSTesseraDataPlane, sdkId 'CredentialBroker', restJson1), found replaying the behavioral suite. BOTH causes must be closed before this issue is submitted.

Related open issue: 20261217T105943Z-credentialbroker-the-data-plane-cannot-resolve-a-control.md describes the same registry split from the WIRE corpus (its Cause 1, GetApiKey only). It does not carry these behavioral check ids and does not cover GetOAuthToken, so this issue is filed separately and names it; closing one does not close the other's replay keys.

Cause 1 of 2: every data-plane operation that takes a credentialProviderArn 404s on a provider that was just created through the control plane, so create-then-use is impossible for both GetApiKey and GetOAuthToken.
  AWS: Smithy (AWSTesseraDataPlane): GetApiKey, POST /GetApiKey, success 200, input GetApiKeyRequest.credentialProviderArn (required, @pattern ^arn:(aws|...):credentialbroker:[a-z0-9-]{1,64}:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}$), output GetApiKeyResponse.apiKey (required, @length 1..65536, @sensitive); GetOAuthToken, POST /oauth2/token, success 200, same credentialProviderArn member plus grantType (required enum), output accessToken/expiresAt/sessionStatus. Both declare ResourceNotFoundException (HTTP 404). The data plane models NO operation that creates a provider: a provider is created on the control plane (CreateCredentialProvider in credentialbroker-control) and the data plane is documented to resolve the ARN the control plane handed back once that provider reports READY. The checks create a pool and a provider on the control plane, poll GetCredentialProvider until status READY (and, for the API-key check, verify the provider reports providerType API_KEY with apiKeySecretSource EXTERNAL and the referenced secret's ARN/JSON key), and then call the data plane with the ARN the control plane returned.
  Emulator: the very first data-plane call is refused with HTTP 404 ResourceNotFoundException, message "Credential provider arn:aws:credentialbroker:<region>:<account>:credentialproviderpool/<poolId>/credentialprovider/<providerId> does not exist.", for a provider the control plane created and reported READY moments earlier. All three checks die on that call (GetApiKey in one, GetOAuthToken in two), so nothing downstream of it (key retrieval, the secret-rotation follow, token caching, grant-type refusal) is exercised at all. The data-plane crate keeps its OWN provider registry, documented at services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/state.rs:1-30 as arriving only through put_provider ("no handler ever invents a provider") and pre-seeded with two fixed bootstrap providers; the control plane's CreateCredentialProvider writes into a different store, so no client-created ARN is ever resolvable.
  Why: the documented purpose of the broker's data plane — a workload fetching the key or token held by a provider its operator created — is unreachable. A client gets a not-found for a resource the control plane reports READY, and there is no data-plane API it could call to register the provider, so there is no workaround. Any SDK retry on 404 never succeeds.
  Fix: provider resolution in the data-plane crate's state (src/state.rs) and the per-operation lookups in src/ops/get_api_key.rs and src/ops/get_oauth_token.rs — resolve a credentialProviderArn against the providers the control plane holds (one shared registry, or the control plane publishing created providers into the data-plane registry), including the provider's allowed grant types and its apiKeySecretReference, so GetApiKey reads the key out of the referenced Secrets Manager secret (honoring apiKeySecretSource EXTERNAL and apiKeySecretJsonKey) and GetOAuthToken issues/caches a token for it.
  Traces: credentialbroker.get-api-key-follows-referenced-secret-until-provider-deleted, credentialbroker.get-oauth-token-client-credentials-caches-until-forced, credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow.

Cause 2 of 2: the provider not-found message is emulator-authored and does not match AWS's wording for this error class.
  AWS: recorded behavior only (the model documents ResourceNotFoundException at HTTP 404 but not its text). The behavioral check asserts the 404 message for a credentialProviderArn that names no provider begins with the fixed text "Credential provider not found: " and ends with the provider's own id (".../credentialprovider/<credentialProviderId>") — i.e. fixed text "Credential provider not found: " followed by the credentialProviderArn taken verbatim from the request; the error code is ResourceNotFoundException and the status 404.
  Emulator: answers the same 404/ResourceNotFoundException but with the message "Credential provider <credentialProviderArn> does not exist." — a different fixed template built by provider_not_found_message() in src/state.rs, which puts the ARN in the middle and ends with " does not exist." instead of prefixing "Credential provider not found: ". The variable part (the ARN from the request) is correct; the surrounding fixed text is wrong, and the message does not end with the provider id.
  Why: a client or test that matches AWS's refusal text (prefix match on "Credential provider not found: ", or a suffix check on the provider id) does not recognize the emulator's refusal, so a deliberate negative path — confirming a deleted provider can no longer vend its key — reads as an unexpected failure rather than the expected not-found.
  Fix: the shared refusal wording in the data-plane crate's state module (provider_not_found_message), so every operation taking a credentialProviderArn reports a missing provider with AWS's fixed text and the request's ARN.
  Traces: credentialbroker.get-api-key-follows-referenced-secret-until-provider-deleted (also observed as the refusal text on the other two checks).

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: credentialbroker 0/3 (0%), 3 errored.

Cause 1 — all three checks error on their first data-plane call:
  [error] credentialbroker.get-api-key-follows-referenced-secret-until-provider-deleted
    botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetApiKey operation: Credential provider arn:aws:credentialbroker:<region>:<account>:credentialproviderpool/<poolId>/credentialprovider/<providerId> does not exist.
    (the provider was created by control.create_credential_provider with providerConfigurationInput.apiKeyConfiguration.apiKeySecretInput.apiKeySecretReference {secretId: a CreateSecret ARN, jsonKey: 'partnerKey'} and had already been polled to status READY with providerType API_KEY and apiKeySecretOutput {apiKeySecretSource: 'EXTERNAL', apiKeySecretJsonKey: 'partnerKey'})
  [error] credentialbroker.get-oauth-token-client-credentials-caches-until-forced
    ResourceNotFoundException when calling the GetOAuthToken operation: Credential provider <same ARN shape> does not exist.
  [error] credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow
    ResourceNotFoundException when calling the GetOAuthToken operation: Credential provider <same ARN shape> does not exist.
Expected in each: HTTP 200 from the data-plane call for the provider the control plane just created and reported READY (apiKey equal to the referenced secret's JSON member for GetApiKey; an access token for GetOAuthToken).

Cause 2 — message wording for the not-found refusal:
  expected (fixed text): "Credential provider not found: " + the credentialProviderArn from the request (so the message ends with "/credentialprovider/<credentialProviderId>")
  actual:                "Credential provider " + the credentialProviderArn + " does not exist."
  status 404 and code ResourceNotFoundException are correct; only the fixed text differs.

Code read: services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/state.rs:1-30 (the provider registry "arrives through put_provider"; a booted store holds only two seeded bootstrap providers) and :738-742 (provider_not_found_message formats "Credential provider {arn} does not exist.").

## Steps to Reproduce
1. Replay checks credentialbroker.get-api-key-follows-referenced-secret-until-provider-deleted, credentialbroker.get-oauth-token-client-credentials-caches-until-forced and credentialbroker.get-oauth-token-refuses-grant-type-the-provider-does-not-allow from suite simparity-behavioral-aws-v1.
2. Cause 1 (GetApiKey): CreateSecret a JSON secret with a key member, CreateCredentialProviderPool and poll it to READY, CreateCredentialProvider with apiKeyConfiguration.apiKeySecretInput.apiKeySecretReference pointing at that secret, poll the provider to READY, then POST /GetApiKey with the credentialProviderArn the control plane returned — the emulator answers 404 ResourceNotFoundException instead of 200 with apiKey.
3. Cause 1 (GetOAuthToken): create an OAuth2 provider through the control plane, poll it to READY, then POST /oauth2/token with its credentialProviderArn and grantType CLIENT_CREDENTIALS — the emulator answers the same 404 instead of 200 with accessToken.
4. Cause 2: POST /GetApiKey (or /oauth2/token) with a well-formed credentialProviderArn that names no provider (e.g. after DeleteCredentialProvider) and compare the 404 body's message with AWS's wording: it must start with "Credential provider not found: " and end with the provider's own id, not read "Credential provider <arn> does not exist.".
