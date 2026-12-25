Issue-Source: trace-sweep-divergence
Issue-Trace: s3-customer-key-copy-source-headers-on-missing-source
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-customer-key-copy-source-headers-on-missing-source s3-random-sequence-8202 s3-multipart-attributes-and-check-order s3-random-sequence-8301 s3-sse-c-headers-1 s3-sse-kms-zero-key-copies-and-parts s3-copy-and-multipart-header-refusals-2 s3-multipart-create-and-part-refused-header-pairs s3-sse-kms-key-forms s3-sse-kms-zero-key-combinations s3-write-header-refusal-order-adjacent-pairs
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CopyObject|4xx->4xx|status
Issue-Key: s3|CopyObject|4xx->4xx|$headers.x-amz-delete-marker
Issue-Key: s3|CopyObject|4xx->4xx|$headers.x-amz-version-id
Issue-Related: 20261217T210340Z-s3-object-reads-replication-and-acl-refusals-answer.md
Issue-Related: 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Related: 20261220T015424Z-s3-sse-c-and-encryption-header-write-refusals.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: dd8afc760a86fcd31fb13a8f3fd080a8a6ec985c

# s3 object write and copy refusals run request checks in the wrong order, answering the wrong HTTP status (8 causes)

> _Note: this issue was identified against the code base at commit `dd8afc760a86fcd31fb13a8f3fd080a8a6ec985c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
SHARED FAULT (8 causes, all net-new; the open issue 20261217T210340Z-s3-precondition-and-range-evaluation-order-diverges-on.md covers precondition/Range ordering on reads and carries different replay keys — it does not cover these steps): the object write/copy handlers evaluate request checks in an order that differs from AWS, so when two faults are present the emulator reports the one AWS resolves LATER (or never reaches the one AWS reports first). Because the two faults map to different HTTP statuses, the status itself diverges — 400 for 404, 400 for 412, 404 for 400. Smithy: CopyObject binds CopySource -> x-amz-copy-source (required, pattern ^\/?.+\/.+$) and UploadPart binds UploadId -> query uploadId (required); S3 models NoSuchKey/NoSuchUpload nowhere on these operations, so the codes/messages below are recorded behavior.

Cause 1 of 8 — CopyObject naming a source key that does not exist, while also carrying SSE-C copy-source headers without the key MD5.
AWS: resolves the copy source first: 404 with Error/Code NoSuchKey, Error/Message 'The specified key does not exist.' (fixed text) and Error/Key = the missing source key from x-amz-copy-source.
Emulator: 400 InvalidArgument 'Requests specifying Server Side Encryption with Customer provided keys must provide the client calculated MD5 of the secret key.' with no Key element.
Why: a client gets a retriable-looking 400 where AWS gives a definitive 404, and no indication the source object is absent.
Fix: the CopyObject handler — source resolution must precede SSE-C header validation.
Traces: s3-customer-key-copy-source-headers-on-missing-source#task#6 (+1 more: s3-random-sequence-8202#task#8).

Cause 2 of 8 — UploadPart against an upload id that does not exist, with an invalid Content-MD5 also present.
AWS: 404 with Error/Code NoSuchUpload, Error/Message 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or completed.' (fixed text) and Error/UploadId = the upload id from the request's uploadId query parameter.
Emulator: 400 InvalidDigest 'The Content-MD5 you specified was invalid.' with no UploadId element.
Why: a client that aborts/completes on NoSuchUpload instead keeps retrying a part upload; the upload id at fault is not reported.
Fix: the UploadPart handler — upload lookup must precede Content-MD5/checksum verification.
Traces: s3-multipart-attributes-and-check-order#task#37.

Cause 3 of 8 — CopyObject whose source key is absent (a delete marker is current) and whose source/destination are otherwise identical.
AWS: 404 NoSuchKey 'The specified key does not exist.' with Error/Key = the source key, and the response carries x-amz-delete-marker: true plus x-amz-version-id for the delete marker that hides it.
Emulator: 400 InvalidRequest "This copy request is illegal because it is trying to copy an object to itself without changing the object's metadata, storage class, website redirect location or encryption attributes." with neither header.
Why: the copy-to-itself check runs before source resolution, so a client is told its request is illegal when the real answer is that the source is gone; the delete-marker headers that explain why are missing (the version id value itself is per-run and not asserted).
Fix: the CopyObject handler — source resolution (including delete-marker handling) must precede the self-copy check, and the delete-marker response headers must be emitted.
Traces: s3-random-sequence-8301#task#23.

Cause 4 of 8 — CopyObject carrying an illegal copy-source SSE-C header against a source that does not exist.
AWS: refuses the header first: 400 InvalidArgument with Error/Message 'Illegal copy header' (fixed text), Error/ArgumentName 'x-amz-copy-source-x-amz-server-side-encryption-customer-algorithm' and Error/ArgumentValue = the value sent for it.
Emulator: 404 NoSuchKey 'The specified key does not exist.' — it resolves the source first.
Why: the inverse of cause 1 and proof the ordering is not merely shifted but inconsistent: a malformed request is reported as a missing object, so a caller never learns its header is illegal.
Fix: the CopyObject handler — copy-source header legality must be checked before source resolution, matching AWS's order.
Traces: s3-sse-c-headers-1#task#12.

Cause 5 of 8 — CopyObject naming a KMS key that does not exist, with precondition headers also present.
AWS: 400 with Error/Code KMS.NotFoundException and Error/Message "Key '<kms-key-arn>' does not exist" — fixed text around the KMS key ARN taken verbatim from x-amz-server-side-encryption-aws-kms-key-id.
Emulator: 412 PreconditionFailed 'At least one of the pre-conditions you specified did not hold' — the precondition evaluation wins.
Why: a 412 invites a conditional-retry loop; the real fault (an unknown KMS key) is never reported, and the KMS error class is lost.
Fix: the CopyObject handler — KMS key resolution must be ordered as AWS orders it relative to precondition evaluation.
Traces: s3-sse-kms-zero-key-copies-and-parts#task#8 (+1 more: s3-sse-kms-zero-key-copies-and-parts#task#9).

Cause 6 of 8 — CreateMultipartUpload carrying both an unsupported x-amz-server-side-encryption value and a malformed x-amz-tagging header.
AWS: reports the encryption fault: 400 InvalidArgument 'The encryption method specified is not supported' with ArgumentName 'x-amz-server-side-encryption' and ArgumentValue = the unsupported value sent.
Emulator: 400 InvalidArgument with the tagging message "The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates.", ArgumentName 'x-amz-tagging' and the tagging value.
Why: the caller fixes the tagging header and the request still fails; two round trips where AWS needs one.
Fix: the CreateMultipartUpload handler's header-validation order (encryption before tagging).
Traces: s3-copy-and-multipart-header-refusals-2#task#14 (+5 more, incl. s3-sse-kms-key-forms#task#18, s3-multipart-attributes-and-check-order#task#30).

Cause 7 of 8 — CreateMultipartUpload carrying an unsupported x-amz-server-side-encryption value together with an invalid x-amz-checksum-type.
AWS: 400 InvalidArgument 'The encryption method specified is not supported' with ArgumentName 'x-amz-server-side-encryption' and ArgumentValue = the unsupported value.
Emulator: 400 InvalidRequest 'Value for x-amz-checksum-type header is invalid.' with no argument members — the checksum-type check preempts the encryption check and uses a different error code.
Why: as cause 6, and the code class changes from InvalidArgument to InvalidRequest.
Fix: the CreateMultipartUpload handler's header-validation order (encryption before checksum-type).
Traces: s3-multipart-create-and-part-refused-header-pairs#task#11 (+2 more).

Cause 8 of 8 — CreateMultipartUpload carrying an SSE-C secret-key fault together with an invalid x-amz-checksum-type.
AWS: 400 InvalidArgument 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.' with ArgumentName 'x-amz-server-side-encryption'.
Emulator: 400 InvalidRequest 'Value for x-amz-checksum-type header is invalid.' with no ArgumentName.
Why: as cause 7, for the SSE-C branch.
Fix: the CreateMultipartUpload handler's header-validation order.
Traces: s3-write-header-refusal-order-adjacent-pairs#task#75 (+1 more: s3-write-header-refusal-order-adjacent-pairs#task#94).

## Evidence
Replay of trace set simparity-wire-aws-v1, 8 divergence clusters (21 affected steps):
- s3-customer-key-copy-source-headers-on-missing-source#task#6 CopyObject: status expected 404, got 400; Code expected 'NoSuchKey', got 'InvalidArgument'; Message expected 'The specified key does not exist.', got 'Requests specifying Server Side Encryption with Customer provided keys must provide the client calculated MD5 of the secret key.'; Error/Key missing (2 steps)
- s3-multipart-attributes-and-check-order#task#37 UploadPart: status expected 404, got 400; Code expected 'NoSuchUpload', got 'InvalidDigest'; Message expected 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or completed.', got 'The Content-MD5 you specified was invalid.'; Error/UploadId missing
- s3-random-sequence-8301#task#23 CopyObject: status expected 404, got 400; Code expected 'NoSuchKey', got 'InvalidRequest'; headers x-amz-delete-marker and x-amz-version-id missing
- s3-sse-c-headers-1#task#12 CopyObject: status expected 400, got 404; Code expected 'InvalidArgument', got 'NoSuchKey'; Message expected 'Illegal copy header'; ArgumentName/ArgumentValue missing
- s3-sse-kms-zero-key-copies-and-parts#task#8 CopyObject: status expected 400, got 412; Code expected 'KMS.NotFoundException', got 'PreconditionFailed'; Message expected "Key '<arn>' does not exist", got 'At least one of the pre-conditions you specified did not hold' (2 steps)
- s3-copy-and-multipart-header-refusals-2#task#14 CreateMultipartUpload: Message expected 'The encryption method specified is not supported', got the x-amz-tagging encoding message; ArgumentName expected 'x-amz-server-side-encryption', got 'x-amz-tagging' (6 steps)
- s3-multipart-create-and-part-refused-header-pairs#task#11 CreateMultipartUpload: Code expected 'InvalidArgument', got 'InvalidRequest'; Message expected 'The encryption method specified is not supported', got 'Value for x-amz-checksum-type header is invalid.' (3 steps)
- s3-write-header-refusal-order-adjacent-pairs#task#75 CreateMultipartUpload: Code expected 'InvalidArgument', got 'InvalidRequest'; Message expected the SSE-C secret-key text, got 'Value for x-amz-checksum-type header is invalid.' (2 steps)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture s3-customer-key-copy-source-headers-on-missing-source step task#6 (CopyObject with SSE-C copy-source headers naming a source key that was never written) and compare the HTTP status and Error element with the recorded 404 NoSuchKey.
3. Replay s3-multipart-attributes-and-check-order#task#37 (UploadPart with uploadId=nope plus a bad Content-MD5) — AWS answers 404 NoSuchUpload, the emulator 400 InvalidDigest.
4. Repeat for each fixture#step in trace_ids; each pairs two faults and shows which one the emulator resolves first.
