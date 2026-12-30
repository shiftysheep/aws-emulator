Issue-Source: trace-sweep-divergence
Issue-Trace: s3-bucket-names-tags-listing-caps-and-abort-rules
Issue-Step: task#32
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-bucket-names-tags-listing-caps-and-abort-rules s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range s3-get-part-with-an-encryption-request-header-refused s3-sse-kms-objects-with-the-aws-managed-key s3-weak-etag-reads-and-versioned-not-modified s3-multipart-create-forms-part-digests-and-completion-orders s3-object-key-relative-path-segments s3-multipart-create-lowercase-checksum-values s3-two-broken-header-message-orders-continued
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|HeadObject|2xx->2xx|$headers.x-amz-meta-word
Issue-Key: s3|HeadObject|2xx->2xx|$headers.content-disposition
Issue-Key: s3|GetPart|2xx->2xx|$headers.x-amz-checksum-crc64nvme
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-server-side-encryption-aws-kms-key-id
Issue-Key: s3|HeadObject|3xx->4xx|$headers.etag
Issue-Key: s3|HeadObject|3xx->4xx|$headers.last-modified
Issue-Key: s3|HeadObject|3xx->4xx|$headers.x-amz-version-id
Issue-Key: s3|HeadObject|3xx->4xx|status
Issue-Key: s3|HeadObject|4xx->2xx|$headers.content-type
Issue-Key: s3|HeadObject|4xx->2xx|status
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.CommonPrefixes
Issue-Key: s3|CreateMultipartUpload|2xx->4xx|$headers.x-amz-checksum-algorithm
Issue-Key: s3|CreateMultipartUpload|2xx->4xx|$headers.x-amz-checksum-type
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 object read responses serialize wrong headers and stale object state

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
HeadObject

## Description
Object reads serialize stored header values with the wrong encoding, drop checksum headers, and report object state that does not match what was written. 8 causes.

Cause 1 of 8: a non-ASCII user-metadata value is returned RFC 2047 base64-encoded instead of quoted-printable.
  AWS: recorded behavior only. Recording: HeadObject returns x-amz-meta-<name> as an RFC 2047 encoded-word in the 'Q' (quoted-printable) form, i.e. '=?UTF-8?Q?<quoted-printable bytes>?=' - the charset and the 'Q' encoding token are fixed, the encoded text comes from the value stored on the object.
  Emulator: returns the 'B' (base64) form, '=?UTF-8?B?<base64>?='.
  Why: both decode to the same text, but a client comparing the raw header value against what it sent, or one that only handles the Q form, mis-reads the metadata.
  Fix: the user-metadata header serializer shared by HeadObject/GetObject.
  Traces: s3-bucket-names-tags-listing-caps-and-abort-rules#task#32 (3 affected steps)

Cause 2 of 8: Content-Disposition stored from ISO-8859-1 bytes is returned RFC 2047 encoded.
  AWS: recorded behavior only. Recording: HeadObject returns Content-Disposition verbatim as the stored value, e.g. 'attachment; filename="<name>"' with the non-ASCII characters passed through - AWS does not encoded-word the system metadata headers.
  Emulator: returns the whole header wrapped as '=?UTF-8?Q?...?=', with the '=' of filename= escaped as '=3D'.
  Why: a browser receiving that Content-Disposition saves the file under a literal encoded-word name.
  Fix: the system-metadata header serializer - do not RFC 2047 encode Content-Disposition.
  Traces: s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3

Cause 3 of 8: GetPart omits the part's checksum header.
  AWS: recorded behavior only for this response header. Recording: the 200 GetPart response carries x-amz-checksum-crc64nvme for a part uploaded with that algorithm.
  Emulator: omits the header.
  Why: a client verifying a part against its stored checksum has nothing to compare.
  Fix: the GetPart response serializer - emit the stored checksum header for the part.
  Traces: s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range#task#9 (2 affected steps)

Cause 4 of 8: HeadObject of an object encrypted with the AWS-managed KMS key is refused.
  AWS: recording: 200 with Last-Modified, ETag, Accept-Ranges 'bytes', the object's Content-Type, x-amz-server-side-encryption 'aws:kms' and x-amz-server-side-encryption-aws-kms-key-id naming the key the object was encrypted with.
  Emulator: 400 with an application/xml error body and none of those headers.
  Why: an object written under the default aws/s3 managed key cannot be read back at all.
  Fix: the AWS-managed-key branch of the HeadObject encryption handling.
  Traces: s3-sse-kms-objects-with-the-aws-managed-key#task#18

