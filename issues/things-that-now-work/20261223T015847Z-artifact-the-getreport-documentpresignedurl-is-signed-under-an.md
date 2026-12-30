Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: artifact.report-document-url-expiry-is-signed
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact.report-document-url-expiry-is-signed|run#20|AssertionError|assert (scope_service, scope_end) == ("s3", "aws4_request"), (
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: f287f918dab549866ef6910ac4eee9161bdf2be7

# artifact: the GetReport documentPresignedUrl is signed under an 'artifact' credential scope instead of S3's, so the address is not a presigned S3 URL (1 cause)

> _Note: this issue was identified against the code base at commit `f287f918dab549866ef6910ac4eee9161bdf2be7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetReport

## Description
Cause 1 of 1: the SigV4 query-string credential scope of the report document address AWS Artifact hands back names this service instead of the object store the document is served from.

AWS: GetReport answers with `documentPresignedUrl`, documented in the Smithy model as "Presigned S3 url to access the report content" (Smithy: GetReport output member documentPresignedUrl, target String, @length 1..10240; model path services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json). A presigned S3 URL states its authorization in SigV4's query-string form (AWS General Reference, *Authenticating Requests: Using Query Parameters (AWS Signature Version 4)*), whose `X-Amz-Credential` is `<access-key-id>/<YYYYMMDD>/<region>/<signing-name>/aws4_request`. Because the object is served by Amazon S3, the fourth field — the signing name — is the literal `s3` and the fifth is the literal `aws4_request`. Those two fields are fixed text of the scope template; the key id, the date and the region are values taken from the signer and the request. The recording shows the remaining fields of the address (algorithm AWS4-HMAC-SHA256, an 899 s X-Amz-Expires, a YYYYMMDDTHHMMSSZ X-Amz-Date, a scope date equal to the X-Amz-Date day, an access-key-id-shaped key id and a Region-shaped region) agreeing with AWS already — only the signing-name field diverges.

Emulator: the credential scope of the URL GetReport returns ends `artifact/aws4_request`. The replay reads the scope back as 'artifact'/'aws4_request' where 's3'/'aws4_request' is required, and the check stops there, so the two behaviors behind that address that the same check exercises — the 403 `SignatureDoesNotMatch` refusal (S3's fixed message "The request signature we calculated does not match the signature you provided. Check your key and signing method.") of the same address with X-Amz-Expires raised by one second, and the 200 `application/pdf` body starting `%PDF-` for the address exactly as issued — are left unverified by this run rather than shown to diverge.

Why: a client that treats `documentPresignedUrl` as what the model says it is — an S3 presigned address — reads, validates or re-derives the scope's signing name as `s3`. Anything that pre-flights the address (an SDK presigned-request parser, a proxy or gateway that routes or authorizes query-signed S3 reads by credential scope, a compliance pipeline that records which service a download was authorized against, or a test that re-signs the address to confirm the lifetime is covered by the signature) sees a scope naming `artifact`, concludes the URL was not minted by S3 and refuses or misroutes a download the real service serves.

Fix: the signing name the document-URL signer puts in the credential scope, in this service's document-signature component, not in the GetReport handler's control flow; the same signer mints and verifies the address, so the document data plane that resolves a presigned fetch by that scope has to resolve the S3-named scope too, otherwise the address stops resolving back to this emulator (the module's own comment names exactly that trade-off as the reason it chose this service's name). GetTermForReport and ExportComplianceInquiry announce their addresses through the same signer and carry the same scope, so the fix is one change for all three.

Traces: artifact.report-document-url-expiry-is-signed. Cited files: services/service-com-amazonaws-artifact-artifact/src/state/document_signature.rs:46 (DOCUMENT_SIGNING_NAME) and :254-278 (presign_document, which passes it as `signing_name`); services/service-com-amazonaws-artifact-artifact/src/ops/get_report.rs:231-238 (the handler that announces it).

## Evidence
Check artifact.report-document-url-expiry-is-signed, assertion at check_artifact_report_document_url_expiry_is_signed.py:73:

  AssertionError: credential scope ends 'artifact'/'aws4_request', expected 's3'/'aws4_request'

Expected: the X-Amz-Credential of the GetReport documentPresignedUrl splits into 5 '/'-separated fields whose last two are the fixed literals `s3` and `aws4_request` (preceded by the signer's key id, the signing day and the Region).
Actual: the last two fields are `artifact` and `aws4_request`.

Source in the checkout: services/service-com-amazonaws-artifact-artifact/src/state/document_signature.rs line 46 sets `const DOCUMENT_SIGNING_NAME: &str = "artifact";`, and presign_document() (same file, lines 254-278) passes it as the PresignTarget `signing_name`, so every document address this service announces carries it.

Not shown to diverge by this run (the check stops at the scope assertion): the 403 SignatureDoesNotMatch refusal of the address with X-Amz-Expires raised by one second, and the 200 application/pdf response for the address as issued.

## Steps to Reproduce
1. ListReports and pick a report whose state is PUBLISHED, acceptanceType is PASSTHROUGH and uploadState is COMPLETE or absent.
2. GetTermForReport(reportId=<that id>) and take the termToken.
3. GetReport(reportId=<that id>, termToken=<that token>) and read documentPresignedUrl.
4. Percent-decode the X-Amz-Credential query parameter and split it on '/'.
5. Observe the 4th field is 'artifact'; AWS presigns the report document with S3, so it must be 's3' (5th field 'aws4_request' in both).
