Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-api-key-lifecycle
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-api-key-lifecycle wafv2-delete-apikey-nonexistent-rejected
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CreateAPIKey|2xx->2xx|$.APIKey
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 869ab48cea1e3cb2ed79ed9dd7c63d6b7d4673b6

# CreateAPIKey key value still diverges from the recorded APIKey shape after the KMS-blob rendering

> _Note: this issue was identified against the code base at commit `869ab48cea1e3cb2ed79ed9dd7c63d6b7d4673b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAPIKey

## Description
Cause 1 of 1: the APIKey value CreateAPIKey publishes is not of the form the recorded WAF key has, so the fixture's shape assertion on $.APIKey fails.

AWS: Smithy (services/service-com-amazonaws-wafv2-awswaf-20190729/smithy-model) — CreateAPIKey takes Scope (required, CLOUDFRONT|REGIONAL) and TokenDomains (required, APIKeyTokenDomains @length min 1) and answers CreateAPIKeyResponse$APIKey, target shape APIKey: string, @length(1..2048), @pattern \S; APIKeySummary$APIKey documents it as "The generated, encrypted API key. You can copy this for use in your JavaScript CAPTCHA integration." and GetDecryptedAPIKey "returns your API key in decrypted form". The model constrains nothing beyond that width band and the no-whitespace pattern, so for the token's rendering this is recorded behavior only: the recording does not assert the key's literal bytes (a key is minted per call and carries fresh randomness) — it asserts the key's SHAPE, i.e. the published form every WAF-issued key has (its width or width band, its alphabet, its padding, its leading signature). The replayed step records that assertion as '<shaped-not-asserted>' and reports the emulator's value as not satisfying it. Status and body of the step are otherwise correct: the recorded response is 200 and the emulator answers 200.

Emulator: CreateAPIKey answers 200 with a key the wafv2 crate renders itself. It seals the key's record (generation byte, scope byte, version, creation millis, a 16-byte identifier, then the normalized token domains separated by \n) with AES-256-GCM into a fixed-width data region, prepends a fixed 5-byte blob signature plus a 120-byte handle/nonce region and appends the 16-byte GCM tag, and publishes the resulting 397-byte envelope as PADDED standard base64 (alphabet A-Za-z0-9+/, '=' padding). Every key therefore comes out at one fixed width of 532 characters, always beginning with the same signature characters 'AQICAHh' (the 5-byte signature 01 02 02 00 78) and always ending in '=='. The replayed value is e.g. 'AQICAHh6IGHMGQxqtEThd1AfdMASw47ltmMpBjRmKoZxVllsFRNxD5cDxbYCJ/Vy...kycAWhai337B3A==' — 532 characters, standard-alphabet, padded. That satisfies APIKey's @length and @pattern but is still not the shape the recording asserts, so the step diverges on $.APIKey.

This is the SAME cluster that several now-resolved issues attacked with different renderings, and each rendering was rejected by the same assertion: 20261108T045108Z (wrong form), 20261119T053105Z (wrong width), 20261122T142826Z and 20261205T200642Z and 20261208T133833Z and 20261212T033142Z and 20261213T005341Z (synthesis still fails the recorded shape) and most recently 20261221T045831Z, whose state was an UNPADDED standard-base64 92-character value whose width tracked the token domain's own length. The current build has moved to the fixed-width padded KMS-signature blob described above and the assertion still fails, so the remaining degrees of freedom — the published width (or width band), the alphabet (standard vs. URL-safe), whether the value is padded, and whether it carries a fixed leading signature at all — are what a fix has to settle against WAF's published key form rather than re-render again. No OPEN issue carries this step's replay key (the replay reports owned_by empty for this cluster), and a resolved issue does not cover a failure that still replays.

Why: the APIKey value is an opaque token a client copies verbatim into its JavaScript CAPTCHA integration (the integration script loaded from ListAPIKeys' ApplicationIntegrationURL) and hands to other tooling. Anything that recognises, validates, sizes or stores a WAF API key by its published form — an SDK, a CAPTCHA front end, a config schema, a fixture assertion — rejects or mis-handles the emulator's token. The emulator reads its own token back happily on DeleteAPIKey and GetDecryptedAPIKey, so the divergence is invisible inside the emulator and only surfaces in the client that consumes the key.

Fix: the APIKey minting and rendering in the wafv2 crate's API-key state — the coder the envelope is written with, the fixed width constants, and new_api_key — together with the matching reader (the envelope parser and the is-shaped predicate) so the form a key is ACCEPTED in stays the form it is handed OUT in. Nothing in the handler, the serializer or the store needs to change: the operation's status, error set and body shape all replay correctly.

Traces: wafv2-api-key-lifecycle#task#1 (representative) and wafv2-delete-apikey-nonexistent-rejected#task#4 (same cluster, affected_count 2). Rendering code: services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/api_keys.rs — api_key_coder and the API_KEY_BLOB_SIGNATURE / API_KEY_HEADER_LEN / API_KEY_ENVELOPE_LEN / API_KEY_RENDERED_LEN constants (lines 60-250) and new_api_key.

## Evidence
Replay of fixture wafv2-api-key-lifecycle, step task#1 (CreateAPIKey, Scope=REGIONAL with one token domain): verdict mismatch, expected status 200, actual status 200, divergence_key 'service=wafv2|CreateAPIKey|status=200->200|keys=$.APIKey'. Detail: "$.APIKey: value_mismatch (expected '<shaped-not-asserted>', got 'AQICAHh6IGHMGQxqtEThd1AfdMASw47ltmMpBjRmKoZxVllsFRNxD5cDxbYCJ/VyhKiIA0lRjNdnGDAPNp8mpYK6x9OokNByqm+/gx+xRLqjP7F8N0LWuo4ScYshA6MQ7NdC/Pma7fGqaGsB01EQ8O2PTQVAJAdF0+xOuhDFxEg7JlW9uZZPmpuTJmzJnXaT0VAIuVbVU3oWrQyAoUGiRb+3cgfozC38lD2tpXGfNQP0iVoD4Yju1luNzUrSMUdC7klqF2T4HyXogLQ+tm1ik90+tfB5sAE8S6nN2x0I26pvgng/rBU5o61BoowqwM/scCMTLbmI7o4foIJEAPI/Y/Y8ffXJ+qcLJ7TEX0GRuRnbp+FZYQZzN/R0dXAkpnRdhef0qM7sBdkmykdEr8UPgi0lrT4UF+AIEEjk+pVArVP/e+HFM83QOfDEgJ2mogi9Q2pYGAQOxFqrhFkjUMoubeFQkVHyG82/IpyHtki/70F8pYXR47d9u6fpMmJVsGY9WvWnKycAWhai337B3A==')". affected: ['wafv2-api-key-lifecycle#task#1', 'wafv2-delete-apikey-nonexistent-rejected#task#4'], affected_count 2, stub_path empty, owned_by empty (no open issue carries this replay key).

Expected per the model: APIKey @length(1..2048), @pattern \S — both satisfied by the emulator's value, so the divergence is in the published FORM the recording asserts, not in the modelled constraints.

Expected per the recording: a key of WAF's published form (the shape assertion). Actual: a fixed-width 532-character padded standard-base64 rendering of a 397-byte envelope (5-byte signature 01 02 02 00 78 -> leading 'AQICAHh', 120-byte handle/nonce region, 256-byte sealed data region, 16-byte AES-GCM tag), identical in width, leading characters and trailing '==' for every key regardless of the request's token domains. Source confirming the rendering is deliberate: services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/api_keys.rs, API_KEY_BLOB_SIGNATURE (line 66), API_KEY_HANDLE_REGION_LEN (line 74), API_KEY_ENVELOPE_LEN (line 238), API_KEY_RENDERED_LEN (line 242) and api_key_coder (lines 288-299, base64 STANDARD with padding).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture wafv2-api-key-lifecycle.
2. At step task#1 the harness calls wafv2 CreateAPIKey with Scope=REGIONAL and a single token domain; the response is 200.
3. Read $.APIKey from that 200 body: it is a 532-character padded standard-base64 string beginning 'AQICAHh' and ending '=='; repeat the call with a different number and length of token domains and the width, leading characters and padding are unchanged.
4. Compare it with the recorded response's asserted key shape: the step reports $.APIKey as value_mismatch against '<shaped-not-asserted>'. The same divergence replays at wafv2-delete-apikey-nonexistent-rejected#task#4.
