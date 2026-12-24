Issue-Source: trace-sweep-divergence
Issue-Trace: s3-list-parts-max-parts-beyond-int64
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-list-parts-max-parts-beyond-int64 s3-listing-and-upload-query-parameter-refusals s3-listing-parameters-of-parts-uploads-and-versions s3-wire-mutations s3-multipart-upload-listing s3-multipart-upload-listing-2 s3-multipart-part-number-bounds-and-completion-documents s3-upload-part-non-numeric-part-number s3-lock-reads-context-and-bypass-without-lock s3-sse-kms-zero-key-combinations s3-write-header-refusal-order-adjacent-pairs s3-unconfigured-bucket-subresources-and-empty-notifications s3-object-lock-date-forms-and-default-retention-values s3-object-lock-mode-and-date-header-pairs s3-object-lock-governance-retention-and-legal-hold-documents s3-metadata-configuration-error-codes s3-metadata-configuration-reads-and-refusals s3-metadata-configurations s3-metadata-configurations-2 s3-metadata-configurations-3 s3-metadata-configurations-4 s3-object-annotation-refusals-and-metadata-configuration-documents s3-get-part-request-payer-and-checksum-mode-outside-their-enums
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|ListParts|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListParts|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|ListParts|4xx->4xx|$.Error.Code
Issue-Key: s3|ListParts|4xx->4xx|$.Error.Message
Issue-Key: s3|ListMultipartUploads|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListMultipartUploads|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|ListMultipartUploads|4xx->4xx|$.Error.Code
Issue-Key: s3|ListMultipartUploads|4xx->4xx|$.Error.Message
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|DeleteObjects|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|DeleteObjects|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteObjects|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketNotificationConfiguration|2xx->4xx|$
Issue-Key: s3|PutBucketNotificationConfiguration|2xx->4xx|status
Issue-Key: s3|PutObjectLockConfiguration|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutObjectLockConfiguration|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutObjectLockConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectLockConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateBucketMetadataConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|CreateBucketMetadataConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|GetPart|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|GetPart|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|GetPart|4xx->4xx|$.Error.Code
Issue-Key: s3|GetPart|4xx->4xx|$.Error.Message
Issue-Related: 20261217T091649Z-s3-picks-the-wrong-header-to-refuse-when.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 request value parse failures leak ValidationException instead of InvalidArgument

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListParts

## Description
10 causes. S3 is a REST-XML service: every request-value refusal is an <Error> document whose Code is an S3 code (InvalidArgument / InvalidRequest / MalformedXML). The emulator's generated deserializer refuses out-of-range and non-parsable integers and booleans before any S3 handler runs, and emits a generic `ValidationException` carrying the Rust parse diagnostic. Every such refusal is wrong in code, message and detail members. Related open issue '20261217T091649Z-s3-answers-validationexception-for-header-and-query-values.md' covers the header/query set it names; none of the ten below carry its replay key, so they are net-new.

Cause 1 of 10 (ListParts, max-parts beyond int64). AWS: recorded behavior only — 400, Code 'InvalidArgument', Message 'Provided max-parts not an integer or within integer range' (fixed text), with ArgumentName 'max-parts' and ArgumentValue set to the value from the request. Smithy: ListParts.MaxParts is httpQuery 'max-parts', type integer, no modeled errors. Emulator: 400 Code 'ValidationException', Message 'invalid i32 `9223372036854775808`: number too large to fit in target type', no ArgumentName/ArgumentValue. Why: a client matching on InvalidArgument sees an unknown code and cannot tell which parameter it got wrong. Fix: ListParts' input validation — reject the query value in the operation handler and emit the S3 error, not the deserializer. Traces: s3-list-parts-max-parts-beyond-int64#task#6.

Cause 2 of 10 (ListMultipartUploads, max-uploads non-numeric). AWS: recorded behavior only — 400 InvalidArgument, Message 'Provided max-uploads not an integer or within integer range', ArgumentName 'max-uploads', ArgumentValue the supplied text. Emulator: 400 ValidationException 'invalid i32 `abc`: invalid digit found in string'. Why/Fix: as cause 1, in ListMultipartUploads' validation. Traces: s3-listing-parameters-of-parts-uploads-and-versions#task#16.

Cause 3 of 10 (UploadPart, non-numeric partNumber). AWS: recorded behavior only — 400 InvalidArgument whose Error carries ArgumentName 'partNumber' and ArgumentValue the supplied text. Emulator: the code and message match but ArgumentName and ArgumentValue are absent. Why: a client that reads ArgumentName to report the offending parameter gets nothing. Fix: UploadPart's validation/serializer — populate the Argument* members. Traces: s3-multipart-part-number-bounds-and-completion-documents#task#7.

