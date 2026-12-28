Issue-Source: trace-sweep-divergence
Issue-Trace: s3-customer-key-multipart-parts-and-completion
Issue-Step: task#21
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-customer-key-multipart-parts-and-completion s3-sync-canned-acl-choices-on-enforced-bucket s3-object-key-relative-path-segments s3-directory-bucket-configuration-order-and-session-modes s3-directory-bucket-zone-and-configuration-elements s3-object-lock-date-forms-and-default-retention-values s3-object-lock-governance-retention-and-legal-hold-documents s3-get-object-if-match-star-old-unmodified-since
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|2xx->4xx|$headers.x-amz-mp-parts-count
Issue-Key: s3|GetObject|2xx->4xx|$headers.x-amz-server-side-encryption-customer-algorithm
Issue-Key: s3|GetObject|2xx->4xx|$headers.x-amz-server-side-encryption-customer-key-md5
Issue-Key: s3|GetObjectAcl|2xx->4xx|$.AccessControlPolicy
Issue-Key: s3|GetObjectAcl|2xx->4xx|status
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.CommonPrefixes
Issue-Key: s3|CreateBucket|2xx->4xx|$headers.location
Issue-Key: s3|CreateBucket|2xx->4xx|$headers.x-amz-bucket-arn
Issue-Key: s3|CreateBucket|2xx->4xx|status
Issue-Key: s3|ListDirectoryBuckets|2xx->2xx|$.ListAllMyDirectoryBucketsResult.Buckets.Bucket
Issue-Key: s3|HeadObject|2xx->2xx|$headers.x-amz-object-lock-retain-until-date
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-meta-note
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261215T215056Z-s3-listobjectsv2-a-completed-omics-read-set-export.md
Issue-Related: 20261221T043001Z-s3-getobject-ranged-reads-fail-instead-of-returning.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 4a0dc0883880b7057d1074c45df6c370f9fc6606

# s3 reads lose multipart, copy and directory-bucket state and mis-format headers (7 causes)

> _Note: this issue was identified against the code base at commit `4a0dc0883880b7057d1074c45df6c370f9fc6606`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Seven read paths disagree with AWS about the state a prior write created, the scope of what a listing returns, or the on-wire format of a response header. Four are state losses — an object or ACL that exists is reported absent, a write is not visible to a listing, a create is refused outright; three are shape/scope defects in a successful response.

Cause 1 of 7: a completed SSE-C multipart object is not readable — GetObject answers 404 NoSuchKey.
  AWS: after CompleteMultipartUpload succeeds, a ranged GetObject on that key returns HTTP 206 with the object's bytes, `accept-ranges: bytes`, a `content-range` of the form `bytes <first>-<last>/<total>`, `etag`, `last-modified`, `content-type: binary/octet-stream`, the SSE-C echo headers `x-amz-server-side-encryption-customer-algorithm: AES256` and `x-amz-server-side-encryption-customer-key-md5` (the base64 MD5 supplied on the request), and `x-amz-mp-parts-count` carrying the number of parts the object was assembled from.
  Emulator: HTTP 404 with `<Code>NoSuchKey</Code>` / "The specified key does not exist." and `content-type: application/xml` — the object the multipart upload just completed is not in state at all for an SSE-C read.
  Why: a client that uploads with SSE-C multipart cannot read back what it wrote; the object is effectively lost.
  Fix: the multipart completion path's state write (or the SSE-C read path's key lookup) in the object store.
  Traces: s3-customer-key-multipart-parts-and-completion#task#21.

