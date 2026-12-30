Issue-Source: trace-sweep-divergence
Issue-Trace: s3-complete-multipart-part-checksum-and-missing-elements
Issue-Step: task#24
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-complete-multipart-part-checksum-and-missing-elements s3-list-multipart-uploads-delimiter s3-object-lock-date-forms-and-default-retention-values s3-tagging-limits-and-characters s3-version-listing-markers-and-parameters s3-versioning-and-listing-5 s3-versioning-and-listing-6
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|ListObjects|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListObjects|4xx->4xx|$.Error.Message
Issue-Related: 20261220T015424Z-s3-sse-c-and-encryption-header-write-refusals.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: dd8afc760a86fcd31fb13a8f3fd080a8a6ec985c

# s3 parameter validation answers wrong codes for checksum-type, retain-until-date, tagging and max-keys (5 causes)

> _Note: this issue was identified against the code base at commit `dd8afc760a86fcd31fb13a8f3fd080a8a6ec985c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadPart

## Description
SHARED FAULT (5 causes, all net-new; the open issues 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md and 20261218T100143Z-s3-request-value-refusals-carry-the-wrong-code.md describe this family but carry different replay keys and do not cover these steps): request-value validation refuses with a generic, emulator-internal verdict instead of the specific AWS refusal — a wrong error code, a reworded message, and in one case a Smithy ValidationException leaking through the S3 error shape. In every cause the message's fixed text is AWS's, while names/values/limits in it come from the request.

Cause 1 of 5 — UploadPart whose part checksum uses a different checksum TYPE than the upload was created with.
AWS: 400 with Error/Code InvalidRequest and Error/Message 'Checksum Type mismatch occurred, expected checksum Type: <upload-type>, actual checksum Type: <part-type>' — fixed text with the upload's checksum type and the part's checksum type substituted from the upload record and the request headers.
Emulator: 400 BadDigest 'The CRC32 you specified did not match the calculated checksum.' — it treats a type mismatch as a value mismatch.
Why: BadDigest tells a client its bytes were corrupted in transit, so it retries forever; the real fault is that it must use the upload's checksum type.
Fix: the UploadPart handler's checksum validation — compare the checksum TYPE against the upload record before comparing digests.
Traces: s3-complete-multipart-part-checksum-and-missing-elements#task#24.

Cause 2 of 5 — CreateMultipartUpload asking for checksum type FULL_OBJECT with an algorithm that does not support it (sha1).
AWS: 400 with Error/Message 'The FULL_OBJECT checksum type cannot be used with the <algorithm> checksum algorithm.' — fixed text with the algorithm from x-amz-checksum-algorithm substituted.
Emulator: 400 'Value for x-amz-checksum-type header is invalid.' — it calls the header value invalid when the value is a legal ChecksumType and the combination is what AWS refuses. Smithy: CreateMultipartUpload binds ChecksumType -> x-amz-checksum-type (enum ChecksumType) and ChecksumAlgorithm -> x-amz-checksum-algorithm (enum ChecksumAlgorithm), so FULL_OBJECT is in the enum.
Why: the caller is told to fix the checksum-type header, but the fix is to change the algorithm (or drop FULL_OBJECT).
Fix: the CreateMultipartUpload handler's checksum validation — validate the algorithm/type PAIR and word the refusal after it.
Traces: s3-list-multipart-uploads-delimiter#task#4.

Cause 3 of 5 — PutObject with an unparseable x-amz-object-lock-retain-until-date.
AWS: 400 with Error/Code InvalidArgument, Error/Message 'The retain until date must be provided in ISO 8601 format' (fixed text), Error/ArgumentName 'x-amz-object-lock-retain-until-date' and Error/ArgumentValue = the unparseable value from the request.
Emulator: 400 with Code ValidationException and Message 'invalid timestamp `<value>`: invalid date-time: Smithy does not support timezone offsets in RFC-3339 date times' — a framework deserialization error leaking through the S3 error document, with no argument members. Smithy: PutObject.ObjectLockRetainUntilDate -> header x-amz-object-lock-retain-until-date, timestampFormat date-time.
Why: ValidationException is not an S3 error code at all, so SDK error mapping fails outright, and the message exposes emulator internals ('Smithy does not support...') instead of the ISO 8601 rule.
Fix: the PutObject handler's object-lock header parsing — catch the timestamp parse failure and raise the InvalidArgument refusal with ArgumentName/ArgumentValue rather than letting the deserializer's error escape.
Traces: s3-object-lock-date-forms-and-default-retention-values#task#18.

Cause 4 of 5 — CopyObject with a malformed x-amz-tagging header (a bare '=' / duplicate tag names).
AWS: 400 with Error/Code InvalidArgument, Error/Message "The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates." (fixed text), Error/ArgumentName 'x-amz-tagging' and Error/ArgumentValue = the malformed header value.
Emulator: 400 InvalidTag 'The TagKey you have provided is invalid' with no argument members — it reports a tag-key content fault for a header-encoding fault.
Why: InvalidTag directs the caller at the tag key's characters when the header itself is not valid URL-encoded query syntax; the offending header and value are not named.
Fix: the CopyObject handler's tagging-header parsing (and the error serializer's argument members).
Traces: s3-tagging-limits-and-characters#task#38.

Cause 5 of 5 — ListObjects with a negative max-keys.
AWS: 400 InvalidArgument with Error/Message 'Argument maxKeys must be an integer between 0 and 2147483647' (fixed text naming the modelled member and the int32 range) and Error/ArgumentName 'maxKeys' — the MEMBER name, not the query-parameter name.
Emulator: 400 with Message 'max-keys cannot be negative' and ArgumentName 'max-keys' — its own wording and the wire parameter name. Smithy: ListObjects.MaxKeys -> httpQuery 'max-keys', type integer.
Why: the message and the argument name are both part of the refusal clients and tests assert on; the emulator also omits the upper bound, so a caller cannot learn the accepted range.
Fix: the ListObjects handler's query-parameter validation (and the shared max-keys range check used by the listing operations).
Traces: s3-version-listing-markers-and-parameters#task#19 (+2 more: s3-versioning-and-listing-5#task#15, s3-versioning-and-listing-6#task#16).

## Evidence
Replay of trace set simparity-wire-aws-v1, 5 divergence clusters (7 affected steps), all expected_status 400 / actual_status 400:
- s3-complete-multipart-part-checksum-and-missing-elements#task#24 UploadPart: Code expected 'InvalidRequest', got 'BadDigest'; Message expected 'Checksum Type mismatch occurred, expected checksum Type: crc64nvme, actual checksum Type: crc32', got 'The CRC32 you specified did not match the calculated checksum.'
- s3-list-multipart-uploads-delimiter#task#4 CreateMultipartUpload: Message expected 'The FULL_OBJECT checksum type cannot be used with the sha1 checksum algorithm.', got 'Value for x-amz-checksum-type header is invalid.'
- s3-object-lock-date-forms-and-default-retention-values#task#18 PutObject: Code expected 'InvalidArgument', got 'ValidationException'; Message expected 'The retain until date must be provided in ISO 8601 format', got 'invalid timestamp `not-a-date`: invalid date-time: Smithy does not support timezone offsets in RFC-3339 date times'; ArgumentName expected 'x-amz-object-lock-retain-until-date' and ArgumentValue expected the sent value, both missing
- s3-tagging-limits-and-characters#task#38 CopyObject: Code expected 'InvalidArgument', got 'InvalidTag'; Message expected "The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates.", got 'The TagKey you have provided is invalid'; ArgumentName/ArgumentValue missing
- s3-version-listing-markers-and-parameters#task#19 ListObjects: Message expected 'Argument maxKeys must be an integer between 0 and 2147483647', got 'max-keys cannot be negative'; ArgumentName expected 'maxKeys', got 'max-keys' (3 steps)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture s3-complete-multipart-part-checksum-and-missing-elements step task#24 (UploadPart whose checksum header is of a different checksum type than the upload) and compare Error/Code and Error/Message with the recorded response.
3. Replay s3-object-lock-date-forms-and-default-retention-values#task#18 (PutObject with x-amz-object-lock-retain-until-date: not-a-date) — the emulator answers Code ValidationException with a Smithy deserializer message instead of InvalidArgument / 'The retain until date must be provided in ISO 8601 format'.
4. Repeat for the remaining fixture#step entries in trace_ids.
