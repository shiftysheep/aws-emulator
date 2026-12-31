Issue-Source: trace-sweep-divergence
Issue-Trace: wisdom-knowledge-base-object-fields-count-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wisdom-knowledge-base-object-fields-count-bounds
Issue-Shape-Id: com.amazonaws.wisdom#WisdomService
Issue-Key: wisdom|CreateKnowledgeBase|4xx->2xx|$.message
Issue-Key: wisdom|CreateKnowledgeBase|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateKnowledgeBase|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.wisdom#WisdomService
Issue-Trace-Services: com.amazonaws.wisdom#WisdomService
Issue-Commit: fd375a270861ac105777fef533f8a553a2122792

# wisdom: CreateKnowledgeBase accepts an appIntegrations ARN naming no DataIntegration

> _Note: this issue was identified against the code base at commit `fd375a270861ac105777fef533f8a553a2122792`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKnowledgeBase

## Description
One cause: a CreateKnowledgeBase request whose sourceConfiguration.appIntegrations.appIntegrationArn is well formed but refers to an AppIntegrations DataIntegration that does not exist is refused by AWS and created by the emulator.

Cause 1 of 1: CreateKnowledgeBase with a dangling appIntegrationArn (fixture wisdom-knowledge-base-object-fields-count-bounds, step task#2).
  AWS: Smithy model CreateKnowledgeBase -> POST /knowledgeBases (success 200), sourceConfiguration targets the SourceConfiguration union whose appIntegrations branch is AppIntegrationsConfiguration; its @required appIntegrationArn targets GenericArn with @length 1..2048 and pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$, and objectFields targets ObjectFieldsList with @length 1..100. Modeled errors are AccessDeniedException (403), ConflictException (409), ServiceQuotaExceededException (402) and ValidationException (400). The ARN here satisfies the shape, so the refusal is a semantic (post-shape) rule the model does not state — recorded behavior: AWS answers HTTP 400 with the message 'DataIntegration does not exist.' (fixed text, no variable parts: the ARN is not echoed), with the error-type header asserted only as a shape.
  Emulator: HTTP 200 — the knowledge base is created and returned, with no message and no x-amzn-errortype header at all.
  Why: the whole point of the appIntegrations source configuration is that the referenced DataIntegration exists and can be ingested from; by accepting a dangling reference the emulator hands the client a knowledge base AWS would never have created, so the misconfiguration is never reported, every later step of such a flow runs against state AWS does not have, and an error-path test for a missing DataIntegration sees a success.
  Fix: the CreateKnowledgeBase handler's post-shape source-configuration resolution — look the appIntegrationArn up in the emulator's AppIntegrations state and, when it resolves to nothing, raise the recorded 400 with the message 'DataIntegration does not exist.' instead of committing the resource.
  Traces: wisdom-knowledge-base-object-fields-count-bounds#task#2.

No open issue covers this. The open 20261229T145751Z-wisdom-six-requests-are-graded-against-the-wrong.md is the same fault class (missing post-shape semantic rules answering 200 where AWS refuses 400) but on CreateAIAgent, CreateMessageTemplate, CreateSession, CreateMessageTemplateVersion and RenderMessageTemplate; it names neither CreateKnowledgeBase nor the DataIntegration existence rule.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200, score 92.6%). One mismatch cluster, service 'wisdom':

wisdom-knowledge-base-object-fields-count-bounds#task#2, CreateKnowledgeBase, expected_status 400 / actual_status 200:
  status: expected 400, got 200
  $.message: missing — expected 'DataIntegration does not exist.', got None
  $headers.x-amzn-errortype: missing — expected '<shaped-not-asserted>', got None

The expected message is entirely fixed text; the request's ARN is not part of it.

Model evidence (smithy_query on services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json): CreateKnowledgeBase models ValidationException at httpError 400; SourceConfiguration is a union with an appIntegrations branch targeting AppIntegrationsConfiguration, whose appIntegrationArn is @required, targets GenericArn (@length 1..2048, ARN pattern) and is documented as 'The Amazon Resource Name (ARN) of the AppIntegrations DataIntegration to use for ingesting content'; objectFields targets ObjectFieldsList with @length 1..100.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the built emulator.
2. Fixture wisdom-knowledge-base-object-fields-count-bounds step task#2 — POST /knowledgeBases with knowledgeBaseType EXTERNAL and sourceConfiguration.appIntegrations.appIntegrationArn set to a syntactically valid AppIntegrations DataIntegration ARN that has not been created, plus the fixture's objectFields list.
3. Compare the status (recorded 400, emulator 200), $.message (recorded 'DataIntegration does not exist.', emulator none) and the presence of x-amzn-errortype.
