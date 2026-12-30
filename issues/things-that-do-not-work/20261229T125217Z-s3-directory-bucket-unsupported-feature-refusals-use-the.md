Issue-Source: trace-sweep-divergence
Issue-Trace: directory-bucket-put-object-acl-and-retain-until-date-refused
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: directory-bucket-put-object-acl-and-retain-until-date-refused s3-directory-bucket-unsupported-configuration-reads-and-tagging s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObject|5xx->4xx|$.Error.Code
Issue-Key: s3|PutObject|5xx->4xx|$.Error.Message
Issue-Key: s3|PutObject|5xx->4xx|status
Issue-Key: s3|PutObject|2xx->4xx|$headers.x-amz-expiration
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-expiration
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-storage-class
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents[Key="private.txt"]
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->5xx|$.Error.Code
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->5xx|$.Error.Message
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->5xx|status
Issue-Key: s3|GetObjectLockConfiguration|5xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectLockConfiguration|5xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectLockConfiguration|5xx->4xx|status
Issue-Key: s3|PutBucketLifecycleConfiguration|5xx->5xx|$.Error.Header
Issue-Key: s3|PutBucketLifecycleConfiguration|2xx->2xx|$headers.content-type
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 directory-bucket unsupported-feature refusals use the wrong code and status

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
S3 Express One Zone (directory) buckets refuse unsupported features with a different status and code than AWS, and one of those wrong refusals aborts a request AWS accepts, so the object never lands. 8 causes.

Cause 1 of 8: PutObject carrying x-amz-acl into a directory bucket.
  AWS: recorded behavior only (the ACL-unsupported refusal is not in the Smithy model). Recording: 501 with Error.Code 'NotSupported' and Error.Message 'This bucket does not support ACLs' - fixed text, no variable part. 501/NotSupported is AWS's class for a feature the bucket type does not have.
  Emulator: 400 Error.Code 'AccessControlListNotSupported', Error.Message 'The bucket does not allow ACLs' - the general-purpose-bucket ownership refusal.
  Why: the client cannot tell 'this bucket type never supports ACLs' from 'this bucket's ownership setting forbids ACLs', and the status class differs (501 vs 400).
  Fix: the directory-bucket branch of the PutObject ACL-header validation.
  Traces: directory-bucket-put-object-acl-and-retain-until-date-refused#task#4 (2 affected steps)

Cause 2 of 8: the following PutObject, which AWS accepts, is refused.
  AWS: recording: 200 with ETag, x-amz-server-side-encryption 'AES256', x-amz-checksum-crc32, x-amz-checksum-type 'FULL_OBJECT' and x-amz-expiration.
  Emulator: 400 with none of those headers - the request is rejected.
  Why: the object is never written, which is what causes causes 3 and 4.
  Fix: the same directory-bucket header gate in the PutObject handler - it must not reject the header combination AWS accepts.
  Traces: directory-bucket-put-object-acl-and-retain-until-date-refused#task#5

Cause 3 of 8: HeadObject for that object.
  AWS: recording: 200 with ETag, Accept-Ranges 'bytes', Last-Modified, x-amz-storage-class 'EXPRESS_ONEZONE', Content-Type of the stored object, x-amz-server-side-encryption 'AES256'.
  Emulator: 404 with an application/xml error body.
  Why: a read of an object the client believes it wrote returns NoSuchKey.
  Fix: downstream of cause 2 - the object must exist in state.
  Traces: directory-bucket-put-object-acl-and-retain-until-date-refused#task#8

Cause 4 of 8: ListObjectsV2 of the directory bucket.
  AWS: recording: KeyCount '3' including the key from cause 2 with its ChecksumAlgorithm, ETag, LastModified, Size, StorageClass 'EXPRESS_ONEZONE' and ChecksumType.
  Emulator: KeyCount '2'; that key is absent.
  Why: the listing disagrees with the writes the client made.
  Fix: downstream of cause 2.
  Traces: directory-bucket-put-object-acl-and-retain-until-date-refused#task#10