Cause 4 of 10 (DeleteObjects, non-canonical boolean header). AWS: recorded behavior only — 400 InvalidArgument, Message 'x-amz-bypass-governance-retention is only applicable to Object Lock enabled buckets.', ArgumentName 'x-amz-bypass-governance-retention'. Emulator: 400 ValidationException 'invalid bool `TRUE`'. Why: the client learns nothing about the Object Lock precondition it actually violated. Fix: DeleteObjects' header validation. Traces: s3-lock-reads-context-and-bypass-without-lock#task#26.

Cause 5 of 10 (CreateMultipartUpload, x-amz-server-side-encryption-bucket-key-enabled outside true/false). AWS: recorded behavior only — 400 InvalidArgument, Message "Value should be either 'true' or 'false'" (fixed text), ArgumentName 'x-amz-server-side-encryption-bucket-key-enabled'. Smithy: BucketKeyEnabled is httpHeader, type boolean. Emulator: 400 ValidationException 'invalid bool `maybe`'. Fix: CreateMultipartUpload's header validation. Traces: s3-sse-kms-zero-key-combinations#task#24.

Cause 6 of 10 (PutBucketNotificationConfiguration, boolean element AWS accepts). AWS: recorded behavior only — 200 with an empty body. Emulator: 400 ValidationException 'invalid bool `maybe`'. Why: a configuration AWS stores is refused, so the bucket is left unconfigured. Fix: the notification-document parser, which must apply S3's boolean lenience rather than the generated bool parse. Traces: s3-unconfigured-bucket-subresources-and-empty-notifications#task#15.

Cause 7 of 10 (PutObjectLockConfiguration, empty/zero Years). AWS: recorded behavior only — 400 InvalidArgument, Message 'Default retention period must be a positive integer value.', ArgumentName 'Years', ArgumentValue the submitted value. Smithy: PutObjectLockConfiguration declares no errors, so the refusal is recorded behavior. Emulator: 400 ValidationException 'invalid integer: cannot parse integer from empty string'. Fix: the ObjectLockConfiguration document validator. Traces: s3-object-lock-date-forms-and-default-retention-values#task#20.

Cause 8 of 10 (PutObjectLockConfiguration, non-numeric retention value). AWS: recorded behavior only — 400 MalformedXML, Message 'The XML you provided was not well-formed or did not validate against our published schema'. Emulator: 400 ValidationException 'invalid integer: invalid digit found in string'. Fix: same validator — a value that does not fit the schema is MalformedXML. Traces: s3-object-lock-date-forms-and-default-retention-values#task#23.

Cause 9 of 10 (CreateBucketMetadataConfiguration, non-numeric integer element). AWS: recorded behavior only — 400 InvalidRequest, Message 'Request invalid'. Emulator: 400 ValidationException 'invalid integer: invalid digit found in string'. Fix: the metadata-configuration document validator. Traces: s3-metadata-configuration-error-codes#task#6.

Cause 10 of 10 (GetPart, x-amz-checksum-mode outside its enum). AWS: recorded behavior only — 400 InvalidArgument, Message 'Value for x-amz-checksum-mode is invalid.', ArgumentName 'x-amz-checksum-mode', ArgumentValue the supplied value. Smithy: GetPart.ChecksumMode is httpHeader 'x-amz-checksum-mode', type enum. Emulator: 400 InvalidRequest, Message 'Value for x-amz-checksum-mode header is invalid.' (the word 'header' is inserted and the code family is wrong), no Argument* members. Fix: GetPart's header validation. Traces: s3-get-part-request-payer-and-checksum-mode-outside-their-enums#task#7.

## Evidence
Representative: ListParts with max-parts=9223372036854775808 — expected 400 InvalidArgument 'Provided max-parts not an integer or within integer range' with ArgumentName=max-parts and ArgumentValue=9223372036854775808; got 400 ValidationException 'invalid i32 `9223372036854775808`: number too large to fit in target type' with no Argument members. The other nine causes replace an S3 code (InvalidArgument / InvalidRequest / MalformedXML) with ValidationException and a Rust parse diagnostic, or accept/refuse the opposite way (cause 6: 400 ValidationException where AWS answers 200).

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus (replay_wire_corpus). 3. Re-run fixture s3-list-parts-max-parts-beyond-int64 step task#4..task#6 plus the nine fixtures named in trace_ids, and compare $.Error.Code, $.Error.Message, $.Error.ArgumentName and $.Error.ArgumentValue against the recorded responses.
