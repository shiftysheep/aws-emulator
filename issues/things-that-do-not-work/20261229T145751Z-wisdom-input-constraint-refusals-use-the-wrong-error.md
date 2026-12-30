Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-push-template-empty-image-icon-url
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-push-template-empty-image-icon-url qconnect-template-default-account-number-length qconnect-render-template-birth-date-length qconnect-ai-agent-guardrail-identifier-grammar qconnect-email-template-header-name-colon qconnect-message-template-version-content-checksum-grammar qconnect-ai-agent-versions-next-token-length
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: wisdom|CreateMessageTemplate|4xx->4xx|$.message
Issue-Key: wisdom|CreateMessageTemplate|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wisdom|RenderMessageTemplate|4xx->4xx|$.message
Issue-Key: wisdom|RenderMessageTemplate|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateAIAgent|4xx->4xx|$.message
Issue-Key: wisdom|CreateAIAgent|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateMessageTemplateVersion|4xx->4xx|$.message
Issue-Key: wisdom|ListAIAgentVersions|4xx->4xx|$
Issue-Key: wisdom|ListAIAgentVersions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: c7199dba3dd286956ecb3abd1291ab4768acc911

# wisdom: input-constraint refusals use the wrong error class and message wording

> _Note: this issue was identified against the code base at commit `c7199dba3dd286956ecb3abd1291ab4768acc911`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMessageTemplate

## Description
Seven causes, all one fault class: when a Q in Connect (wisdom-signing) request violates an input constraint, the emulator picks a different refusal envelope than AWS does. In three cases it degrades AWS's shaped ValidationException detail sentence into the unmodeled BadRequestException/'Invalid request body' pair; in three others it does the opposite, emitting a detail sentence (or a ValidationException body) where AWS emits a value-less sentence or an empty body. The HTTP status is 400 on both sides in every cause, so the divergence is confined to the error code header and the message body — the two things a client's error handling keys on. Severity is HIGH because the x-amzn-errortype a client dispatches on changes.

