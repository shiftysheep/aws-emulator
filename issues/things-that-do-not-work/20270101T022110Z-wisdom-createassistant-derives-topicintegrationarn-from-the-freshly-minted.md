Issue-Source: trace-sweep-divergence
Issue-Trace: wisdom-assistant-association-error-paths
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wisdom-assistant-association-error-paths
Issue-Shape-Id: com.amazonaws.wisdom#WisdomService
Issue-Key: wisdom|CreateAssistant|2xx->2xx|$.assistant.integrationConfiguration.topicIntegrationArn
Issue-Finder-Service: com.amazonaws.wisdom#WisdomService
Issue-Trace-Services: com.amazonaws.wisdom#WisdomService
Issue-Commit: 008e319a6d0cf5d3399c1cc92cf3eeb576feb681

# wisdom: CreateAssistant derives topicIntegrationArn from the freshly minted assistantId instead of reporting the session's integrated streaming topic

> _Note: this issue was identified against the code base at commit `008e319a6d0cf5d3399c1cc92cf3eeb576feb681`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssistant

## Description
Cause 1 of 1: `CreateAssistant` answers 200, but `$.assistant.integrationConfiguration.topicIntegrationArn` is an ARN the emulator COMPOSES from the assistant it has just minted, rather than the integrated streaming topic the recorded session already holds. Because the emulator's topic name embeds the new `assistantId`, the reported value can never equal a topic ARN that was established before that assistant existed, so the member cannot round-trip for any session that carries the topic forward.

AWS: recorded behavior only for the value's provenance; the Smithy model (services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json) states the shape but not the rule. `CreateAssistant` is POST /assistants, success 200, and its input has NO topic member at all (clientToken, name [required, @length 1..255, @pattern ^[a-zA-Z0-9\s_.,-]+], type [required, AssistantType=AGENT], description, tags, serverSideEncryptionConfiguration); errors AccessDeniedException 403, ConflictException 409, ServiceQuotaExceededException 402, ValidationException 400. The value appears only on output: `AssistantData.integrationConfiguration` -> `AssistantIntegrationConfiguration.topicIntegrationArn`, target GenericArn, @length 1..2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$, documented as "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages." The recording binds that ARN as the session variable `topic_arn` and the step under replay is graded against that ALREADY-BOUND binding, not against a value captured at this step. The requirement is an identity, never a literal: the ARN reported at create is the integrated streaming topic the session holds for that account/assistant, reported unchanged here and by every later read of the assistant. Hypothesis: AWS integrates ONE streaming topic that the session established before the assistant was created (which is why the binding already exists at this step), rather than minting a topic per assistant; the model does not state this, and the recording shows only that the expected ARN pre-dates the assistant. Region, 12-digit account id and any generated uuid inside the topic name are per-run values and are NOT part of the requirement; neither status nor error code diverges here, so no error message is at issue.

Emulator: at fixture `wisdom-assistant-association-error-paths` step `setup#1` the replay reports verdict `mismatch`, expected_status 200 and actual_status 200, with detail `$.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch (expected '{{topic_arn}}', got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-7e74caf7-3c29-7dec-f658-d455fc284e8c')`. The handler mints a fresh `assistantId`, leaves its first critical section, then hops into the co-mounted Amazon SNS to create a topic named `<arn-namespace>-assistant-<assistantId>` and stores whatever that returns. The response therefore names a brand-new topic whose NAME is a function of the brand-new assistant id. The `000000000000` account and the `us-west-2` Region in the observed value are per-run and not the defect; the defect is that the topic is derived per-assistant at create time instead of being the session's integrated topic, which is structurally incapable of matching a binding that existed beforehand. Every other member of the projection matched, including `assistantId` and `assistantArn`, so the harness resolves this session's generated ids correctly and this one member is the whole divergence.

Why: a client reads `integrationConfiguration.topicIntegrationArn` from the create response in order to subscribe to the assistant's chat-message stream, to assert on it, or to hand it to a downstream call. Against the emulator it receives an ARN for a topic the integration does not actually stream through, so the subscription is made against the wrong topic and no chat message ever arrives; any flow that established the integrated topic first and then created the assistant sees the two disagree, and a later step keyed on the session's topic no longer resolves.

Fix: the CreateAssistant handler's topic provisioning and the member it writes onto the assistant record — the `assistant_streaming_topic::provision` hop and the second critical section that stores `topic_integration_arn` — together with the single rendering of the topic shared by the two co-hosted models of this endpoint, whose `topic_name` is what keys the topic to the new assistant id. The reported ARN must be the integrated streaming topic the account/session holds, must not be derived from the freshly minted assistantId, and must stay identical across the create response and every later GetAssistant/ListAssistants read.

