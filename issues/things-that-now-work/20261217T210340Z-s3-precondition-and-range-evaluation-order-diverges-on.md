Issue-Source: trace-sweep-divergence
Issue-Trace: s3-object-reads-combining-ranges-parts-conditions-and-overrides
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-object-reads-combining-ranges-parts-conditions-and-overrides s3-range-edge-values s3-random-sequence-8201 s3-newer-checksum-algorithms-on-writes-reads-and-uploads s3-customer-key-part-headers-and-copy-algorithm s3-rename-object-conditions-on-a-directory-bucket
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|4xx->4xx|$.Error.Condition
Issue-Key: s3|GetObject|3xx->4xx|$headers.etag
Issue-Key: s3|GetObject|3xx->4xx|$headers.last-modified
Issue-Key: s3|GetObject|3xx->4xx|status
Issue-Key: s3|HeadObject|3xx->4xx|$headers.etag
Issue-Key: s3|HeadObject|3xx->4xx|$headers.last-modified
Issue-Key: s3|HeadObject|3xx->4xx|status
Issue-Key: s3|HeadObject|2xx->4xx|$headers.content-language
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-checksum-md5
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-checksum-sha512
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-checksum-xxhash64
Issue-Key: s3|CopyObject|2xx->4xx|$headers.x-amz-server-side-encryption-customer-algorithm
Issue-Key: s3|CopyObject|2xx->4xx|$headers.x-amz-server-side-encryption-customer-key-md5
Issue-Key: s3|RenameObject|2xx->4xx|$
Issue-Key: s3|RenameObject|2xx->4xx|status
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261217T091649Z-s3-conditional-headers-are-mis-evaluated-on-reads.md
Issue-Related: 20261217T091649Z-s3-object-reads-carrying-an-origin-header-are.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 precondition and Range evaluation order diverges on reads and copies

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
10 causes. AWS evaluates the conditional headers (If-Match, If-None-Match, If-Modified-Since, If-Unmodified-Since, and the rename-source equivalents) before it considers Range, and it returns 412 PreconditionFailed or 304 Not Modified accordingly. The emulator evaluates Range first and, on several writes, fails a condition that the recording shows holding. Smithy: GetObject/HeadObject carry IfMatch/IfNoneMatch/IfModifiedSince/IfUnmodifiedSince and Range as httpHeader members; the 412/416/304 statuses are recorded behavior only (GetObject models only NoSuchKey and InvalidObjectState). Related open issue '20261217T091649Z-s3-conditional-headers-are-mis-evaluated-on-reads.md' owns the clusters that carry its replay key; the ten below do not.

Cause 1 of 10 (GetObject, failing If-Match with a Range). AWS: 412 Code 'PreconditionFailed', Message 'At least one of the pre-conditions you specified did not hold' (fixed text) with Error.Condition naming the header that failed — 'If-Match'. Emulator: 416 Code 'InvalidRange', Message 'The requested range is not satisfiable', no Condition. Fix: GetObject's request handler — order the condition evaluation before Range. Traces: s3-object-reads-combining-ranges-parts-conditions-and-overrides#task#6.

Cause 2 of 10 (GetObject, satisfied If-None-Match/If-Modified-Since with a Range). AWS: 304 with Last-Modified and ETag and no body. Emulator: 416. Fix: same ordering, and the 304 response must still carry Last-Modified and ETag. Traces: s3-object-reads-combining-ranges-parts-conditions-and-overrides#task#7.

Cause 3 of 10 (HeadObject, same case). AWS: 304 with Last-Modified and ETag. Emulator: 416. Fix: HeadObject's handler. Traces: s3-object-reads-combining-ranges-parts-conditions-and-overrides#task#13.

Cause 4 of 10 (GetObject, failing If-Match on an SSE-C object). AWS: 412 PreconditionFailed with Condition 'If-Match'. Emulator: 400 InvalidRequest 'The encryption parameters are not applicable to this object.' — the SSE-C check preempts the condition. Fix: evaluate conditions before the SSE-C applicability check. Traces: s3-object-reads-combining-ranges-parts-conditions-and-overrides#task#15.

Cause 5 of 10 (HeadObject, satisfiable Range refused). AWS: 200 with the object's Last-Modified, ETag, checksum headers, x-amz-server-side-encryption, Content-Language, Accept-Ranges and the stored Content-Type. Emulator: 416 with an application/xml error. Why: a read of an existing object fails outright. Fix: the Range parser's satisfiability test. Traces: s3-random-sequence-8201#task#15.

Causes 6-8 of 10 (HeadObject after writes declaring MD5, SHA512 and XXHASH64 checksums). AWS: 200 with Last-Modified, ETag, the matching x-amz-checksum-* header (Smithy declares ChecksumMD5/ChecksumSHA512/ChecksumXXHASH64 as httpHeader output members), x-amz-checksum-type FULL_OBJECT, x-amz-server-side-encryption and Accept-Ranges. Emulator: 412 PreconditionFailed with an application/xml body — a condition the recording shows holding is failed. Fix: the conditional evaluation against objects written with the newer checksum algorithms (the stored ETag/validator appears to be recomputed differently per algorithm). Traces: s3-newer-checksum-algorithms-on-writes-reads-and-uploads#task#29, #task#30, #task#31.

Cause 9 of 10 (CopyObject with SSE-C part headers and a source condition that holds). AWS: 200 with CopyObjectResult (LastModified, ETag, ChecksumCRC32, ChecksumType) and the x-amz-server-side-encryption-customer-algorithm / -key-MD5 echo headers. Emulator: 412. Fix: CopyObject's source-condition evaluation. Traces: s3-customer-key-part-headers-and-copy-algorithm#task#24.

Cause 10 of 10 (RenameObject with a satisfied x-amz-rename-source-if-modified-since). AWS: 200 with an empty body. Emulator: 412 PreconditionFailed with Condition 'x-amz-rename-source-if-modified-since'. Smithy: RenameObject.SourceIfModifiedSince is httpHeader 'x-amz-rename-source-if-modified-since' with timestampFormat http-date — the emulator appears to compare it without the http-date parse. Fix: RenameObject's source-condition evaluation. Traces: s3-rename-object-conditions-on-a-directory-bucket#task#10.

## Evidence
Representative: GetObject with a failing If-Match plus a Range — expected 412 PreconditionFailed 'At least one of the pre-conditions you specified did not hold' with Error.Condition 'If-Match'; got 416 InvalidRange 'The requested range is not satisfiable' with no Condition. Across the bundle: 304 answers become 416, satisfied conditions become 412, and 304 responses omit Last-Modified/ETag.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-object-reads-combining-ranges-parts-conditions-and-overrides#task#6 and the nine fixture#step pairs in trace_ids; assert the recorded status (412/304/200), Error.Condition, and the Last-Modified/ETag/x-amz-checksum-* headers on the 200 and 304 answers.
