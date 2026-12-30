Issue-Source: trace-sweep-divergence
Issue-Trace: connectparticipant-request-member-bounds-and-enums
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectparticipant-request-member-bounds-and-enums
Issue-Shape-Id: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Key: connectparticipant|CreateParticipantConnection|4xx->4xx|$.message
Issue-Key: connectparticipant|CreateParticipantConnection|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connectparticipant|GetAttachment|4xx->4xx|$.message
Issue-Key: connectparticipant|GetAttachment|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Trace-Services: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Commit: 659f070a46b4938e8a0c6cfc706d1ea5edd6d006

# connectparticipant: 2 causes — out-of-bounds request body members refused as ValidationException constraint reports instead of 400 "Invalid request body"

> _Note: this issue was identified against the code base at commit `659f070a46b4938e8a0c6cfc706d1ea5edd6d006`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateParticipantConnection

## Description
Two net-new root causes found by replaying the wire fixture `connectparticipant-request-member-bounds-and-enums` against the emulator. Both are the same underlying fault seen on two different operations and two different kinds of member constraint (an enum member inside a list, and a string @length bound): the Amazon Connect Participant Service refuses a request whose JSON body carries a member value it cannot accept at the protocol/body-deserialization layer, with an opaque fixed message, whereas the emulator routes the request into a Smithy shape-constraint validator and answers a ValidationException carrying a per-member constraint report.

