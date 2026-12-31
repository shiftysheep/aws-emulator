Issue-Source: trace-sweep-divergence
Issue-Trace: s3-bucket-settings-torrents-tag-deletes-and-missing-keys
Issue-Step: task#20
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-bucket-settings-torrents-tag-deletes-and-missing-keys s3-customer-key-head-on-missing-key-after-keyless-write s3-customer-key-header-sets-on-uploads-copies-and-reads s3-customer-key-object-reads-copies-and-header-conflicts s3-customer-key-read-paths-and-missing-objects s3-sse-c-headers-2 s3-sse-c-reads-3 s3-customer-key-copy-source-headers-on-missing-source s3-customer-key-headers-on-missing-and-plain-keys s3-customer-key-read-with-lowercase-algorithm s3-customer-key-multipart-parts-and-completion s3-object-lock-governance-retention-and-legal-hold-documents s3-object-lock-mode-and-date-header-pairs s3-customer-key-object-attributes-and-copy-source-keys s3-sse-c-reads-4
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|HeadObject|4xx->4xx|status
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Key
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.Code
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|GetObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|GetObjectAttributes|4xx->2xx|$.Error
Issue-Key: s3|GetObjectAttributes|4xx->2xx|status
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261217T091649Z-s3-picks-the-wrong-header-to-refuse-when.md
Issue-Related: 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 SSE-C header validation returns the wrong code message and precedence

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
10 causes. The SSE-C (server-side encryption with customer-provided key) header set is validated by one emulator-authored routine that fires before object lookup, collapses every malformed-header case onto the 'must provide the client calculated MD5' sentence, and never emits the dedicated InvalidEncryptionAlgorithmError code. Smithy: the SSE-C members (SSECustomerAlgorithm / SSECustomerKey / SSECustomerKeyMD5, headers x-amz-server-side-encryption-customer-algorithm / -key / -key-MD5) are plain httpHeader members on GetObject, CreateMultipartUpload, UploadPart, UploadPartCopy, CopyObject and GetObjectAttributes with no modeled constraints, so the refusals are recorded behavior only.

Cause 1 of 10 (HeadObject with SSE-C headers on an absent key). AWS: 404 (Smithy models NoSuchKey at httpError 404 for the object read path); HEAD carries no body. Emulator: 400. Why: a client probing for existence is told its headers are wrong instead of that the object is absent. Fix: HeadObject's handler — object lookup must precede SSE-C header validation. Traces: s3-bucket-settings-torrents-tag-deletes-and-missing-keys#task#20.

Cause 2 of 10 (CopyObject with SSE-C source headers on an absent source). AWS: 404 Code 'NoSuchKey', Message 'The specified key does not exist.' with Error.Key set to the source key from x-amz-copy-source. Emulator: 400 Code 'InvalidArgument', Message 'Requests specifying Server Side Encryption with Customer provided keys must provide the client calculated MD5 of the secret key.', no Key member. Fix: CopyObject — resolve the source before validating source SSE-C headers. Traces: s3-customer-key-copy-source-headers-on-missing-source#task#6.

Cause 3 of 10 (CreateMultipartUpload, SSE-C algorithm outside AES256). AWS: recorded behavior only — 400 Code 'InvalidEncryptionAlgorithmError', Message 'The Encryption request you specified is not valid. Supported value: AES256.' (fixed text) with Error.ArgumentValue set to the algorithm from the request. Emulator: Code 'InvalidArgument', Message 'Requests specifying Server Side Encryption with Customer provided keys must provide a valid encryption algorithm.', no ArgumentValue. Fix: the SSE-C algorithm check must emit the dedicated code. Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#8.

Cause 4 of 10 (UploadPart, same algorithm case). AWS/Emulator: as cause 3. Fix: same routine, reached from UploadPart. Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#23.

Cause 5 of 10 (CreateMultipartUpload, SSE-C combined with x-amz-server-side-encryption). AWS: recorded behavior only — 400 Message 'Server Side Encryption with Customer provided key is incompatible with the encryption method specified' (fixed text) with ArgumentValue set to the conflicting encryption method from the request (here the aws:kms token). Emulator: the MD5 sentence and no ArgumentValue. Fix: the SSE-C/SSE conflict check. Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#24.

Cause 6 of 10 (UploadPartCopy, SSE-C headers against an object not stored that way). AWS: recorded behavior only — 400 Code 'InvalidRequest', Message 'The encryption parameters are not applicable to this object.' (fixed text). Emulator: Code 'InvalidArgument' with the MD5 sentence. Fix: UploadPartCopy's SSE-C applicability check. Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#42.

Cause 7 of 10 (GetObject, SSE-C algorithm outside AES256). AWS/Emulator: as cause 3, on the read path. Fix: the shared SSE-C algorithm check reached from GetObject. Traces: s3-customer-key-headers-on-missing-and-plain-keys#task#11.

Cause 8 of 10 (GetObject carrying x-amz-server-side-encryption). AWS: recorded behavior only — 400 Code 'InvalidArgument' with ArgumentName 'x-amz-server-side-encryption'. Emulator: Code 'InvalidDigest' and no ArgumentName. Why: InvalidDigest tells the client its Content-MD5 was wrong, which is a different, retry-irrelevant fault. Fix: GetObject's header validation. Traces: s3-customer-key-headers-on-missing-and-plain-keys#task#14.

Cause 9 of 10 (CreateMultipartUpload InvalidArgument omits ArgumentValue). AWS: recorded behavior only — the Error carries ArgumentValue set to the algorithm value from the request. Emulator: the member is absent. Fix: the error serializer for this refusal. Traces: s3-customer-key-multipart-parts-and-completion#task#25.

Cause 10 of 10 (GetObjectAttributes on an SSE-C object without the key). AWS: recorded behavior only — 400 Code 'InvalidRequest', Message 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.' (fixed text). Emulator: 200, serving the attributes without any key. Why: encrypted-object attributes are disclosed to a caller holding no key. Fix: GetObjectAttributes' SSE-C requirement check. Traces: s3-customer-key-object-attributes-and-copy-source-keys#task#8.

## Evidence
Representative: HeadObject with SSE-C headers against a key that does not exist — expected 404, got 400. Across the bundle the emulator substitutes InvalidArgument (with the 'client calculated MD5' sentence) for InvalidEncryptionAlgorithmError / InvalidRequest / NoSuchKey / InvalidDigest, drops Error.Key and Error.ArgumentName/ArgumentValue, and in cause 10 answers 200 where AWS answers 400 InvalidRequest.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-bucket-settings-torrents-tag-deletes-and-missing-keys#task#20 and the nine fixture#step pairs in trace_ids; assert the recorded status, Error.Code, Error.Message and the recorded Key/ArgumentName/ArgumentValue members.