Cause 5 of 8: PutBucketLifecycleConfiguration on a directory bucket with an invalid x-amz-checksum-* algorithm.
  AWS: recorded behavior only. Recording: 400 Error.Code 'InvalidRequest', Error.Message 'The algorithm type you specified in x-amz-checksum- header is invalid.' - the request-shape check runs before the feature check.
  Emulator: 501 NotImplemented 'Transition rules are not supported in S3 Express lifecycle configurations.' - the feature check runs first.
  Why: the caller is told the lifecycle rule is unsupported when the real problem is its checksum header, so fixing the body never helps.
  Fix: ordering in the PutBucketLifecycleConfiguration handler - validate the checksum header before the Express feature gate.
  Traces: s3-directory-bucket-unsupported-configuration-reads-and-tagging#task#46 (4 affected steps)

Cause 6 of 8: GetObjectLockConfiguration on a directory bucket.
  AWS: recorded behavior only. Recording: 501 Error.Code 'NotImplemented', Error.Message 'This bucket does not support Object Locks.' - fixed text.
  Emulator: 405 MethodNotAllowed 'The specified method is not allowed against this resource.'
  Why: a 405 says the verb is wrong; AWS says the bucket type lacks the feature, which is what a client must branch on.
  Fix: the directory-bucket branch of the GetObjectLockConfiguration handler.
  Traces: s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes#task#32 (3 affected steps)

Cause 7 of 8: the Express lifecycle NotImplemented envelope omits its Header member.
  AWS: recorded behavior only. Recording: the 501 envelope carries an Error.Header member naming the unsupported lifecycle element ('Transition' here - the element name taken from the submitted document).
  Emulator: emits the envelope without Error.Header.
  Why: the client has to parse the prose message to learn which element was unsupported.
  Fix: the error serializer for the Express lifecycle refusal - populate Header from the offending element.
  Traces: s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes#task#35 (8 affected steps)

Cause 8 of 8: a successful PutBucketLifecycleConfiguration omits Content-Type.
  AWS: recording: 200 with Content-Type 'application/xml'.
  Emulator: 200 with no Content-Type header.
  Why: clients and proxies that key on the response media type mis-handle the reply.
  Fix: the PutBucketLifecycleConfiguration response serializer.
  Traces: s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes#task#55 (4 affected steps)

## Evidence
Replay clusters index 1,2,3,4,77,78,79,81 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

PutObject, directory-bucket-put-object-acl-and-retain-until-date-refused#task#4: status expected 501, got 400; Code expected 'NotSupported', got 'AccessControlListNotSupported'; Message expected 'This bucket does not support ACLs', got 'The bucket does not allow ACLs'.
PutObject, ...#task#5: status expected 200, got 400; etag, x-amz-expiration, x-amz-server-side-encryption 'AES256', x-amz-checksum-crc32, x-amz-checksum-type 'FULL_OBJECT' all missing.
HeadObject, ...#task#8: status expected 200, got 404; etag/accept-ranges/last-modified/x-amz-storage-class 'EXPRESS_ONEZONE'/x-amz-server-side-encryption missing; content-type expected the object's type, got 'application/xml'.
ListObjectsV2, ...#task#10: KeyCount expected '3', got '2'; the written key is missing from Contents.
PutBucketLifecycleConfiguration, s3-directory-bucket-unsupported-configuration-reads-and-tagging#task#46: status expected 400, got 501; Code expected 'InvalidRequest', got 'NotImplemented'; Message expected 'The algorithm type you specified in x-amz-checksum- header is invalid.', got 'Transition rules are not supported in S3 Express lifecycle configurations.'
GetObjectLockConfiguration, s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes#task#32: status expected 501, got 405; Code expected 'NotImplemented', got 'MethodNotAllowed'; Message expected 'This bucket does not support Object Locks.', got 'The specified method is not allowed against this resource.'
PutBucketLifecycleConfiguration, ...#task#35: $.Error.Header missing (expected 'Transition').
PutBucketLifecycleConfiguration, ...#task#55: $headers.content-type missing (expected 'application/xml').

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture directory-bucket-put-object-acl-and-retain-until-date-refused and compare steps task#4, task#5, task#8, task#10.
3. Replay fixture s3-directory-bucket-unsupported-configuration-reads-and-tagging and compare step task#46.
4. Replay fixture s3-directory-bucket-wrong-owner-config-reads-and-lifecycle-shapes and compare steps task#32, task#35, task#55.