Cause 1 of 7: CreateMessageTemplate — empty push imageIconUrl (fixture qconnect-push-template-empty-image-icon-url, step task#2).
  AWS: Smithy model CreateMessageTemplate -> POST /knowledgeBases/{knowledgeBaseId}/messageTemplates, errors include ValidationException (httpError 400); content targets MessageTemplateContentProvider, whose push/adm branch PushADMMessageTemplateContent.imageIconUrl targets NonEmptyUnlimitedString with @length min 1. Recorded: HTTP 400 with the shaped ValidationException sentence "1 validation error detected: Value at 'content.<channel>.<service>.<member>' failed to satisfy constraint: Member must have length greater than or equal to 1" — fixed text "1 validation error detected: Value at '", the member path taken from the request's content tree, "' failed to satisfy constraint: Member must have length greater than or equal to ", and the modeled minimum. For this fixture's request the path is content.push.adm.imageIconUrl and the minimum is 1.
  Emulator: HTTP 400 with x-amzn-errortype 'BadRequestException' and $.message 'Invalid request body' — an error shape the operation does not model and a message that names neither the member nor the constraint.
  Why: a client that parses the ValidationException detail to point the caller at the offending member, or that distinguishes ValidationException from a transport-level bad body, gets an unmodeled error code its generated SDK union cannot map and a message with no member path, so the actual input error is unreportable.
  Fix: the CreateMessageTemplate input-validation component — the constraint checker must raise the service's modeled ValidationException with the detail sentence instead of letting a generic body-shape rejection answer.
  Traces: qconnect-push-template-empty-image-icon-url#task#2 (representative), qconnect-template-default-account-number-length#task#2 (same cluster).

Cause 2 of 7: RenderMessageTemplate — over-length customer-profile attribute (fixture qconnect-render-template-birth-date-length, step task#4).
  AWS: Smithy model RenderMessageTemplate -> POST /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId}/render, errors include ValidationException (400); attributes is @required MessageTemplateAttributes, whose CustomerProfileAttributes members (birthDate among them) target MessageTemplateAttributeValue with @length 1..32767 and are @sensitive. Recorded: HTTP 400 with "1 validation error detected: Value at 'attributes.customerProfileAttributes.<member>' failed to satisfy constraint: Member must have length less than or equal to 32767" — note the value itself is NOT echoed, consistent with the member's sensitivity; fixed text as quoted, with the member path from the request and the modeled maximum.
  Emulator: HTTP 400 with x-amzn-errortype 'BadRequestException' and $.message 'Invalid request body'.
  Why: same as Cause 1 — the caller cannot tell which attribute exceeded the limit, and an unmodeled error code breaks typed error handling.
  Fix: the RenderMessageTemplate input-validation component (attributes tree length checks), raising ValidationException with the detail sentence.
  Traces: qconnect-render-template-birth-date-length#task#4.

Cause 3 of 7: CreateAIAgent — malformed AI Guardrail identifier (fixture qconnect-ai-agent-guardrail-identifier-grammar, step task#4).
  AWS: Smithy model CreateAIAgent -> POST /assistants/{assistantId}/aiagents; ManualSearchAIAgentConfiguration.answerGenerationAIGuardrailId targets UuidWithQualifier with pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}(:[A-Z0-9_$]+){0,1}$. Recorded: HTTP 400 whose body message is the flat 'Invalid request body' (the recording asserts the error-type header only as a shape, i.e. NOT the ValidationException constraint envelope) — so for this configuration member AWS refuses a non-conforming identifier WITHOUT the per-member constraint sentence.
  Emulator: HTTP 400 with x-amzn-errortype 'ValidationException' and $.message "1 validation error detected: Value '<the rejected identifier>' at 'configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}(:[A-Z0-9_$]+){0,1}" — it both changes the error code and echoes the caller's identifier.
  Why: the client sees a different error code than AWS sends for the same request, and the emulator leaks the rejected identifier into a message AWS keeps flat; retry/branching logic written against the recorded refusal takes the wrong branch.
  Fix: the CreateAIAgent configuration-validation component — this member's grammar refusal must use the flat body AWS sends, not the generic Smithy constraint-sentence path.
  Traces: qconnect-ai-agent-guardrail-identifier-grammar#task#4.

Cause 4 of 7: CreateMessageTemplate — email header name grammar (fixture qconnect-email-template-header-name-colon, step task#2).
  AWS: Smithy model EmailHeader.name targets EmailHeaderKey, @length 1..126, pattern ^[!-9;-@A-~]+$ (which excludes ':'). Recorded: HTTP 400 ValidationException with "1 validation error detected: Value at 'content.email.headers.<n>.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [!-9;-@A-~]+" — fixed text as quoted, with the list index and member path from the request and the pattern from the model, and crucially NO echo of the rejected header name.
  Emulator: HTTP 400 ValidationException (right status and code) but the message inserts the rejected value: "Value '<header name>' at 'content.email.headers.1.member.name' failed to satisfy constraint: ...". The divergence is the "Value <X> at" vs "Value at" form; the index and pattern agree.
  Why: the header name is caller content inside the template's email tree, and AWS withholds it from the refusal; a client (or log sink) written against AWS's wording gets an extra, unexpected quoted value — and templates' header values are sensitive data a client may be obliged not to log. Hypothesis: AWS suppresses the value echo for members under the email-content tree because that subtree is sensitive.
  Fix: the message-template validation component's message formatter — choose the value-less "Value at '<path>'" form for this member rather than the value-echoing form.
  Traces: qconnect-email-template-header-name-colon#task#2.

Cause 5 of 7: CreateMessageTemplateVersion — messageTemplateContentSha256 grammar (fixture qconnect-message-template-version-content-checksum-grammar, step task#3).
  AWS: Smithy model CreateMessageTemplateVersion.messageTemplateContentSha256 targets MessageTemplateContentSha256, @length 1..64, pattern ^[a-zA-Z0-9]+$. Recorded: HTTP 400 ValidationException "1 validation error detected: Value at 'messageTemplateContentSha256' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]+" — again the value-less "Value at" form, with the member name and the modeled pattern as the only variable parts.
  Emulator: HTTP 400 ValidationException with "Value '<the rejected checksum>' at 'messageTemplateContentSha256' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]+" — the rejected checksum is echoed where AWS omits it.
  Why: same wording defect as Cause 4 on a different operation, so a client asserting the refusal text never matches; it also shows the formatter choice is global rather than per-member.
  Fix: same formatter component as Cause 4, applied to the version-creation input validation.
  Traces: qconnect-message-template-version-content-checksum-grammar#task#3.

Cause 6 of 7: ListAIAgentVersions — refusal body where AWS sends none (fixture qconnect-ai-agent-versions-next-token-length, step task#5).
  AWS: Smithy model ListAIAgentVersions -> GET /assistants/{assistantId}/aiagents/{aiAgentId}/versions, nextToken is an httpQuery member targeting NextToken with @length 1..2048; modeled errors include ValidationException (400). Recorded: HTTP 400 with an EMPTY JSON body ({}) — no __type, no message. That is the recorded behavior for this refusal; the model does not state it.
  Emulator: HTTP 400 with the body {"__type": "ValidationException", "message": "Invalid parameter"} — it invents both an error code and a message where AWS serializes neither.
  Why: a client that treats a 400 with no error code as a protocol-level/paging refusal, or that reads __type to decide whether an error is retryable, is handed a ValidationException that AWS never sent, and the message 'Invalid parameter' is not AWS text for any wisdom refusal.
  Fix: the ListAIAgentVersions query-parameter validation path (and its error serializer) — this refusal must be answered with the empty body AWS sends.
  Traces: qconnect-ai-agent-versions-next-token-length#task#5.

Cause 7 of 7: ListAIAgentVersions — over-length nextToken message (fixture qconnect-ai-agent-versions-next-token-length, step task#6).
  AWS: same operation/member as Cause 6, @length max 2048. Recorded: HTTP 400 whose $.message is the detail sentence that DOES echo the rejected token — "1 validation error detected: Value '<the rejected nextToken>' at '<member>' failed to satisfy constraint: ..." — i.e. for this member AWS uses the value-echoing form (the opposite of Causes 4 and 5, which is why one global formatter choice cannot satisfy both).
  Emulator: HTTP 400 with a different $.message (the replay records value_mismatch on $.message for this step; the emulator does not reproduce the recorded sentence). The status matched.
  Why: the paging token is the one value a client must correct to recover, and AWS names it in the refusal; a reworded message hides it, and a client asserting the refusal text never matches.
  Fix: the ListAIAgentVersions nextToken validation message — emit the detail sentence with the rejected token, per-member, rather than a reworded or generic message.
  Traces: qconnect-ai-agent-versions-next-token-length#task#6.

No open issue covers these. The nearest open wisdom issue, 20261229T140006Z-wisdom-updatecontent-length-refusal-elides-the-rejected-revisionid-at.md, is about UpdateContent eliding a revisionId at 256 characters and does not cover any operation or member above.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200, score 80.8%). Seven mismatch clusters, all service 'wisdom':

Cause 1 — qconnect-push-template-empty-image-icon-url#task#2, CreateMessageTemplate, expected_status 400 / actual_status 400 (affected_count 2; also qconnect-template-default-account-number-length#task#2):
  $.message: value_mismatch — expected "1 validation error detected: Value at 'content.push.adm.imageIconUrl' failed to satisfy constraint: Member must have length greater than or equal to 1", got 'Invalid request body'
  $headers.x-amzn-errortype: shape_mismatch — got 'BadRequestException'

Cause 2 — qconnect-render-template-birth-date-length#task#4, RenderMessageTemplate, 400/400:
  $.message: value_mismatch — expected "1 validation error detected: Value at 'attributes.customerProfileAttributes.birthDate' failed to satisfy constraint: Member must have length less than or equal to 32767", got 'Invalid request body'
  $headers.x-amzn-errortype: shape_mismatch — got 'BadRequestException'

Cause 3 — qconnect-ai-agent-guardrail-identifier-grammar#task#4, CreateAIAgent, 400/400:
  $.message: value_mismatch — expected 'Invalid request body', got "1 validation error detected: Value 'd1d032de-4bae-53b5-6d32-18dce15e423f:latest' at 'configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}(:[A-Z0-9_$]+){0,1}"
  $headers.x-amzn-errortype: shape_mismatch — got 'ValidationException'

Cause 4 — qconnect-email-template-header-name-colon#task#2, CreateMessageTemplate, 400/400:
  $.message: value_mismatch — expected "1 validation error detected: Value at 'content.email.headers.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [!-9;-@A-~]+", got "1 validation error detected: Value 'List:Unsubscribe' at 'content.email.headers.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [!-9;-@A-~]+"

Cause 5 — qconnect-message-template-version-content-checksum-grammar#task#3, CreateMessageTemplateVersion, 400/400:
  $.message: value_mismatch — expected "1 validation error detected: Value at 'messageTemplateContentSha256' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]+", got "1 validation error detected: Value 'abc_123' at 'messageTemplateContentSha256' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]+"

Cause 6 — qconnect-ai-agent-versions-next-token-length#task#5, ListAIAgentVersions, 400/400:
  $: value_mismatch — expected {}, got {'__type': 'ValidationException', 'message': 'Invalid parameter'}

Cause 7 — qconnect-ai-agent-versions-next-token-length#task#6, ListAIAgentVersions, 400/400:
  $.message: value_mismatch — expected the detail sentence "1 validation error detected: Value '<2049-char nextToken>' at ... failed to satisfy constraint: ...", got a different message.

Quoted identifiers, header names and token bodies above are this corpus's values filling the message template; the requirement is the fixed text plus the member path, constraint and (where AWS echoes it) the rejected value from the request.

Model evidence (smithy_query on services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json): CreateMessageTemplate/RenderMessageTemplate/CreateMessageTemplateVersion/CreateAIAgent/ListAIAgentVersions each model ValidationException at httpError 400 and none model BadRequestException; PushADMMessageTemplateContent.imageIconUrl @length min 1; CustomerProfileAttributes.birthDate @length 1..32767 @sensitive; EmailHeader.name @length 1..126 pattern ^[!-9;-@A-~]+$; MessageTemplateContentSha256 @length 1..64 pattern ^[a-zA-Z0-9]+$; NextToken @length 1..2048; ManualSearchAIAgentConfiguration.answerGenerationAIGuardrailId pattern ^[a-f0-9]{8}-...(:[A-Z0-9_$]+){0,1}$.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the built emulator.
2. Cause 1: fixture qconnect-push-template-empty-image-icon-url step task#2 — POST /knowledgeBases/{knowledgeBaseId}/messageTemplates with channelSubtype PUSH and content.push.adm.imageIconUrl set to the empty string; compare x-amzn-errortype and $.message against the recording.
3. Cause 2: fixture qconnect-render-template-birth-date-length step task#4 — POST .../messageTemplates/{messageTemplateId}/render with attributes.customerProfileAttributes.birthDate longer than 32767 characters.
4. Cause 3: fixture qconnect-ai-agent-guardrail-identifier-grammar step task#4 — POST /assistants/{assistantId}/aiagents with configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId whose UUID is non-hex and whose qualifier is lowercase.
5. Cause 4: fixture qconnect-email-template-header-name-colon step task#2 — CreateMessageTemplate for an EMAIL template whose content.email.headers[1].name contains ':'.
6. Cause 5: fixture qconnect-message-template-version-content-checksum-grammar step task#3 — POST .../messageTemplates/{messageTemplateId}/versions with messageTemplateContentSha256 containing '_'.
7. Causes 6 and 7: fixture qconnect-ai-agent-versions-next-token-length steps task#5 and task#6 — GET /assistants/{assistantId}/aiagents/{aiAgentId}/versions with the fixture's nextToken query values; compare the whole 400 body for task#5 and $.message for task#6.
