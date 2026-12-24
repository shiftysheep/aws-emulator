Issue-Source: trace-sweep-divergence
Issue-Trace: s3-bucket-name-suffix-separator-and-reserved-rules
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-bucket-name-suffix-separator-and-reserved-rules s3-create-bucket-document-elements-and-tag-values s3-create-bucket-tags-and-config-4 s3-create-bucket-tags-and-configuration-errors s3-create-bucket-tags-and-name-edge-rules s3-directory-bucket-configuration-order-and-session-modes s3-directory-bucket-create-3 s3-directory-bucket-create-4 s3-directory-bucket-zone-and-configuration-elements s3-directory-bucket-zones-1 s3-bucket-listing s3-bucket-listing-2 s3-bucket-listing-3 s3-bucket-listing-4 s3-empty-token-annotation-role-and-encryption-root s3-list-buckets-bucket-region-values-and-order s3-complete-multipart-checksums-3 s3-complete-multipart-checksums-4 s3-multipart-checksum-types s3-multipart-checksum-types-2 s3-newer-checksum-algorithms-on-writes-reads-and-uploads s3-sse-kms-zero-key-copies-and-parts s3-upload-part-checksum-algorithm-against-the-declared-one s3-upload-part-checksum-other-algorithm s3-upload-part-checksum-other-algorithm-full-object s3-complete-multipart-checksum-type-declared-at-create s3-complete-multipart-part-checksum-and-missing-elements s3-complete-multipart-whole-object-checksum-values s3-batch-delete-documents s3-batch-keys-tagging-digests-and-part-reads s3-conditional-deletes-versions-and-batches s3-key-length-other-operations s3-lock-reads-context-and-bypass-without-lock s3-key-length-limits s3-subresource-deletes-torrents-and-delete-markers s3-configuration-deletes-and-low-coverage-writes s3-website-and-cors-empty-doubled-and-unknown-elements s3-copy-source-conditions-directives-and-part-ranges s3-random-sequence-8101
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CreateBucket|4xx->2xx|$
Issue-Key: s3|CreateBucket|4xx->2xx|$headers.content-type
Issue-Key: s3|CreateBucket|4xx->2xx|status
Issue-Key: s3|ListBuckets|4xx->2xx|$.Error
Issue-Key: s3|ListBuckets|4xx->2xx|status
Issue-Key: s3|UploadPart|4xx->2xx|$.Error
Issue-Key: s3|UploadPart|4xx->2xx|$headers.content-type
Issue-Key: s3|UploadPart|4xx->2xx|status
Issue-Key: s3|CompleteMultipartUpload|4xx->2xx|$.Error
Issue-Key: s3|CompleteMultipartUpload|4xx->2xx|status
Issue-Key: s3|DeleteObjects|4xx->2xx|$.Error
Issue-Key: s3|DeleteObjects|4xx->2xx|status
Issue-Key: s3|DeleteObject|4xx->2xx|$
Issue-Key: s3|DeleteObject|4xx->2xx|$headers.content-type
Issue-Key: s3|DeleteObject|4xx->2xx|status
Issue-Key: s3|PutBucketRequestPayment|4xx->2xx|$
Issue-Key: s3|PutBucketRequestPayment|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketRequestPayment|4xx->2xx|status
Issue-Key: s3|PutBucketAccelerateConfiguration|4xx->2xx|$
Issue-Key: s3|PutBucketAccelerateConfiguration|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketAccelerateConfiguration|4xx->2xx|status
Issue-Key: s3|PutBucketCors|4xx->2xx|$
Issue-Key: s3|PutBucketCors|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketCors|4xx->2xx|status
Issue-Key: s3|CopyObject|4xx->2xx|$.Error
Issue-Key: s3|CopyObject|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 accepts requests AWS refuses: ten write and list validations are missing

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket

## Description
Ten net-new causes, one fault: the operation performs the request and answers success where AWS refuses it, so no refusal exists to compare. S3 models no errors in Smithy, so every AWS side is recorded behavior only (status, Code and Message taken from the recorded response). Each message below is fixed text except the interpolated name/value, which comes from the request.

Cause 1 of 10: CreateBucket with a name AWS rejects (label ending in a separator, reserved form). AWS: 400 'InvalidBucketName', 'The specified bucket is not valid.', <BucketName> the requested name, content-type application/xml. Emulator: 200 and the bucket is created. Fix: CreateBucket name validation. Traces: s3-bucket-name-suffix-separator-and-reserved-rules#task#6 (+14 steps).

Cause 2 of 10: ListBuckets with bucket-region against a non-matching regional endpoint. AWS: 400 'InvalidArgument', 'Requests with bucket-region specified must be made to the corresponding regional endpoint', ArgumentName 'bucket-region'. Emulator: 200 with a listing. Fix: ListBuckets query validation. Traces: s3-bucket-listing#task#19 (+8 steps).

