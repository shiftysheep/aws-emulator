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
Issue-Commit: a0fdc479953f2b6d341c73eebb74c85f99153116

# wafv2 CreateAPIKey publishes every API key at one fixed 532-character width

> _Note: this issue was identified against the code base at commit `a0fdc479953f2b6d341c73eebb74c85f99153116`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAPIKey

## Description
1 cause. Cause 1 of 1: the `APIKey` value wafv2 `CreateAPIKey` answers does not have the form a WAF-issued API key has — every key this emulator mints is rendered at ONE constant width, independent of the definition it was minted over, and the replay checker reports the member as `value_mismatch` on every CreateAPIKey step in the corpus (fixture `wafv2-api-key-lifecycle`, step `task#1`; the same cluster also covers `wafv2-delete-apikey-nonexistent-rejected#task#4`).

AWS: Smithy: `CreateAPIKeyResponse.APIKey` targets `APIKey` — `@length(min 1, max 2048)`, `@pattern(\S)` — documented as "The generated, encrypted API key. You can copy this for use in your JavaScript CAPTCHA integration." (`APIKeySummary$APIKey` carries the same shape and doc). The model constrains nothing about the value's internal form beyond that, so the REQUIRED form here is recorded behavior only: the recording asserts the member's SHAPE rather than a literal (expected `<shaped-not-asserted>`), i.e. the value must have the form a real WAF-issued, encrypted key value has, and the checker evaluates the emitted value against that shape. Status in the recording is 200, and the emulator also answers 200 — the divergence is in the value alone, not the status or the error class. Hypothesis (neither the model nor the recording states the sealing format): AWS seals the key's actual definition, so the published ciphertext's width tracks what was sealed rather than being padded out to a single constant for every key.

Emulator: answers 200 and a value that is always the same width: standard-alphabet, padded base64 (`state::api_keys::api_key_coder` = `base64::engine::general_purpose::STANDARD`) over a 397-byte envelope — a 5-byte fixed blob signature `01 02 02 00 78` (so every key begins with the same `AQICAHj` prefix), a 120-byte handle region, a 256-byte data region, and a 16-byte AEAD tag — which renders as exactly 532 characters for every key (`API_KEY_RENDERED_LEN`). The data region is deliberately the WHOLE per-key byte budget (`MAX_API_KEY_DATA_BYTES = 256`) with the record written into it and the remainder zero-filled, so a key over one short token domain and a key over five long ones are published at identical width. The emitted value satisfies `APIKey`'s own `@length`/`@pattern` (532 <= 2048, no whitespace), which is why the step still returns 200; what the checker rejects is its form.

Why: the API key is a value a client copies verbatim out of the response and into its JavaScript CAPTCHA integration, and hands back to `DeleteAPIKey` / `GetDecryptedAPIKey`. A client that carries keys of the form AWS issues — sized or formatted per its own fixtures, stored in a field sized from real keys, or asserted against a recorded key's shape in a test — sees a key of the wrong form from this emulator, so integration code and tests that are correct against AWS fail here even though the call reported success. The fault is symmetric and therefore load-bearing: the reader `is_api_key_shaped`/`api_key_envelope` rejects outright any value whose length is not exactly `API_KEY_RENDERED_LEN`, so a key of AWS's real shape handed back to this emulator is refused as not a key at all. Writer and reader must be corrected together or one half starts rejecting the other's keys.

Fix: the wafv2 API-key VALUE rendering in the service state — `crate::state::new_api_key` and the envelope constants it composes the blob from, together with the matching reader (`api_key_envelope` / `is_api_key_shaped` / `decrypt_api_key`) that admits a value only at that one width. Not the `CreateAPIKey` handler's control flow: the handler's validation, quota refusals and store bookkeeping all behave as recorded and every other step of these two fixtures passes. The emulator's stored record beside the key (`ApiKeyEntry`, what `ListAPIKeys` enumerates) is not implicated either.

No existing open issue covers this member. Named only so a fixer can tell them apart: `20261227T125036Z-wafv2-publishes-applicationintegrationurl-on-the-public-captcha-sdk.md` owns `$.ApplicationIntegrationURL` on `ListAPIKeys`/`GetWebACL` and happens to cite the same two fixtures, and `20261217T011258Z-wafv2-validation-clause-elides-a-long-nextmarker-value-instead` concerns `ListAPIKeys` paging refusals; neither touches `$.APIKey` on `CreateAPIKey`.

Traces: `wafv2-api-key-lifecycle#task#1`, `wafv2-delete-apikey-nonexistent-rejected#task#4`.

## Evidence
Replay of simparity-wire-aws-v1: 142 fixtures, 796 steps, 782 passed, 14 mismatched, score 98.2%. Emulator was serving: /__admin/health answered 200 and the :35945 data listener accepts.

