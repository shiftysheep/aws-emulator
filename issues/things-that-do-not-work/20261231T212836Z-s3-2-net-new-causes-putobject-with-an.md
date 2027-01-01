Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.ownership-controls-lowercase-value-rejected-and-object-writer-acls-still-accepted s3.object-metadata-unicode-value-round-trip
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.ownership-controls-lowercase-value-rejected-and-object-writer-acls-still-accepted|_err#17|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: s3.object-metadata-unicode-value-round-trip|run#11|AssertionError|assert head["Metadata"]["nonascii"] == encoded_value, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 5b3f3c3268bc68ff6b2f661fcfe51a370bdef907

# s3: 2 net-new causes — PutObject with an ACL grant is accepted on a BucketOwnerEnforced bucket, and a user-metadata value is re-encoded instead of round-tripping byte-identical

> _Note: this issue was identified against the code base at commit `5b3f3c3268bc68ff6b2f661fcfe51a370bdef907`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
This bundle carries 2 net-new root causes in the S3 object-write path. Both were replayed by the behavioral suite against the emulator built from this checkout; neither is marked ALREADY FILED or OWNED by an open issue.

Cause 1 of 2: PutObject carrying an ACL grant header is accepted (200) on a bucket whose Object Ownership is BucketOwnerEnforced, instead of being refused.
AWS: Smithy: PutObject, PUT /{Bucket}/{Key+}?x-id=PutObject, success code 200; its ACL inputs are ACL -> header x-amz-acl and the explicit grant headers GrantFullControl -> x-amz-grant-full-control, GrantRead -> x-amz-grant-read, GrantReadACP -> x-amz-grant-read-acp, GrantWriteACP -> x-amz-grant-write-acp. The ObjectOwnership enum (BucketOwnerPreferred | ObjectWriter | BucketOwnerEnforced) documents that under BucketOwnerEnforced access control lists are disabled and no longer affect permissions, and that the bucket only accepts requests that do not specify an ACL. Recorded behavior: such a PutObject is refused with HTTP 400, Error.Code 'AccessControlListNotSupported' and Error.Message 'The bucket does not allow ACLs'. That message is entirely fixed text — it carries no request- or state-derived part — and the refused upload stores nothing, so a following HeadObject on the key answers 404.
Emulator: answers HTTP 200 and stores the object. The replayed response carried ETag, ChecksumCRC32, ChecksumType FULL_OBJECT and ServerSideEncryption AES256 — i.e. an ordinary successful write — where AWS raises AccessControlListNotSupported. (The same check shows the emulator does get the neighbouring cases right: lowercase 'bucketownerenforced' in PutBucketOwnershipControls is refused MalformedXML, and a GrantRead upload under ObjectWriter is accepted and reads back a single READ grant; only the enforced-ownership refusal is missing.)
Why: a client that uses the refusal to discover that a bucket has ACLs disabled — the standard migration path of 'try the ACL'd write, catch AccessControlListNotSupported, fall back to a bucket policy' — never sees it, so it keeps writing objects with grants it believes were applied. Worse, the object exists with an ACL the emulator pretends to honour, so an uploader and an auditor disagree about who can read the key: on real AWS that object would not exist at all.
Fix: the PutObject handler's ownership/ACL gate (the same gate that already governs PutBucketAcl under BucketOwnerEnforced) — when the target bucket's ObjectOwnership is BucketOwnerEnforced, a request carrying x-amz-acl or any x-amz-grant-* header must be refused 400 AccessControlListNotSupported with the fixed message, before any object state is written. Related open issue 20261228T183551Z-s3-acl-and-object-ownership-enforcement-answers-wrong.md covers PutBucketAcl, CopyObject and GetObjectAcl under BucketOwnerEnforced but does NOT cover PutObject's grant headers, so this cause is net-new.
Traces: s3.ownership-controls-lowercase-value-rejected-and-object-writer-acls-still-accepted.

