Issue-Source: trace-sweep-divergence
Issue-Trace: resource-api-key-provider-name-validation
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-api-key-provider-name-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 1ff1a93c321dae4e1a071d76d28a14208fd2cfea

# GetResourceApiKey 401 refusal sends the wrong x-amzn-errortype error shape

> _Note: this issue was identified against the code base at commit `1ff1a93c321dae4e1a071d76d28a14208fd2cfea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceApiKey

## Description
One cause. The AgentCore identity data plane answers the refused GetResourceApiKey call with HTTP 401 and a body the recording accepts, but the `x-amzn-errortype` response header names a different error shape than the recorded wire response does. This service is restJson1 and its error bodies are `{"message"}` only (see `UnauthorizedException`/`AccessDeniedException` below) — they carry no `__type` discriminator — so that header is the WHOLE of the error code on the wire: getting the status and the message right while getting the header wrong still hands an SDK the wrong exception class.

Cause 1 of 1: the 401 refusal of a GetResourceApiKey call (POST /identities/api-key) is reported under an error shape AWS does not name for it.
  AWS: Smithy (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json) — `GetResourceApiKey` POST /identities/api-key, required `workloadIdentityToken` (WorkloadIdentityTokenType @length 1..131072, @sensitive) and required `resourceCredentialProviderName` (CredentialProviderName @length 1..128, @pattern ^[a-zA-Z0-9\-_]+$); modelled errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, UnauthorizedException 401, ValidationException 400. `UnauthorizedException` (httpError 401, single optional `message` -> NonBlankString) is documented as "thrown when the JWT bearer token is invalid or not found for OAuth bearer token based access" and `AccessDeniedException` (403) as the insufficient-permissions verdict. Recorded behavior only for the shape's identity: the recorded response for this step is HTTP 401 carrying an `x-amzn-errortype` whose error shape is NOT `UnauthorizedException`; the fixture asserts that header by SHAPE rather than by literal, so the recording — not this report — is the authority for which shape it is, and the replay withholds the literal. The recorded status (401) and the recorded body both match what the emulator serves, so only the header's error shape is at issue.
  Emulator: answers 401 with `x-amzn-errortype: UnauthorizedException`. Replay detail, verbatim: `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'UnauthorizedException')` (divergence_key `service=bedrock-agentcore|GetResourceApiKey|status=401->401|keys=$headers.x-amzn-errortype`; expected_status 401, actual_status 401, affected_count 1). The 401 is NOT raised by this operation's handler: services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/get_resource_api_key.rs raises only AccessDeniedException 403 (`invalid_workload_access_token()`, `crate::state::authorize`), ResourceNotFoundException 404 (`provider_problem`) and InternalServerException 500 (`missing_state`), and its own module doc states that "the modelled `UnauthorizedException` (401) belongs to the caller's own inbound OAuth bearer credential, which this operation is handed none of" — so the 401 and its header come from the request-auth gate ahead of the handler, which is where the wrong shape is stamped.
  Why: an SDK or CLI selects its exception class from `x-amzn-errortype`. A client that catches the exception class AWS actually raises for this refusal catches nothing here, and the call escapes as an unexpected `UnauthorizedException`; a credential-refresh path keyed on AWS's class never runs, so a workload that would re-mint its identity token or re-authenticate instead surfaces an unhandled error even though the status and the message look correct.
  Fix: the pre-handler request-auth gate that produces this 401 for GetResourceApiKey, together with the error serializer that stamps `x-amzn-errortype` — the refusal must be serialized as the error shape the recording names for a 401 on this route, rather than being folded into the modelled `UnauthorizedException`. Nothing in `ops/get_resource_api_key.rs`'s own refusal set needs to change.
  Hypothesis: the gate maps every 401 it produces onto the operation's modelled 401 shape, so a protocol/credential-layer refusal AWS reports under its own error shape (or under a differently-spelled errortype token for the same class) is reported here as the service's `UnauthorizedException`.
  Traces: resource-api-key-provider-name-validation#task#7.

Not covered by any open issue: of the 47 open bedrock-agentcore issues, the error-class reports (20261102T113600Z-bedrock-agentcore-agentcore-not-found-refusals-diverge-wrong-status-wrong.md, 20261217T033722Z-bedrock-agentcore-request-validation-preempts-authorization-payments-and-cross-account.md, 20261227T213615Z-bedrock-agentcore-delete-path-404s-name-the-wrong.md) concern not-found/validation-vs-authorization refusals on other operations and none names GetResourceApiKey or this replay key; the replay reported this cluster with empty `owned_by` and empty `stub_path`.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, bootstrap_signal false, 129 fixtures, 688 steps, 664 passed, 24 mismatched, 0 errored, 0 blocked, score 96.5%, 14 divergence clusters).

Cluster — service `bedrock-agentcore`, operation GetResourceApiKey, verdict `mismatch`, fixture `resource-api-key-provider-name-validation`, step `task#7`, affected `[resource-api-key-provider-name-validation#task#7]` (affected_count 1), `stub_path` empty, `owned_by` empty:
  expected_status 401, actual_status 401
  detail: `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'UnauthorizedException')`
  divergence_key: `service=bedrock-agentcore|GetResourceApiKey|status=401->401|keys=$headers.x-amzn-errortype`
  Expected: `x-amzn-errortype` naming the error shape the recorded 401 carries for this refusal (asserted by shape; the literal is withheld by the replay).
  Actual: `x-amzn-errortype: UnauthorizedException`.

Only the `$headers.x-amzn-errortype` key diverged in this cluster — the HTTP status (401) and the response body (including `message`) matched the recording — so the divergence is exactly the error shape that header names.

Model citations (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json): `GetResourceApiKey` POST /identities/api-key, success 200, readonly; errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, UnauthorizedException 401, ValidationException 400. `UnauthorizedException` = structure {message -> NonBlankString @pattern ^[\s\S]+$}, errorKind client, httpError 401, doc "thrown when the JWT bearer token is invalid or not found for OAuth bearer token based access". `AccessDeniedException` = same single-member body, httpError 403.

Emulator code: services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/get_resource_api_key.rs lines 8-27 (the documented three-step refusal order) and lines 228-270 (`provider_problem`, `invalid_workload_access_token`, `missing_state`) — the handler constructs no 401 at all, so the 401 and its errortype header are stamped by the request-auth gate ahead of it.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Call replay_wire_corpus() on trace set simparity-wire-aws-v1. The cluster reproduces on every replay.
3. Replay fixture `resource-api-key-provider-name-validation`, step `task#7` — POST /identities/api-key (GetResourceApiKey) with the credential the fixture presents for that step, i.e. the one the recorded service refuses with HTTP 401 rather than with the 403/404 the handler itself raises.
4. Compare ONLY the `x-amzn-errortype` response header against the fixture: the status (401) and the body already match, so that header is the sole divergence to close. The emulator returns `UnauthorizedException`; the recording names a different error shape for that 401.
