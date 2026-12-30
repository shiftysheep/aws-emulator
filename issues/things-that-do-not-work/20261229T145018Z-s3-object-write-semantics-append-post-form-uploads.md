Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.append-offset-zero-creates-a-missing-object-and-is-refused-once-it-exists s3.put-object-append-with-an-empty-body-rejected s3.put-object-append-with-user-metadata-to-an-existing-object-rejected s3.write-offset-append-on-a-general-purpose-bucket-rejected-and-object-kept s3.post-object-cache-control-and-disposition-fields-are-served-on-get s3.post-object-sha256-checksum-field-mismatch-rejected s3.post-upload-tagging-field-that-is-not-tagging-xml-rejected-and-stores-nothing s3.put-object-without-a-checksum-into-a-default-retention-bucket-rejected s3.put-object-bucket-key-header-off-leaves-the-bucket-default-on s3.versioning-configuration-without-status-rejected-on-enabled-bucket s3.versioning-configuration-without-status-rejected-on-unversioned-bucket s3.lifecycle-expiration-empty-days-element-rejected s3.replication-time-value-without-minutes-rejected s3.versioned-multipart-uploads-of-one-key-current-version-is-the-later-initiated s3.get-part-of-an-sse-c-upload-rejected s3.directory-bucket-put-object-ignores-event-hold-headers s3.directory-bucket-put-object-legal-hold-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.append-offset-zero-creates-a-missing-object-and-is-refused-once-it-exists|run#10|AssertionError|assert (code, msg) == ("NoSuchKey", "The specified key does not exist."), (
Issue-Key: s3.put-object-append-with-an-empty-body-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: s3.put-object-append-with-user-metadata-to-an-existing-object-rejected|_refused#16|AssertionError|raise AssertionError(f"the call was expected to be refused and returned {answer!r}")
Issue-Key: s3.write-offset-append-on-a-general-purpose-bucket-rejected-and-object-kept|run#12|AssertionError|assert (code, msg) == ("NotImplemented", "A header you provided implies functionality that is not implemented"), (
Issue-Key: s3.post-object-cache-control-and-disposition-fields-are-served-on-get|run#27|AssertionError|assert plain.get("ContentType") == "binary/octet-stream", (
Issue-Key: s3.post-object-sha256-checksum-field-mismatch-rejected|run#16|AssertionError|assert head.get("ChecksumSHA256") == digest, (
Issue-Key: s3.post-upload-tagging-field-that-is-not-tagging-xml-rejected-and-stores-nothing|run#13|AssertionError|assert status == 400, f"a query-string tagging field got HTTP {status}: {body[:300]!r}"
Issue-Key: s3.put-object-without-a-checksum-into-a-default-retention-bucket-rejected|_denied#12|AssertionError|raise AssertionError(f"the upload was expected to be refused and returned {resp!r}")
Issue-Key: s3.put-object-bucket-key-header-off-leaves-the-bucket-default-on|run#18|AssertionError|assert "BucketKeyEnabled" not in put, (
Issue-Key: s3.versioning-configuration-without-status-rejected-on-enabled-bucket|run#11|AssertionError|assert got == (_CODE, 400, _MESSAGE), f"an MFADelete-only body was refused with {got!r}"
Issue-Key: s3.versioning-configuration-without-status-rejected-on-unversioned-bucket|run#10|AssertionError|assert got == (_NO_STATUS[0], 400, _NO_STATUS[1]), (
Issue-Key: s3.lifecycle-expiration-empty-days-element-rejected|run#10|AssertionError|assert got == _REFUSAL, f"an Expiration with an empty Days element answered {got!r}"
Issue-Key: s3.replication-time-value-without-minutes-rejected|run#10|AssertionError|assert got == _REFUSAL, f"an empty RTC Minutes on a fresh bucket answered {got!r}"
Issue-Key: s3.versioned-multipart-uploads-of-one-key-current-version-is-the-later-initiated|run#23|AssertionError|assert current_body == b"build from the later upload", (
Issue-Key: s3.get-part-of-an-sse-c-upload-rejected|run#27|AssertionError|assert got == _SSE_C_REFUSAL, (
Issue-Key: s3|PutObject|InvalidRequest
Issue-Key: s3.directory-bucket-put-object-legal-hold-rejected|run#11|AssertionError|assert (code, message) == ("NotImplemented", "This bucket does not support Object Locks."), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# S3 object-write semantics: append, POST-form uploads, retention checksums, bucket-key header, versioning and XML refusals diverge

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
Nine net-new root causes in S3's object-write and configuration-write paths.

