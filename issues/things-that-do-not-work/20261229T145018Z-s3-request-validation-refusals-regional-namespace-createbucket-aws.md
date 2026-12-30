Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.account-regional-bucket-name-naming-another-region-rejected s3.account-regional-namespace-on-a-name-without-the-suffix-rejected s3.chunked-put-decoded-length-past-the-streamed-bytes-rejected s3.chunked-put-missing-its-zero-length-final-chunk-rejected s3.chunked-put-with-a-truncated-streaming-sentinel-rejected s3.streaming-put-non-final-chunk-under-8192-bytes-rejected s3.streaming-put-short-chunk-outranks-a-wrong-decoded-length s3.streaming-put-without-aws-chunked-content-encoding s3.complete-multipart-empty-part-number-element-rejected s3.complete-multipart-if-none-match-after-a-mid-upload-delete-marker-conflict-rejected s3.complete-multipart-if-none-match-after-deleting-a-never-written-key-conflict-rejected s3.complete-multipart-upload-if-none-match-after-a-delete-conflicts s3.complete-multipart-upload-sha512-undeclared-at-create-rejected s3.delete-objects-1001-entries-naming-one-key-rejected s3.delete-objects-key-listed-twice-with-a-stale-etag-rejected s3.delete-objects-naming-one-key-twice-writes-one-delete-marker s3.delete-objects-without-any-integrity-header-rejected-and-keys-kept
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.account-regional-bucket-name-naming-another-region-rejected|_refused#7|AssertionError|raise AssertionError(f"the request was accepted with HTTP {status!r}")
Issue-Key: s3.account-regional-namespace-on-a-name-without-the-suffix-rejected|_refused#6|AssertionError|raise AssertionError(f"the request was accepted with HTTP {status!r}")
Issue-Key: s3.chunked-put-decoded-length-past-the-streamed-bytes-rejected|run#7|AssertionError|assert (status, code, message) == (
Issue-Key: s3.chunked-put-missing-its-zero-length-final-chunk-rejected|run#7|AssertionError|assert (status, code, message) == (400, "IncompleteBody", "The request body terminated unexpectedly"), (
Issue-Key: s3.chunked-put-with-a-truncated-streaming-sentinel-rejected|run#7|AssertionError|assert status == 400, f"a chunked PUT declaring {off_value!r} answered {status}: {raw[:400]!r}"
Issue-Key: s3.streaming-put-non-final-chunk-under-8192-bytes-rejected|run#5|AssertionError|assert (status, _xml_error(raw)) == (403, (
Issue-Key: s3.streaming-put-short-chunk-outranks-a-wrong-decoded-length|run#5|AssertionError|assert (status, _xml_error(raw)) == (400, (
Issue-Key: s3.streaming-put-without-aws-chunked-content-encoding|run#12|AssertionError|assert body == data, (
Issue-Key: s3.complete-multipart-empty-part-number-element-rejected|run#14|AssertionError|assert got == _REFUSAL, f"completing with an empty PartNumber element answered {got!r}"
Issue-Key: s3.complete-multipart-if-none-match-after-a-mid-upload-delete-marker-conflict-rejected|_refusal_of#29|AssertionError|raise AssertionError(f"the call was accepted, expected a refusal: {result!r}")
Issue-Key: s3.complete-multipart-if-none-match-after-deleting-a-never-written-key-conflict-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: s3.complete-multipart-upload-if-none-match-after-a-delete-conflicts|_error#18|AssertionError|raise AssertionError(f"expected the request to be refused, it returned {out!r}")
Issue-Key: s3.complete-multipart-upload-sha512-undeclared-at-create-rejected|run#20|AssertionError|assert got == want, f"CompleteMultipartUpload with an undeclared SHA512: expected {want!r}, got {got!r}"
Issue-Key: s3.delete-objects-1001-entries-naming-one-key-rejected|run#17|AssertionError|assert keys == [_KEY], f"1000 entries for one key reported {len(keys)} deletions"
Issue-Key: s3.delete-objects-key-listed-twice-with-a-stale-etag-rejected|run#14|AssertionError|assert errors == [(_KEY, "PreconditionFailed", _PRECONDITION)], (
Issue-Key: s3.delete-objects-naming-one-key-twice-writes-one-delete-marker|run#16|AssertionError|assert len(deleted) == 1, f"two entries for one key gave {len(deleted)} result entries: {deleted!r}"
Issue-Key: s3.delete-objects-without-any-integrity-header-rejected-and-keys-kept|_refused_with#12|AssertionError|raise AssertionError(f"DeleteObjects was accepted, expected a refusal: {out!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# S3 request-validation refusals: regional-namespace CreateBucket, aws-chunked framing, CompleteMultipartUpload and DeleteObjects

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
Four net-new root causes in S3's request validation.

