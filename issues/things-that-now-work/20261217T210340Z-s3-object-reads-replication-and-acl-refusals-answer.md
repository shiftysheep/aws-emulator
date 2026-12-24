Issue-Source: trace-sweep-divergence
Issue-Trace: s3-customer-key-multipart-parts-and-completion
Issue-Step: task#21
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-customer-key-multipart-parts-and-completion s3-default-encryption-rule-elements s3-multipart-attributes-and-check-order s3-lock-reads-context-and-bypass-without-lock s3-ownership-controls-and-acl-document-shapes s3-put-bucket-acl-canned-owner-enforced s3-replication-documents-3 s3-replication-documents-4 s3-replication-documents-refused-element-order s3-replication-schema-and-semantics s3-replication-schema-and-semantics-2 s3-replication-schema-errors-with-a-missing-destination s3-sse-kms-key-forms s3-sse-kms-zero-key-combinations s3-wire-mutations-3
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|2xx->4xx|$headers.x-amz-mp-parts-count
Issue-Key: s3|GetObject|2xx->4xx|$headers.x-amz-server-side-encryption-customer-algorithm
Issue-Key: s3|GetObject|2xx->4xx|$headers.x-amz-server-side-encryption-customer-key-md5
Issue-Key: s3|PutBucketEncryption|4xx->4xx|$.Error.CalculatedDigest
Issue-Key: s3|PutBucketEncryption|4xx->4xx|$.Error.ExpectedDigest
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.UploadId
Issue-Key: s3|UploadPart|4xx->4xx|status
Issue-Key: s3|HeadObject|2xx->4xx|$headers.cache-control
Issue-Key: s3|GetObject|2xx->4xx|$headers.expires
Issue-Key: s3|PutBucketAcl|4xx->4xx|$.Error.Message
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.Code
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.Message
Issue-Key: s3|ListObjectsV2|4xx->4xx|status
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261217T091649Z-s3-document-validation-answers-malformedxml-instead-of-the.md
Issue-Related: 20261217T091649Z-s3-loses-object-state-after-a-write-reads.md
Issue-Related: 20261217T091649Z-s3-picks-the-wrong-header-to-refuse-when.md
Issue-Related: 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md
Issue-Related: 20261217T210340Z-s3-schema-validation-preempts-the-semantic-refusal-aws.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 object reads replication and ACL refusals answer wrong results

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
9 causes. A written object is not readable back, two refusals are checked in the wrong order, two messages are emulator-authored, and one valid signature is rejected.

Cause 1 of 9 (GetObject partNumber read of an SSE-C multipart object). AWS: recorded behavior only — 206 with Accept-Ranges: bytes, Content-Range for the part, Last-Modified, ETag, Content-Type binary/octet-stream, the x-amz-server-side-encryption-customer-algorithm / -key-MD5 echo headers and x-amz-mp-parts-count. Emulator: 404 NoSuchKey 'The specified key does not exist.' with an application/xml body. Why: an object the client just completed is unreadable. Fix: the SSE-C multipart completion's effect on the object index. Traces: s3-customer-key-multipart-parts-and-completion#task#21.

Cause 2 of 9 (PutBucketEncryption Content-MD5 mismatch omits the digests). AWS: recorded behavior only — the 400 Error carries CalculatedDigest (the digest the service computed over the body) and ExpectedDigest (the digest the request supplied). Emulator: both members are absent. Why: the client cannot see which digest it sent versus what the service computed. Fix: the InvalidDigest error serializer. Traces: s3-default-encryption-rule-elements#task#18.

Cause 3 of 9 (UploadPart, unknown uploadId plus a bad Content-MD5). AWS: 404 Code 'NoSuchUpload', Message 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or completed.' with Error.UploadId set to the supplied upload id — the upload lookup runs first. Emulator: 400 Code 'InvalidDigest', Message 'The Content-MD5 you specified was invalid.'. Fix: UploadPart's check order. Traces: s3-multipart-attributes-and-check-order#task#37.

