Issue-Source: trace-sweep-divergence
Issue-Trace: s3-wire-mutations-3
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-wire-mutations-3 s3-multipart-upload-listing-2 s3-multipart-create-and-part-refused-header-pairs s3-write-header-refusal-order-adjacent-pairs s3-object-lock-governance-retention-and-legal-hold-documents s3-ownership-controls-and-acl-document-shapes s3-put-bucket-acl-canned-owner-enforced s3-metadata-configuration-error-codes s3-metadata-encryption-key-forms s3-metadata-role-and-sse-forms s3-get-part-follows-the-completed-object-it-built s3-get-part-open-upload-range-past-the-part-and-two-ranges-refused s3-get-part-reads-in-progress-and-completed-uploads s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range s3-get-part-on-open-and-completed-uploads s3-copy-object-unquoted-if-none-match
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.Code
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.Message
Issue-Key: s3|ListMultipartUploads|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListMultipartUploads|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|ListMultipartUploads|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutObjectLockConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectLockConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketAcl|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateBucketMetadataConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|GetPart|4xx->4xx|$.Error.Message
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Condition
Issue-Related: 20261217T091649Z-s3-document-validation-answers-malformedxml-instead-of-the.md
Issue-Related: 20261217T210340Z-s3-getpart-and-listparts-messages-markers-and-pagination.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Related: 20261220T194417Z-s3-server-side-encryption-header-validation-answers-the.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 4a0dc0883880b7057d1074c45df6c370f9fc6606

# s3 refusals answer the wrong error code and message (10 causes)

> _Note: this issue was identified against the code base at commit `4a0dc0883880b7057d1074c45df6c370f9fc6606`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
Ten S3 refusals reach the correct HTTP status but serialise the wrong `<Error>` contents: the wrong `<Code>`, the wrong `<Message>`, missing `<ArgumentName>`/`<ArgumentValue>`/`<UploadId>`/`<PartNumber>` detail members, or — in one case — an error shape that is not an S3 error at all. Clients branch on `<Code>` and surface `<Message>`, so each of these is a behavioural divergence even where the status matches.

Cause 1 of 10: ListObjectsV2 leaks a generic framework parse error for a non-integer max-keys.
  AWS: Smithy models MaxKeys as an integer bound to the `max-keys` query parameter. A value that is not an integer (or is outside integer range) is refused with HTTP 400 and `<Code>InvalidArgument</Code>`, fixed message "Provided max-keys not an integer or within integer range", with `<ArgumentName>max-keys</ArgumentName>` (fixed) and `<ArgumentValue>` carrying the rejected value from the request.
  Emulator: HTTP 400 but `<Code>ValidationException</Code>` with the message "invalid i32 ` 1`: invalid digit found in string" and no ArgumentName/ArgumentValue. `ValidationException` is not an S3 error code and the message is a Rust integer-parse diagnostic.
  Why: an SDK matching on InvalidArgument does not recognise the failure, and the leaked internal text tells a caller nothing about which parameter was wrong.
  Fix: ListObjectsV2's query-parameter validation — parse max-keys into the S3 error, not the shared deserializer's error.
  Traces: s3-wire-mutations-3#task#6.

Cause 2 of 10: ListMultipartUploads validates its query parameters in the wrong order.
  AWS: when a request carries both an invalid `max-uploads` and an invalid `encoding-type`, AWS reports max-uploads first: HTTP 400, `<Code>InvalidArgument</Code>`, fixed message "Provided max-uploads not an integer or within integer range", `<ArgumentName>max-uploads</ArgumentName>` and `<ArgumentValue>` carrying the rejected max-uploads value from the request.
  Emulator: refuses on encoding-type instead — message "Invalid Encoding Method specified in Request", ArgumentName 'encoding-type', ArgumentValue the encoding-type value.
  Why: a caller fixing the parameter the error names still fails, because the parameter actually checked first is a different one.
  Fix: ListMultipartUploads' validation order.
  Traces: s3-multipart-upload-listing-2#task#22.

