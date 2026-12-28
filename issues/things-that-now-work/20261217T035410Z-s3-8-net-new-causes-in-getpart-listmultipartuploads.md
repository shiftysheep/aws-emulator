Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part s3.get-part-multi-range-and-unparseable-range-rejected s3.get-part-with-two-byte-ranges-rejected s3.get-part-refuses-a-part-number-past-the-completed-object s3.get-part-refuses-an-upload-completed-with-non-consecutive-part-numbers s3.get-part-reports-the-storage-class-an-open-upload-started-with s3.list-multipart-uploads-unissued-upload-id-marker-rejected s3.self-copy-without-a-class-header-is-admitted-once-a-bucket-default-is-set s3.sse-kms-bucket-default-key-yields-to-a-key-named-on-put-object
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part|run#27|AssertionError|assert _checksums(exact) == {"ChecksumCRC32C": expected}, (
Issue-Key: s3.get-part-multi-range-and-unparseable-range-rejected|run#17|AssertionError|assert got == _BAD_RANGE, f"a two-range request answered {got!r}, expected {_BAD_RANGE!r}"
Issue-Key: s3.get-part-with-two-byte-ranges-rejected|_code_and_message#18|AssertionError|raise AssertionError(
Issue-Key: s3.get-part-refuses-a-part-number-past-the-completed-object|run#20|AssertionError|assert message == "The specified part does not exist.", f"NoSuchPart message was {message!r}"
Issue-Key: s3.get-part-refuses-an-upload-completed-with-non-consecutive-part-numbers|_refusal#11|AssertionError|raise AssertionError(f"GetPart served a part it should refuse: {answer!r}")
Issue-Key: s3|GetPart|InvalidObjectState
Issue-Key: s3.list-multipart-uploads-unissued-upload-id-marker-rejected|_refusal#16|AssertionError|raise AssertionError(
Issue-Key: s3|CopyObject|InvalidRequest
Issue-Key: s3.sse-kms-bucket-default-key-yields-to-a-key-named-on-put-object|run#26|AssertionError|assert named_sse == ("aws:kms", named_key, True), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# s3: 8 net-new causes in GetPart, ListMultipartUploads, self-copy and SSE-KMS bucket-key reporting

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPart

## Description
Eight independent defects in S3's part-level reads and two adjacent object-write paths.

Cause 1 of 8: GetPart omits the part checksum when the Range covers the whole part.
AWS: Smithy — GetPart output models `ChecksumCRC32C` on header `x-amz-checksum-crc32c` (and the other algorithms) with `httpChecksum.responseAlgorithms`. Recorded behavior: a Range naming every byte of the part is treated as the whole part, so the part's checksum is returned; a Range covering only part of it returns no checksum.
Emulator: a Range naming every byte of the part returns no checksum at all.
Why: a client verifying a part's integrity from a ranged GetPart has nothing to compare against.
Fix: GetPart's response serializer / its range-covers-whole-part test.
Traces: s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part.

Cause 2 of 8: GetPart accepts a multi-range and an unparseable Range instead of refusing them.
AWS: recorded behavior only — GetPart with two byte ranges, or with a Range it cannot parse, is refused 400 `InvalidArgument` with `The requested range is not valid.` (fixed text; no per-run values).
Emulator: answers HTTP 200 and serves the whole part body, with no `Content-Range`.
Why: a client that sends a multi-range by mistake silently receives the full part and treats it as the requested slice.
Fix: GetPart's Range parsing and validation.
Traces: s3.get-part-multi-range-and-unparseable-range-rejected, s3.get-part-with-two-byte-ranges-rejected.

Cause 3 of 8: the NoSuchPart message is not AWS's sentence.
AWS: Smithy — GetPart models error `NoSuchPart` (client, httpError 404). Recorded behavior: its message is exactly `The specified part does not exist.`
Emulator: answers NoSuchPart with `The specified multipart upload part does not exist. Either the part has not been uploaded, or the part number exceeds the number of parts in the completed object.`
Why: a client or fixture matching AWS's sentence never matches.
Fix: the NoSuchPart error's message in GetPart's handler.
Traces: s3.get-part-refuses-a-part-number-past-the-completed-object.

Cause 4 of 8: GetPart serves a part of an upload completed with non-consecutive part numbers.
AWS: recorded behavior only — when an upload was completed with part numbers that are not consecutive, GetPart for the affected part number is refused rather than served.
Emulator: answers 200 with the part body, `x-amz-multipart-upload-status: COMPLETED`.
Why: part-level reads return data for parts the completed object does not actually expose, so a part-by-part reader reconstructs the wrong object.
Fix: GetPart's part-number resolution against the completed object's part manifest.
Traces: s3.get-part-refuses-an-upload-completed-with-non-consecutive-part-numbers.