Cause 3 of 10: UploadPart whose checksum algorithm differs from the one the upload was created with. AWS: 400 'InvalidRequest', 'Checksum Type mismatch occurred, expected checksum Type: <created-with>, actual checksum Type: <submitted>'. Emulator: 200, part stored. Fix: UploadPart checksum validation against the upload's declared algorithm. Traces: s3-complete-multipart-checksums-3#task#6 (+26 steps).

Cause 4 of 10: CompleteMultipartUpload carrying two whole-object checksum headers. AWS: 400 'InvalidArgument', 'Invalid Base64 or multiple checksums present in request', ArgumentName 'Checksum', ArgumentValue the submitted checksum list. Emulator: 200, upload completed. Fix: CompleteMultipartUpload checksum-header validation. Traces: s3-complete-multipart-checksum-type-declared-at-create#task#28 (+6 steps).

Cause 5 of 10: DeleteObjects with x-amz-bypass-governance-retention against a bucket without Object Lock. AWS: 400 'InvalidArgument', 'x-amz-bypass-governance-retention is only applicable to Object Lock enabled buckets.', ArgumentName 'x-amz-bypass-governance-retention' (the header is modeled as BypassGovernanceRetention on DeleteObjects). Emulator: 200, objects deleted. Fix: DeleteObjects header validation. Traces: s3-batch-delete-documents#task#13 (+5 steps).

Cause 6 of 10: DeleteObject with the same header on a lock-less bucket. AWS: 400 with the same sentence and ArgumentName. Emulator: 204, object deleted. Fix: DeleteObject header validation. Traces: s3-conditional-deletes-versions-and-batches#task#11 (+5 steps).

Cause 7 of 10: PutBucketRequestPayment with a document that does not validate. AWS: 400 MalformedXML, 'The XML you provided was not well-formed or did not validate against our published schema', content-type application/xml. Emulator: 200, empty body. Fix: PutBucketRequestPayment document validation. Traces: s3-configuration-deletes-and-low-coverage-writes#task#53.

Cause 8 of 10: PutBucketAccelerateConfiguration with such a document. AWS: 400 MalformedXML. Emulator: 200. Fix: PutBucketAccelerateConfiguration document validation. Traces: s3-configuration-deletes-and-low-coverage-writes#task#54.

Cause 9 of 10: PutBucketCors with an empty/unknown-element document. AWS: 400 MalformedXML (CORSRule requires AllowedMethods and AllowedOrigins per the model). Emulator: 200, configuration stored. Fix: PutBucketCors document validation. Traces: s3-website-and-cors-empty-doubled-and-unknown-elements#task#13 (+1 step).

Cause 10 of 10: CopyObject of an object onto itself with no metadata/storage-class/redirect/encryption change. AWS: 400 'InvalidRequest', "This copy request is illegal because it is trying to copy an object to itself without changing the object's metadata, storage class, website redirect location or encryption attributes." Emulator: 200 with a CopyObjectResult. Fix: CopyObject same-source check. Traces: s3-copy-source-conditions-directives-and-part-ranges#task#12 (+1 step).

Why: a client that relies on S3 to reject these gets the opposite answer — illegal bucket names appear to exist, governance-protected deletes appear to be allowed, a mixed-checksum multipart upload completes with an object whose checksum nothing verified, and invalid configuration documents are stored and later served back, so every downstream read diverges too.

## Evidence
Ten mismatch clusters where a refusal is absent (expected -> actual):
1. s3-bucket-name-suffix-separator-and-reserved-rules#task#6 CreateBucket: 400 InvalidBucketName body -> 200 empty body, content-type header absent (15 steps).
2. s3-bucket-listing#task#19 ListBuckets: 400 InvalidArgument bucket-region -> 200 (9 steps).
3. s3-complete-multipart-checksums-3#task#6 UploadPart: 400 InvalidRequest 'Checksum Type mismatch occurred...' -> 200 (27 steps).
4. s3-complete-multipart-checksum-type-declared-at-create#task#28 CompleteMultipartUpload: 400 InvalidArgument 'Invalid Base64 or multiple checksums present in request' -> 200 (7 steps).
5. s3-batch-delete-documents#task#13 DeleteObjects: 400 InvalidArgument bypass-governance -> 200 (6 steps).
6. s3-conditional-deletes-versions-and-batches#task#11 DeleteObject: 400 -> 204 (6 steps).
7. s3-configuration-deletes-and-low-coverage-writes#task#53 PutBucketRequestPayment: 400 MalformedXML -> 200.
8. ...#task#54 PutBucketAccelerateConfiguration: 400 MalformedXML -> 200.
9. s3-website-and-cors-empty-doubled-and-unknown-elements#task#13 PutBucketCors: 400 MalformedXML -> 200 (2 steps).
10. s3-copy-source-conditions-directives-and-part-ranges#task#12 CopyObject: 400 InvalidRequest copy-to-itself -> 200 (2 steps).

## Steps to Reproduce
Replay the listed fixture steps; each expects a 4xx and receives 2xx. Equivalently: CreateBucket with a name ending in '-.b', or DeleteObject with x-amz-bypass-governance-retention: true on a bucket created without Object Lock.