Cause 2 of 7: GetObjectAcl answers 404 for an object that exists on an ownership-enforced bucket.
  AWS: GetObjectAcl returns HTTP 200 with an `<AccessControlPolicy>` carrying `<Owner><ID>` (the bucket owner's canonical user id, a value from the account) and an `<AccessControlList>` with a single `<Grant>` giving that same owner `FULL_CONTROL`.
  Emulator: HTTP 404 — no AccessControlPolicy at all.
  Why: a client reading an object's ACL after a canned-ACL write is told the object does not exist, contradicting the successful write that preceded it in the same session.
  Fix: GetObjectAcl's handler/state lookup — synthesise the owner-FULL_CONTROL policy for objects on ownership-enforced buckets rather than 404ing.
  Traces: s3-sync-canned-acl-choices-on-enforced-bucket#task#12.

Cause 3 of 7: objects written under keys containing relative path segments are invisible to ListObjectsV2.
  AWS: a key containing `.` or `..` segments is stored literally; a subsequent delimiter-ed ListObjectsV2 reports them — KeyCount counts both the top-level key and the rolled-up prefix, with `<Contents>` for the object and `<CommonPrefixes><Prefix>` for the rolled-up directory.
  Emulator: `<KeyCount>0</KeyCount>` with no `<Contents>` and no `<CommonPrefixes>` — the listing is empty although the writes succeeded.
  Why: a client that writes keys with dot segments (common when keys are built from file paths) sees an empty bucket and concludes its uploads failed.
  Fix: the object store's key normalisation on write, or ListObjectsV2's prefix/delimiter matching, so the stored key and the listed key agree.
  Traces: s3-object-key-relative-path-segments#task#11.

Cause 4 of 7: CreateBucket refuses a valid directory-bucket create.
  AWS: a directory-bucket CreateBucket (an `--x-s3`-suffixed name with a CreateBucketConfiguration naming its availability zone) returns HTTP 200 with `x-amz-bucket-arn` (Smithy: CreateBucket.BucketArn -> header x-amz-bucket-arn, pattern `^arn:[^:]+:(s3|s3express):`) and a `Location` header holding the bucket's s3express endpoint URL.
  Emulator: HTTP 400, with neither header — the create is rejected. The fixture differs from the passing ones only in the ORDER of the elements inside CreateBucketConfiguration, so the parser appears order-sensitive where the schema is not.
  Why: no directory-bucket work is possible at all for a client whose SDK serialises the configuration elements in this order.
  Fix: CreateBucket's CreateBucketConfiguration parsing (element order independence) for directory buckets.
  Traces: s3-directory-bucket-configuration-order-and-session-modes#task#6.

Cause 5 of 7: ListDirectoryBuckets returns buckets outside the requested scope.
  AWS: ListDirectoryBuckets (Smithy: ListDirectoryBucketsOutput, xmlName ListAllMyDirectoryBucketsResult, Buckets -> list of Bucket with xmlName Bucket) returns only the buckets in scope for the request — in the recording, the single bucket the caller asked about, each with Name, CreationDate and BucketArn.
  Emulator: returns the whole set of directory buckets in state (two `<Bucket>` elements where one is expected), ignoring the request's scoping.
  Why: a client enumerating its directory buckets sees buckets from outside the scope it asked for, so any count or set assertion over the listing is wrong.
  Fix: ListDirectoryBuckets' handler — apply the request's scope/continuation filtering before serialising Buckets.
  Traces: s3-directory-bucket-zone-and-configuration-elements#task#14.

Cause 6 of 7: the x-amz-object-lock-retain-until-date header is serialised with millisecond precision.
  AWS: ObjectLockRetainUntilDate is modelled as a `date-time` timestamp (Smithy: ObjectLockRetainUntilDate, timestampFormat date-time), so HeadObject/GetObject emit `x-amz-object-lock-retain-until-date` in RFC3339 seconds precision — `YYYY-MM-DDThh:mm:ssZ`, with no fractional-seconds component.
  Emulator: emits `YYYY-MM-DDThh:mm:ss.000Z`, i.e. it appends a milliseconds field the modelled format does not have. (The date value itself varies per run and is not the requirement here — the FORMAT is.)
  Why: clients and tools that compare or parse the retain-until-date against a canonical RFC3339 seconds string mismatch on every locked object.
  Fix: the HeadObject/GetObject header serializer for date-time timestamps.
  Traces: s3-object-lock-date-forms-and-default-retention-values#task#8, #task#9, #task#14, s3-object-lock-governance-retention-and-legal-hold-documents#task#44, #task#45.

Cause 7 of 7: user-metadata header bytes are re-decoded instead of being echoed back as stored.
  AWS: S3 stores `x-amz-meta-*` header values as the bytes it received and returns those bytes unchanged. When a caller sends an RFC2047-encoded-word value whose encoded bytes are themselves a UTF-8 encoding of UTF-8 text, GetObject echoes the original encoded-word verbatim; the double encoding is preserved because S3 does not interpret the value.
  Emulator: returns a value with one layer of that encoding collapsed — the metadata round-trip is lossy, so bytes come back differing from the bytes written.
  Why: user metadata is an opaque byte channel; a client storing encoded or binary-ish metadata cannot round-trip it, and any integrity check over the metadata value fails.
  Fix: the PutObject/GetObject user-metadata path — store and echo `x-amz-meta-*` values as opaque bytes rather than decoding and re-encoding them.
  Traces: s3-get-object-if-match-star-old-unmodified-since#task#5.

Related open issues that do NOT cover these: "S3 GetObject ranged reads fail instead of returning 206", "s3 copy and list responses report wrong ETags, part markers and statuses", "s3 ListObjectsV2 reports CRC64NVME and the wrong template object key" and "S3 ACL, copy and header responses omit or reorder values AWS returns" are open and adjacent, but the replay report marks all seven clusters above as owned by none of them.

## Evidence
Replay of trace set simparity-wire-aws-v1, expected (recorded AWS) vs actual:

1. GetObject (s3-customer-key-multipart-parts-and-completion#task#21): expected 206 with a body, accept-ranges 'bytes', content-range 'bytes 0-3/4', last-modified, etag, content-type 'binary/octet-stream', x-amz-server-side-encryption-customer-algorithm 'AES256', x-amz-server-side-encryption-customer-key-md5, x-amz-mp-parts-count '1'; actual 404 with {'Error': {'Code': 'NoSuchKey', 'Message': 'The specified key does not exist.', 'Key': 'mp.bin'}} and content-type 'application/xml'.
2. GetObjectAcl (s3-sync-canned-acl-choices-on-enforced-bucket#task#12): expected 200 with AccessControlPolicy {Owner.ID, AccessControlList.Grant{Grantee.ID, Permission FULL_CONTROL}}; actual 404, $.AccessControlPolicy missing.
3. ListObjectsV2 (s3-object-key-relative-path-segments#task#11): expected KeyCount '2' with Contents (Key 'copied.wmv', ETag, ChecksumAlgorithm CRC32, ChecksumType FULL_OBJECT, Size '8', StorageClass STANDARD) and CommonPrefixes {Prefix 'videos/'}; actual KeyCount '0', Contents missing, CommonPrefixes missing.
4. CreateBucket (s3-directory-bucket-configuration-order-and-session-modes#task#6): expected 200 with x-amz-bucket-arn 'arn:aws:s3express:...:bucket/<name>--usw2-az1--x-s3' and location 'https://<name>--usw2-az1--x-s3.s3express-usw2-az1.us-west-2.amazonaws.com/'; actual 400 with neither header.
5. ListDirectoryBuckets (s3-directory-bucket-zone-and-configuration-elements#task#14), 200->200: expected ListAllMyDirectoryBucketsResult.Buckets.Bucket to be the one in-scope bucket; actual a list of two buckets (the '...-dza-...' bucket plus an out-of-scope '...-dzd-...' bucket).
6. HeadObject (s3-object-lock-date-forms-and-default-retention-values#task#8, 5 steps), 200->200: x-amz-object-lock-retain-until-date shape_mismatch — expected the RFC3339 seconds form '<YYYY-MM-DDThh:mm:ss>Z' (recording: '2026-12-16T00:00:00Z'), actual carries a milliseconds field '<...>.000Z' (recording: '2026-12-25T00:00:00.000Z'). The differing instant is per-run; the extra '.000' is the defect.
7. GetObject (s3-get-object-if-match-star-old-unmodified-since#task#5), 200->200: x-amz-meta-note expected '=?UTF-8?Q?caf=C3=83=C2=A9?=' (the bytes as written), actual '=?UTF-8?Q?caf=C3=A9?=' (one encoding layer collapsed).

Model citations: Smithy CreateBucket.BucketArn (header x-amz-bucket-arn, pattern ^arn:[^:]+:(s3|s3express):) and CreateBucket.Location (header Location); ListDirectoryBucketsOutput (xmlName ListAllMyDirectoryBucketsResult; Buckets -> Buckets list whose member has xmlName Bucket); ObjectLockRetainUntilDate (timestamp, timestampFormat date-time); GetPart/GetObject streaming payload and x-amz-mp-parts-count.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Replay fixture s3-customer-key-multipart-parts-and-completion and inspect step task#21: a ranged GetObject of the key just completed by an SSE-C multipart upload returns 404 NoSuchKey instead of 206 with the SSE-C echo headers and x-amz-mp-parts-count.
4. Repeat per cause: s3-sync-canned-acl-choices-on-enforced-bucket#task#12 (GetObjectAcl 404 for an existing object), s3-object-key-relative-path-segments#task#11 (ListObjectsV2 KeyCount 0 after successful writes), s3-directory-bucket-configuration-order-and-session-modes#task#6 (directory-bucket CreateBucket refused 400), s3-directory-bucket-zone-and-configuration-elements#task#14 (ListDirectoryBuckets returns an out-of-scope bucket), s3-object-lock-date-forms-and-default-retention-values#task#8 (HeadObject retain-until-date carries '.000'), s3-get-object-if-match-star-old-unmodified-since#task#5 (x-amz-meta-note round-trip is lossy).
5. Compare each response against the recorded AWS response in the fixture.