Cause 1 of 4: CreateBucket accepts account-regional-namespace names AWS refuses.
AWS: a bucket created in the account regional namespace must carry the namespace suffix and must name the region it is created in; a name naming another region, and a name without the suffix, are each refused with a 400 error whose message names the offending bucket name. Smithy: CreateBucket carries CreateBucketConfiguration with the bucket-type/namespace members; the naming rule is recorded behavior only.
Emulator: both requests are accepted with HTTP 200 and the bucket is created.
Why: a client gets buckets whose names break the namespace contract — the name is then not resolvable the way the namespace promises, and a negative test of the naming rule passes vacuously.
Fix: CreateBucket's request validation in the s3 handler.
Traces: s3.account-regional-bucket-name-naming-another-region-rejected, s3.account-regional-namespace-on-a-name-without-the-suffix-rejected.

Cause 2 of 4: aws-chunked streaming PUT framing is validated with the wrong codes/messages, and a body sent without the aws-chunked content encoding is stored raw.
AWS: for a STREAMING-AWS4-HMAC-SHA256-PAYLOAD body, S3 reports a decoded length that disagrees with the streamed bytes, a missing zero-length final chunk, a truncated streaming sentinel and a non-final chunk under 8192 bytes each with its own S3 error code and message (not a generic 'malformed request: aws-chunked body: ...' InvalidRequest), and a short chunk outranks a wrong decoded length. A streaming PUT whose Content-Encoding does not declare aws-chunked must still be decoded, so the stored object is the decoded bytes, not the chunk framing. Smithy: PutObject's Body is a StreamingBlob with httpChecksum; the aws-chunked rules are recorded behavior only.
Emulator: the decoded-length and final-chunk cases answer 400 InvalidRequest with 'malformed request: aws-chunked body: ...' text that is not AWS's; a body declaring 'STREAMING-AWS4-HMAC-SHA256' answers 200; a non-final 8191-byte chunk answers 200; and a streaming PUT without the Content-Encoding stores 9263 bytes beginning b'2000;chunk-signature=...' instead of the 9000 decoded bytes.
Why: a client that uploads with aws-chunked gets a corrupted object (the chunk framing stored as data) or an error whose code and message it cannot match; integrity failures are reported with the wrong class.
Fix: the aws-chunked body decoder and its error mapping in the PutObject/UploadPart path.
Traces: s3.chunked-put-decoded-length-past-the-streamed-bytes-rejected, s3.chunked-put-missing-its-zero-length-final-chunk-rejected, s3.chunked-put-with-a-truncated-streaming-sentinel-rejected, s3.streaming-put-non-final-chunk-under-8192-bytes-rejected, s3.streaming-put-short-chunk-outranks-a-wrong-decoded-length, s3.streaming-put-without-aws-chunked-content-encoding.

Cause 3 of 4: CompleteMultipartUpload does not enforce its conditional headers or its checksum-type rule.
AWS: CompleteMultipartUpload carries If-Match/If-None-Match; an If-None-Match: * completion that races a delete (or a delete of a never-written key) is refused with a 409 PreconditionFailed/ConditionalRequestConflict rather than succeeding, an empty <PartNumber> element is refused with S3's schema error for that element, and completing with a checksum type that was not declared at CreateMultipartUpload is refused with ('InvalidRequest', 'Checksum Type mismatch occurred, expected checksum Type: null, actual checksum Type: sha512'). Smithy: CompleteMultipartUpload declares IfMatch/IfNoneMatch and the full ChecksumSHA512/ChecksumType member set.
Emulator: all three conditional completions answer 200 with a normal result; the empty PartNumber element answers ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema'); the undeclared SHA512 answers ('BadDigest', 'The crc64nvme you specified did not match the calculated checksum.').
Why: a client using If-None-Match to make a multipart write idempotent gets a silent overwrite of a concurrently deleted key, and checksum misuse is reported as a digest mismatch of a different algorithm.
Fix: the CompleteMultipartUpload handler's conditional evaluation, XML schema validation and checksum-type check.
Traces: s3.complete-multipart-empty-part-number-element-rejected, s3.complete-multipart-if-none-match-after-a-mid-upload-delete-marker-conflict-rejected, s3.complete-multipart-if-none-match-after-deleting-a-never-written-key-conflict-rejected, s3.complete-multipart-upload-if-none-match-after-a-delete-conflicts, s3.complete-multipart-upload-sha512-undeclared-at-create-rejected.

