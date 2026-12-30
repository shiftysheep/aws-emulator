Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-ai-agent-guardrail-identifier-grammar
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-ai-agent-guardrail-identifier-grammar qconnect-email-template-header-name-colon qconnect-session-orchestrator-agent-id-qualifier-case qconnect-message-template-version-content-checksum-grammar qconnect-render-template-birth-date-length qconnect-template-default-account-number-length
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: wisdom|CreateAIAgent|4xx->2xx|$.message
Issue-Key: wisdom|CreateAIAgent|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateAIAgent|4xx->2xx|status
Issue-Key: wisdom|CreateMessageTemplate|4xx->2xx|$.message
Issue-Key: wisdom|CreateMessageTemplate|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateMessageTemplate|4xx->2xx|status
Issue-Key: wisdom|CreateSession|4xx->2xx|$.message
Issue-Key: wisdom|CreateSession|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateSession|4xx->2xx|status
Issue-Key: wisdom|CreateMessageTemplateVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateMessageTemplateVersion|4xx->4xx|status
Issue-Key: wisdom|RenderMessageTemplate|2xx->4xx|$.attachments
Issue-Key: wisdom|RenderMessageTemplate|2xx->4xx|$.attributesNotInterpolated
Issue-Key: wisdom|RenderMessageTemplate|2xx->4xx|$.content
Issue-Key: wisdom|RenderMessageTemplate|2xx->4xx|status
Issue-Key: wisdom|CreateMessageTemplate|2xx->4xx|$.messageTemplate
Issue-Key: wisdom|CreateMessageTemplate|2xx->4xx|status
Issue-Related: 20261229T145751Z-wisdom-input-constraint-refusals-use-the-wrong-error.md
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: c7199dba3dd286956ecb3abd1291ab4768acc911

# wisdom: six requests are graded against the wrong status class — four AWS refuses are accepted and two AWS accepts are refused

> _Note: this issue was identified against the code base at commit `c7199dba3dd286956ecb3abd1291ab4768acc911`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAIAgent

## Description
Six causes in which the emulator answers a different HTTP status CLASS than AWS: four semantic refusals AWS makes after the request passes shape validation are not made at all (the emulator returns 200 and commits the resource), one refusal is made with the wrong status and code, and one request AWS accepts is refused 400. Each is a missing or mis-scoped semantic (post-shape) rule rather than a message defect, so a client's success/failure branch itself is wrong. Severity HIGH.

