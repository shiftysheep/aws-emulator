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
Issue-Commit: 854156f559fcfc458e8d753e79e2c9a230a9adb9

# CreateAssistant reports a self-named streaming topic in integrationConfiguration.topicIntegrationArn

> _Note: this issue was identified against the code base at commit `854156f559fcfc458e8d753e79e2c9a230a9adb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssistant

## Description
Cause 1 of 1: CreateAssistant returns 200 with a well-formed AssistantData, but the assistant's chat-message streaming topic it reports does not agree with the topic the corpus binds for that assistant.

AWS: CreateAssistant (POST /assistants, success 200) answers AssistantData, whose optional member `integrationConfiguration` is an `AssistantIntegrationConfiguration` with member `topicIntegrationArn` (Smithy: com.amazonaws.wisdom#AssistantIntegrationConfiguration$topicIntegrationArn, target GenericArn, @length min 1 max 2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$), documented as "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages." CreateAssistantRequest models NO member for this topic (its members are clientToken, name, type, description, tags, serverSideEncryptionConfiguration), so the service provisions the topic itself and reports its ARN. The recorded step asserts that reported ARN against the corpus's binding for this assistant's streaming topic, carried as the template variable `{{topic_arn}}`; the per-run segments of an ARN (region, 12-digit account, generated id) are not the requirement here, since every other ARN member of the same response — assistantArn, which likewise embeds a freshly generated uuid and the emulator's account — matched in the same step. Hypothesis: the corpus's `topic_arn` binding comes from the topic Amazon SNS actually holds for the assistant in this replay, and the name under which the emulator registers that topic is what fails to join it.

Emulator: the step replays as a 200->200 mismatch with exactly one diverging JSON path, `$.assistant.integrationConfiguration.topicIntegrationArn`: expected the step's bound `{{topic_arn}}`, got an ARN the emulator composed its own name for, of the shape `arn:aws:sns:<region>:<account>:<arn-namespace>-assistant-<assistantId>` (the replay observed `arn:aws:sns:us-west-2:000000000000:wisdom-assistant-1af5ba6f-066e-f9a8-e13a-340bdbff693b`; the region, the account and the uuid in it are per-run values and are not the finding — the `<arn-namespace>-assistant-<assistantId>` naming scheme is). The topic name is minted in services/common/src/assistant_streaming_topic.rs `topic_name()` as `format!("{service_name}-assistant-{assistant_id}")` and passed to SNS CreateTopic by `provision()`, which CreateAssistant calls with `crate::state::ARN_NAMESPACE`; the ARN SNS answers is stored on the record and echoed on this response and on every later GetAssistant/ListAssistants.

Why: a client that reads AssistantData.integrationConfiguration.topicIntegrationArn in order to subscribe to the assistant's chat-message stream — or that correlates the assistant with the SNS topic it was recorded against — receives a topic identity the service's own recorded answer does not use. Any client, test or template that joins the assistant to its streaming topic by that ARN resolves to a different topic than AWS reports, and cross-service fixtures that bind the topic from one side and assert it from the other never agree.

Fix: the streaming-topic provisioning shared by this operation — the topic naming/ARN binding in services/common/src/assistant_streaming_topic.rs that CreateAssistant's handler drives, and the `topic_integration_arn` it writes onto the stored assistant in services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs — so the ARN reported for an assistant's integrated topic is the one the corpus binds for that assistant rather than a name this service composes for itself.

Traces: wisdom-assistant-association-error-paths#setup#1 (CreateAssistant, verdict mismatch, 200 -> 200).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200, data listener accepting; 137 steps, 131 passed, score 95.6%).

Fixture: wisdom-assistant-association-error-paths
Step: setup#1 (operation CreateAssistant, service wisdom)
Verdict: mismatch — expected_status 200, actual_status 200
Detail (verbatim): $.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch (expected '{{topic_arn}}', got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-1af5ba6f-066e-f9a8-e13a-340bdbff693b')
Divergence key: service=wisdom|CreateAssistant|status=200->200|keys=$.assistant.integrationConfiguration.topicIntegrationArn
Affected: wisdom-assistant-association-error-paths#setup#1 (affected_count 1)

Expected: the response's $.assistant.integrationConfiguration.topicIntegrationArn is the ARN of the SNS topic bound for this assistant's chat stream (the step's `{{topic_arn}}`).
Actual: an ARN the service names itself, `arn:aws:sns:<region>:<account>:<arn-namespace>-assistant-<assistantId>`. Fixed part of that value: the literal `-assistant-` infix and the `<arn-namespace>` prefix (`wisdom`) taken from crate::state::ARN_NAMESPACE. Variable parts, taken from the request/state and NOT part of the requirement: region (us-west-2), account (000000000000) and the generated assistantId (1af5ba6f-066e-f9a8-e13a-340bdbff693b).

Every other member of the same 200 response matched, including assistantId and assistantArn, which also carry freshly generated per-run values — so the mismatch is not an artifact of per-run id or account differences.

No open issue covers this: the three open wisdom-named issues concern CloudFormation AWS::Wisdom::* resource-type registration (two) and the Service Quotas default-quota catalog, none of which touch CreateAssistant's response.

## Steps to Reproduce
1. Boot the emulator built from this checkout (wisdom mounted; Amazon SNS mounted beside it, since the streaming topic is provisioned there over the in-process callback).
2. Replay fixture wisdom-assistant-association-error-paths from trace set simparity-wire-aws-v1, step setup#1: POST /assistants with a CreateAssistant body carrying name and type=AGENT.
3. The call returns 200. Read $.assistant.integrationConfiguration.topicIntegrationArn from the response body.
4. Observe it is an SNS ARN whose topic name the service composed as <arn-namespace>-assistant-<assistantId>, which does not match the topic ARN the step binds as {{topic_arn}} for that assistant; the replay reports the step as a 200->200 mismatch on that single JSON path.
5. A follow-up GetAssistant on the same assistantId echoes the same self-named ARN, confirming the value is persisted and not a one-off serialization slip.
