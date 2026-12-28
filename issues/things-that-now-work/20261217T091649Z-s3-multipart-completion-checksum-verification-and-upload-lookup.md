Issue-Source: trace-sweep-divergence
Issue-Trace: s3-complete-multipart-checksum-type-declared-at-create
Issue-Step: task#25
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-complete-multipart-checksum-type-declared-at-create s3-complete-multipart-part-checksum-and-missing-elements s3-complete-multipart-size-order-and-part-list-check-order s3-complete-multipart-whole-object-checksum-values s3-completion-whole-object-checksum-of-another-algorithm s3-customer-key-part-headers-and-copy-algorithm s3-customer-key-header-sets-on-uploads-copies-and-reads s3-unknown-checksum-header-names-on-writes-and-completions s3-upload-part-checksum-algorithm-against-the-declared-one s3-get-part-on-open-and-completed-uploads s3-object-read-range-part-checksum-and-override-combinations s3-read-overrides-part-numbers-and-checksum-mode s3-upload-part-crc32-lowercase-checksum-type
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|CompleteMultipartUpload|2xx->4xx|$.CompleteMultipartUploadResult
Issue-Key: s3|CompleteMultipartUpload|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|CompleteMultipartUpload|2xx->4xx|status
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.Key
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-checksum-crc32
Issue-Key: s3|CreateMultipartUpload|2xx->4xx|$headers.x-amz-checksum-algorithm
Issue-Key: s3|CreateMultipartUpload|2xx->4xx|$headers.x-amz-checksum-type
Issue-Key: s3|ListMultipartUploads|2xx->2xx|$.ListMultipartUploadsResult.NextKeyMarker
Issue-Key: s3|ListMultipartUploads|2xx->2xx|$.ListMultipartUploadsResult.NextUploadIdMarker
Issue-Key: s3|ListMultipartUploads|2xx->2xx|$.ListMultipartUploadsResult.Upload[*]
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261217T091649Z-s3-accepts-requests-aws-refuses-ten-write-and.md
Issue-Related: 20261217T091649Z-s3-document-validation-answers-malformedxml-instead-of-the.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 multipart completion checksum verification and upload lookup diverge from AWS

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteMultipartUpload

## Description
Ten net-new causes in the multipart upload path. S3 models no errors in Smithy (CompleteMultipartUpload.errors is empty), so each AWS side is recorded behavior only; the checksum members and ChecksumType (COMPOSITE|FULL_OBJECT) are modeled on CompleteMultipartUpload/CreateMultipartUpload/UploadPart. Messages are fixed text with the algorithm name, part number and checksum list interpolated from the request and the upload's state.

Cause 1 of 10: completion carrying a malformed/second whole-object checksum. AWS: 400 'InvalidArgument', 'Invalid Base64 or multiple checksums present in request', ArgumentName 'Checksum', ArgumentValue the submitted '<ALG>:<value>;' list. Emulator: 400 'InvalidRequest' with 'The upload was created using a <alg> checksum. The complete request must include the checksum for each part. It was missing for part <n> in the request.' — the wrong check fires first and both contextual members are absent. Fix: CompleteMultipartUpload checksum validation order. Traces: s3-complete-multipart-checksum-type-declared-at-create#task#25 (+4 steps).

Cause 2 of 10: completion whose whole-object header is not valid for the declared algorithm. AWS: 'Value for x-amz-checksum-sha256 header is invalid.' Emulator: 'Checksum Type mismatch occurred, expected checksum Type: crc32, actual checksum Type: sha256'. Fix: same validator. Traces: ...#task#26 (+3 steps).

Cause 3 of 10: completion in the wrong checksum mode for the upload. AWS: 400 InvalidRequest 'The upload was created using the COMPOSITE checksum mode. The complete request must use the same checksum mode.' Emulator: 404 'NoSuchUpload' — the upload is reported missing although it exists. Status diverges 400 -> 404. Fix: CompleteMultipartUpload upload lookup/mode check. Traces: s3-complete-multipart-part-checksum-and-missing-elements#task#10 (+3 steps).

Cause 4 of 10: a legal completion of an existing upload. AWS: 200 with CompleteMultipartUploadResult (Location/Bucket/Key/ETag/Checksum*/ChecksumType) and x-amz-server-side-encryption AES256. Emulator: 404 NoSuchUpload — the upload is lost. Fix: multipart upload state. Traces: ...#task#13 (+3 steps).

