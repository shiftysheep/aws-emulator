Issue-Source: trace-sweep-divergence
Issue-Trace: s3-restore-object-wrong-body-digests-on-a-standard-object
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-restore-object-wrong-body-digests-on-a-standard-object s3-delete-objects-request-body-digests s3-checksum-header-validation-on-object-writes s3-two-broken-headers-check-order-on-object-operations s3-two-broken-headers-check-order-on-object-operations-continued s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts s3-two-broken-query-parameters-on-list-operations s3-object-read-write-condition-orders
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|RestoreObject|4xx->4xx|status
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.Key
Issue-Key: s3|DeleteObjects|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteObjects|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteObjects|4xx->4xx|status
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.Code
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.Message
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Content-MD5
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.MaxSizeAllowed
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Size
Issue-Key: s3|ListObjectVersions|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListObjectVersions|4xx->4xx|$.Error.Message
Issue-Key: s3|ListObjectVersions|4xx->4xx|$.Error.ArgumentValue
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Related: 20261220T194417Z-s3-server-side-encryption-header-validation-answers-the.md
Issue-Related: 20261224T182622Z-s3-refusals-answer-the-wrong-error-code-and.md
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Related: 20261229T125217Z-s3-bucket-level-deny-and-expected-bucket-owner.md
Issue-Related: 20261229T125217Z-s3-bucket-policy-explicit-deny-is-not-enforced.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 request validation runs body digest checks before resource and state checks

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RestoreObject

## Description
When a request carries more than one defect, the emulator reports the one AWS reports last. Body/header digest validation is run ahead of resource existence, object state, header-shape and query-parameter validation, and the first query parameter in sort order wins instead of AWS's documented precedence. 10 causes.

Cause 1 of 10: RestoreObject on a STANDARD object with a wrong request-body checksum.
  AWS: Smithy: RestoreObject binds httpChecksum requestAlgorithmMember ChecksumAlgorithm and models ObjectAlreadyInActiveTierError (403). Recording: 403 Error.Code 'InvalidObjectState', Error.Message "Restore is not allowed for the object's current storage class" (fixed text) - the object-state check precedes the digest check.
  Emulator: 400 BadDigest 'The CRC32 you specified did not match the calculated checksum.'
  Why: the caller fixes its checksum and retries forever against an object that can never be restored.
  Fix: ordering in the RestoreObject handler - storage-class check before request-body digest verification.
  Traces: s3-restore-object-wrong-body-digests-on-a-standard-object#task#5 (14 affected steps)

Cause 2 of 10: RestoreObject on an absent key with a wrong request-body checksum.
  AWS: recording: 404 Code 'NoSuchKey', Message 'The specified key does not exist.' with Error.Key set to the requested key.
  Emulator: 400 BadDigest 'The CRC32C you specified did not match the calculated checksum.', no Error.Key.
  Why: the caller cannot see that the object does not exist.
  Fix: same ordering - key lookup before digest verification.
  Traces: s3-restore-object-wrong-body-digests-on-a-standard-object#task#18 (3 affected steps)

Cause 3 of 10: DeleteObjects with a wrong request-body digest on a denied bucket.
  AWS: recording: 403 AccessDenied 'Access Denied' (fixed text) - authorization precedes digest verification.
  Emulator: 400 BadDigest 'The XXHASH3 you specified did not match the calculated checksum.'
  Why: a denied batch delete is reported as a client digest error.
  Fix: authorization before digest verification in the DeleteObjects handler.
  Traces: s3-delete-objects-request-body-digests#task#75 (3 affected steps)

Cause 4 of 10: CompleteMultipartUpload whose checksum TYPE disagrees with the upload's.
  AWS: recording: 400 Code 'InvalidRequest', Message 'Checksum Type mismatch occurred, expected checksum Type: <created-with>, actual checksum Type: <supplied>' - fixed text 'Checksum Type mismatch occurred, expected checksum Type: ' and ', actual checksum Type: ', with the algorithm names taken from the upload's creation and from the completion request.
  Emulator: 400 BadDigest 'The <algorithm> you specified did not match the calculated checksum.' - it compares digest values rather than detecting the type mismatch.
  Why: the client is told its digest is wrong when the real fault is a mismatched checksum algorithm, which it must fix at CreateMultipartUpload time.
  Fix: the checksum-type comparison in the CompleteMultipartUpload validation, ahead of the value comparison.
  Traces: s3-checksum-header-validation-on-object-writes#task#16 (2 affected steps)

Cause 5 of 10: UploadPartCopy with both a bad x-amz-copy-source-range and a failing copy-source precondition.
  AWS: recording: 400 Code 'InvalidArgument', Message 'The x-amz-copy-source-range value must be of the form bytes=first-last where first and last are the zero-based offsets of the first and last bytes to copy' (fixed text), with Error.ArgumentName 'x-amz-copy-source-range' and Error.ArgumentValue set to the offending header value - the header-shape check precedes condition evaluation.
  Emulator: 412 PreconditionFailed 'At least one of the pre-conditions you specified did not hold', without ArgumentName/ArgumentValue.
  Why: wrong status class and no indication of which header is malformed.
  Fix: ordering in the UploadPartCopy handler - range-header parsing before copy-source conditions - plus the ArgumentName/ArgumentValue members on the InvalidArgument envelope.
  Traces: s3-two-broken-headers-check-order-on-object-operations#task#51

Cause 6 of 10: PutObject with both a malformed Content-MD5 and another bad header.
  AWS: recording: 400 Code 'InvalidDigest', Message 'The Content-MD5 you specified was invalid.' (fixed text) with an Error.Content-MD5 member carrying the value the client sent.
  Emulator: 400 InvalidArgument "Value should be either 'true' or 'false'" - it reports the other header first and omits the Content-MD5 member.
  Why: the caller never learns its Content-MD5 is unparsable.
  Fix: Content-MD5 parsing precedence in the PutObject header validation, and the Content-MD5 member on the InvalidDigest envelope.
  Traces: s3-two-broken-headers-check-order-on-object-operations-continued#task#16