Cause 1 of 9: PutObject append (x-amz-write-offset-bytes) is not enforced.
AWS: an append whose offset does not match the current object size is refused with 400 InvalidWriteOffset and the message 'The write offset value that you specified does not match the current object size.' (Smithy: PutObject declares the InvalidWriteOffset error and the WriteOffsetBytes header); an append at offset 0 creates a missing object; an append with an empty body is refused; an append carrying user metadata to an existing object is refused; and an append to a general purpose bucket is refused with S3's own append-unsupported error, not the generic 'A parameter or header in your request isn't valid...' sentence. An offset past a MISSING key must not be reported as an offset mismatch.
Emulator: an append at offset 6 to a missing key answers InvalidWriteOffset/'...does not match the current object size.'; an empty-body append and a metadata-bearing append to an existing object both answer 200 with Size; the general purpose bucket answers ('InvalidRequest', "A parameter or header in your request isn't valid. For details, see the description of this API operation.").
Why: a client appending to S3 Express objects gets silent no-op or corrupting writes accepted and cannot distinguish "wrong offset" from "no such object" or "appends unsupported here".
Fix: the PutObject handler's write-offset validation and bucket-type gate.
Traces: s3.append-offset-zero-creates-a-missing-object-and-is-refused-once-it-exists, s3.put-object-append-with-an-empty-body-rejected, s3.put-object-append-with-user-metadata-to-an-existing-object-rejected, s3.write-offset-append-on-a-general-purpose-bucket-rejected-and-object-kept.

Cause 2 of 9: browser POST-form uploads drop their form fields.
AWS: a POST object upload stores the Content-Type, Cache-Control and Content-Disposition fields of the form and serves them back on GET (an upload with no Content-Type field is NOT stored as application/octet-stream by default); a mismatched x-amz-checksum-sha256 field is refused and nothing is stored; a 'tagging' field that is not Tagging XML is refused and nothing is stored.
Emulator: an upload without a Content-Type field is stored as 'application/octet-stream'; the SHA-256 field is not stored at all (read back None); a query-string-shaped tagging field answers HTTP 204 and the object is stored.
Why: browser-upload flows get the wrong Content-Type served back, lose their checksum, and store objects AWS refuses.
Fix: the POST-object form handler's field parsing, checksum verification and tagging validation.
Traces: s3.post-object-cache-control-and-disposition-fields-are-served-on-get, s3.post-object-sha256-checksum-field-mismatch-rejected, s3.post-upload-tagging-field-that-is-not-tagging-xml-rejected-and-stores-nothing.

Cause 3 of 9: a bucket with default Object Lock retention accepts an upload without a checksum.
AWS: PutObject into a bucket with a default retention configuration requires a checksum (Content-MD5 or an x-amz-checksum-* header) and is refused with 400 InvalidRequest when none is supplied.
Emulator: the upload answers 200 with a VersionId and a server-computed ChecksumCRC64NVME.
Why: WORM-protected writes bypass the integrity requirement that protects them.
Fix: the PutObject handler's Object Lock default-retention checksum gate.
Traces: s3.put-object-without-a-checksum-into-a-default-retention-bucket-rejected.

Cause 4 of 9: x-amz-server-side-encryption-bucket-key-enabled: false is ignored.
AWS: the per-request BucketKeyEnabled header overrides the bucket default, so a PutObject sending false into a bucket whose default is on answers BucketKeyEnabled false for that object (Smithy: PutObject input and output both carry BucketKeyEnabled).
Emulator: the response reports BucketKeyEnabled true.
Why: a client that opts an object out of S3 Bucket Keys is told it succeeded while the object is written the other way.
Fix: the PutObject handler's encryption-option resolution.
Traces: s3.put-object-bucket-key-header-off-leaves-the-bucket-default-on.

Cause 5 of 9: PutBucketVersioning without a Status is refused with the wrong error.
AWS: VersioningConfiguration.Status is optional in the model, so a body carrying only MFADelete (or an empty VersioningConfiguration) is refused with S3's MalformedXML-class schema error, not with an IllegalVersioningConfigurationException whose message enumerates the allowed values. Smithy: PutBucketVersioning's VersioningConfiguration is required but its Status member is not.
Emulator: both the enabled-bucket and the unversioned-bucket case answer ('IllegalVersioningConfigurationException', 400, 'VersioningConfiguration.Status must be one of ["Enabled", "Suspended"], got None').
Why: a client matching S3's schema error code cannot match this one, and the message text is not AWS's.
Fix: the PutBucketVersioning handler's body validation and error mapping.
Traces: s3.versioning-configuration-without-status-rejected-on-enabled-bucket, s3.versioning-configuration-without-status-rejected-on-unversioned-bucket.

Cause 6 of 9: empty elements in lifecycle and replication XML are refused with a generic MalformedXML instead of S3's element-specific error.
AWS: an Expiration with an empty <Days/> element, and a ReplicationTime with an empty <Minutes/>, are each refused with S3's own error naming the element rather than the generic 'The XML you provided was not well-formed or did not validate against our published schema'.
Emulator: both answer ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema').
Why: the client cannot tell which element is wrong from the response.
Fix: the lifecycle and replication configuration parsers' error mapping.
Traces: s3.lifecycle-expiration-empty-days-element-rejected, s3.replication-time-value-without-minutes-rejected.