Cause 1 of 2: CreateParticipantConnection — an out-of-enum entry in the `Type` list.
Fixture/step: connectparticipant-request-member-bounds-and-enums#task#6 (cluster also covers task#7).
AWS: Smithy — CreateParticipantConnection POST /participant/connection; input member `Type` targets `com.amazonaws.connectparticipant#ConnectionTypeList` (@length min 1) whose member targets the enum `com.amazonaws.connectparticipant#ConnectionType` with values [WEBSOCKET, CONNECTION_CREDENTIALS, WEBRTC_CONNECTION]; modelled errors are AccessDeniedException(403), InternalServerException(500), ThrottlingException(429), ValidationException(400). Recorded behavior: a `Type` entry outside that value set is refused before member-constraint validation with HTTP 400 and the body message `Invalid request body`, and the `x-amzn-errortype` header does NOT carry `ValidationException` (the recorded step asserts that header by shape, and the emulator's value fails it; the connectparticipant behavioral corpus records the same refusal class as error code `InvalidRequestException`, see open issue 20261229T143140Z-connectparticipant-2-causes-getattachment-refuses-an-unlisted-urlcontentdisposition.md). The message `Invalid request body` is entirely fixed text: it contains no member name, no submitted value and no accepted value set.
Emulator: same request answers HTTP 400 (status agrees) but with `x-amzn-errortype: ValidationException` and the body message `1 validation error detected: Value 'CHAT_STREAM' at 'type.1.member' failed to satisfy constraint: Member must satisfy enum value set: [WEBSOCKET, CONNECTION_CREDENTIALS, WEBRTC_CONNECTION]`. In that emulator message the fixed frame is `N validation error(s) detected: Value '<v>' at '<path>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]`, with the value (`CHAT_STREAM` in this recording) taken from the request, the member path (`type.1.member`) synthesised from the input shape, and the value list taken from the model.
Why: a client branching on the error type takes the wrong branch — it sees a field-level validation failure where AWS reports an unparseable request body, and the emulator leaks the member path and the full accepted enum set that AWS deliberately withholds, so a client written against the emulator will parse detail AWS never sends and an SDK consumer matching AWS's recorded error type will not match the emulator's.
Fix: belongs in the connectparticipant request-deserialization layer for CreateParticipantConnection — an unrecognised enum token in the JSON body must be surfaced as the protocol-level bad-body refusal (400, fixed message `Invalid request body`, the recorded error type) instead of being handed to the shape-constraint validator that emits ValidationException.

Cause 2 of 2: GetAttachment — an `AttachmentId` longer than its @length max.
Fixture/step: connectparticipant-request-member-bounds-and-enums#task#9 (cluster also covers task#10 and task#12).
AWS: Smithy — GetAttachment POST /participant/attachment; required input member `AttachmentId` targets `com.amazonaws.connectparticipant#ArtifactId`, a string with @length min 1 max 256; same four modelled errors, with ValidationException(400). Recorded behavior: an `AttachmentId` over 256 characters is refused with HTTP 400 and the fixed body message `Invalid request body`, and again the recorded `x-amzn-errortype` is not `ValidationException`.
Emulator: answers HTTP 400 with `x-amzn-errortype: ValidationException` and the body message `1 validation error detected: Value '<the submitted 257-byte id>' at 'attachmentId' failed to satisfy constraint: Member must have length less than or equal to 256` — fixed frame `N validation error(s) detected: Value '<v>' at '<path>' failed to satisfy constraint: Member must have length less than or equal to <max>`, with the value echoed from the request, the member path from the input shape and the bound from the model.
Why: same client impact as cause 1, plus the emulator echoes the entire oversized attachment id back in the error message where AWS returns nothing of the request, so error-log and error-surface behavior differ materially.
Fix: belongs in the connectparticipant request-deserialization/validation layer for GetAttachment — an over-length `AttachmentId` must produce the protocol-level 400 `Invalid request body` refusal rather than the constraint report.

Note: open issue 20261229T143140Z-connectparticipant-2-causes-getattachment-refuses-an-unlisted-urlcontentdisposition.md describes the same misclassification for GetAttachment's `UrlContentDisposition` enum from the behavioral corpus; it does not carry these two fixture steps' replay keys and does not cover the `Type`-list enum path or the `AttachmentId` @length path, so both causes are filed here.

Traces: connectparticipant-request-member-bounds-and-enums#task#6 (+task#7) and #task#9 (+task#10, task#12). Handler/validation surface: services/service-com-amazonaws-connectparticipant-amazonconnectparticipantservicelambda/src/ops (CreateParticipantConnection, GetAttachment) together with the service's shape-validation layer.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): 41 steps, 36 passed, 5 mismatched, score 87.8%. Both divergence clusters are service=connectparticipant, verdict=mismatch, expected_status=400 / actual_status=400.

Cause 1 — fixture connectparticipant-request-member-bounds-and-enums, step task#6, operation CreateParticipantConnection (affected: task#6, task#7):
  $.message: value_mismatch — expected 'Invalid request body', got "1 validation error detected: Value 'CHAT_STREAM' at 'type.1.member' failed to satisfy constraint: Member must satisfy enum value set: [WEBSOCKET, CONNECTION_CREDENTIALS, WEBRTC_CONNECTION]"
  $headers.x-amzn-errortype: shape_mismatch — expected '<shaped-not-asserted>', got 'ValidationException'
  divergence_key: service=connectparticipant|CreateParticipantConnection|status=400->400|keys=$.message,$headers.x-amzn-errortype
  Model: ConnectionTypeList(@length min 1) of enum ConnectionType = [WEBSOCKET, CONNECTION_CREDENTIALS, WEBRTC_CONNECTION]; ValidationException @httpError 400 with required Message.

Cause 2 — fixture connectparticipant-request-member-bounds-and-enums, step task#9, operation GetAttachment (affected: task#9, task#10, task#12):
  $.message: value_mismatch — expected 'Invalid request body', got "1 validation error detected: Value 'sim2real-probe-cpatt-945d40c1...' [257 bytes] at 'attachmentId' failed to satisfy constraint: Member must have length less than or equal to 256"
  $headers.x-amzn-errortype: shape_mismatch — expected '<shaped-not-asserted>', got 'ValidationException'
  divergence_key: service=connectparticipant|GetAttachment|status=400->400|keys=$.message,$headers.x-amzn-errortype
  Model: GetAttachmentRequest.AttachmentId -> ArtifactId, string @length min 1 max 256, required.

In both clusters the HTTP status (400) is the only part of the response that agrees; the error type header and the message class both diverge.

## Steps to Reproduce
Cause 1 (CreateParticipantConnection, fixture connectparticipant-request-member-bounds-and-enums step task#6):
1. POST /participant/connection with header X-Amz-Bearer=<a valid participant token> and body {"Type": ["WEBSOCKET", "CHAT_STREAM"]} — i.e. any Type entry outside [WEBSOCKET, CONNECTION_CREDENTIALS, WEBRTC_CONNECTION].
2. Observe the emulator answer 400 with x-amzn-errortype: ValidationException and message "1 validation error detected: Value 'CHAT_STREAM' at 'type.1.member' failed to satisfy constraint: Member must satisfy enum value set: [WEBSOCKET, CONNECTION_CREDENTIALS, WEBRTC_CONNECTION]"; the recording has 400 with the fixed message "Invalid request body" and a different error type.

Cause 2 (GetAttachment, same fixture step task#9):
1. POST /participant/attachment with header X-Amz-Bearer=<a valid connection token> and body {"AttachmentId": "<any string longer than 256 characters>"}.
2. Observe the emulator answer 400 with x-amzn-errortype: ValidationException and message "1 validation error detected: Value '<the submitted id>' at 'attachmentId' failed to satisfy constraint: Member must have length less than or equal to 256"; the recording has 400 with the fixed message "Invalid request body" and a different error type.

Re-replay both by running replay_wire_corpus and checking steps task#6, task#7, task#9, task#10 and task#12 of fixture connectparticipant-request-member-bounds-and-enums.
