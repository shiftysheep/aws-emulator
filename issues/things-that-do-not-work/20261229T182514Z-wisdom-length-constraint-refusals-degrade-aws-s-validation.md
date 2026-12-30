Issue-Source: trace-sweep-divergence
Issue-Trace: wisdom-quick-response-description-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wisdom-quick-response-description-length-bounds wisdom-quick-response-name-length-bounds wisdom-assistant-tag-value-length-bounds
Issue-Shape-Id: com.amazonaws.wisdom#WisdomService
Issue-Key: wisdom|CreateQuickResponse|4xx->4xx|$.message
Issue-Key: wisdom|CreateQuickResponse|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateAssistant|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.wisdom#WisdomService
Issue-Trace-Services: com.amazonaws.wisdom#WisdomService
Issue-Commit: fd375a270861ac105777fef533f8a553a2122792

# wisdom: length-constraint refusals degrade AWS's validation sentence to a flat 'Invalid request body'

> _Note: this issue was identified against the code base at commit `fd375a270861ac105777fef533f8a553a2122792`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQuickResponse

## Description
Two causes, one fault class: when a wisdom request violates a modeled @length constraint, the emulator answers HTTP 400 (the right status) but replaces AWS's shaped ValidationException detail sentence with the flat message 'Invalid request body', and in the quick-response case also replaces the error code with the unmodeled 'BadRequestException'. The member that failed, the constraint it failed and the rejected value are all lost. Severity HIGH because the x-amzn-errortype a generated SDK dispatches on changes to a shape the operation does not model.

Cause 1 of 2: CreateQuickResponse — over-length description and name (fixture wisdom-quick-response-description-length-bounds, step task#4; the same cluster also covers wisdom-quick-response-description-length-bounds#task#5 and wisdom-quick-response-name-length-bounds#task#4).
  AWS: Smithy model CreateQuickResponse -> POST /knowledgeBases/{knowledgeBaseId}/quickResponses; description targets QuickResponseDescription with @length 1..255 and name targets QuickResponseName with @length 1..40; modeled errors include ValidationException (httpError 400) and NOT BadRequestException. Recorded: HTTP 400 with the shaped sentence "1 validation error detected: Value '<the rejected value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>" — fixed text "1 validation error detected: Value '", then the request's value, "' at '", the member name from the request, "' failed to satisfy constraint: Member must have length less than or equal to ", then the modeled maximum (255 for description, 40 for name). The error-type header is asserted as a shape, i.e. the service's modeled ValidationException.
  Emulator: HTTP 400 with x-amzn-errortype 'BadRequestException' and $.message 'Invalid request body' — an error shape the operation does not model and a message naming neither the member nor the bound.
  Why: a client parsing the detail sentence to tell the caller which field is too long has nothing to parse, and a typed SDK cannot map BadRequestException into CreateQuickResponse's modeled error union, so the input error is unreportable and may surface as an unknown/transport error instead.
  Fix: the CreateQuickResponse input-validation component — its @length checks must raise the modeled ValidationException with the detail sentence instead of letting a generic body-shape rejection answer.
  Traces: wisdom-quick-response-description-length-bounds#task#4 (representative), #task#5 and wisdom-quick-response-name-length-bounds#task#4 (same cluster).

Cause 2 of 2: CreateAssistant — over-length tag value (fixture wisdom-assistant-tag-value-length-bounds, step task#3).
  AWS: Smithy model CreateAssistant -> POST /assistants; tags targets Tags, a map whose value targets TagValue with @length 1..256; ValidationException is httpError 400. Recorded: HTTP 400 with "1 validation error detected: Value '<the request's tag map rendered as {key=value, key=value}>' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]" — fixed text is everything outside the quoted value, the single variable part is the submitted tag map; note the refusal names the member 'addedTags' (not 'tags') and states the lower bound as 0 even though the model's TagValue minimum is 1, so the sentence is taken from the recording, not re-derived from the model.
  Emulator: HTTP 400 with $.message 'Invalid request body'; the error-type header matched.
  Why: same loss as Cause 1 — a caller tagging a resource cannot tell which tag exceeded 256 characters, and a suite asserting AWS's wording never matches.
  Fix: the CreateAssistant tag validation path and the shared validation-message formatter — emit the map-value constraint sentence under the 'addedTags' member name rather than the flat body rejection.
  Traces: wisdom-assistant-tag-value-length-bounds#task#3.

No open issue covers these. The open issue 20261229T145751Z-wisdom-input-constraint-refusals-use-the-wrong-error.md describes the same fault class but on the qconnect-signing message-template/AI-agent operations (CreateMessageTemplate, RenderMessageTemplate, CreateMessageTemplateVersion, CreateAIAgent, ListAIAgentVersions) and names none of the operations or members above; fixing it would not necessarily cover CreateQuickResponse's or CreateAssistant's tag/length paths.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, score 92.6%, 13 mismatched steps). Two mismatch clusters, both service 'wisdom':

Cause 1 — wisdom-quick-response-description-length-bounds#task#4, CreateQuickResponse, expected_status 400 / actual_status 400 (affected_count 3; also wisdom-quick-response-description-length-bounds#task#5 and wisdom-quick-response-name-length-bounds#task#4):
  $.message: value_mismatch — expected "1 validation error detected: Value 'Quick response description at the documented maximum length. Quick response description at the documented maximum length. Quick response description at the documented maximum length. Quick response description at the documented maximum length. xxxxxxxxxxxz' at 'description' failed to satisfy constraint: Member must have length less than or equal to 255", got 'Invalid request body'
  $headers.x-amzn-errortype: shape_mismatch — expected '<shaped-not-asserted>' (the modeled ValidationException), got 'BadRequestException'

Cause 2 — wisdom-assistant-tag-value-length-bounds#task#3, CreateAssistant, 400/400:
  $.message: value_mismatch — expected "1 validation error detected: Value '{boundary=tag value at the documented maximum length ... tag value at the documented maximum lengtq, sim2real=assistant-tag-value-length-bounds}' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]", got 'Invalid request body'

The quoted descriptions and tag maps are this corpus's values filling the template; the requirement is the fixed text plus the member name, the constraint bound and the rejected value taken from the request.

Model evidence (smithy_query on services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json): CreateQuickResponse.description -> QuickResponseDescription @length 1..255; CreateQuickResponse.name -> QuickResponseName @length 1..40; CreateAssistant.tags -> Tags map with value TagValue @length 1..256; both operations model ValidationException (httpError 400, structure with a single 'message' member) and neither models BadRequestException.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the built emulator.
2. Cause 1: fixture wisdom-quick-response-description-length-bounds steps task#4 and task#5 — POST /knowledgeBases/{knowledgeBaseId}/quickResponses with a description longer than 255 characters; and fixture wisdom-quick-response-name-length-bounds step task#4 with a name longer than 40 characters. Compare x-amzn-errortype (ValidationException vs BadRequestException) and $.message against the recordings.
3. Cause 2: fixture wisdom-assistant-tag-value-length-bounds step task#3 — POST /assistants with a tags entry whose value is longer than 256 characters; compare $.message against the recorded 'addedTags' map-value constraint sentence.