Cause 2 of 2: a user-metadata value is rewritten by the emulator instead of being returned byte-identical.
AWS: Smithy: PutObject input member Metadata is an httpPrefixHeaders map bound to the 'x-amz-meta-' header prefix, and HeadObject/GetObject return the same map from the same prefix. S3 treats a metadata value as an opaque ASCII header value: whatever ASCII bytes the caller signed and sent come back unchanged, which is exactly why callers carry non-ASCII text as an RFC 2047 encoded-word. Recorded behavior: a value of the form '=?UTF-8?B?<base64 of the UTF-8 text>?=' is stored and served back character-for-character by both HeadObject and GetObject, and decoding it yields the original text.
Emulator: serves a different string. For a value sent as the base64 ('B') encoded-word the emulator returned the quoted-printable ('Q') form of the same text — i.e. it decoded the encoded-word and re-encoded it in another RFC 2047 encoding. The fixed parts of the divergence are the encoding letter ('B' -> 'Q') and the re-encoded payload; the text itself is the caller's value from the request.
Why: metadata is a byte channel. A client that round-trips its own encoded-word — or that compares the stored value with the one it sent, or signs/checksums it — sees a value it never wrote, and a decoder written for the 'B' form it chose fails outright. Any value that merely LOOKS like an encoded-word (a literal string a user stored) is silently corrupted the same way.
Fix: the PutObject metadata state and the HeadObject/GetObject metadata serializers — x-amz-meta-* values must be stored and emitted as the opaque bytes received, with no RFC 2047 decode/re-encode step in the write or read path.
Traces: s3.object-metadata-unicode-value-round-trip.

## Evidence
Cause 1 — check s3.ownership-controls-lowercase-value-rejected-and-object-writer-acls-still-accepted: after PutBucketOwnershipControls set ObjectOwnership to 'BucketOwnerEnforced' (and GetBucketOwnershipControls read it back as BucketOwnerEnforced), PutObject(Bucket=<bucket>, Key='c.txt', Body=b'charlie', GrantRead='id=<bucket owner canonical id>') was expected to be refused ('AccessControlListNotSupported', 'The bucket does not allow ACLs') with the key left absent (HeadObject -> 404). The emulator answered HTTP 200 with {'ETag': '"bf779e0933a882808585d19455cd7937"', 'ChecksumCRC32': ..., 'ChecksumType': 'FULL_OBJECT', 'ServerSideEncryption': 'AES256'} — the harness reported: "the call was expected to be refused but returned {...'HTTPStatusCode': 200...}". (The ETag/request-id/date values above are one run's values, not requirements; the requirement is status 400 with that code and that fixed message.)

Cause 2 — check s3.object-metadata-unicode-value-round-trip: PutObject with Metadata={'nonascii': '=?UTF-8?B?w4RNw4Raw5XDkSBTMyDml6XmnKzoqp4=?=', 'ascii': 'PLAIN-ASCII-VALUE'}, then HeadObject. Expected Metadata['nonascii'] identical to the value sent; got '=?UTF-8?Q?=C3=84M=C3=84Z=C3=95=C3=91_S3_=E6=97=A5=E6=9C=AC=E8=AA=9E?='. Assertion: "expected the RFC-2047 encoded-word to survive byte-identical, sent '=?UTF-8?B?...?=', got '=?UTF-8?Q?...?='". The 'ascii' value round-tripped correctly, so only values the emulator judges re-encodable are affected.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1: run check s3.ownership-controls-lowercase-value-rejected-and-object-writer-acls-still-accepted. Manually: CreateBucket with ObjectOwnership='ObjectWriter'; PutBucketOwnershipControls with Rules=[{ObjectOwnership: 'BucketOwnerEnforced'}]; poll GetBucketOwnershipControls until it reads BucketOwnerEnforced; then PutObject(Key='c.txt', Body='charlie', GrantRead='id=<owner canonical id>'). Expect 400 AccessControlListNotSupported / 'The bucket does not allow ACLs' and HeadObject('c.txt') -> 404; observe 200 and a stored object instead.
3. Cause 2: run check s3.object-metadata-unicode-value-round-trip. Manually: PutObject with Metadata={'nonascii': '=?UTF-8?B?' + base64(utf8 text) + '?='}; then HeadObject and GetObject and compare the returned value byte-for-byte with the value sent. Observe the '=?UTF-8?Q?...?=' rewrite.