Cause 1 — wafv2 CreateAPIKey, fixture `wafv2-api-key-lifecycle` step `task#1`, expected status 200, actual status 200, verdict `mismatch`:
  $.APIKey: value_mismatch (expected '<shaped-not-asserted>', got 'AQICAHjuD1X5y8Z20OuNULDPpeClo56X1YoUAtjMvpN53DGQaMLwEvyw7ade2mXmYDrwZd+BFbsev4drwEDf/qaRqoAlBKr8ea7C4fJnAzNCeyZFvOmpU+MExTaC5C7ucghjLW9FWGtYlPjkb0L1orbP453YtN/MbutkDGNrZmZM9vcmwfsQDbCpmbTks77R7haB8CqNUl2ddApns+XGpKz0WgvAHAQCN7retNYUP8fSUORVnTcfNv+r+ZBCjsFH7MG6ZcXsQHTzQ03lWfookWb77waW4HnJDRxIeXBj03D7n0LtPQiRCmEpTR7W8OX/XUucWXIXG7TLWsyoknYDmHSIIQPtDlIa96dFlJPKD6YO0E4L3/DSsYKCEYv7FNK1rz4D1Pp249R50zoFjqomB3PD5tCJ9fCz912XBuy+V5Fx4ctg6iA1lcHVhCYKqQQqDq3q3WsbP5UPAdBmMcruAiLlNKEuDB8aMQOStduNKHZ0ijWdbO4apEyyNdrD146Htp4vg4lsbGU2nR7cmg==')
  divergence_key: service=wafv2|CreateAPIKey|status=200->200|keys=$.APIKey
  affected_count 2: wafv2-api-key-lifecycle#task#1, wafv2-delete-apikey-nonexistent-rejected#task#4
  owned_by: (none)   stub_path: (none)

The particular bytes above are a per-run sealing and are NOT the requirement — the key carries fresh randomness per mint by design, and the recording asserts no literal. What is invariant, and what is being reported, is the FORM: every value the emulator emits is padded base64 of exactly 397 bytes = 532 characters, opening with the same `AQICAHj` prefix, whatever scope or token-domain set it was minted over.

Source of that invariant in the checkout (for orientation only, the code may have drifted):
  services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/api_keys.rs:66  API_KEY_BLOB_SIGNATURE = [0x01, 0x02, 0x02, 0x00, 0x78]
  services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/api_keys.rs:195 MAX_API_KEY_DATA_BYTES = 256 (the data region is the whole budget, zero-filled)
  services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/api_keys.rs:238 API_KEY_ENVELOPE_LEN = 141 + 256 = 397 bytes
  services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/api_keys.rs:242 API_KEY_RENDERED_LEN = 532 characters, one width for every key
  services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/api_keys.rs:531 api_key_envelope() refuses any value whose length != API_KEY_RENDERED_LEN
  services/service-com-amazonaws-wafv2-awswaf-20190729/src/ops/create_api_key.rs:316 the handler answers crate::state::new_api_key(...) verbatim

Model checked: smithy_query(query="operation", operation="CreateAPIKey") -> output APIKey: target APIKey, length {min 1, max 2048}, pattern "\\S"; smithy_query(query="shape", shape="APIKey,APIKeySummary") -> same constraints, doc "The generated, encrypted API key...". Nothing in the model fixes a width, so the 200 status is correct and only the value's form diverges.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay fixture `wafv2-api-key-lifecycle` and inspect step `task#1` (wafv2 CreateAPIKey, REGIONAL scope over the fixture's token domains). The response is 200 and `$.APIKey` is a 532-character padded standard-base64 string beginning `AQICAHj`.
3. Repeat with a different definition — e.g. one short token domain vs. five long ones, and either Scope — and measure `len($.APIKey)` each time. It is 532 characters every time: the published width is invariant to the definition, because the sealed data region is padded out to the full 256-byte per-key budget.
4. Replay fixture `wafv2-delete-apikey-nonexistent-rejected` and inspect step `task#4` (the second CreateAPIKey in the corpus): same divergence, same cluster. Every CreateAPIKey step in the corpus diverges on this member; no CreateAPIKey step passes.
5. Confirm the reader is bound to the same width: hand `DeleteAPIKey`/`GetDecryptedAPIKey` a key value of any other length and it is refused as not a key at all (`api_key_envelope` length gate), so correcting only the writer would make the emulator reject its own former keys.
6. Expected after the fix: `$.APIKey` has the form a WAF-issued encrypted key value has — in particular its width follows the key definition that was sealed rather than being padded to one constant for every key — while still satisfying `APIKey`'s `@length(1..2048)`/`@pattern(\S)`, and the same value continues to round-trip through `ListAPIKeys`, `DeleteAPIKey` and `GetDecryptedAPIKey`.