NOTE FOR THE FIXER — this divergence has REGRESSED four times. Four issues on this exact divergence_key are already in the resolved folder: 20261030T103839Z-wisdom-createassistant-fabricates-a-per-assistant-topicintegrationarn-instead.md (which diagnosed precisely this: a per-assistant fabrication instead of the account's integrated topic), 20261122T235416Z-wisdom-createassistant-reports-a-q-in-connect-named.md, 20261130T224134Z-wisdom-createassistant-reports-a-streaming-topicintegrationarn-that-does.md and 20261225T142322Z-wisdom-createassistant-reports-a-streaming-topic-arn-that-is.md. A resolved issue covers nothing, and this step still diverges, so the per-assistant derivation is the part that keeps being reinstated; a fix that only changes WHICH service composes the per-assistant name will regress again. No OPEN issue covers it (the cluster carries no `owned_by`); the open wisdom issues concern message templates, ListAIAgents, UpdateContent and CloudFormation/Service Quotas registration and do not touch the assistant's integration configuration.

Traces: wisdom-assistant-association-error-paths#setup#1 (CreateAssistant, 200 vs 200, body value mismatch on $.assistant.integrationConfiguration.topicIntegrationArn).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health answered 200 and the data listener accepts; bootstrap_signal false; 175 steps, 169 passed, score 96.6%). One divergence cluster, service `wisdom`:

  fixture_id:      wisdom-assistant-association-error-paths
  step_key:        setup#1
  operation:       CreateAssistant
  service:         wisdom
  verdict:         mismatch
  expected_status: 200
  actual_status:   200
  detail:          $.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch
                   (expected '{{topic_arn}}',
                    got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-7e74caf7-3c29-7dec-f658-d455fc284e8c')
  divergence_key:  service=wisdom|CreateAssistant|status=200->200|keys=$.assistant.integrationConfiguration.topicIntegrationArn
  affected:        wisdom-assistant-association-error-paths#setup#1 (affected_count 1)
  stub_path:       (none)    owned_by: (none)

Expected: the response reports at $.assistant.integrationConfiguration.topicIntegrationArn the integrated streaming-topic ARN the recorded session already holds (its `topic_arn` binding), reported unchanged.
Actual: the response reports a different ARN — one for a topic the emulator provisions at create time under the name `wisdom-assistant-<new assistantId>`. Because the name embeds the id minted during this very call, no value the session bound earlier can ever match it. The Region, the 000000000000 account and the uuid are this run's values and are not the requirement; the requirement is that the reported ARN be the session's integrated topic.

Status, error code and headers did not diverge — the divergence is confined to this one body member; all sibling members of AssistantData (assistantId, assistantArn, name, type, status, description, tags) matched.

Model evidence (smithy_query, services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json):
  CreateAssistant: http POST /assistants, code 200, @idempotent; input CreateAssistantRequest members clientToken (ClientToken, @idempotencyToken, @length 1..4096), name (required, @length 1..255, @pattern ^[a-zA-Z0-9\s_.,-]+), type (required, AssistantType), description, tags, serverSideEncryptionConfiguration — NO topic member; output CreateAssistantResponse.assistant -> AssistantData; errors AccessDeniedException 403, ConflictException 409, ServiceQuotaExceededException 402, ValidationException 400.
  AssistantData.integrationConfiguration -> AssistantIntegrationConfiguration.topicIntegrationArn: GenericArn, @length 1..2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$, doc "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages." (The observed value satisfies the @pattern — this is a value divergence, not a shape divergence.)

Emulator code path:
  services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs:255 — `let assistant_id = crate::state::new_resource_id();` (fresh uuid minted for this call)
  services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs:274 — record inserted with `topic_integration_arn: None`
  services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs:298-304 — `service_common::assistant_streaming_topic::provision(ctx.callback(), &region, crate::state::ARN_NAMESPACE, &assistant_id)`
  services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs:310-333 — second critical section writes that ARN onto the record and answers from it
  services/common/src/assistant_streaming_topic.rs:39-41 — `fn topic_name(service_name, assistant_id) -> format!("{service_name}-assistant-{assistant_id}")`, i.e. the topic NAME is keyed to the newly minted assistant id
  services/common/src/assistant_streaming_topic.rs:50-81 — `provision` calls SNS CreateTopic with that name and returns the ARN SNS answers

## Steps to Reproduce
1. git_clone(), then boot the emulator built from that checkout (wisdom mounted beside Amazon SNS, the mount the replay uses).
2. Call replay_wire_corpus() on trace set simparity-wire-aws-v1 and look at fixture `wisdom-assistant-association-error-paths`, step `setup#1`.
3. That step POSTs CreateAssistant to /assistants with a name and type AGENT and receives HTTP 200.
4. Compare $.assistant.integrationConfiguration.topicIntegrationArn in the response against the integrated streaming-topic ARN the session binds as `topic_arn`: the emulator answers a freshly composed `arn:aws:sns:<region>:<account>:wisdom-assistant-<new uuid>` instead, which is the reported value_mismatch. Note that the expected binding pre-dates the assistant, so any name containing the new assistantId must mismatch.
5. Equivalently by hand: establish the session's integrated streaming topic, then call CreateAssistant and read back the returned topicIntegrationArn — it names a different topic; then call GetAssistant/ListAssistants for the same assistant and confirm which ARN the service considers the assistant's integration topic. The create response, the later reads and the session's integrated topic must all name the SAME topic.
6. Regression check: the same divergence_key (service=wisdom|CreateAssistant|status=200->200|keys=$.assistant.integrationConfiguration.topicIntegrationArn) is carried by four issues already in issues/things-that-now-work/, so re-replay this fixture step after the fix rather than relying on those being closed.