Cause 3 of 10: CreateMultipartUpload reports a checksum-type error ahead of an unsupported server-side-encryption method.
  AWS: an out-of-range `x-amz-server-side-encryption` value is refused first: HTTP 400, `<Code>InvalidArgument</Code>`, fixed message "The encryption method specified is not supported", `<ArgumentName>x-amz-server-side-encryption</ArgumentName>` (fixed) and `<ArgumentValue>` carrying the rejected header value from the request.
  Emulator: HTTP 400 with `<Code>InvalidRequest</Code>` and "Value for x-amz-checksum-type header is invalid.", omitting both argument members.
  Why: wrong code class (InvalidRequest vs InvalidArgument) and a message naming a header the caller did not get wrong.
  Fix: CreateMultipartUpload's header-validation order and its SSE-header validation.
  Traces: s3-multipart-create-and-part-refused-header-pairs#task#11, s3-write-header-refusal-order-adjacent-pairs#task#77, #task#93.

Cause 4 of 10: CreateMultipartUpload reports a checksum-type error ahead of a missing SSE-C secret key.
  AWS: a request declaring SSE-C without a usable customer key is refused with HTTP 400, `<Code>InvalidArgument</Code>`, fixed message "Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key." and `<ArgumentName>x-amz-server-side-encryption</ArgumentName>`.
  Emulator: HTTP 400 with `<Code>InvalidRequest</Code>` and "Value for x-amz-checksum-type header is invalid.", no ArgumentName.
  Why: same as cause 3 — the caller is pointed at the wrong header, and the SSE-C precondition is never reported.
  Fix: CreateMultipartUpload's SSE-C header validation, ordered ahead of checksum-type.
  Traces: s3-write-header-refusal-order-adjacent-pairs#task#75, #task#94.

Cause 5 of 10: PutObjectLockConfiguration reports MalformedXML for a well-formed but semantically invalid DefaultRetention.
  AWS: a DefaultRetention element that specifies neither a fixed retention (Days or Years) nor a DefaultEventHold parses fine but is semantically invalid, so AWS answers HTTP 400 with `<Code>InvalidRequest</Code>` and the fixed message "DefaultRetention must specify a fixed retention (Days or Years) or a DefaultEventHold." (no variable parts).
  Emulator: `<Code>MalformedXML</Code>` with "The XML you provided was not well-formed or did not validate against our published schema".
  Why: the caller is told its document is syntactically broken when the shape is fine and only the combination of values is wrong, so it rewrites the serialisation rather than the policy.
  Fix: PutObjectLockConfiguration's validation — separate schema validation from the semantic DefaultRetention check.
  Traces: s3-object-lock-governance-retention-and-legal-hold-documents#task#26.

Cause 6 of 10: PutBucketAcl answers InvalidArgument with an empty message where the bucket forbids ACLs.
  AWS: when the bucket's object ownership is BucketOwnerEnforced, any ACL write is refused with HTTP 400, `<Code>AccessControlListNotSupported</Code>` and the fixed message "The bucket does not allow ACLs" (no variable parts).
  Emulator: `<Code>InvalidArgument</Code>` with an EMPTY `<Message>`.
  Why: the ownership-enforced condition is the specific thing a client needs to detect to fall back to bucket policies; InvalidArgument with no message is undiagnosable.
  Fix: PutBucketAcl's handler — check the bucket's ownership setting and raise AccessControlListNotSupported with its message.
  Traces: s3-ownership-controls-and-acl-document-shapes#task#20, s3-put-bucket-acl-canned-owner-enforced#task#5.

Cause 7 of 10: CreateBucketMetadataConfiguration returns a long advisory message where AWS returns a terse one.
  AWS: an invalid metadata configuration (Smithy: MetadataConfiguration with required JournalTableConfiguration) is refused with HTTP 400 and the fixed message "Request invalid" — AWS does not enumerate the offending field or its valid range in this error.
  Emulator: the same 400, but with a multi-sentence message describing the RecordExpiration Days range ("When RecordExpiration is set to ENABLED, the Days value must be specified. This value must be a whole number from 7 to 2147483647. Specify a valid Days value, and then try again.").
  Why: a client asserting on, logging or matching the error message sees text AWS never emits.
  Fix: CreateBucketMetadataConfiguration's validation — emit the modelled terse message.
  Traces: s3-metadata-configuration-error-codes#task#16, #task#18, s3-metadata-encryption-key-forms#task#5, #task#6, #task#7, #task#8, #task#10, #task#11, s3-metadata-role-and-sse-forms#task#11, #task#12.