Cause 5 of 8: HeadObject with a weak-ETag If-None-Match on a versioned object answers 412 instead of 304.
  AWS: recorded behavior only for weak-comparison semantics. Recording: 304 Not Modified with Last-Modified, ETag and x-amz-version-id for the version read.
  Emulator: 412 PreconditionFailed, without those headers.
  Why: a conditional GET/HEAD cache revalidation turns into a hard failure instead of a cache hit.
  Fix: weak-comparison handling for If-None-Match in the conditional-request evaluation on the HeadObject path, and the 304 header set.
  Traces: s3-weak-etag-reads-and-versioned-not-modified#task#30

Cause 6 of 8: HeadObject answers 200 for a key AWS reports as absent.
  AWS: recording: 404 with Content-Type 'application/xml'.
  Emulator: 200 with Content-Type 'binary/octet-stream' - an object exists in emulator state that AWS does not have, i.e. a completion/abort in the preceding multipart sequence left the key behind.
  Why: the client sees an object that should not exist and will read stale bytes.
  Fix: the multipart completion/abort state transitions that leave the destination key present.
  Traces: s3-multipart-create-forms-part-digests-and-completion-orders#task#43

Cause 7 of 8: ListObjectsV2 after writes under keys containing relative path segments returns nothing.
  AWS: recording: KeyCount '2' with one Contents entry (Key, LastModified, ETag, ChecksumAlgorithm, ChecksumType, Size, StorageClass) and one CommonPrefixes entry for the delimiter-truncated prefix.
  Emulator: KeyCount '0', no Contents and no CommonPrefixes - keys containing '.' / '..' segments are normalised away on write or on list.
  Why: objects written under those keys are unreachable and absent from listings.
  Fix: object-key normalisation in the write path / the ListObjectsV2 prefix-and-delimiter grouping.
  Traces: s3-object-key-relative-path-segments#task#11

Cause 8 of 8: CreateMultipartUpload with lowercase x-amz-checksum-algorithm values is refused.
  AWS: recording: 200 with InitiateMultipartUploadResult (Bucket, Key, UploadId) and headers x-amz-server-side-encryption 'AES256', x-amz-checksum-algorithm 'CRC32' and x-amz-checksum-type 'FULL_OBJECT' - the algorithm token is matched case-insensitively and echoed back uppercase.
  Emulator: 400, with no result document and none of those headers.
  Why: a client that sends the algorithm in lowercase cannot start a multipart upload at all.
  Fix: case-insensitive parsing of the checksum-algorithm header in the CreateMultipartUpload validation, and the canonical uppercase echo in its serializer.
  Traces: s3-multipart-create-lowercase-checksum-values#task#4 (2 affected steps)

## Evidence
Replay clusters index 19,126,102,148,160,121,130,122 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

HeadObject, s3-bucket-names-tags-listing-caps-and-abort-rules#task#32: $headers.x-amz-meta-word expected '=?UTF-8?Q?caf=C3=A9?=', got '=?UTF-8?B?Y2Fmw6k=?='.
HeadObject, s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3: $headers.content-disposition expected 'attachment; filename="résumé.txt"', got '=?UTF-8?Q?attachment;_filename=3D"r=C3=A9sum=C3=A9.txt"?='.
GetPart, s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range#task#9: $headers.x-amz-checksum-crc64nvme missing.
HeadObject, s3-sse-kms-objects-with-the-aws-managed-key#task#18: status expected 200, got 400; last-modified/etag/accept-ranges/x-amz-server-side-encryption 'aws:kms'/x-amz-server-side-encryption-aws-kms-key-id missing; content-type 'application/xml' instead of the object's type.
HeadObject, s3-weak-etag-reads-and-versioned-not-modified#task#30: status expected 304, got 412; last-modified/etag/x-amz-version-id missing.
HeadObject, s3-multipart-create-forms-part-digests-and-completion-orders#task#43: status expected 404, got 200; content-type expected 'application/xml', got 'binary/octet-stream'.
ListObjectsV2, s3-object-key-relative-path-segments#task#11: KeyCount expected '2', got '0'; Contents and CommonPrefixes missing.
CreateMultipartUpload, s3-multipart-create-lowercase-checksum-values#task#4: status expected 200, got 400; InitiateMultipartUploadResult, x-amz-server-side-encryption, x-amz-checksum-algorithm and x-amz-checksum-type missing.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay s3-bucket-names-tags-listing-caps-and-abort-rules (task#32) and s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab (task#3) and compare the metadata/Content-Disposition response headers.
3. Replay s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range (task#9), s3-sse-kms-objects-with-the-aws-managed-key (task#18) and s3-weak-etag-reads-and-versioned-not-modified (task#30).
4. Replay s3-multipart-create-forms-part-digests-and-completion-orders (task#43), s3-object-key-relative-path-segments (task#11) and s3-multipart-create-lowercase-checksum-values (task#4).