Cause 7 of 9: with two multipart uploads of one key, the current version is the earlier-initiated one.
AWS: on a versioned bucket, the current version after two concurrent multipart uploads of the same key is the one COMPLETED last, so the later-initiated upload's bytes are served.
Emulator: the current version holds the earlier upload's bytes.
Why: a client's last-writer-wins expectation is inverted and it reads stale data.
Fix: the CompleteMultipartUpload version-ordering in s3 state.
Traces: s3.versioned-multipart-uploads-of-one-key-current-version-is-the-later-initiated.

Cause 8 of 9: GetPart of an SSE-C upload is refused with the wrong sentence.
AWS: GetObject with partNumber against an SSE-C upload is refused with ('InvalidRequest', 'Server-side encryption with customer-provided keys (SSE-C) is not supported for this operation.').
Emulator: it answers ('InvalidRequest', 'The object was stored using a form of Server Side Encryption. The correct parameters must be provided to retrieve the object.') — the generic missing-SSE-C-parameters sentence, which misdirects the caller into supplying the key.
Fix: the GetObject part-number path's SSE-C refusal message.
Traces: s3.get-part-of-an-sse-c-upload-rejected.

Cause 9 of 9: directory-bucket PutObject mishandles the Object Lock hold headers.
AWS: a directory bucket PutObject IGNORES the event-hold headers (x-amz-object-lock-event-hold and its duration members, which the model does define on PutObject) rather than failing the request, while an explicit legal-hold upload is refused with S3's directory-bucket unsupported-feature error — not with ('InvalidRequest', 'Bucket is missing ObjectLockConfiguration').
Emulator: the event-hold upload raises InvalidRequest 'A parameter or header in your request isn't valid. For details, see the description of this API operation.' and the legal-hold upload is refused with 'Bucket is missing ObjectLockConfiguration'.
Why: an SDK that always sends the hold members cannot write to a directory bucket at all, and the legal-hold refusal names a configuration that is not the reason.
Fix: the PutObject handler's directory-bucket header handling and refusal messages.
Traces: s3.directory-bucket-put-object-ignores-event-hold-headers, s3.directory-bucket-put-object-legal-hold-rejected.

## Evidence
append-offset-zero-...: AssertionError: an append at offset 6 to a missing key answered ('InvalidWriteOffset', 'The write offset value that you specified does not match the current object size.').
put-object-append-with-an-empty-body-rejected: accepted 200 with 'Size': 23.
write-offset-append-on-a-general-purpose-bucket-rejected-and-object-kept: answered ('InvalidRequest', "A parameter or header in your request isn't valid. For details, see the description of this API operation.").
post-object-cache-control-and-disposition-fields-are-served-on-get: an upload without a Content-Type field is stored as 'application/octet-stream'.
post-object-sha256-checksum-field-mismatch-rejected: stored SHA-256 is None, expected '39y1VZ8kto83Iv6rpBI5YsA5uR9IBGt2jbYTZRmUe84='.
post-upload-tagging-field-...: a query-string tagging field got HTTP 204.
put-object-without-a-checksum-into-a-default-retention-bucket-rejected: accepted 200 with VersionId and ChecksumCRC64NVME.
put-object-bucket-key-header-off-...: PutObject with the header false answered BucketKeyEnabled True.
versioning-configuration-without-status-*: refused with ('IllegalVersioningConfigurationException', 400, 'VersioningConfiguration.Status must be one of ["Enabled", "Suspended"], got None').
lifecycle-expiration-empty-days-element-rejected / replication-time-value-without-minutes-rejected: ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema').
versioned-multipart-uploads-of-one-key-...: the current version holds b'build from the earlier upload'.
get-part-of-an-sse-c-upload-rejected: got ('InvalidRequest', 'The object was stored using a form of Server Side Encryption...'), expected ('InvalidRequest', 'Server-side encryption with customer-provided keys (SSE-C) is not supported for this operation.').
directory-bucket-put-object-ignores-event-hold-headers: botocore.errorfactory.InvalidRequest on PutObject.
directory-bucket-put-object-legal-hold-rejected: refused with ('InvalidRequest', 'Bucket is missing ObjectLockConfiguration').

## Steps to Reproduce
1. PutObject with x-amz-write-offset-bytes against a missing key, with an empty body, with user metadata to an existing object, and against a general purpose bucket; compare codes and messages.
2. POST an object form without a Content-Type field, with a mismatched x-amz-checksum-sha256 field, and with a query-string-shaped tagging field.
3. PutObject with no checksum into a bucket with default Object Lock retention.
4. PutObject with x-amz-server-side-encryption-bucket-key-enabled: false into a bucket whose default has it on.
5. PutBucketVersioning with a body carrying only MFADelete; PutBucketLifecycleConfiguration with an empty <Days/>; PutBucketReplication with an empty RTC <Minutes/>.
6. Run two multipart uploads of one key on a versioned bucket and read the current version.
7. GetObject with partNumber on an SSE-C upload; PutObject with the event-hold and legal-hold headers to a directory bucket.
