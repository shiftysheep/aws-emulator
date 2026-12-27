Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-account-bootstrap
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-account-bootstrap
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|InitializeService|4xx->2xx|$headers.content-length
Issue-Related: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 77a00bda72cb74b298b8dd2ffc5199b93b7be913

# mgn InitializeService answers 204 empty success instead of the modeled 400 ValidationException with error headers

> _Note: this issue was identified against the code base at commit `77a00bda72cb74b298b8dd2ffc5199b93b7be913`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitializeService

## Description
Single cause (Cause 1 of 1): the mgn InitializeService handler has no failure path at all — it unconditionally emits the modeled 204 success response, so the modeled client-error outcome of account initialization is never produced, and with it none of the error framing (status, x-amzn-errortype, Content-Length, awsJson __type body) is emitted.

AWS: Smithy (com.amazonaws.mgn, ApplicationMigrationService) models InitializeService as http {method: POST, uri: "/InitializeService", code: 204} with errors AccessDeniedException (httpError 403) and ValidationException (httpError 400). When service-linked-role / instance-profile setup cannot be completed for the account, the recorded service answers the modeled client error, not the 204 success code: HTTP 400, response header `x-amzn-errortype: ValidationException`, a `Content-Length` header matching the serialized error body, and an awsJson1_1 error body whose `__type` is `com.amazon.mgn#ValidationException` with `reason` drawn from ValidationExceptionReason (the recording carries `OTHER`) and `message` describing the failure. Message rule for this error class: the fixed text is AWS's wording for the initialization failure — the recording shows `Failed to create SLR or instance profiles` — and it carries no values from this particular request or state, so that text is the requirement; the variable parts of the response are the `reason` enum value and any `fieldList`/`code` members, which come from the initialization attempt, not from a recording. Recorded behavior only for the exact status/code pairing beyond what the model states (the model gives httpError 400 and the ValidationException shape; the recording gives the errortype header, the __type string and reason OTHER).

Emulator: the request is answered HTTP 204 with an entirely empty body and no error headers. Replay reports verbatim: `status: expected 400, got 204`; `$: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})`; `$headers.content-length: missing (expected '123', got None)`; `$headers.x-amzn-errortype: missing (expected 'ValidationException', got None)`. (The recorded `123` is this body's byte length, an example of a Content-Length that must be present and must match the serialized body, not a fixed value.)

Why: a client bootstrapping an account through InitializeService is told initialization succeeded when it did not. SDKs decide failure from the 4xx status and the `x-amzn-errortype` header, so no ValidationException is raised, `reason` is never surfaced, no remediation or retry path runs, and every subsequent MGN call proceeds against an account that was never actually initialized. The missing Content-Length additionally leaves strict HTTP clients without a framed error body even if the status were corrected.

Fix: the mgn InitializeService handler plus its error serializer. The handler must be able to conclude in failure based on the initialization state it attempts to establish rather than always returning the 204 success code; the error serializer must set HTTP 400, emit `x-amzn-errortype: ValidationException`, emit `Content-Length` for the serialized error body, and write a body carrying `__type: com.amazon.mgn#ValidationException` with `reason` populated from ValidationExceptionReason and `message` set to AWS's wording for the initialization failure.

Related open issue: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md describes the same 204-instead-of-400 surface but its replay key does not own this cluster (replay reports owned_by: [] for it), and it does not cover the missing `Content-Length` header this cluster now reports — so this cluster is filed here rather than left to that issue.

Traces: fixture mgn-account-bootstrap, step task#1 (the only member of this cluster; affected_count 1).

## Evidence
Fixture mgn-account-bootstrap, step task#1, operation InitializeService, service mgn, verdict mismatch, affected: [mgn-account-bootstrap#task#1].

Expected (recorded AWS response):
  HTTP 400
  x-amzn-errortype: ValidationException
  content-length: <byte length of the error body> (recorded example: 123)
  body: {"__type": "com.amazon.mgn#ValidationException", "reason": "OTHER", "message": "Failed to create SLR or instance profiles"}

Actual (emulator):
  HTTP 204
  no x-amzn-errortype header
  no content-length header
  empty body ({})

Replay detail verbatim:
  status: expected 400, got 204
  $: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})
  $headers.content-length: missing (expected '123', got None)
  $headers.x-amzn-errortype: missing (expected 'ValidationException', got None)

Model support (smithy_query operation=InitializeService on services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): http {method POST, uri /InitializeService, code 204}; errors = [AccessDeniedException httpError 403, ValidationException httpError 400].

Message-rule breakdown: fixed text = "Failed to create SLR or instance profiles" (no request- or state-derived substitutions in this error class); variable parts = the `reason` enum member (OTHER here, drawn from ValidationExceptionReason) and the optional `code`/`fieldList` members, which come from the initialization attempt.

## Steps to Reproduce
1. git_clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay fixture mgn-account-bootstrap alone.
3. Observe step task#1: POST /InitializeService against the mgn endpoint.
4. The emulator answers HTTP 204 with an empty body and neither x-amzn-errortype nor content-length; the recorded AWS response for the same step is HTTP 400 with x-amzn-errortype: ValidationException, a content-length matching the body, and a com.amazon.mgn#ValidationException body with reason OTHER.
5. Re-replay mgn-account-bootstrap#task#1 after the fix to confirm the 400 / ValidationException path, its errortype header and its Content-Length are produced.
