Issue-Source: trace-sweep-divergence
Issue-Trace: s3-directory-bucket-configuration-and-header-messages-continued
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-directory-bucket-configuration-and-header-messages-continued s3-directory-bucket-upload-and-copy-header-values s3-metadata-configuration-error-codes s3-metadata-configurations s3-object-lock-mode-and-date-header-pairs s3-object-write-header-checks-on-multipart-copy-and-put s3-copy-source-conditions-directives-and-part-ranges
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CreateBucketMetadataConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectLockConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectLockConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|CopyObject|2xx->2xx|$headers.x-amz-copy-source-version-id
Issue-Related: 20261229T125217Z-s3-request-validation-runs-body-digest-checks-before.md
Issue-Related: 20261230T182544Z-s3-request-header-validation-refuses-the-wrong-header.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 3db020753d80353d4f1d1ca632080de696005854

# s3 refusal bodies and copy response headers diverge: 5 wording, error-code and missing-member causes

> _Note: this issue was identified against the code base at commit `3db020753d80353d4f1d1ca632080de696005854`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMultipartUpload

## Description
Five paths where the emulator reaches the right decision but serialises a body or header AWS does not: the wrong error code, the emulator's own wording in place of AWS's fixed sentence, or an omitted response header. Five causes. (5 causes; each must be closed.)

Cause 1 of 5 — CreateMultipartUpload on a directory bucket with an x-amz-checksum-algorithm value that bucket type does not accept.
AWS: refuses 400 with Error.Message 'Invalid value for checksum algorithm for this request: x-amz-checksum-algorithm' — fixed text whose only variable part is the offending header name. AWS does not enumerate the algorithms it would have accepted.
Emulator: answers 'Checksum algorithm provided is unsupported. Please try again with any of the valid types: [CRC32, CRC32C, CRC64NVME, MD5, SHA1, SHA256, SHA512, XXHASH128, XXHASH3, XXHASH64]' — its own wording, and a list that advertises algorithms the request context does not allow.
Why: a client matching on the message text does not match, and the advertised list sends it to retry with an algorithm that will also be refused.
Fix: the checksum-algorithm validation shared by CreateMultipartUpload's directory-bucket path (its refusal message builder).
Traces: s3-directory-bucket-configuration-and-header-messages-continued#task#8, #task#9, #task#10; s3-directory-bucket-upload-and-copy-header-values#task#3, #task#4.

Cause 2 of 5 — CreateBucketMetadataConfiguration with a RecordExpiration that omits Days.
AWS: refuses 400 with Error.Message 'Request invalid' — fixed text with no variable part; the detail is not disclosed in the message. Smithy: CreateBucketMetadataConfiguration.MetadataConfiguration is @required and the httpPayload; the service declares no operation-specific error for it.
Emulator: answers 'When RecordExpiration is set to ENABLED, the Days value must be specified. This value must be a whole number from 7 to 2147483647. Specify a valid Days value, and then try again.'
Why: the message is entirely the emulator's invention, so any assertion on AWS's refusal text fails, and a client is trained on a diagnostic AWS never sends.
Fix: CreateBucketMetadataConfiguration's validation refusal message.
Traces: s3-metadata-configuration-error-codes#task#18; s3-metadata-configurations#task#6.

Cause 3 of 5 — PutObjectLockConfiguration whose DefaultRetention carries neither Days nor Years.
AWS: the body fails schema validation: 400 with Error.Code 'MalformedXML' and Error.Message 'The XML you provided was not well-formed or did not validate against our published schema' (fixed text).
Emulator: answers Error.Code 'InvalidRequest' with Error.Message 'DefaultRetention must specify a fixed retention (Days or Years) or a DefaultEventHold.'
Why: 'MalformedXML' is the code clients branch on to distinguish a bad document from a semantically rejected one; reporting InvalidRequest with prose AWS does not emit breaks that branch.
Fix: PutObjectLockConfiguration's payload validation — classify a DefaultRetention that satisfies no schema alternative as MalformedXML.
Traces: s3-object-lock-mode-and-date-header-pairs#task#27.

Cause 4 of 5 — UploadPartCopy whose x-amz-copy-source carries an unparsable versionId.
AWS: refuses 400 with Error.Code 'InvalidArgument', Error.Message 'Invalid version id specified' (fixed text), Error.ArgumentName 'x-amz-copy-source' (fixed) and Error.ArgumentValue carrying the rejected version id from the request. Smithy: UploadPartCopy.CopySource is @required with @pattern '^\\/?.+\\/.+$' and bound to header x-amz-copy-source.
Emulator: answers Error.Code 'InvalidRequest' / Error.Message 'Invalid Request' and omits both Argument members.
Why: the caller learns nothing about which header or value was rejected, and the generic code collides with every other InvalidRequest refusal.
Fix: UploadPartCopy's copy-source parsing — emit the InvalidArgument body with ArgumentName/ArgumentValue for a bad source version id.
Traces: s3-object-write-header-checks-on-multipart-copy-and-put#task#33.

Cause 5 of 5 — CopyObject success response omits x-amz-copy-source-version-id.
AWS: a successful copy always reports the source version it read in the x-amz-copy-source-version-id response header; for a source in an unversioned (or never-versioned) bucket the value is the literal 'null'. Smithy: CopyObject/UploadPartCopy bind CopySourceVersionId to response header x-amz-copy-source-version-id.
Emulator: answers 200 with the header absent.
Why: a client that records the source version it copied (for audit or for a follow-up conditional read) gets nothing, and cannot distinguish 'unversioned source' from 'header not implemented'.
Fix: CopyObject's response serializer — always emit x-amz-copy-source-version-id, using 'null' when the source has no version.
Traces: s3-copy-source-conditions-directives-and-part-ranges#task#10.

## Evidence
Replay of simparity-wire-aws-v1. Representative: fixture 's3-directory-bucket-configuration-and-header-messages-continued' step 'task#8' (divergence_key service=s3|CreateMultipartUpload|status=400->400|keys=$.Error.Message) — expected 'Invalid value for checksum algorithm for this request: x-amz-checksum-algorithm', got 'Checksum algorithm provided is unsupported. Please try again with any of the valid types: [CRC32, ...]'. Other causes, expected -> actual: CreateBucketMetadataConfiguration 'Request invalid' -> 'When RecordExpiration is set to ENABLED, the Days value must be specified...'; PutObjectLockConfiguration 'MalformedXML'/'The XML you provided was not well-formed or did not validate against our published schema' -> 'InvalidRequest'/'DefaultRetention must specify a fixed retention (Days or Years) or a DefaultEventHold.'; UploadPartCopy 'InvalidArgument'/'Invalid version id specified' + ArgumentName 'x-amz-copy-source' + ArgumentValue -> 'InvalidRequest'/'Invalid Request' with no Argument members; CopyObject response header x-amz-copy-source-version-id expected 'null' -> header absent.

## Steps to Reproduce
1) Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2) Representative: fixture 's3-directory-bucket-configuration-and-header-messages-continued', step 'task#8' — CreateMultipartUpload on a directory bucket with an unaccepted x-amz-checksum-algorithm; compare Error.Message.
3) Replay the other bundled causes named in trace_ids: s3-metadata-configuration-error-codes#task#18, s3-object-lock-mode-and-date-header-pairs#task#27, s3-object-write-header-checks-on-multipart-copy-and-put#task#33, s3-copy-source-conditions-directives-and-part-ranges#task#10.
4) All five must pass before the issue is closed.