Cause 5 of 10: completion whose per-part checksum does not match the stored part. AWS: 400 'BadDigest', 'The <alg> you specified for part <n> did not match what we received.' Emulator: 400 InvalidRequest 'missing for part <n>' — it reports the checksum absent rather than wrong. Fix: per-part checksum comparison. Traces: ...#task#16 (+15 steps).

Cause 6 of 10: completion naming a key that does not exist. AWS: 404 'NoSuchKey', 'The specified key does not exist.', <Key> the requested key. Emulator: 404 NoSuchUpload with the upload sentence and no Key member. Fix: completion not-found classification. Traces: s3-complete-multipart-whole-object-checksum-values#task#24 (+1 step).

Cause 7 of 10: GetObject of a composite multipart object. AWS returns the composite checksum over the part digests in x-amz-checksum-crc32. Emulator returns a different value carrying a '-1' part-count suffix in the header, i.e. the digest is computed over the wrong input and formatted like an ETag. Fix: composite checksum computation/serialisation. Traces: s3-complete-multipart-checksum-type-declared-at-create#task#20 (+6 steps).

Cause 8 of 10: CreateMultipartUpload with a lowercase x-amz-checksum-type value. AWS: 200 with InitiateMultipartUploadResult and x-amz-checksum-algorithm/x-amz-checksum-type echoed. Emulator: 400 — the enum match is case-sensitive where AWS accepts the recorded casing. Fix: CreateMultipartUpload header parsing. Traces: s3-upload-part-crc32-lowercase-checksum-type#task#4.

Cause 9 of 10: UploadPart that AWS refuses 400 is accepted 200. Fix: UploadPart validation. Traces: s3-complete-multipart-checksum-type-declared-at-create#setup#22.

Cause 10 of 10: ListMultipartUploads ordering and paging. AWS orders uploads by key then upload-id and sets NextKeyMarker/NextUploadIdMarker to the last returned upload; it also reports each upload's ChecksumAlgorithm/ChecksumType and StorageClass as created. Emulator returns a different page (different key at index 1 and 3), different markers, and omits ChecksumAlgorithm/ChecksumType on an upload that declared them. Fix: ListMultipartUploads ordering/pagination and the upload record. Traces: ...#task#34.

Why: a client that uploads parts and completes cannot distinguish 'wrong checksum' from 'checksum missing' or from 'upload gone' — cause 4 fails a legal completion outright, cause 7 makes integrity verification fail on every read of a multipart object, and cause 10 makes paging through uploads skip and repeat entries.

## Evidence
Ten mismatch clusters (expected -> actual):
1. ...checksum-type-declared-at-create#task#25: InvalidArgument 'Invalid Base64 or multiple checksums present in request' + ArgumentName/ArgumentValue -> InvalidRequest missing-part-checksum (5 steps).
2. ...#task#26: 'Value for x-amz-checksum-sha256 header is invalid.' -> 'Checksum Type mismatch occurred, expected checksum Type: crc32, actual checksum Type: sha256' (4 steps).
3. s3-complete-multipart-part-checksum-and-missing-elements#task#10: 400 InvalidRequest COMPOSITE-mode -> 404 NoSuchUpload (4 steps).
4. ...#task#13: 200 CompleteMultipartUploadResult -> 404 NoSuchUpload (4 steps).
5. ...#task#16: BadDigest 'The crc32 you specified for part 1 did not match what we received.' -> InvalidRequest missing-for-part (16 steps).
6. s3-complete-multipart-whole-object-checksum-values#task#24: NoSuchKey + Key -> NoSuchUpload (2 steps).
7. ...checksum-type-declared-at-create#task#20 GetObject 206: x-amz-checksum-crc32 'ImjKIA==' -> 'Z8A9PQ==-1' (7 steps).
8. s3-upload-part-crc32-lowercase-checksum-type#task#4 CreateMultipartUpload: 200 + checksum headers -> 400.
9. ...checksum-type-declared-at-create#setup#22 UploadPart: 400 -> 200.
10. ...#task#34 ListMultipartUploads: NextKeyMarker/NextUploadIdMarker and Upload[1]/Upload[3] diverge.

## Steps to Reproduce
Replay the listed fixture steps. Equivalently: create a CRC32 multipart upload, upload one part, then complete it with a per-part checksum that is wrong (expect BadDigest naming the part) and read back the object's x-amz-checksum-crc32 (expect the composite digest with no '-1' suffix).