Cause 8 of 10: GetPart's NoSuchUpload message uses "completed" where AWS says "deleted".
  AWS: the NoSuchUpload error (Smithy: GetPart errors include NoSuchUpload, httpError 404) carries the fixed message "The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or deleted." (no variable parts).
  Emulator: HTTP 404, correct code, but the message ends "...aborted or completed."
  Why: the message is part of the error contract; a client asserting on or surfacing it sees wording AWS does not emit.
  Fix: GetPart's NoSuchUpload error text.
  Traces: s3-get-part-follows-the-completed-object-it-built#task#7, #task#13, s3-get-part-open-upload-range-past-the-part-and-two-ranges-refused#task#8, s3-get-part-reads-in-progress-and-completed-uploads#task#13, s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range#task#5.

Cause 9 of 10: GetPart's NoSuchPart uses the model's prose as its message and omits its detail members.
  AWS: on the wire the NoSuchPart error (Smithy: GetPart errors include NoSuchPart, httpError 404) carries the fixed message "The specified part does not exist." plus `<UploadId>` and `<PartNumber>` detail members taken from the request's uploadId and partNumber.
  Emulator: HTTP 404 with the Smithy shape's DOCUMENTATION string used as the message ("The specified multipart upload part does not exist. Either the part has not been uploaded, or the part number exceeds the number of parts in the completed object.") and no UploadId or PartNumber members at all.
  Why: the detail members are how a client correlates the failure to the part it asked for; and the doc string is documentation, not the wire message.
  Fix: GetPart's error serializer — emit the wire message and populate UploadId/PartNumber from the request.
  Traces: s3-get-part-on-open-and-completed-uploads#task#5, s3-get-part-reads-in-progress-and-completed-uploads#task#7, #task#10, s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range#task#8.

Cause 10 of 10: CopyObject's 412 names the wrong copy-source precondition in `<Condition>`.
  AWS: when a copy-source precondition fails, the 412 PreconditionFailed body's `<Condition>` names the header that actually failed, taken from the request — here `x-amz-copy-source-If-None-Match`.
  Emulator: HTTP 412 (correct) but `<Condition>x-amz-copy-source-If-Unmodified-Since</Condition>`, i.e. it evaluates/reports the copy-source preconditions in the wrong precedence, naming a header the caller did not supply as the failing one. (An unquoted ETag value in If-None-Match is what triggers it.)
  Why: a client reading `<Condition>` to decide which precondition to relax relaxes the wrong one and the copy keeps failing.
  Fix: CopyObject's copy-source precondition evaluation order and the Condition it reports.
  Traces: s3-copy-object-unquoted-if-none-match#task#5.

Related open issues that do NOT cover these: "S3 request validation misclassifies errors and checks them out of order", "s3 parameter validation answers wrong codes for checksum-type, retain-until-date, tagging and max-keys", "S3 request-document validation returns the wrong error code and message" and "s3 server-side-encryption header validation answers the wrong error and in the wrong order" are open and thematically adjacent, but none carries the replay keys of the ten causes above — the replay report marks every one of these clusters as owned by nothing.

## Evidence
Replay of trace set simparity-wire-aws-v1, expected (recorded AWS) vs actual:

