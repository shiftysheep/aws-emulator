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
Issue-Commit: 9597254165f11244d52a32d5d0e4988738f98821

# CreateAssistant reports a streaming topic ARN that is not the assistant's recorded topicIntegrationArn

> _Note: this issue was identified against the code base at commit `9597254165f11244d52a32d5d0e4988738f98821`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssistant

## Description
Cause 1 of 1: `CreateAssistant` answers 200 with an `assistant.integrationConfiguration.topicIntegrationArn` that is not the streaming-topic ARN the fixture binds for the assistant it just created, so the one value the recorded session carries forward for that assistant does not round-trip.

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json) gives `CreateAssistant` NO input member for a topic — input is clientToken/name/type/description/tags/serverSideEncryptionConfiguration — and models the value only on output, as `AssistantData.integrationConfiguration` -> `AssistantIntegrationConfiguration.topicIntegrationArn` (target GenericArn, @length 1..2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$), documented as "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages." The service therefore provisions the topic itself and REPORTS it. The recording for this fixture binds that reported ARN as the fixture variable `topic_arn` and the CreateAssistant response body carries exactly that ARN at `$.assistant.integrationConfiguration.topicIntegrationArn`; the step that followed it in the recorded session is keyed on the same binding. The requirement is the identity, not any particular literal: whatever ARN the service integrates for an assistant is the ARN that assistant's create response — and every later read of that assistant — reports, unchanged. The ARN's account id, Region and the generated assistant uuid inside the topic name are per-run values and are NOT part of the requirement; the fixed part is that the value reported equals the topic the service actually integrated for that assistant.

Emulator: at step setup#1 of fixture wisdom-assistant-association-error-paths the replay reports verdict `mismatch` with expected status 200 and actual status 200, and detail `$.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch (expected '{{topic_arn}}', got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-8bd57dcb-3c03-4c4f-fe47-5e04e1723d26')`. The handler mints the assistant, then hops into the co-mounted Amazon SNS to create a topic named `<arn-namespace>-assistant-<assistantId>` and writes back whatever that returns, so the ARN it reports is a freshly composed one for a freshly minted uuid rather than the topic bound to the assistant the step is replaying. No status or error-code divergence is involved — the whole divergence is the body value.

Why: a client reads the integrated topic from the create response and then uses it — subscribes to it, asserts on it, or passes it to a downstream call — expecting it to name the same SNS topic the service reports for that assistant everywhere else. Getting an ARN that does not match the assistant's bound topic makes the chat-message stream unreachable from the create response: the subscription is made against a topic other than the one the assistant streams through, and any later step keyed on the topic the service first reported no longer resolves.

Fix: the CreateAssistant handler's topic provisioning and the member it writes onto the assistant record — services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs (the `assistant_streaming_topic::provision` hop and the second critical section that stores `topic_integration_arn`), plus the single rendering of the topic in services/common/src/assistant_streaming_topic.rs (`topic_name`/`provision`). The reported ARN must be the topic the service integrated for that assistant and must stay stable across the create response and every later read of the record.

Traces: wisdom-assistant-association-error-paths#setup#1 (CreateAssistant, 200 vs 200, body value mismatch on $.assistant.integrationConfiguration.topicIntegrationArn).

No open issue covers this: the only open wisdom-named issues are CloudFormation resource-type registration gaps (20261109T223435Z-cloudformation-wisdom-...) and a Service Quotas default-quota catalog defect (20261223T065503Z-service-quotas-...), neither of which touches the assistant's integration configuration.

## Evidence
Replay of fixture `wisdom-assistant-association-error-paths`, step `setup#1`, operation CreateAssistant, service wisdom:

  verdict:         mismatch
  expected_status: 200
  actual_status:   200
  detail:          $.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch
                   (expected '{{topic_arn}}',
                    got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-8bd57dcb-3c03-4c4f-fe47-5e04e1723d26')
  divergence_key:  service=wisdom|CreateAssistant|status=200->200|keys=$.assistant.integrationConfiguration.topicIntegrationArn
  affected:        wisdom-assistant-association-error-paths#setup#1 (1 step)
  stub_path:       (none)   owned_by: (none)

Expected: the response reports, at $.assistant.integrationConfiguration.topicIntegrationArn, the streaming-topic ARN bound for this assistant by the recorded session ({{topic_arn}}) — i.e. the topic the service integrated for that assistant, reported unchanged.
Actual: the response reports a different ARN — one the emulator composes for a freshly provisioned topic named `wisdom-assistant-<new assistantId>` in the co-mounted Amazon SNS.

Model evidence (smithy_query, services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json):
  CreateAssistant input members: clientToken, name (required), type (required), description, tags, serverSideEncryptionConfiguration — NO topic member.
  AssistantData.integrationConfiguration -> AssistantIntegrationConfiguration.topicIntegrationArn: GenericArn, @length 1..2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$, doc "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages."

Emulator code path: services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs -> service_common::assistant_streaming_topic::provision(...) -> services/common/src/assistant_streaming_topic.rs topic_name() = "{service_name}-assistant-{assistant_id}".

## Steps to Reproduce
1. Boot the emulator built from this checkout (wisdom mounted beside Amazon SNS, the same mount the replay uses).
2. Replay the wire corpus `simparity-wire-aws-v1` (replay_wire_corpus) and look at fixture `wisdom-assistant-association-error-paths`, step `setup#1`.
3. That step POSTs CreateAssistant to /assistants with a name and type AGENT and receives HTTP 200.
4. Compare $.assistant.integrationConfiguration.topicIntegrationArn in the response with the streaming-topic ARN the fixture binds for that assistant (`{{topic_arn}}`): the emulator answers a different ARN (a freshly composed `arn:aws:sns:<region>:<account>:wisdom-assistant-<new uuid>`), which is the reported divergence.
5. Equivalently, by hand: call CreateAssistant, note the returned topicIntegrationArn, and check it against the topic the service integrated for that assistant — they must be the same topic for the create response and every later GetAssistant/ListAssistants read.
