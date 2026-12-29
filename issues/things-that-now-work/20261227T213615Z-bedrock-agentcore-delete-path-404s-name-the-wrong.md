Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-capacity-provider-session-delete-refusals
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-capacity-provider-session-delete-refusals bedrock-agentcore-dataset-generation-delete-identifier-bounds delete-dataset-generation-id-charset-and-suffix-refused
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|DeleteCapacityProviderSession|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|DeleteDatasetGeneration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: a3fa80b779fa3781386864b46583eeb3103558d7

# bedrock-agentcore delete-path 404s name the wrong resource: DeleteCapacityProviderSession and DeleteDatasetGeneration (2 causes)

> _Note: this issue was identified against the code base at commit `a3fa80b779fa3781386864b46583eeb3103558d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCapacityProviderSession

## Description
TWO net-new root causes in the bedrock-agentcore data plane, both on the same fault: a DELETE of a nested resource answers the right status (404) and the right error class (ResourceNotFoundException) but its message names the PARENT container instead of the resource the path addressed, because the handler resolves the parent first and refuses about it. A fixer must close BOTH before submitting.

Cause 1 of 2: DeleteCapacityProviderSession refuses about the capacity PROVIDER instead of the capacity-provider SESSION.
AWS: Smithy (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json): DeleteCapacityProviderSession is DELETE /capacity-providers/{capacityProviderId}/sessions/{sessionId} with @http code 202; capacityProviderId is a @required @httpLabel (CapacityProviderId, @length 12..59, @pattern ^[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}$) and sessionId a @required @httpLabel (SessionId, @length 1..100, @pattern ^[a-zA-Z0-9][a-zA-Z0-9-_]*$); modeled errors include ResourceNotFoundException @httpError 404 and ValidationException @httpError 400. Recorded behavior only: a delete whose path members are both well formed but address no live session is refused 404 ResourceNotFoundException with the message template 'CapacityProviderSession not found: ' + the sessionId from the request path. The lead-in 'CapacityProviderSession not found: ' is FIXED text; the only variable part is the sessionId, taken from the request. AWS reports this about the SESSION even when the named capacity provider does not exist either — it never names the capacityProviderId in this refusal. Hypothesis: AWS resolves the (provider, session) pair as one lookup on this delete path and reports the leaf resource the call addressed.
Emulator: answers 404 ResourceNotFoundException with the control plane's provider-missing sentence instead, of the form 'No capacity provider found with id ' + the capacityProviderId from the path — the wrong resource type, the wrong identifier and a sentence AWS does not produce for this operation. The handler checks control_plane::state capacity_providers for the id and returns control_plane::state::capacity_provider_not_found(...) before crate::state::deprovision_capacity_provider_session is ever consulted, so the modelled session message (crate::state::capacity_provider_session_not_found) is unreachable whenever the provider is absent.
Why: a client deleting a session it believes it holds is told the capacity provider is gone, so its recovery is wrong — it re-creates or re-resolves a provider rather than accepting that the session has already ended, and any log/alarm matching AWS's 'CapacityProviderSession not found: <sessionId>' sentence to tie the refusal to a session id stops matching and loses the session id entirely.
Fix: the not-found arm of DeleteCapacityProviderSession's handler and the order of its two existence checks (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/delete_capacity_provider_session.rs): the provider-existence precondition must not produce this operation's refusal — let the session lookup decide and raise ResourceNotFoundException with 'CapacityProviderSession not found: {sessionId}' (crate::state::capacity_provider_session_not_found) for a path that resolves no live session, whether the provider is absent or merely holds no such session.
Traces: bedrock-agentcore-capacity-provider-session-delete-refusals#task#1.

Cause 2 of 2: DeleteDatasetGeneration refuses about the DATASET instead of the dataset GENERATION.
AWS: Smithy (same model): DeleteDatasetGeneration is DELETE /datasets/{datasetId}/generations/{generationId} with @http code 202; datasetId is a @required @httpLabel (@pattern ^[a-zA-Z0-9_-]{1,110}$) and generationId a @required @httpLabel (@pattern ^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$); modeled errors include ResourceNotFoundException @httpError 404 and ValidationException @httpError 400. Recorded behavior only: a delete whose path members are both well formed but resolve no generation is refused 404 ResourceNotFoundException with the message 'Dataset generation not found' — that sentence is ENTIRELY fixed text, with no variable part: it carries neither the datasetId nor the generationId. AWS reports it about the generation even when the addressed dataset is itself absent.
Emulator: answers 404 ResourceNotFoundException with 'Dataset not found' — a different, emulator-authored sentence naming the parent resource. The handler tests crate::state::generation_dataset_is_held first and returns crate::state::GENERATION_DATASET_NOT_FOUND_MESSAGE, so remove_dataset_generation's own refusal never runs when the dataset is absent.
Why: the two sentences drive different client recovery — 'Dataset not found' sends a caller off to re-create or re-resolve the dataset, while AWS's refusal says only that this generation record is gone (an expected outcome of a repeated or raced delete, which this @idempotent operation invites). SDK tests and retry logic that match AWS's exact 'Dataset generation not found' text to treat the delete as already satisfied stop matching and escalate instead.
Why this is one issue with the above: both are the same parent-before-leaf resolution/wording gate on this service's nested DELETE paths, in the same crate, and both are fixed by making the leaf lookup author the 404.
Fix: the dataset precondition and the not_found helper in DeleteDatasetGeneration's handler (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/delete_dataset_generation.rs, plus the GENERATION_DATASET_NOT_FOUND_MESSAGE constant in src/state.rs): refuse with the fixed text 'Dataset generation not found' for any path that resolves no generation, including one whose dataset does not exist.
Traces: bedrock-agentcore-dataset-generation-delete-identifier-bounds#task#1, delete-dataset-generation-id-charset-and-suffix-refused#task#1.

Neither cause is covered by an open issue. 20261102T113600Z-bedrock-agentcore-agentcore-not-found-refusals-diverge-wrong-status-wrong.md reports the same FAMILY (wrong resource / reworded ResourceNotFoundException) for InvokeAgentRuntime, StopCodeInterpreterSession, GetEvent and BatchCreateMemoryRecords, but names neither of these two operations and carries neither replay key; 20261221T090158Z-bedrock-agentcore-ec2-the-deletecapacityprovidersession-flow-never-settles.md is about the SUCCESS path of DeleteCapacityProviderSession (deprovisioning never settling), not its refusal wording. Both steps must be replayed even if those are closed first.

## Evidence
Both causes from the wire replay of simparity-wire-aws-v1 against the booted emulator (emulator_up=true, bootstrap_signal=false, 688 steps, 24 mismatched).

Cause 1 - fixture bedrock-agentcore-capacity-provider-session-delete-refusals, step task#1, DeleteCapacityProviderSession [mismatch], status 404 on both sides, divergence_key service=bedrock-agentcore|DeleteCapacityProviderSession|status=404->404|keys=$.message:
  $.message: expected 'CapacityProviderSession not found: <sessionId>', got 'No capacity provider found with id <capacityProviderId>'
In the recording the request addressed capacityProviderId 'sim2realnocap-a1b2c3d4e5' (no such provider) and sessionId 'sim2real-session-0001'; AWS answered 'CapacityProviderSession not found: sim2real-session-0001'. Fixed text of the requirement: 'CapacityProviderSession not found: '. Variable part: the sessionId from the request path. Those two identifiers are this recording's request values, not requirements. The emulator's sentence names the provider id and omits the session id altogether.

Cause 2 - fixture bedrock-agentcore-dataset-generation-delete-identifier-bounds, step task#1, DeleteDatasetGeneration [mismatch], status 404 on both sides, divergence_key service=bedrock-agentcore|DeleteDatasetGeneration|status=404->404|keys=$.message; the same cluster also covers delete-dataset-generation-id-charset-and-suffix-refused#task#1:
  $.message: expected 'Dataset generation not found', got 'Dataset not found'
The expected message is wholly fixed text with no variable part - it names no id.

In both clusters the HTTP status (404) and the error class (ResourceNotFoundException) already agree; only the message text diverges, and in both it is the parent container that is reported instead of the addressed resource.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay the wire corpus simparity-wire-aws-v1.
2. Cause 1 - bedrock-agentcore-capacity-provider-session-delete-refusals, task#1: send DELETE /capacity-providers/{capacityProviderId}/sessions/{sessionId} with a well-formed capacityProviderId that names no capacity provider of the account (e.g. one matching ^[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}$ that was never created) and any well-formed sessionId. The emulator answers 404 'No capacity provider found with id <capacityProviderId>'; AWS answers 404 ResourceNotFoundException 'CapacityProviderSession not found: <sessionId>'. Repeat with a provider that DOES exist but holds no such session: AWS answers the same session sentence.
3. Cause 2 - bedrock-agentcore-dataset-generation-delete-identifier-bounds, task#1 (and delete-dataset-generation-id-charset-and-suffix-refused, task#1): send DELETE /datasets/{datasetId}/generations/{generationId} with both path members well formed per their patterns but naming no existing dataset/generation. The emulator answers 404 'Dataset not found'; AWS answers 404 ResourceNotFoundException with the fixed text 'Dataset generation not found'.
4. Compare each response's $.message against the expected text above; status and x-amzn-errortype already match.
