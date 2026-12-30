Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devicefarm__s3.upload-url-put-with-unsigned-content-type-rejected
Issue-Key: devicefarm__s3.upload-url-put-with-unsigned-content-type-rejected|_presigned#19|AssertionError|assert unquote(parts.path) == key, (
Issue-Finder-Service: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Trace-Services: com.amazonaws.devicefarm#DeviceFarm_20150623 com.amazonaws.s3#AmazonS3
Issue-Commit: af3730b7865cf87c64d904a300cd28f769a04101

# DeviceFarm upload presigned URL is not S3-shaped as AWS's is: object key is uploads/<project-id>/<upload-id> in a devicefarm-uploads-* bucket instead of <project ARN>/uploads/<upload ARN>/<file name>, and the write URL binds no Content-Type

> _Note: this issue was identified against the code base at commit `af3730b7865cf87c64d904a300cd28f769a04101`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUpload

## Description
One root cause with two observable facets, both in how the Device Farm emulator composes the presigned Amazon S3 URL it publishes as Upload$url. A fixer must close BOTH before submitting.

Cause 1 of 2: the presigned URL addresses the wrong object.
AWS: Smithy (com-amazonaws-devicefarm-devicefarm-20150623): CreateUpload returns Upload, whose url member is documented as "The presigned Amazon S3 URL that was used to store a file using a PUT request". The model does not state the object's address, so this is recorded behavior only: the URL AWS returns is an https URL whose decoded path is /<project ARN>/uploads/<upload ARN>/<file name> — the upload's own project ARN, the literal segment "uploads", the upload's full ARN, and the file name CreateUpload was given, with the bucket carried in the host (virtual-hosted style), and carrying X-Amz-Algorithm=AWS4-HMAC-SHA256 and a 64-lowercase-hex-digit X-Amz-Signature.
Emulator: publishes a path-style URL of its own namespace instead: /<bucket>/uploads/<project-id>/<upload-id>, where the bucket is devicefarm-uploads-<account>-<region> (services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/state/upload_content.rs — upload_content_bucket() and upload_content_key(), which joins the "uploads" prefix to devicefarm_resource_id(arn) only). Neither the project ARN, nor the upload ARN, nor the uploaded file name appears in the key.
Why: the upload URL is a data-plane address clients inspect and operate on — tooling derives the bucket/key to grant access, to mirror or to clean up artifacts, and a client that parses the key to recover the project or the file name finds neither. The decoded path also no longer identifies which upload the URL belongs to.
Fix: the upload-locator composition in the Device Farm state (upload_content_key / upload_content_url) — the signed object address must be the key AWS uses, built from the project ARN, the upload ARN and the upload's file name, with the bucket in the host rather than in the path.

Cause 2 of 2: the write URL binds no Content-Type, so a PUT with a media type the URL did not sign is accepted instead of refused.
AWS: recorded behavior only — the PUT URL CreateUpload returns when the request carried a contentType signs that header: X-Amz-SignedHeaders is "content-type;host". A PUT that sends a different Content-Type is therefore refused by Amazon S3 with HTTP 403, code SignatureDoesNotMatch and message "The request signature we calculated does not match the signature you provided. Check your key and signing method." (whole sentence is fixed text), the refusal is synchronous so nothing is stored and the upload stays INITIALIZED; the same PUT with the signed Content-Type answers 200. The read URL of the SUCCEEDED upload signs "host" only.
Emulator: the locator is signed with no header bound at all — upload_content.rs documents this explicitly ("A presigned Amazon S3 write binds no header, so the request verifies whatever body and whatever media type the caller sends with it"), so X-Amz-SignedHeaders cannot be "content-type;host" and a PUT with any Content-Type is admitted and stored.
Why: a client relying on AWS's behavior believes the media type it declared at CreateUpload is enforced on the write; against the emulator a mismatched upload is silently accepted and processed, so a negative test for the signature refusal passes in production and not here (and vice versa).
Fix: the same locator composition — the write URL must sign the content-type header when the upload has a contentType (signed headers "content-type;host"), and the read URL must sign "host" only, so the two signatures differ.

This check is listed under the cross-service heading devicefarm__s3; the defect is on the Device Farm side (the URL it composes and signs), not in the S3 emulator, which verifies the signature it is given correctly. Note the companion issue filed for the devicefarm heading in this same sweep, which covers the PUT-only signing of that URL (GET → 403) — this one is about the URL's object address and bound headers.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, devicefarm__s3 0/1 (0%), 1 failed:

  [mismatch] devicefarm__s3.upload-url-put-with-unsigned-content-type-rejected
    File "check_devicefarm__s3_upload_url_put_with_unsigned_content_type_rejected.py", line 139: put_query = _presigned(put_url, object_key, "content-type;host")
    line 69: assert unquote(parts.path) == key
    AssertionError: URL path is not /<project ARN>/uploads/<upload ARN>/<file name> of this upload

  The check builds object_key = f"/{project_arn}/uploads/{upload_arn}/{file_name}" from the ARNs CreateProject/CreateUpload returned, and would next assert X-Amz-SignedHeaders == "content-type;host" on the CreateUpload url (and == "host" on the SUCCEEDED upload's url) — it never reaches those assertions because the path assertion fails first.

  Source of both facets: services/service-com-amazonaws-devicefarm-devicefarm-20150623/src/state/upload_content.rs — UPLOAD_CONTENT_KEY_PREFIX = "uploads"; upload_content_key(arn) = format!("{prefix}/{resource_id}") with resource_id = <project-id>/<upload-id>; upload_content_bucket(region) = "devicefarm-uploads-<account>-<region>"; upload_content_url() signs the path "/{bucket}/{key}" via SignedUrlRequest::new(Method::PUT, "s3", &path) with no header bound (see the function's own doc comment, lines ~122-137).

  Expected S3 refusal text for the unsigned-Content-Type PUT (fixed text, no per-run values): status 403, <Code>SignatureDoesNotMatch</Code>, <Message>The request signature we calculated does not match the signature you provided. Check your key and signing method.</Message>.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite (run_behavioral_suite); see the ### devicefarm__s3 section.
3. Replay devicefarm__s3.upload-url-put-with-unsigned-content-type-rejected: CreateProject, then CreateUpload(name=<file>.dat, type=EXTERNAL_DATA, contentType=application/octet-stream).
4. Split the returned upload.url: compare its percent-decoded path with /<project ARN>/uploads/<upload ARN>/<file name> — the emulator answers /devicefarm-uploads-<account>-<region>/uploads/<project-id>/<upload-id>.
5. Read X-Amz-SignedHeaders off the same URL: it is not "content-type;host".
6. PUT the payload to that URL with Content-Type: text/plain (a type the URL did not sign) — expect 403 SignatureDoesNotMatch and the upload still INITIALIZED; the emulator stores the object and the upload proceeds to processing.