Cause 4 of 4: DeleteObjects does not validate the batch or require an integrity header.
AWS: DeleteObjects is requestChecksumRequired (Smithy: httpChecksum.requestChecksumRequired true on DeleteObjects), so a request with no Content-MD5 and no x-amz-checksum-* header is refused with a 400 InvalidRequest and the keys are kept; a Delete body naming more than 1000 entries is refused with MalformedXML; naming one key twice yields ONE result entry and ONE delete marker; and a duplicate entry carrying a stale ETag is reported per AWS's own duplicate-key handling rather than as two identical PreconditionFailed errors.
Emulator: the header-less request is accepted with 200 and three Deleted entries; 1000 entries for one key report 1000 deletions; two entries for one key return two Deleted entries with two distinct DeleteMarkerVersionIds; the stale-ETag pair returns two identical PreconditionFailed entries.
Why: a client loses the integrity guarantee the operation requires, and its per-key accounting of deletions and delete markers is wrong (double-counted markers, phantom deletions).
Fix: the DeleteObjects handler's checksum requirement, batch-size/duplicate-key handling and result assembly.
Traces: s3.delete-objects-1001-entries-naming-one-key-rejected, s3.delete-objects-key-listed-twice-with-a-stale-etag-rejected, s3.delete-objects-naming-one-key-twice-writes-one-delete-marker, s3.delete-objects-without-any-integrity-header-rejected-and-keys-kept.

## Evidence
account-regional-*: AssertionError: the request was accepted with HTTP 200.
chunked-put-decoded-length-past-the-streamed-bytes-rejected: got status 400, code 'InvalidRequest', message 'malformed request: aws-chunked body: x-amz-decoded-content-length says 1025 bytes but the body decodes to 1024'.
chunked-put-with-a-truncated-streaming-sentinel-rejected: a chunked PUT declaring 'STREAMING-AWS4-HMAC-SHA256' answered 200.
streaming-put-without-aws-chunked-content-encoding: stored object is 9263 bytes starting b'2000;chunk-signature=e890e3b1...'; expected the 9000 decoded bytes.
complete-multipart-upload-sha512-undeclared-at-create-rejected: expected ('InvalidRequest', 'Checksum Type mismatch occurred, expected checksum Type: null, actual checksum Type: sha512', 400), got ('BadDigest', 'The crc64nvme you specified did not match the calculated checksum.', 400).
complete-multipart-if-none-match-...: HTTP 200 with a CompleteMultipartUploadResult where a conflict was expected.
delete-objects-without-any-integrity-header-rejected-and-keys-kept: accepted with 'Deleted': [{'Key': 'batch/a.log'}, {'Key': 'batch/b.log'}, {'Key': 'batch/c.log'}].
delete-objects-naming-one-key-twice-writes-one-delete-marker: two entries for one key gave 2 result entries with two DeleteMarkerVersionIds.

## Steps to Reproduce
1. CreateBucket with an account-regional-namespace name that names another region, and one without the namespace suffix; both answer 200.
2. PUT an object with an aws-chunked body whose x-amz-decoded-content-length exceeds the streamed bytes, one with no zero-length final chunk, one declaring 'STREAMING-AWS4-HMAC-SHA256', one with a non-final 8191-byte chunk, and one with a chunked body but no aws-chunked Content-Encoding; compare codes, messages and stored bytes.
3. Initiate a multipart upload, delete the key mid-upload, and CompleteMultipartUpload with If-None-Match: *; also complete with an empty <PartNumber/> element and with an undeclared SHA512.
4. Call DeleteObjects with no Content-MD5/checksum header, with 1001 entries for one key, and with one key listed twice (including with a stale ETag).
