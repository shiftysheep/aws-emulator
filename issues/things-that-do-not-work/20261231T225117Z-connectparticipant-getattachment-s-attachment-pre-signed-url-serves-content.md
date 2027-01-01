Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connectparticipant.get-attachment-unlisted-content-disposition-rejected
Issue-Shape-Id: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Key: connectparticipant.get-attachment-unlisted-content-disposition-rejected|run#9|AssertionError|assert served == want, (
Issue-Finder-Service: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Trace-Services: com.amazonaws.connectparticipant#AmazonConnectParticipantServiceLambda
Issue-Commit: 8b829306fc79d997f1c683a417b480b531cdf4e1

# GetAttachment's ATTACHMENT pre-signed URL serves Content-Disposition without the filename parameter

> _Note: this issue was identified against the code base at commit `8b829306fc79d997f1c683a417b480b531cdf4e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAttachment

## Description
One net-new root cause found by replaying the connectparticipant behavioral checks; the failing check is listed by the suite under `### connectparticipant`.

Cause 1 of 1: the download URL published by GetAttachment for UrlContentDisposition=ATTACHMENT serves a bare `attachment` Content-Disposition, dropping the `filename="<AttachmentName>"` parameter.
Failing check: connectparticipant.get-attachment-unlisted-content-disposition-rejected

AWS: Smithy — GetAttachment POST /participant/attachment; input member `UrlContentDisposition` targets the enum `com.amazonaws.connectparticipant#ContentDisposition` (values [INLINE, ATTACHMENT]); output member `Url` targets `PreSignedAttachmentUrl` (string @length 1..2000). The model documents the member as "Specifies how a browser handles the file at the pre-signed URL": INLINE "Displays the file in the browser", ATTACHMENT "Downloads the file. This is the default behavior." The pre-signed URL's Content-Disposition response header is the mechanism by which that happens. Recorded behavior: a GET on the URL returned for UrlContentDisposition=ATTACHMENT answers 200 with the file's bytes and the response header `Content-Disposition: attachment; filename="<AttachmentName>"`, where the fixed text is `attachment; filename="` + `"` and the variable part is the `AttachmentName` supplied to StartAttachmentUpload for that AttachmentId (in this recording `delivery-note.txt`); for UrlContentDisposition=INLINE the header is the fixed text `inline` with no filename parameter.
Emulator: the bytes, the HTTP 200 and the INLINE case are all correct — the served map is `{'ATTACHMENT': 'attachment', 'INLINE': 'inline'}`. The ATTACHMENT URL serves only the bare disposition type `attachment`, with no `; filename="..."` parameter, so the stored attachment name is never propagated onto the download response.
Why: a browser following the URL names the saved file from the URL path (an opaque S3/object key or attachment id) instead of the name the participant uploaded, and any client that reads the filename out of Content-Disposition to name, extension-check or deduplicate the downloaded file gets nothing where AWS supplies the attachment's real name. The download-vs-display distinction that `UrlContentDisposition` exists to express is only half implemented.
Fix: belongs in the connectparticipant GetAttachment handler / its pre-signed-download serializer and the attachment state it reads: when UrlContentDisposition is ATTACHMENT (including the documented default), the published URL must cause the download response to carry `Content-Disposition: attachment; filename="<the AttachmentName recorded by StartAttachmentUpload for that AttachmentId>"`, while INLINE keeps the bare `inline`. The attachment's name must therefore be retained in state from StartAttachmentUpload through to the download path.
Note: the refusal half of this same check (an unlisted UrlContentDisposition answering InvalidRequestException / "Invalid request body") now passes; it was cause 1 of the resolved issue 20261229T143140Z-connectparticipant-2-causes-getattachment-refuses-an-unlisted-urlcontentdisposition.md. This finding is a different, later assertion in the same check (the Content-Disposition actually served by the published URL), not a regression of that refusal. The open issue 20261229T174930Z-connectparticipant-2-causes-out-of-bounds-request-body.md concerns request-body refusal classification only and does not cover this response-header path.
Traces: the handler surface is services/service-com-amazonaws-connectparticipant-amazonconnectparticipantservicelambda/src/ops (GetAttachment, StartAttachmentUpload) together with the emulator's pre-signed attachment download endpoint.

## Evidence
connectparticipant.get-attachment-unlisted-content-disposition-rejected [mismatch]:
  AssertionError: each URL should carry its requested Content-Disposition, got {'ATTACHMENT': 'attachment', 'INLINE': 'inline'}
  raised at check_connectparticipant_get_attachment_unlisted_content_disposition_rejected.py line 54, `assert served == want`.
  Expected (AWS, recorded): {'ATTACHMENT': 'attachment; filename="delivery-note.txt"', 'INLINE': 'inline'} — the ATTACHMENT value is the fixed text `attachment; filename="<name>"` with <name> = the AttachmentName passed to StartAttachmentUpload (here delivery-note.txt).
  Actual   (emulator):      {'ATTACHMENT': 'attachment', 'INLINE': 'inline'}.
  Everything else in the check passed: the unlisted disposition DOWNLOAD was refused ('InvalidRequestException', 'Invalid request body'); GetAttachment reported AttachmentSizeInBytes equal to the uploaded payload length for both listed dispositions; and the GET on each URL answered HTTP 200 with exactly the uploaded bytes. Only the ATTACHMENT response header diverges.
  Model: GetAttachment output `Url` -> PreSignedAttachmentUrl (@length 1..2000); `UrlContentDisposition` -> ContentDisposition enum [INLINE, ATTACHMENT], documented as ATTACHMENT = "Downloads the file. This is the default behavior."

## Steps to Reproduce
1. Create a Connect instance with an ATTACHMENTS storage config and chat attachments allowed, start a chat contact and create a participant connection (CONNECTION_CREDENTIALS) to get a ConnectionToken.
2. StartAttachmentUpload with ContentType="text/plain", AttachmentName="delivery-note.txt" and the payload's size; PUT the bytes to UploadMetadata.Url with its HeadersToInclude; CompleteAttachmentUpload for the returned AttachmentId; wait until GetTranscript lists it APPROVED.
3. Call GetAttachment with ConnectionToken=<token>, AttachmentId=<the id>, UrlContentDisposition="ATTACHMENT", UrlExpiryInSeconds=60.
4. GET the returned Url and inspect the response's Content-Disposition header: the emulator serves `attachment`; AWS serves `attachment; filename="delivery-note.txt"` (the AttachmentName from step 2).
5. Repeat step 3/4 with UrlContentDisposition="INLINE": both AWS and the emulator serve `inline` (positive control).
Re-replay by running the behavioral suite and checking connectparticipant.get-attachment-unlisted-content-disposition-rejected.
