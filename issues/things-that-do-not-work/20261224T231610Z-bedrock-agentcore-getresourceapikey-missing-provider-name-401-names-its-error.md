Issue-Source: trace-sweep-divergence
Issue-Trace: resource-api-key-provider-name-validation
Issue-Step: task#7
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-api-key-provider-name-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: a18a01610c9fca519258f358c2e0437c9e0dea91

# GetResourceApiKey missing-provider-name 401 names its error shape in a form this surface's recorded wire does not carry

> _Note: this issue was identified against the code base at commit `a18a01610c9fca519258f358c2e0437c9e0dea91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceApiKey

## Description
1 cause.

Cause 1 of 1: the 401 refusal the identities credential surface answers a GetResourceApiKey call that provides no `resourceCredentialProviderName` names its error shape on `x-amzn-errortype` in a different form from the recorded refusal, while the status and the sentence already agree.

  AWS: Smithy (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json): GetResourceApiKey, POST /identities/api-key, input members `workloadIdentityToken` (@sensitive, @length 1..131072, required) and `resourceCredentialProviderName` (CredentialProviderName, @length 1..128, @pattern ^[a-zA-Z0-9\-_]+$, required); modelled errors include UnauthorizedException (errorKind client, @httpError 401) and ValidationException (@httpError 400). For the refusal itself the model says nothing beyond the status, so: recorded behavior only. The recording for a call of this surface that provides no provider name is HTTP 401 carrying the fixed sentence `CredentialProviderName must be provided` (entirely fixed text — no part of it is taken from the request or from state), and the emulator matches both the status and that sentence. What does NOT match is the response's `x-amzn-errortype`: the corpus asserts that header shape-wise, and the bare shape name the emulator writes fails that assertion even though the status (401), the shape named in the body's `__type` and the message all pass. Hypothesis: this credential surface's refusals are rendered by the service stack whose envelope also capitalises the body's `Message` key (the emulator already reproduces that capitalisation from the same recordings), and a stack of that family QUALIFIES the shape on the header with its coral locator — `UnauthorizedException:http://internal.amazon.com/coral/com.amazonaws.bedrockagentcore/` — which is exactly the form the shared helper services/common/src/error_type_locator.rs exists to serve (LOCATOR_ROOT, `namespace_locator`/`shape_locator`, `with_error_type_locator`, `QualifiedErrorTypeOperation`). The shape NAME is unchanged by that form: every SDK resolves the modelled class from the text before the ':' separator, so serving the recorded value does not break a typed catch.

  Emulator: HTTP 401 with `x-amzn-errortype: UnauthorizedException` — the BARE shape name — and body {"__type":"UnauthorizedException","Message":"CredentialProviderName must be provided"}. The bare form is a deliberate choice of the hand-written route, not an oversight: services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/service/resource_credential_provider_name.rs states in its module docs (lines 27-34) that the shape is marked "the BARE shape name on x-amzn-errortype" and that "a value carrying anything after the shape name resolves to no modelled shape", and `unauthorized_response` (lines 148-168) inserts the bare constant. The reasoning is wrong about SDK behaviour (the locator is stripped at the separator) and, more to the point, it is a choice against the recording.

  Why: a client, proxy or test that reads or compares the WHOLE `x-amzn-errortype` value — not just the shape name in front of the separator — sees a value this AWS surface never emits, so a refusal recorded against AWS does not round-trip against the emulator and an error-handling path keyed on the full header value cannot be exercised locally. It is also an inconsistency inside the emulator itself: this one hand-rolled route bypasses the error-type seam the rest of the tree's answers go through.

  Fix: the credential surface's pre-walk refusal route — serve its response through the shared qualified-error-type seam (services/common/src/error_type_locator.rs: `with_error_type_locator` / `QualifiedErrorTypeOperation`, qualified from this service's own Smithy shape id) instead of inserting the bare shape name directly in `unauthorized_response`, so the header carries the recorded form while the body keeps the shape and the sentence it already has.

  Traces: resource-api-key-provider-name-validation#task#7.

Not covered by an existing issue: the replay reports no owning issue for this step, and the neighbouring open reports on this service's refusals — 20261217T033722Z-bedrock-agentcore-request-validation-preempts-authorization-payments-and-cross-account.md (status/class inversion on payments and cross-account runtime calls) and 20261224T024835Z-bedrock-agentcore-lambda-3-refusals-still-diverge-after.md (403 AccessDenied instead of 401 on unsigned gateway MCP calls) — concern other operations and other wrong values, and neither carries this replay key.

## Evidence
Replay of fixture resource-api-key-provider-name-validation, step task#7 (GetResourceApiKey): expected status 401, actual 401 — status, body message and body `__type` all agree; the single reported divergence is `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'UnauthorizedException')`, i.e. the recorded refusal names its error shape in a form other than the bare `UnauthorizedException` the emulator writes. Emulator source confirming the bare form is intentional: services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/service/resource_credential_provider_name.rs lines 27-34 (module docs), line 59 (`const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException"`) and lines 148-168 (`unauthorized_response`, `headers.insert(ERROR_TYPE_HEADER, UNAUTHORIZED_EXCEPTION)`). The shared facility for the qualified form is services/common/src/error_type_locator.rs lines 40-63 and 200-229 (`LOCATOR_ROOT = "http://internal.amazon.com/coral/"`, `namespace_locator`, `shape_locator`).

## Steps to Reproduce
1. POST to the emulator's bedrock-agentcore endpoint at /identities/api-key with a SigV4-signed body that provides a `workloadIdentityToken` but NO `resourceCredentialProviderName` (an absent member, a null one, or an empty string all take this path).
2. Observe HTTP 401 with body {"__type":"UnauthorizedException","Message":"CredentialProviderName must be provided"} and response header `x-amzn-errortype: UnauthorizedException`.
3. Compare the `x-amzn-errortype` value with the recording: the status and the sentence match, the header's form does not (the recorded value qualifies the shape name with this surface's locator rather than standing bare).
4. Re-replay fixture resource-api-key-provider-name-validation, step task#7, to confirm the fix.
