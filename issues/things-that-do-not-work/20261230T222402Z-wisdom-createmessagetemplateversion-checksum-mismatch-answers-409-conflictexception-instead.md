Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-message-template-version-content-checksum-grammar
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-message-template-version-content-checksum-grammar
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: wisdom|CreateMessageTemplateVersion|4xx->4xx|$.message
Issue-Related: 20261229T145751Z-wisdom-six-requests-are-graded-against-the-wrong.md
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: 29657dd29ceebd3c60eb5e23629b40e586b346e6

# wisdom: CreateMessageTemplateVersion checksum mismatch answers 409 ConflictException instead of AWS's 400 ValidationException sentence

> _Note: this issue was identified against the code base at commit `29657dd29ceebd3c60eb5e23629b40e586b346e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMessageTemplateVersion

## Description
One cause.

Cause 1 of 1: a well-formed but non-matching messageTemplateContentSha256 on CreateMessageTemplateVersion is refused with the wrong status class, the wrong error code and an emulator-authored message (fixture qconnect-message-template-version-content-checksum-grammar, step task#4).

  AWS: Smithy model (services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json) CreateMessageTemplateVersion -> POST /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId}/versions, success code 200; modeled errors AccessDeniedException (403), ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (400) and ValidationException (400). The optional input member messageTemplateContentSha256 targets MessageTemplateContentSha256 with @length 1..64 and @pattern ^[a-zA-Z0-9]+$ — it is the optimistic-concurrency precondition for the version cut. The model does not state how a non-matching value is classified, so recorded behavior only: AWS answers HTTP 400 and the message "MessageTemplateContentSha256 does not match with the message template's latest content sha256 for messageTemplateId - <messageTemplateId>". The fixed text is "MessageTemplateContentSha256 does not match with the message template's latest content sha256 for messageTemplateId - "; the only variable part is the messageTemplateId taken from the request path (the recording's 66ec1544-7ddf-d939-2ab8-5d901c822286 is this run's value, not part of the requirement). AWS does NOT disclose the stored checksum and does not name the $LATEST qualifier.

  Emulator: HTTP 409 with x-amzn-errortype 'ConflictException' and the message 'The supplied messageTemplateContentSha256 does not match the messageTemplateContentSha256 <stored sha256> of the message template referenced by the $LATEST qualifier.' — a sentence the service never emits, which additionally leaks the stored digest the recording withholds and omits the messageTemplateId AWS does include.

  Why: 409 ConflictException is the retry-after-refresh class and 400 ValidationException is the do-not-retry class. A client that retries on ConflictException spins on a request AWS calls invalid, while a client catching ValidationException (or matching on AWS's sentence to re-read the template and resubmit with a fresh checksum) never sees the failure at all and treats the version cut as an unexpected hard error. Because the message text differs too, any client keying off the wording — including SDK-level error-message assertions — mis-handles the precondition failure.

  Fix: the CreateMessageTemplateVersion handler's checksum-precondition check — classify a non-matching messageTemplateContentSha256 as the modeled 400 ValidationException and render AWS's sentence with the request's messageTemplateId, instead of raising ConflictException with an emulator-authored message that quotes the stored digest.

  Traces: qconnect-message-template-version-content-checksum-grammar#task#4.

Related open issue: 20261229T145751Z-wisdom-six-requests-are-graded-against-the-wrong.md discusses this status class under its Cause 4, but its replay keys cover only wisdom|CreateMessageTemplateVersion|4xx->4xx|status and |$headers.x-amzn-errortype — the $.message divergence is not carried by any open issue's replay key, so this cluster replays as unowned and the message requirement would be closed unverified. This issue carries the binding for the full cluster (status + errortype + message).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true; /__admin/health answered 200 and the data listener accepts). One mismatch cluster, service 'wisdom', operation CreateMessageTemplateVersion, fixture qconnect-message-template-version-content-checksum-grammar step task#4, owned_by [] (no open issue carries its replay key):

  expected_status 400, actual_status 409
  status: expected 400, got 409
  $.message: value_mismatch — expected "MessageTemplateContentSha256 does not match with the message template's latest content sha256 for messageTemplateId - 66ec1544-7ddf-d939-2ab8-5d901c822286", got 'The supplied messageTemplateContentSha256 does not match the messageTemplateContentSha256 45921f5743f5d8d2424a2a3f7509f39000f29f2e496d91bf0046b3439b1f3192 of the message template referenced by the $LATEST qualifier.'
  $headers.x-amzn-errortype: shape_mismatch — expected <shaped-not-asserted>, got 'ConflictException'

Message decomposition: fixed text = "MessageTemplateContentSha256 does not match with the message template's latest content sha256 for messageTemplateId - "; variable part = the messageTemplateId from the request path (66ec1544-7ddf-d939-2ab8-5d901c822286 here, 3ed83bb5-0a20-2814-3340-a34f8033d4dd in an earlier run — a per-run value, not a requirement). The 64-hex digest in the emulator's message is state, and AWS emits no such value at all.

Model evidence (smithy_query, model_path services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json, query=operation, operation=CreateMessageTemplateVersion): input messageTemplateContentSha256 -> MessageTemplateContentSha256, @length {min 1, max 64}, @pattern ^[a-zA-Z0-9]+$, optional; errors include both ValidationException (httpError 400) and ConflictException (httpError 409); http {method POST, uri /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId}/versions, code 200}.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the emulator built from that checkout.
2. Fixture qconnect-message-template-version-content-checksum-grammar, step task#4: create a knowledge base and a message template, then POST /knowledgeBases/{knowledgeBaseId}/messageTemplates/{messageTemplateId}/versions with a messageTemplateContentSha256 that satisfies @length 1..64 and ^[a-zA-Z0-9]+$ but does not equal the template's current content checksum.
3. Compare the response status (AWS 400, emulator 409), the x-amzn-errortype header (AWS ValidationException, emulator ConflictException) and $.message against AWS's sentence "MessageTemplateContentSha256 does not match with the message template's latest content sha256 for messageTemplateId - <messageTemplateId from the request path>".
4. Re-replay that fixture step to confirm all three fields match.
