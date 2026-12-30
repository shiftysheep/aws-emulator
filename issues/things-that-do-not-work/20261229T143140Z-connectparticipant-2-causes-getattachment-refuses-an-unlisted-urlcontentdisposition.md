Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connectparticipant.get-attachment-unlisted-content-disposition-rejected connectparticipant.describe-view-token-rejected-on-another-chat
Issue-Shape-Id: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Key: connectparticipant.get-attachment-unlisted-content-disposition-rejected|run#5|AssertionError|assert refused == ("InvalidRequestException", _BAD_REQUEST), (
Issue-Key: connectparticipant|CreateView|NotImplemented
Issue-Finder-Service: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Trace-Services: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# connectparticipant: 2 causes — GetAttachment refuses an unlisted UrlContentDisposition as ValidationException instead of InvalidRequestException "Invalid request body", and the view-token path is blocked by a 501 CreateView scaffold stub

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAttachment

## Description
Two net-new root causes found by replaying the connectparticipant behavioral checks. Both failing checks are listed by the suite under `### connectparticipant`.

Cause 1 of 2: GetAttachment misclassifies an out-of-enum UrlContentDisposition.
Failing check: connectparticipant.get-attachment-unlisted-content-disposition-rejected
AWS: GetAttachment's `UrlContentDisposition` targets the `ContentDisposition` enum, whose only members are INLINE and ATTACHMENT (Smithy: com.amazonaws.connectparticipant#ContentDisposition values [INLINE, ATTACHMENT]; GetAttachment POST /participant/attachment, modelled errors AccessDeniedException/InternalServerException/ThrottlingException/ValidationException — note that InvalidRequestException is NOT a modelled shape of this service). Recorded behavior: a value outside that set is refused at the REST-JSON body-deserialization layer, before any member-constraint validation, with HTTP 400, error code `InvalidRequestException` and the message `Invalid request body`. That message is entirely fixed text — it carries no part of the request, no member name and no value.
Emulator: the same call is accepted into member validation and refused with error code `ValidationException` and the constraint-report message `1 validation error detected: Value 'DOWNLOAD' at 'urlContentDisposition' failed to satisfy constraint: Member must satisfy enum value set: [INLINE, ATTACHMENT]` (the fixed parts of that emulator message being the "N validation error(s) detected" / "failed to satisfy constraint: Member must satisfy enum value set" frame, with the value `DOWNLOAD`, the member path `urlContentDisposition` and the member list filled from the request and the model). So both the error code and the message class diverge; only the 400 status agrees.
Why: a client that branches on the error code — retry/report logic, or a UI that distinguishes a malformed request body from a field-level validation failure — takes the wrong branch. Code `InvalidRequestException` is not even modelled for this service, so an SDK consumer matching the modelled ValidationException shape on real AWS will never match, and one written against the emulator will match a code AWS does not send. The emulator is also strictly more informative than AWS here (it leaks the member path and the accepted value set), so a client cannot rely on AWS's opaque body refusal.
Fix: belongs in the connectparticipant request-deserialization/validation layer for GetAttachment — an unparseable enum member in the JSON body must be surfaced as the protocol-level InvalidRequestException (400, message "Invalid request body") rather than routed through the shape-constraint validator that emits ValidationException.

Cause 2 of 2: the Connect views data path cannot be exercised at all because CreateView answers 501 NotImplemented.
Failing check: connectparticipant.describe-view-token-rejected-on-another-chat
AWS: the check sets up its fixture through the Connect control plane (CreateView, to publish a view a Show-view flow block then shows to the chat customer) and then exercises connectparticipant DescribeView: a view token is resolved to the view's latest published content on its own connection and refused with `AccessDeniedException` / `Access denied` on another chat's connection. CreateView is a real, modelled operation of the Connect control plane that returns the created view and its ARN; recorded behavior only for the exact response body.
Emulator: CreateView returns HTTP 501 with error code `NotImplemented` and the message `operation CreateView is scaffolded but not implemented in this emulator`, so the check errors during setup and the whole connectparticipant DescribeView view-token path (own-connection resolution, cross-connection AccessDeniedException refusal, per-chat token uniqueness) is never reached. No existing issue covers this operation: `list_existing_issues` shows stubs filed for connect SearchUsers and connect CreateDataTable, and nothing for CreateView, and the suite did not mark this check ALREADY FILED or OWNED.
Why: any client that builds an interactive (Show view) chat experience cannot create a view at all, and consequently cannot test or run DescribeView against the emulator; the operation fails with a code (`NotImplemented`) that is not in AWS's error surface, so client retry/branching logic sees an error AWS never returns.
Fix: implement the CreateView handler in the Connect control-plane crate's ops module (currently answered from its scaffolded stub table), and then the connectparticipant DescribeView handler/state must mint a per-connection view token and scope it to the connection that was shown the view.

Traces: handler surface for cause 1 is services/service-com-amazonaws-connectparticipant-amazonconnectparticipantservicelambda/src/ops (GetAttachment) with the service's shape validation; cause 2's stub is answered from services/service-com-amazonaws-connect-amazonconnectservice/src/scaffolded.rs.

## Evidence
Cause 1 — connectparticipant.get-attachment-unlisted-content-disposition-rejected [mismatch]:
  Expected (AWS, recorded): ('InvalidRequestException', 'Invalid request body')  [HTTP 400]
  Actual   (emulator):      ('ValidationException', "1 validation error detected: Value 'DOWNLOAD' at 'urlContentDisposition' failed to satisfy constraint: Member must satisfy enum value set: [INLINE, ATTACHMENT]")
  Assertion: `assert refused == ("InvalidRequestException", _BAD_REQUEST)` in check_connectparticipant_get_attachment_unlisted_content_disposition_rejected.py line 35, raised as:
    AssertionError: a disposition outside INLINE and ATTACHMENT should be refused as an invalid body, got ('ValidationException', "1 validation error detected: ...")
  Model: Smithy ContentDisposition = enum [INLINE, ATTACHMENT]; GetAttachment errors = AccessDeniedException(403), InternalServerException(500), ThrottlingException(429), ValidationException(400) — InvalidRequestException is not a modelled shape of connectparticipant, confirming it is the protocol-layer body refusal.

Cause 2 — connectparticipant.describe-view-token-rejected-on-another-chat [error]:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateView operation: operation CreateView is scaffolded but not implemented in this emulator
  Raised during fixture setup (`_published_view(ctx, connect, instance_id)`), so the check's connectparticipant assertions — the interactive item carrying a 1-1000 character viewToken, DescribeView resolving the showing chat's token to the view's latest published content, and `assert crossed == ("AccessDeniedException", "Access denied")` for another chat's token — were never evaluated.

## Steps to Reproduce
Cause 1:
1. Start a chat session with attachments enabled and upload an attachment (StartAttachmentUpload, PUT the bytes, CompleteAttachmentUpload) to obtain an AttachmentId.
2. Call connectparticipant GetAttachment with ConnectionToken=<participant connection token>, AttachmentId=<the id>, UrlContentDisposition="DOWNLOAD" (any value outside INLINE/ATTACHMENT).
3. Observe the refusal: the emulator answers error code ValidationException with the enum-constraint message; AWS answers HTTP 400 InvalidRequestException with message "Invalid request body".

Cause 2:
1. Create a Connect instance, then call connect CreateView to publish a view.
2. Observe HTTP 501 NotImplemented, "operation CreateView is scaffolded but not implemented in this emulator" — the view is never created, so the subsequent Show-view flow, the chat customer's interactive message viewToken and connectparticipant DescribeView (including the cross-connection AccessDeniedException refusal) cannot be reached.