1. ListObjectsV2 (s3-wire-mutations-3#task#6), 400->400: Code expected 'InvalidArgument' got 'ValidationException'; Message expected 'Provided max-keys not an integer or within integer range' got 'invalid i32 ` 1`: invalid digit found in string'; ArgumentName expected 'max-keys' got None; ArgumentValue expected '1' got None.
2. ListMultipartUploads (s3-multipart-upload-listing-2#task#22), 400->400: Message expected 'Provided max-uploads not an integer or within integer range' got 'Invalid Encoding Method specified in Request'; ArgumentName expected 'max-uploads' got 'encoding-type'; ArgumentValue expected 'abc' got 'bogus'.
3. CreateMultipartUpload (s3-multipart-create-and-part-refused-header-pairs#task#11, 3 steps), 400->400: Code expected 'InvalidArgument' got 'InvalidRequest'; Message expected 'The encryption method specified is not supported' got 'Value for x-amz-checksum-type header is invalid.'; ArgumentName expected 'x-amz-server-side-encryption' got None; ArgumentValue expected 'AES512' got None.
4. CreateMultipartUpload (s3-write-header-refusal-order-adjacent-pairs#task#75, 2 steps), 400->400: Code expected 'InvalidArgument' got 'InvalidRequest'; Message expected 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.' got 'Value for x-amz-checksum-type header is invalid.'; ArgumentName expected 'x-amz-server-side-encryption' got None.
5. PutObjectLockConfiguration (s3-object-lock-governance-retention-and-legal-hold-documents#task#26), 400->400: Code expected 'InvalidRequest' got 'MalformedXML'; Message expected 'DefaultRetention must specify a fixed retention (Days or Years) or a DefaultEventHold.' got 'The XML you provided was not well-formed or did not validate against our published schema'.
6. PutBucketAcl (s3-ownership-controls-and-acl-document-shapes#task#20, 2 steps), 400->400: Code expected 'AccessControlListNotSupported' got 'InvalidArgument'; Message expected 'The bucket does not allow ACLs' got '' (empty).
7. CreateBucketMetadataConfiguration (s3-metadata-configuration-error-codes#task#16, 10 steps), 400->400: Message expected 'Request invalid' got 'When RecordExpiration is set to ENABLED, the Days value must be specified. This value must be a whole number from 7 to 2147483647. Specify a valid Days value, and then try again.'
8. GetPart (s3-get-part-follows-the-completed-object-it-built#task#7, 5 steps), 404->404: Message expected 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or deleted.' got '...aborted or completed.'
9. GetPart (s3-get-part-on-open-and-completed-uploads#task#5, 4 steps), 404->404: Message expected 'The specified part does not exist.' got 'The specified multipart upload part does not exist. Either the part has not been uploaded, or the part number exceeds the number of parts in the completed object.' (verbatim the Smithy NoSuchPart doc string); UploadId missing; PartNumber missing.
10. CopyObject (s3-copy-object-unquoted-if-none-match#task#5), 412->412: Condition expected 'x-amz-copy-source-If-None-Match' got 'x-amz-copy-source-If-Unmodified-Since'.

Model citations: Smithy MaxKeys (integer); ListMultipartUploads max-uploads/encoding-type query params; CreateMultipartUpload SSE/SSE-C headers; MetadataConfiguration (JournalTableConfiguration required); GetPart errors NoSuchUpload (httpError 404) and NoSuchPart (httpError 404) — the emulator's NoSuchPart message equals that shape's documentation text in the model.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Replay fixture s3-wire-mutations-3, step task#6: ListObjectsV2 with a non-integer max-keys returns 400 ValidationException with a Rust parse message instead of 400 InvalidArgument / 'Provided max-keys not an integer or within integer range'.
4. Repeat per cause: s3-multipart-upload-listing-2#task#22, s3-multipart-create-and-part-refused-header-pairs#task#11, s3-write-header-refusal-order-adjacent-pairs#task#75, s3-object-lock-governance-retention-and-legal-hold-documents#task#26, s3-ownership-controls-and-acl-document-shapes#task#20, s3-metadata-configuration-error-codes#task#16, s3-get-part-follows-the-completed-object-it-built#task#7, s3-get-part-on-open-and-completed-uploads#task#5, s3-copy-object-unquoted-if-none-match#task#5.
5. In every case the HTTP status matches but the <Error> Code, Message and/or detail members differ from the recorded AWS response.