Cause 4 of 9 (HeadObject answers 404 for a stored object). AWS: 200 with Last-Modified, ETag, x-amz-server-side-encryption, the stored Cache-Control, Accept-Ranges: bytes and the stored Content-Type. Emulator: 404 with application/xml. Fix: the object state store on this write/read sequence. Traces: s3-lock-reads-context-and-bypass-without-lock#task#27.

Cause 5 of 9 (GetObject answers 404 for the same object). AWS: 200 with the stored body, Accept-Ranges, Last-Modified, ETag, x-amz-checksum-crc32, x-amz-checksum-type FULL_OBJECT, the stored Content-Type, Content-Language, Expires and x-amz-server-side-encryption. Emulator: 404 NoSuchKey. Why: written data is lost. Fix: as cause 4. Traces: s3-lock-reads-context-and-bypass-without-lock#task#28.

Cause 6 of 9 (PutBucketAcl on an ownership-enforced bucket). AWS: recorded behavior only — 400 Code 'AccessControlListNotSupported', Message 'The bucket does not allow ACLs' (fixed text). Emulator: 400 Code 'InvalidArgument' with an empty Message. Why: the client gets no code it can act on and no text at all. Fix: PutBucketAcl's ownership-controls gate. Traces: s3-ownership-controls-and-acl-document-shapes#task#20.

Cause 7 of 9 (PutBucketReplication with a destination bucket that does not exist). AWS: recorded behavior only — 400 Message 'Destination bucket must exist.' (fixed text). Emulator: emits the unrelated 'DeleteMarkerReplication must be specified for this version of Cross Region Replication configuration schema...' sentence. Fix: PutBucketReplication's destination resolution, ordered before the schema-version check. Traces: s3-replication-documents-3#task#11.

Cause 8 of 9 (CreateMultipartUpload with a KMS key id under AES256). AWS: recorded behavior only — 400 Message 'Server Side Encryption with AWS KMS managed key requires HTTP header x-amz-server-side-encryption : aws:kms' (fixed text) with ArgumentName 'x-amz-server-side-encryption' and ArgumentValue the supplied algorithm. Emulator: emits its own sentence naming the key-id header and omits both Argument members. Fix: the SSE-KMS header-pair validator. Traces: s3-sse-kms-key-forms#task#18.

Cause 9 of 9 (ListObjectsV2 valid signature rejected). AWS: recorded behavior only — the request is authenticated and refused on its parameter: 400 Code 'InvalidArgument', Message 'Provided max-keys not an integer or within integer range' with ArgumentName 'max-keys' and ArgumentValue the supplied value. Emulator: 403 Code 'SignatureDoesNotMatch', Message 'The request signature we calculated does not match the signature you provided. Check your key and signing method.'. Why: a correctly signed request is rejected, so the client re-signs instead of fixing its parameter. Fix: the SigV4 canonical-request construction for this query form (the emulator's canonicalization of the query string differs from the one the recording was signed with). Traces: s3-wire-mutations-3#task#6.

## Evidence
Representative: GetObject with partNumber against a completed SSE-C multipart object — expected 206 with Content-Range 'bytes 0-3/4', x-amz-mp-parts-count '1' and the SSE-C echo headers; got 404 NoSuchKey with an application/xml body. The bundle also shows missing CalculatedDigest/ExpectedDigest, InvalidDigest where NoSuchUpload is recorded, two 404s where 200 with the full stored header set is recorded, InvalidArgument with an empty Message where AccessControlListNotSupported 'The bucket does not allow ACLs' is recorded, two reworded refusal sentences, and 403 SignatureDoesNotMatch where 400 InvalidArgument is recorded.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-customer-key-multipart-parts-and-completion#task#21 and the eight fixture#step pairs in trace_ids; assert the recorded status, body, Error.Code/Message, Error.UploadId/CalculatedDigest/ExpectedDigest/ArgumentName/ArgumentValue and the response headers listed per cause.
