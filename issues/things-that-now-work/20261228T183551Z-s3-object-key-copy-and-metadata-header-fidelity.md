Issue-Source: trace-sweep-divergence
Issue-Trace: s3-object-key-relative-path-segments
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-object-key-relative-path-segments s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab s3-object-lock-date-forms-and-default-retention-values
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.CommonPrefixes
Issue-Key: s3|HeadObject|2xx->2xx|$headers.content-disposition
Issue-Key: s3|HeadObject|2xx->2xx|$headers.x-amz-object-lock-retain-until-date
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Related: 20261228T183551Z-s3-acl-and-object-ownership-enforcement-answers-wrong.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1fa44aa654b9ac5784e8670be9865fc2ef15cbfb

# s3 object key copy and metadata header fidelity diverge on reads

> _Note: this issue was identified against the code base at commit `1fa44aa654b9ac5784e8670be9865fc2ef15cbfb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
This bundle carries 4 causes in object key handling and object-metadata header fidelity: a copy whose source key contains relative path segments is not found, the listing that should show the copied object is consequently empty, a Content-Disposition value supplied as ISO-8859-1 bytes is served back RFC 2047-encoded, and an object-lock retain-until date is served with the wrong precision and value.

Cause 1 of 4: CopyObject with relative path segments in the copy source cannot find the source object.
AWS: Smithy: CopyObject, PUT /{Bucket}/{Key+}?x-id=CopyObject, required header x-amz-copy-source -> CopySource with pattern '^\\/?.+\\/.+$'; success 200 with the CopyObjectResult payload (LastModified, ETag, checksum members) and the x-amz-server-side-encryption response header. S3 object keys are opaque byte strings: '.' and '..' segments are ordinary characters in a key, not path navigation, so a copy source naming a key that literally contains such segments resolves to that stored key and succeeds.
Emulator: answers 404 with no CopyObjectResult and no x-amz-server-side-encryption header.
Why: a client copying any key that contains a dot or dot-dot segment — common in exported paths and archived trees — is told the source does not exist even though a GET of the same key succeeds. Hypothesis: the copy-source key is being path-normalized (collapsing './' and '../') before the state lookup, so the normalized key no longer matches the stored one.
Fix: the CopyObject handler's copy-source parsing — resolve the key against object state as an opaque string without path normalization.
Traces: s3-object-key-relative-path-segments#task#8.

Cause 2 of 4: ListObjectsV2 reports an empty bucket where the copied object and its common prefix should appear.
AWS: Smithy: ListObjectsV2 output <ListBucketResult> carries KeyCount, Contents (Key, LastModified, ETag, ChecksumAlgorithm, ChecksumType, Size, StorageClass) and CommonPrefixes when a delimiter is supplied. A listing reflects the keys actually stored, and a delimiter rolls the keys beneath it into a CommonPrefixes entry.
Emulator: returns KeyCount '0' with no Contents and no CommonPrefixes where the recording shows KeyCount '2' plus one Contents entry and one CommonPrefixes entry.
Why: the caller cannot see the object it just wrote, so any read-after-write or inventory walk over this bucket reports it as empty. This cause is downstream of Cause 1 in this fixture (the copy that would have created the key was refused), but it is a distinct replay step and must be re-run separately after Cause 1 is fixed — a listing can still under-report keys for its own reasons.
Fix: the ListObjectsV2 handler's key enumeration and delimiter/CommonPrefixes rollup, re-verified once the copy succeeds. The specific key names, ETag and size in the recording are fixture data; the requirement is that stored keys appear with a matching KeyCount and that the delimiter produces the corresponding CommonPrefixes entry.
Traces: s3-object-key-relative-path-segments#task#11.

Cause 3 of 4: a Content-Disposition stored from ISO-8859-1 bytes is served back RFC 2047 encoded-word encoded.
AWS: Smithy: HeadObject output ContentDisposition is bound to the Content-Disposition response header; CopyObject/PutObject accept it on the request. S3 stores the supplied header bytes and returns them on the read, so a value whose filename parameter contains non-ASCII characters comes back as the same characters — it is not re-encoded into an encoded-word form, and the whole header is not wrapped as one encoded word.
Emulator: returns '=?UTF-8?Q?attachment;_filename=3D"r=C3=A9sum=C3=A9.txt"?=' — the entire header value, including the 'attachment;' disposition type and the '=' of the parameter, wrapped in a single RFC 2047 encoded word with quoted-printable escaping.
Why: Content-Disposition is consumed by browsers and HTTP clients, which do not decode RFC 2047 encoded words in this header and certainly not across the disposition type. A download served through the emulator gets a literal '=?UTF-8?Q?...?=' filename instead of the intended name, and any client comparing the stored metadata to what it wrote sees a mismatch.
Fix: the HeadObject/GetObject response serializer's header encoding for object metadata — emit the stored Content-Disposition bytes as stored instead of running non-ASCII values through an encoded-word encoder.
Traces: s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3.

Cause 4 of 4: HeadObject serves an object-lock retain-until date with the wrong precision and the wrong value.
AWS: Smithy: HeadObject output ObjectLockRetainUntilDate -> header x-amz-object-lock-retain-until-date with timestampFormat 'date-time' (CopyObject binds the same member on the request the same way). S3 echoes the retain-until instant that was set on the object — including its sub-second component — in that date-time form; when the date comes from a bucket default retention rule it is the rule applied to the object's own creation instant.
Emulator: serves a value in a coarser form and at a different instant than the one the object carries ('2026-12-29T00:00:00Z' against a stored '2026-12-16T00:00:00.500Z'), i.e. it drops the sub-second component and recomputes rather than echoing the stored retention.
Why: a compliance client reads this header to learn when the object becomes deletable. A truncated or recomputed value means retention is reported as ending at the wrong instant, so governance/compliance checks and lifecycle tooling make deletion decisions against a date the object does not actually carry. The precision loss alone breaks any round-trip of a sub-second retain-until date.
Fix: the HeadObject response serializer and the object-lock retention state — persist and echo the retain-until instant at full date-time precision rather than re-deriving it from the bucket default. The particular dates above are fixture data; the requirement is that the served header reproduces the stored instant, sub-second component included.
Traces: s3-object-lock-date-forms-and-default-retention-values#task#10.

## Evidence
Cause 1 — CopyObject, fixture s3-object-key-relative-path-segments step task#8: status expected 200, got 404; $.CopyObjectResult missing (expected LastModified, ETag, ChecksumCRC32, ChecksumType 'FULL_OBJECT'); response header x-amz-server-side-encryption missing (expected 'AES256').

Cause 2 — ListObjectsV2, same fixture step task#11: status 200 both sides; $.ListBucketResult.KeyCount expected '2', got '0'; $.ListBucketResult.Contents missing (expected the copied key with its ETag, ChecksumAlgorithm CRC32, ChecksumType FULL_OBJECT, Size and StorageClass STANDARD); $.ListBucketResult.CommonPrefixes missing (expected one Prefix entry produced by the delimiter).

Cause 3 — HeadObject, fixture s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab step task#3: status 200 both sides; response header content-disposition expected 'attachment; filename="résumé.txt"', got '=?UTF-8?Q?attachment;_filename=3D"r=C3=A9sum=C3=A9.txt"?=' (the entire header value wrapped in one RFC 2047 encoded word).

Cause 4 — HeadObject, fixture s3-object-lock-date-forms-and-default-retention-values step task#10: status 200 both sides; response header x-amz-object-lock-retain-until-date shape_mismatch — expected a date-time carrying the object's stored sub-second retain-until instant ('2026-12-16T00:00:00.500Z' in this recording), got a whole-second value at a different instant ('2026-12-29T00:00:00Z').

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout.
2. Cause 1: fixture s3-object-key-relative-path-segments, step task#8 — CopyObject whose x-amz-copy-source names a stored key containing '.'/'..' segments; observe 404 instead of 200 + CopyObjectResult.
3. Cause 2: same fixture, step task#11 — ListObjectsV2 with a delimiter over that bucket; compare KeyCount, Contents and CommonPrefixes against the recording (re-run after Cause 1 is fixed).
4. Cause 3: fixture s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab, step task#3 — write an object whose Content-Disposition filename carries non-ASCII bytes, then HeadObject and read the content-disposition response header.
5. Cause 4: fixture s3-object-lock-date-forms-and-default-retention-values, step task#10 — set an object-lock retain-until date with a sub-second component (or let a bucket default retention apply), then HeadObject and read x-amz-object-lock-retain-until-date.