Cause 1 of 6: CreateAIAgent accepts an AI Guardrail reference with no version qualifier (fixture qconnect-ai-agent-guardrail-identifier-grammar, step task#5).
  AWS: Smithy model CreateAIAgent -> POST /assistants/{assistantId}/aiagents, errors include ValidationException (400); ManualSearchAIAgentConfiguration.answerGenerationAIGuardrailId targets UuidWithQualifier, whose pattern makes the ':<QUALIFIER>' suffix OPTIONAL at the shape level. The model does not state the semantic rule, so this is recorded behavior: AWS answers HTTP 400 with the message 'Referenced AIGuardrail must have a version qualifier.' — a fixed sentence with no variable parts — when the guardrail id is a bare UUID. The shape permits the value; the service still requires the qualifier.
  Emulator: HTTP 200 and the AI Agent is created, with no message and no error-type header.
  Why: a client that pins a guardrail by version relies on the service to reject an unqualified reference; against the emulator the agent is created bound to an unqualified guardrail, so the misconfiguration surfaces later (or never) instead of at create time, and error-path tests see a success.
  Fix: the CreateAIAgent handler's post-shape configuration checks — add the qualifier requirement for referenced AI Guardrail ids, raising the recorded 400.
  Traces: qconnect-ai-agent-guardrail-identifier-grammar#task#5.

Cause 2 of 6: CreateMessageTemplate accepts invalid email headers (fixture qconnect-email-template-header-name-colon, step task#3).
  AWS: Smithy model CreateMessageTemplate -> POST /knowledgeBases/{knowledgeBaseId}/messageTemplates, errors include ValidationException (400); EmailHeader.name/value carry @length and @pattern. Beyond the per-member grammar, AWS applies a header-set rule and, when it fails, answers HTTP 400 with the fixed sentence 'Invalid message template email headers.' (recorded behavior; the model states only the member constraints). This is a distinct refusal from the per-member constraint sentence — it is the service's own check on the header collection.
  Emulator: HTTP 200 and the template is created; no message, no error-type header.
  Why: a template that AWS refuses is persisted by the emulator, so a client building email templates believes a header set is acceptable and only discovers otherwise in production; every subsequent step of such a test runs against state AWS would not have.
  Fix: the CreateMessageTemplate handler's email-content validation — the header-set check must run after the per-member grammar check and raise the recorded 400.
  Traces: qconnect-email-template-header-name-colon#task#3.

Cause 3 of 6: CreateSession accepts a non-ORCHESTRATION AI Agent in its orchestrator configuration (fixture qconnect-session-orchestrator-agent-id-qualifier-case, step task#4).
  AWS: Smithy model CreateSession -> POST /assistants/{assistantId}/sessions, input carries orchestratorConfigurationList (OrchestratorConfigurationList) and errors include ValidationException (400). Recorded behavior: when the referenced AI Agent exists but is not of type ORCHESTRATION, AWS answers HTTP 400 with the fixed sentence 'Referenced AIAgent is not of type ORCHESTRATION' (no trailing period, no variable parts).
  Emulator: HTTP 200 and the session is created with the mistyped agent attached.
  Why: the orchestrator slot must hold an ORCHESTRATION agent; accepting another type gives the client a session whose orchestration can never work, and the type error is reported nowhere.
  Fix: the CreateSession handler's orchestrator-configuration resolution — look the referenced agent up in state and reject a type mismatch with the recorded 400.
  Traces: qconnect-session-orchestrator-agent-id-qualifier-case#task#4.

Cause 4 of 6: CreateMessageTemplateVersion answers 409 ConflictException where AWS answers 400 for a stale content checksum (fixture qconnect-message-template-version-content-checksum-grammar, step task#4).
  AWS: Smithy model CreateMessageTemplateVersion models both ValidationException (400) and ConflictException (409); messageTemplateContentSha256 is the optional optimistic-concurrency member. Recorded behavior for a well-formed but non-matching checksum: HTTP 400 with the message "MessageTemplateContentSha256 does not match with the message template's latest content sha256 for messageTemplateId - <messageTemplateId>" — fixed text "MessageTemplateContentSha256 does not match with the message template's latest content sha256 for messageTemplateId - " followed by the request's messageTemplateId. AWS does NOT quote the stored checksum.
  Emulator: HTTP 409 with x-amzn-errortype 'ConflictException' and an emulator-authored sentence 'The supplied messageTemplateContentSha256 does not match the messageTemplateContentSha256 <stored checksum> of the message template referenced by the $LATEST qualifier.' — wrong status, wrong error code, wrong wording, and it discloses the stored checksum the recording withholds.
  Why: 409 is the retry-after-refresh class and 400 is the do-not-retry class; a client that retries on ConflictException loops on a request AWS calls invalid, and a client catching ValidationException never sees the failure at all.
  Fix: the CreateMessageTemplateVersion handler's checksum-precondition check — classify a mismatch as the modeled 400 ValidationException with AWS's sentence, not as ConflictException.
  Traces: qconnect-message-template-version-content-checksum-grammar#task#4.

Cause 5 of 6: RenderMessageTemplate refuses a request AWS renders (fixture qconnect-render-template-birth-date-length, step task#5).
  AWS: Smithy model RenderMessageTemplate.attributes is @required MessageTemplateAttributes; CustomerProfileAttributes members target MessageTemplateAttributeValue with @length 1..32767, so a value AT the boundary is valid. Recorded: HTTP 200 with the rendered body — content (the template's email subject and plainText body with the attribute interpolated), attributesNotInterpolated [] and attachments [].
  Emulator: HTTP 400 — it rejects the boundary-length attribute instead of rendering, so content, attributesNotInterpolated and attachments are all absent from the response.
  Why: an off-by-one at the constraint boundary makes a legitimate render fail; a client sending a maximal profile attribute gets a hard 400 for a request AWS fulfils.
  Fix: the RenderMessageTemplate attribute-length validation — the bound is inclusive (<= 32767), so only values strictly longer may be refused.
  Traces: qconnect-render-template-birth-date-length#task#5.

Cause 6 of 6: CreateMessageTemplate refuses an empty default customer-profile attribute AWS accepts (fixture qconnect-template-default-account-number-length, step task#3).
  AWS: Smithy model CreateMessageTemplate.defaultAttributes targets MessageTemplateAttributes; CustomerProfileAttributes.accountNumber targets MessageTemplateAttributeValue with @length min 1. Recorded behavior overrides the shape minimum for DEFAULT attributes: AWS answers HTTP 200 and the created MessageTemplateData echoes defaultAttributes.customerProfileAttributes.accountNumber as the empty string, with channel CHAT, channelSubtype SMS, attributeTypes [] and the template's SMS content.
  Emulator: HTTP 400 — the whole $.messageTemplate projection is missing, so the template is never created and every later step of such a flow has no template to read.
  Why: a caller seeding a template with a blank default attribute (the common 'declare the slot, leave it empty' pattern) is refused outright on the emulator, so a workflow AWS supports cannot be exercised at all.
  Fix: the CreateMessageTemplate validation of defaultAttributes — do not apply the member minimum-length check to default-attribute values on this path.
  Traces: qconnect-template-default-account-number-length#task#3.

No open issue covers these; the open wisdom issues concern CreateAssistant's topicIntegrationArn and UpdateContent's revisionId refusal and are unrelated.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200). Six mismatch clusters, all service 'wisdom':

Cause 1 — qconnect-ai-agent-guardrail-identifier-grammar#task#5, CreateAIAgent, expected_status 400 / actual_status 200:
  status: expected 400, got 200
  $.message: missing — expected 'Referenced AIGuardrail must have a version qualifier.', got None
  $headers.x-amzn-errortype: missing

Cause 2 — qconnect-email-template-header-name-colon#task#3, CreateMessageTemplate, 400/200:
  status: expected 400, got 200
  $.message: missing — expected 'Invalid message template email headers.', got None
  $headers.x-amzn-errortype: missing

Cause 3 — qconnect-session-orchestrator-agent-id-qualifier-case#task#4, CreateSession, 400/200:
  status: expected 400, got 200
  $.message: missing — expected 'Referenced AIAgent is not of type ORCHESTRATION', got None
  $headers.x-amzn-errortype: missing

Cause 4 — qconnect-message-template-version-content-checksum-grammar#task#4, CreateMessageTemplateVersion, 400/409:
  status: expected 400, got 409
  $.message: value_mismatch — expected "MessageTemplateContentSha256 does not match with the message template's latest content sha256 for messageTemplateId - 3ed83bb5-0a20-2814-3340-a34f8033d4dd", got 'The supplied messageTemplateContentSha256 does not match the messageTemplateContentSha256 45921f5743f5d8d2424a2a3f7509f39000f29f2e496d91bf0046b3439b1f3192 of the message template referenced by the $LATEST qualifier.'
  $headers.x-amzn-errortype: shape_mismatch — got 'ConflictException'
  (the UUID and the hex digest are this run's values; the requirement is the fixed sentence plus the request's messageTemplateId)

Cause 5 — qconnect-render-template-birth-date-length#task#5, RenderMessageTemplate, 200/400:
  status: expected 200, got 400
  $.attachments: missing — expected []
  $.attributesNotInterpolated: missing — expected []
  $.content: missing — expected {'email': {'body': {'plainText': {'content': 'Born on .'}}, 'subject': 'Birthday greetings'}}

Cause 6 — qconnect-template-default-account-number-length#task#3, CreateMessageTemplate, 200/400:
  status: expected 200, got 400
  $.messageTemplate: missing — expected the full MessageTemplateData projection (channel CHAT, channelSubtype SMS, defaultAttributes.customerProfileAttributes.accountNumber '', attributeTypes [], tags {}), got None

Model evidence (smithy_query on services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json): CreateAIAgent, CreateMessageTemplate, CreateMessageTemplateVersion, CreateSession and RenderMessageTemplate all model ValidationException at 400; CreateMessageTemplateVersion additionally models ConflictException at 409; ManualSearchAIAgentConfiguration.answerGenerationAIGuardrailId targets UuidWithQualifier (qualifier optional in the pattern); CreateSession.orchestratorConfigurationList targets OrchestratorConfigurationList; CustomerProfileAttributes.* target MessageTemplateAttributeValue @length 1..32767.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the built emulator.
2. Cause 1: fixture qconnect-ai-agent-guardrail-identifier-grammar step task#5 — POST /assistants/{assistantId}/aiagents whose manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId is a bare UUID with no ':<QUALIFIER>' suffix; the emulator returns 200 instead of the recorded 400.
3. Cause 2: fixture qconnect-email-template-header-name-colon step task#3 — CreateMessageTemplate for an EMAIL template with the fixture's header set; the emulator returns 200 instead of 400 'Invalid message template email headers.'.
4. Cause 3: fixture qconnect-session-orchestrator-agent-id-qualifier-case step task#4 — POST /assistants/{assistantId}/sessions with an orchestratorConfigurationList naming an existing AI Agent that is not of type ORCHESTRATION.
5. Cause 4: fixture qconnect-message-template-version-content-checksum-grammar step task#4 — POST .../messageTemplates/{messageTemplateId}/versions with a well-formed but non-matching messageTemplateContentSha256; compare status (400 vs 409), error type and message.
6. Cause 5: fixture qconnect-render-template-birth-date-length step task#5 — RenderMessageTemplate with attributes.customerProfileAttributes.birthDate exactly 32767 characters long; the emulator refuses 400 instead of rendering 200.
7. Cause 6: fixture qconnect-template-default-account-number-length step task#3 — CreateMessageTemplate with defaultAttributes.customerProfileAttributes.accountNumber = ""; the emulator refuses 400 instead of creating the template.