Cause 5 of 8: GetPart on an INTELLIGENT_TIERING upload answers InvalidObjectState.
AWS: Smithy — GetPart output models `StorageClass` on `x-amz-storage-class`, and `InvalidObjectState` (403) is reserved for a storage class whose objects are not immediately retrievable. Recorded behavior: a part of an open upload started with `StorageClass=INTELLIGENT_TIERING` is served, and reports that storage class; the completed object also lists as INTELLIGENT_TIERING.
Emulator: answers `InvalidObjectState` / `The operation is not valid for the object's storage class`.
Why: Intelligent-Tiering multipart uploads cannot be read part-wise at all.
Fix: GetPart's storage-class gate — restrict InvalidObjectState to the archival classes.
Traces: s3.get-part-reports-the-storage-class-an-open-upload-started-with.

Cause 6 of 8: ListMultipartUploads accepts an UploadIdMarker that was never issued.
AWS: recorded behavior only — ListMultipartUploads with a `KeyMarker` plus an `UploadIdMarker` that names no upload of that key is refused, not answered with a listing.
Emulator: returns a successful listing (`uploads ['ledger/zed.dat'], truncated False`).
Why: a paginating client that corrupts or replays a marker gets a plausible-looking page instead of an error, and can silently skip or repeat uploads.
Fix: ListMultipartUploads' marker validation.
Traces: s3.list-multipart-uploads-unissued-upload-id-marker-rejected.

Cause 7 of 8: a self-copy is still refused once a bucket default storage class makes it legal.
AWS: recorded behavior only — CopyObject whose source and destination are the same key is refused with `InvalidRequest` and the sentence `This copy request is illegal because it is trying to copy an object to itself without changing the object's metadata, storage class, website redirect location or encryption attributes.` ONLY while nothing changes; once the bucket carries a default that the copy would apply (so the storage class/encryption does change), the same self-copy is admitted.
Emulator: keeps refusing with that sentence after the bucket default is set.
Why: the documented way to re-write an object in place onto a new default (a storage-class or encryption refresh) is unavailable.
Fix: CopyObject's self-copy guard — evaluate the effective (bucket-default-resolved) attributes, not just the request headers.
Traces: s3.self-copy-without-a-class-header-is-admitted-once-a-bucket-default-is-set.

Cause 8 of 8: an object written naming its own KMS key loses the bucket's S3 Bucket Key setting.
AWS: Smithy — the SSE-KMS response members include `BucketKeyEnabled` on header `x-amz-server-side-encryption-bucket-key-enabled`. Recorded behavior: with a bucket default of `aws:kms` + `BucketKeyEnabled=true`, a PutObject that names a DIFFERENT KMS key is stored under the named key and still inherits the bucket's S3 Bucket Key, so HeadObject reports `BucketKeyEnabled: true` (the header-free control upload reports the default key and `true`).
Emulator: HeadObject on the object that named its own key reports `BucketKeyEnabled` absent (None), while the named key itself is honoured.
Why: a client that reads back the bucket-key setting to reason about KMS request volume/cost sees it unset for every object that names a key.
Fix: PutObject's SSE resolution — carry the bucket default's BucketKeyEnabled onto an upload that overrides only the key id, and emit the header on the object read.
Traces: s3.sse-kms-bucket-default-key-yields-to-a-key-named-on-put-object.

## Evidence
Cause 1 — `AssertionError: Range bytes=0-1182, naming every byte of the part, reported checksums {}, expected CRC32C '<value>'`.
Cause 2 — `AssertionError: a two-range request answered ('served', 200, <body>, None), expected ('refused', 400, 'InvalidArgument', 'The requested range is not valid.')` and `expected a refusal, got HTTP 200 with ContentRange=None`.
Cause 3 — `AssertionError: NoSuchPart message was 'The specified multipart upload part does not exist. Either the part has not been uploaded, or the part number exceeds the number of parts in the completed object.'`, expected `'The specified part does not exist.'`
Cause 4 — `AssertionError: GetPart served a part it should refuse: {... 'HTTPStatusCode': 200, 'MultipartUploadStatus': 'COMPLETED' ...}`.
Cause 5 — `botocore.errorfactory.InvalidObjectState: An error occurred (InvalidObjectState) when calling the GetPart operation: The operation is not valid for the object's storage class`.
Cause 6 — `AssertionError: the listing was accepted: uploads ['ledger/zed.dat'], truncated False`.
Cause 7 — `InvalidRequest: ... This copy request is illegal because it is trying to copy an object to itself without changing the object's metadata, storage class, website redirect location or encryption attributes.` raised AFTER the bucket default was set.
Cause 8 — `AssertionError: an upload naming a key is stored as (algorithm, key is named, key is default, bucket key) = ('aws:kms', True, False, None)`, expected the bucket key `True`.

## Steps to Reproduce
1. Multipart-upload an object, then GetPart with a Range naming every byte of the part (cause 1), with two byte ranges and with an unparseable Range (cause 2), with a part number past the completed object (cause 3), on an upload completed with non-consecutive part numbers (cause 4), and on an upload created with StorageClass=INTELLIGENT_TIERING (cause 5).
2. ListMultipartUploads with KeyMarker plus an UploadIdMarker that was never issued (cause 6).
3. CopyObject a key onto itself with no headers, set a bucket default storage class, repeat the self-copy (cause 7).
4. PutBucketEncryption with aws:kms + BucketKeyEnabled=true, PutObject naming a second KMS key, then HeadObject and read x-amz-server-side-encryption-bucket-key-enabled (cause 8).
