Issue-Source: trace-sweep-divergence
Issue-Trace: s3-annotation-name-encoding-refusals
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-annotation-name-encoding-refusals object-annotation-content-md5-mismatch-refused-and-prior-payload-kept
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObjectAnnotation|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectAnnotation|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectAnnotation|4xx->2xx|$.Error
Issue-Key: s3|PutObjectAnnotation|4xx->2xx|$headers.content-type
Issue-Key: s3|PutObjectAnnotation|4xx->2xx|status
Issue-Key: s3|GetObjectAnnotation|2xx->4xx|$
Issue-Key: s3|GetObjectAnnotation|2xx->4xx|$headers.etag
Issue-Key: s3|GetObjectAnnotation|2xx->4xx|$headers.last-modified
Issue-Key: s3|GetObjectAnnotation|2xx->4xx|$headers.x-amz-checksum-crc32
Issue-Key: s3|GetObjectAnnotation|2xx->4xx|$headers.x-amz-checksum-type
Issue-Key: s3|GetObjectAnnotation|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|GetObjectAnnotation|2xx->4xx|status
Issue-Key: s3|ListObjectAnnotations|2xx->2xx|$.ListObjectAnnotationsOutput.AnnotationCount
Issue-Key: s3|ListObjectAnnotations|2xx->2xx|$.ListObjectAnnotationsOutput.Annotations
Issue-Key: s3|PutObjectAnnotation|4xx->4xx|$.Error.ExpectedDigest
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 object annotation operations mis-report names digests and existence

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObjectAnnotation

## Description
The object-annotation surface (PutObjectAnnotation / GetObjectAnnotation / ListObjectAnnotations) mis-classifies annotation names, refuses the wrong way for a missing name, and loses a successfully written annotation. 5 causes.

Cause 1 of 5: PutObjectAnnotation with an empty annotationName.
  AWS: Smithy: PutObjectAnnotation.AnnotationName is @required and bound to httpQuery 'annotationName'; modelled errors include InvalidAnnotationName (400) and InvalidRequest (400). For an absent/empty name the recording shows 400 with Error.Code 'UserAnnotationNameMustBeSpecified' and Error.Message 'You must specify a user annotation name.' - entirely fixed text, no variable part.
  Emulator: 400 Error.Code 'InvalidAnnotation', Error.Message 'Your annotation name contains invalid characters.' - it runs the character-class check on the empty name instead of the presence check.
  Why: the client is told its name is malformed rather than missing, so it cannot distinguish the two refusal classes.
  Fix: the PutObjectAnnotation input validation - check presence before the character-class check.
  Traces: s3-annotation-name-encoding-refusals#task#6

Cause 2 of 5: PutObjectAnnotation on a resource shape S3 does not allow annotations on.
  AWS: recorded behavior only. Recording: 405 with XML <Error> Code 'MethodNotAllowed', Message 'The specified method is not allowed against this resource.' (fixed text), plus contextual members Method (the HTTP verb from the request, here 'PUT') and ResourceType (the annotated resource class, here 'OBJECT_ANNOTATIONS'), and Content-Type 'application/xml'.
  Emulator: 200 with no error body and no content-type - the write is accepted.
  Why: an unsupported annotation write silently succeeds, so later reads disagree with AWS.
  Fix: the PutObjectAnnotation handler's resource-type gate, and the serializer that must emit Method/ResourceType on a MethodNotAllowed envelope.
  Traces: s3-annotation-name-encoding-refusals#task#7

Cause 3 of 5: GetObjectAnnotation for an annotation that was just written under a non-ASCII name.
  AWS: Smithy: GetObjectAnnotation returns the AnnotationPayload as the httpPayload with ETag, Last-Modified, x-amz-server-side-encryption and the x-amz-checksum-* headers; NoSuchAnnotation (404) is only for an absent annotation. Recording: 200 with the stored payload and those headers.
  Emulator: 404 NoSuchAnnotation 'The specified annotation does not exist.' - the annotation written under a percent-encoded / non-ASCII name is not found on read, i.e. the name is stored and looked up under different encodings.
  Why: a round-trip write-then-read of any non-ASCII annotation name loses the data.
  Fix: normalise the annotationName query value once (decode on ingress) in the annotation state keying used by both Put and Get.
  Traces: s3-annotation-name-encoding-refusals#task#8

Cause 4 of 5: ListObjectAnnotations after that write.
  AWS: recorded behavior only for the listing shape. Recording: 200 with ListObjectAnnotationsOutput.AnnotationCount '1' and one Annotations/AnnotationEntry carrying AnnotationName, LastModified, ETag, ChecksumAlgorithm and Size.
  Emulator: 200 with AnnotationCount '0' and an empty Annotations element.
  Why: the same lost annotation; a client enumerating annotations sees none.
  Fix: same annotation state keying, read by the ListObjectAnnotations handler.
  Traces: s3-annotation-name-encoding-refusals#task#9

Cause 5 of 5: PutObjectAnnotation refused for a Content-MD5 mismatch reports the expected digest in the wrong encoding.
  AWS: Smithy: PutObjectAnnotation.ContentMD5 is bound to header 'Content-MD5', which AWS specifies as base64. Recording: the 400 BadDigest-class envelope carries Error.ExpectedDigest as the base64 form of the computed MD5 of the payload, matching the encoding of the header the client sent.
  Emulator: emits Error.ExpectedDigest as the lowercase hex form of the same digest.
  Why: a client comparing the returned ExpectedDigest with the Content-MD5 it sent never matches, so it cannot self-correct.
  Fix: the annotation digest-mismatch serializer - render ExpectedDigest base64-encoded, as Content-MD5 is.
  Traces: object-annotation-content-md5-mismatch-refused-and-prior-payload-kept#task#4

## Evidence
Replay clusters index 13,14,15,16,5 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

PutObjectAnnotation, s3-annotation-name-encoding-refusals#task#6: $.Error.Code expected 'UserAnnotationNameMustBeSpecified', got 'InvalidAnnotation'; $.Error.Message expected 'You must specify a user annotation name.', got 'Your annotation name contains invalid characters.'
PutObjectAnnotation, ...#task#7: status expected 405, got 200; $.Error missing (expected Code 'MethodNotAllowed', Message 'The specified method is not allowed against this resource.', Method 'PUT', ResourceType 'OBJECT_ANNOTATIONS'); $headers.content-type missing (expected 'application/xml').
GetObjectAnnotation, ...#task#8: status expected 200, got 404; body is an <Error> with Code 'NoSuchAnnotation' instead of the annotation payload; etag/last-modified/x-amz-server-side-encryption/x-amz-checksum-crc32/x-amz-checksum-type all missing.
ListObjectAnnotations, ...#task#9: $.ListObjectAnnotationsOutput.AnnotationCount expected '1', got '0'; Annotations expected one AnnotationEntry, got ''.
PutObjectAnnotation, object-annotation-content-md5-mismatch-refused-and-prior-payload-kept#task#4: $.Error.ExpectedDigest expected the base64 digest form, got the hex form of the same digest.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture s3-annotation-name-encoding-refusals and compare steps task#6, task#7, task#8, task#9 - the fixture puts an annotation under a non-ASCII name and then reads and lists it.
3. Replay fixture object-annotation-content-md5-mismatch-refused-and-prior-payload-kept and compare step task#4, which sends a Content-MD5 that does not match the annotation payload.
