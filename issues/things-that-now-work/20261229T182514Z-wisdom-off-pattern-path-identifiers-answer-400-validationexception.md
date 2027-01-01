Issue-Source: trace-sweep-divergence
Issue-Trace: assistant-association-assistant-id-off-pattern
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assistant-association-assistant-id-off-pattern quick-response-delete-identifier-off-pattern
Issue-Shape-Id: com.amazonaws.wisdom#WisdomService
Issue-Key: wisdom|CreateAssistantAssociation|4xx->4xx|$.message
Issue-Key: wisdom|CreateAssistantAssociation|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wisdom|CreateAssistantAssociation|4xx->4xx|status
Issue-Key: wisdom|DeleteQuickResponse|4xx->4xx|$.message
Issue-Key: wisdom|DeleteQuickResponse|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wisdom|DeleteQuickResponse|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.wisdom#WisdomService
Issue-Trace-Services: com.amazonaws.wisdom#WisdomService
Issue-Commit: fd375a270861ac105777fef533f8a553a2122792

# wisdom: off-pattern path identifiers answer 400 ValidationException where AWS answers 401 Unauthorized

> _Note: this issue was identified against the code base at commit `fd375a270861ac105777fef533f8a553a2122792`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssistantAssociation

## Description
Two causes, one fault: when a request carries a resource identifier in its URI path that does not match the service's UuidOrArn grammar, AWS refuses the request at the front door with HTTP 401 and the body message 'Unauthorized' (no error-type assertion beyond shape), while the emulator runs the operation's input validation first and answers HTTP 400 with x-amzn-errortype 'ValidationException' and the per-member constraint sentence. The status CLASS a client branches on is wrong (401 authentication vs 400 input validation), and the emulator additionally echoes the rejected identifier in a message AWS never sends for this request. Severity HIGH: 401 is the re-authenticate class and 400 is the fix-your-input class, so a client's recovery path is inverted.

Cause 1 of 2: CreateAssistantAssociation with an off-pattern assistantId (fixture assistant-association-assistant-id-off-pattern, step task#3).
  AWS: Smithy model CreateAssistantAssociation -> POST /assistants/{assistantId}/associations; assistantId is an @required @httpLabel targeting UuidOrArn with pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$|^arn:[a-z-]*?:wisdom:...$; the operation models AccessDeniedException (403), ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402) and ValidationException (400) — it does NOT model any 401. So the 401 is recorded behavior only: the recording shows HTTP 401 with $.message exactly 'Unauthorized' — the whole message is fixed text with no variable parts — for a request whose assistantId is a UUID with one extra hex character in its final group. Hypothesis: the service's front door rejects a path that matches no route/identifier grammar as unauthenticated, before the operation's modeled validation ever runs.
  Emulator: HTTP 400 with x-amzn-errortype 'ValidationException' and $.message "1 validation error detected: Value '<the rejected identifier>' at 'assistantId' failed to satisfy constraint: Member must satisfy regular expression pattern: <the UuidOrArn pattern>".
  Why: a client that treats 401 as 'refresh credentials and retry' and 400 as 'the input is wrong' takes the opposite branch against the emulator; error-path suites that assert the recorded 401/'Unauthorized' never match, and an SDK that maps 401 to an auth failure type sees a typed ValidationException instead.
  Fix: the request-routing / authentication layer that precedes CreateAssistantAssociation's input validation — an httpLabel that does not satisfy the UuidOrArn grammar must be answered with the recorded 401 'Unauthorized' rather than reaching the operation's constraint checker.
  Traces: assistant-association-assistant-id-off-pattern#task#3.

Cause 2 of 2: DeleteQuickResponse with an off-pattern quickResponseId (fixture quick-response-delete-identifier-off-pattern, step task#3).
  AWS: Smithy model DeleteQuickResponse -> DELETE /knowledgeBases/{knowledgeBaseId}/quickResponses/{quickResponseId} (success code 204); both knowledgeBaseId and quickResponseId are @required @httpLabel members targeting UuidOrArn with the same pattern; modeled errors are AccessDeniedException (403), ResourceNotFoundException (404) and ValidationException (400) — again no 401. Recorded behavior: HTTP 401 with $.message 'Unauthorized' (fixed text, no variable parts) when quickResponseId carries an extra hex character.
  Emulator: HTTP 400 with x-amzn-errortype 'ValidationException' and the same "1 validation error detected: Value '<id>' at 'quickResponseId' failed to satisfy constraint: Member must satisfy regular expression pattern: ..." sentence.
  Why: identical to Cause 1 on a second operation and a second label member, which is what shows the defect is in the shared pre-validation path rather than in one handler.
  Fix: same layer as Cause 1, applied to the quick-response route's label members.
  Traces: quick-response-delete-identifier-off-pattern#task#3.

No open issue covers these. The nearest open wisdom issues — 20261229T145751Z-wisdom-input-constraint-refusals-use-the-wrong-error.md (wrong error class/wording on 400-vs-400 constraint refusals) and 20261229T145751Z-wisdom-six-requests-are-graded-against-the-wrong.md (semantic 400-vs-200 rules) — concern message-template/AI-agent operations and neither covers a 401-vs-400 ordering defect on path identifiers.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200 and the data listener accepting, score 92.6%, 13 mismatched steps). Two mismatch clusters, both service 'wisdom':

Cause 1 — assistant-association-assistant-id-off-pattern#task#3, CreateAssistantAssociation, expected_status 401 / actual_status 400:
  status: expected 401, got 400
  $.message: value_mismatch — expected 'Unauthorized', got "1 validation error detected: Value 'e576a89f-7e6f-b4c2-29d4-b8ed5c706c600' at 'assistantId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$|^arn:[a-z-]*?:wisdom:[a-z0-9-]*?:[0-9]{12}:[a-z-]*?/[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}(?:/[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}){0,2}"
  $headers.x-amzn-errortype: shape_mismatch — expected '<shaped-not-asserted>', got 'ValidationException'

Cause 2 — quick-response-delete-identifier-off-pattern#task#3, DeleteQuickResponse, expected_status 401 / actual_status 400:
  status: expected 401, got 400
  $.message: value_mismatch — expected 'Unauthorized', got "1 validation error detected: Value '84560994-e12a-9936-669c-ad411016425a0' at 'quickResponseId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-..."
  $headers.x-amzn-errortype: shape_mismatch — got 'ValidationException'

The quoted identifiers are this corpus's values; the requirement is the status 401 and the fixed message 'Unauthorized' for any path identifier that fails the UuidOrArn grammar.

Model evidence (smithy_query on services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json): CreateAssistantAssociation.assistantId and DeleteQuickResponse.knowledgeBaseId/quickResponseId are @required @httpLabel members targeting UuidOrArn (pattern as quoted above); neither operation models a 401 error — ValidationException is httpError 400, AccessDeniedException 403.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the built emulator.
2. Cause 1: fixture assistant-association-assistant-id-off-pattern step task#3 — POST /assistants/{assistantId}/associations where assistantId is a UUID with one extra hex character in its last group; compare status (401 vs 400), $.message and x-amzn-errortype against the recording.
3. Cause 2: fixture quick-response-delete-identifier-off-pattern step task#3 — DELETE /knowledgeBases/{knowledgeBaseId}/quickResponses/{quickResponseId} where quickResponseId has one extra hex character; the recording is 401 with body message 'Unauthorized', the emulator answers 400 ValidationException.