Cause 7 of 10: CopyObject with oversized metadata headers into an ACL-restricted bucket.
  AWS: recording: 400 Code 'MetadataTooLarge', Message 'Your metadata headers exceed the maximum allowed metadata size' (fixed text), with Error.MaxSizeAllowed set to the limit S3 enforces and Error.Size set to the submitted metadata size.
  Emulator: 400 AccessControlListNotSupported 'The bucket does not allow ACLs', with neither member.
  Why: the caller is sent to fix ACL headers rather than to shrink its metadata, and loses the two numbers that say by how much.
  Fix: metadata-size validation ahead of the ACL-support check in the CopyObject handler, plus MaxSizeAllowed/Size on the envelope.
  Traces: s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts#task#7 (9 affected steps)

Cause 8 of 10: ListObjectVersions with both a bad encoding-type and a version-id-marker without a key-marker.
  AWS: recording: 400 Message 'A version-id marker cannot be specified without a key marker.' with Error.ArgumentName 'version-id-marker'.
  Emulator: 400 'Invalid Encoding Method specified in Request' with ArgumentName 'encoding-type'.
  Why: the caller fixes encoding-type and hits the same 400 again.
  Fix: the query-parameter validation order in the ListObjectVersions handler (marker consistency before encoding-type).
  Traces: s3-two-broken-query-parameters-on-list-operations#task#16

Cause 9 of 10: ListObjectVersions with both a bad encoding-type and an out-of-range max-keys.
  AWS: recording: 400 Message 'Provided max-keys not an integer or within integer range' with Error.ArgumentName 'max-keys' and Error.ArgumentValue carrying the submitted value.
  Emulator: 400 'Invalid Encoding Method specified in Request' with ArgumentName 'encoding-type' and ArgumentValue of the encoding value.
  Why: as cause 8.
  Fix: same ordering.
  Traces: s3-two-broken-query-parameters-on-list-operations#task#18

Cause 10 of 10: CopyObject with a failing x-amz-copy-source-If-Match and SSE-KMS headers.
  AWS: recording: 412 Code 'PreconditionFailed', Message 'At least one of the pre-conditions you specified did not hold' (fixed text) with Error.Condition naming the failing header, here 'x-amz-copy-source-If-Match'.
  Emulator: 400 'KMS.NotFoundException' with message "Key '<kms-key-arn>' does not exist" and no Condition member - the KMS key resolution runs before the copy-source conditions.
  Why: the caller is told the key is missing instead of that the source changed.
  Fix: copy-source condition evaluation before encryption-key resolution in the CopyObject handler.
  Traces: s3-object-read-write-condition-orders#task#18 (3 affected steps)

## Evidence
Replay clusters index 145,146,66,24,152,153,103,156,157,132 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

RestoreObject, s3-restore-object-wrong-body-digests-on-a-standard-object#task#5: status expected 403, got 400; Code expected 'InvalidObjectState', got 'BadDigest'; Message expected "Restore is not allowed for the object's current storage class", got 'The CRC32 you specified did not match the calculated checksum.'
RestoreObject, ...#task#18: expected 404 NoSuchKey 'The specified key does not exist.' + Error.Key, got 400 BadDigest 'The CRC32C you specified did not match the calculated checksum.'
DeleteObjects, s3-delete-objects-request-body-digests#task#75: expected 403 AccessDenied 'Access Denied', got 400 BadDigest 'The XXHASH3 you specified did not match the calculated checksum.'
CompleteMultipartUpload, s3-checksum-header-validation-on-object-writes#task#16: Code expected 'InvalidRequest', got 'BadDigest'; Message expected 'Checksum Type mismatch occurred, expected checksum Type: crc32, actual checksum Type: sha512', got 'The crc32 you specified did not match the calculated checksum.'
UploadPartCopy, s3-two-broken-headers-check-order-on-object-operations#task#51: status expected 400, got 412; Code expected 'InvalidArgument', got 'PreconditionFailed'; ArgumentName 'x-amz-copy-source-range' and ArgumentValue missing.
PutObject, s3-two-broken-headers-check-order-on-object-operations-continued#task#16: Code expected 'InvalidDigest', got 'InvalidArgument'; Message expected 'The Content-MD5 you specified was invalid.', got "Value should be either 'true' or 'false'"; $.Error.Content-MD5 missing.
CopyObject, s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts#task#7: Code expected 'MetadataTooLarge', got 'AccessControlListNotSupported'; MaxSizeAllowed and Size missing.
ListObjectVersions, s3-two-broken-query-parameters-on-list-operations#task#16 and #task#18: ArgumentName expected 'version-id-marker' / 'max-keys', got 'encoding-type'.
CopyObject, s3-object-read-write-condition-orders#task#18: status expected 412, got 400; Code expected 'PreconditionFailed', got 'KMS.NotFoundException'; Error.Condition 'x-amz-copy-source-If-Match' missing.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay s3-restore-object-wrong-body-digests-on-a-standard-object (steps task#5, task#18), s3-delete-objects-request-body-digests (task#75) and s3-checksum-header-validation-on-object-writes (task#16).
3. Replay s3-two-broken-headers-check-order-on-object-operations (task#51), s3-two-broken-headers-check-order-on-object-operations-continued (task#16) and s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts (task#7).
4. Replay s3-two-broken-query-parameters-on-list-operations (task#16, task#18) and s3-object-read-write-condition-orders (task#18).
Each step sends a request with two independent defects; compare which one the response reports.
