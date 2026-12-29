Issue-Source: trace-sweep-divergence
Issue-Trace: s3-acl-grant-sets-and-documents
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-acl-grant-sets-and-documents s3-object-acls s3-copy-source-conditions-2 s3-copy-source-conditions-directives-and-part-ranges s3-object-key-relative-path-segments s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CreateMultipartUpload|4xx->2xx|$.Error
Issue-Key: s3|CreateMultipartUpload|4xx->2xx|status
Issue-Key: s3|GetObjectAcl|2xx->2xx|$.AccessControlPolicy.AccessControlList.Grant[*].Permission
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.Condition
Issue-Key: s3|CopyObject|2xx->2xx|$headers.x-amz-copy-source-version-id
Issue-Key: s3|CopyObject|2xx->4xx|$.CopyObjectResult
Issue-Key: s3|CopyObject|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|CopyObject|2xx->4xx|status
Issue-Key: s3|HeadObject|2xx->2xx|$headers.content-disposition
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1d1eac792140fb0632e51a7df1e5bb74b4a79afe

# S3 ACL, copy and header responses omit or reorder values AWS returns

> _Note: this issue was identified against the code base at commit `1d1eac792140fb0632e51a7df1e5bb74b4a79afe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMultipartUpload

## Description
Six net-new causes on the s3 object path: an ACL-bearing request a bucket with ACLs disabled must refuse is accepted, a returned ACL's grants come back in the wrong order, copy-source precondition reporting names the wrong condition, a modeled copy response header is dropped, a copy whose key carries relative path segments 404s, and a response header value is re-encoded. Related open issues do not cover these and none carries the replay keys below: 's3 copy and list responses report wrong ETags, part markers and statuses' (20261220T194417Z-s3-copy-and-list-responses-report-wrong-etags.md), 's3 object write and copy refusals run request checks in the wrong order' (20261220T015424Z-s3-object-write-and-copy-refusals-run-request.md), 's3 PutObject stores an RFC 2047 encoded-word user-metadata value verbatim' (20261222T045240Z-s3-putobject-stores-an-rfc-2047-encoded-word.md — that one is about stored user metadata, cause 6 here is about a response header the emulator itself encodes).

Cause 1 of 6: CreateMultipartUpload carrying ACL grants against a bucket whose ownership setting disables ACLs is accepted. (fixture s3-acl-grant-sets-and-documents, step task#17)
AWS: recorded behavior only — the model binds ACL/x-amz-acl and the x-amz-grant-* headers on the multipart-initiate input and declares no errors; the recording shows S3 refusing the request with HTTP 400, Error.Code 'AccessControlListNotSupported' and the fixed message 'The bucket does not allow ACLs' (no request-derived parts).
Emulator: HTTP 200 with a normal initiate result and no error at all.
Why: the bucket's 'ACLs disabled' (BucketOwnerEnforced) guarantee is silently broken — a client that relies on S3 to reject ACL-bearing writes gets an upload that appears to carry grants, and an application testing the refusal path sees success where production fails.
Fix: the CreateMultipartUpload handler's ACL/ownership precondition — the ACL-disabled check applied to PutObject must also gate multipart initiation.
Traces: s3-acl-grant-sets-and-documents#task#17.

Cause 2 of 6: GetObjectAcl returns the object's grants in a different order than AWS. (fixture s3-acl-grant-sets-and-documents, step task#31)
AWS: Smithy: GetObjectAcl output Grants (xmlName AccessControlList) is a @list, and a list's wire order is significant; the recording shows S3 returning the grants in the order the ACL was established, with the READ grant ahead of the FULL_CONTROL grant.
Emulator: returns the same grants transposed — Grant[0].Permission 'FULL_CONTROL' and Grant[1].Permission 'READ'.
Why: clients and ACL-diffing tools compare the serialized grant list positionally (and SDK round-trips re-Put what they read), so a reordered list reads as a changed ACL and produces spurious drift/idempotency failures.
Fix: the object-ACL state and GetObjectAcl serializer — preserve grant order as established rather than emitting owner/full-control grants first.
Traces: s3-acl-grant-sets-and-documents#task#31 (cluster also covers s3-object-acls#task#11).

Cause 3 of 6: UploadPartCopy names the wrong copy-source precondition in its 412 body. (fixture s3-copy-source-conditions-2, step task#17)
AWS: recorded behavior only — the model binds CopySourceIfMatch/IfNoneMatch/IfModifiedSince/IfUnmodifiedSince as x-amz-copy-source-if-* headers; when several copy-source preconditions are supplied, the recording shows S3's 412 Error.Condition naming 'x-amz-copy-source-If-Unmodified-Since'. Error.Condition's value is the name of the header whose condition S3 actually evaluated as failing, taken from the request.
Emulator: HTTP 412 with Error.Condition 'x-amz-copy-source-If-None-Match'.
Why: Condition is the only machine-readable hint about which precondition lost; naming the wrong header sends a client to re-read the wrong metadata (ETag instead of Last-Modified) and makes conditional-copy retry loops incorrect.
Fix: the UploadPartCopy copy-source precondition evaluation — the precedence between the match and time-based copy-source conditions, and the Condition member it reports.
Traces: s3-copy-source-conditions-2#task#17.

Cause 4 of 6: CopyObject omits the x-amz-copy-source-version-id response header. (fixture s3-copy-source-conditions-directives-and-part-ranges, step task#10)
AWS: Smithy: CopyObject output member CopySourceVersionId is bound to the response header x-amz-copy-source-version-id. The recording shows S3 always emitting it on a successful copy, with the literal value 'null' when the source object has no version (the string 'null' is S3's fixed spelling for an unversioned source, not a per-run value).
Emulator: the header is absent from the 200 response.
Why: a client that records which source version it copied gets no value; SDK fields bound to that header come back unset, so copy provenance and versioned-source assertions silently degrade.
Fix: the CopyObject response serializer — always bind CopySourceVersionId, using 'null' for an unversioned source.
Traces: s3-copy-source-conditions-directives-and-part-ranges#task#10.

Cause 5 of 6: CopyObject fails with 404 when the key path carries relative path segments. (fixture s3-object-key-relative-path-segments, step task#8)
AWS: recorded behavior only — the model binds Key as @httpLabel on /{Bucket}/{Key+} and CopySource as the x-amz-copy-source header with pattern ^\/?.+\/.+$; the recording shows S3 resolving the request path's relative ('.'/'..') segments before key lookup, so the copy succeeds with HTTP 200, a CopyObjectResult body (LastModified, ETag, ChecksumCRC32, ChecksumType FULL_OBJECT) and the x-amz-server-side-encryption: AES256 header.
Emulator: HTTP 404 with no CopyObjectResult and no x-amz-server-side-encryption header.
Why: an object that was written and is readable under the same path spelling cannot be copied, so any client whose key construction yields dot segments (path joins, prefix concatenation) breaks on copy only — an inconsistency between the write path and the copy path.
Fix: the request path/key normalization shared by the object handlers, so CopyObject resolves relative segments the same way the write path does.
Traces: s3-object-key-relative-path-segments#task#8.

Cause 6 of 6: HeadObject re-encodes Content-Disposition as an RFC 2047 encoded word. (fixture s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab, step task#3)
AWS: Smithy: ContentDisposition is bound to the Content-Disposition header on both the write and the HeadObject/GetObject response; S3 stores and returns the header value byte-for-byte as supplied, so the recording returns the non-ASCII disposition exactly as it was written (e.g. a filename parameter containing non-ASCII characters is echoed as those characters).
Emulator: returns the value wrapped as an RFC 2047 encoded word, '=?UTF-8?Q?...?=', with the whole header (including the 'attachment;' token and the '=' of filename=) quoted-printable encoded.
Why: the encoded word is not a valid Content-Disposition value — a browser or SDK parsing it gets a filename of literal '=?UTF-8?Q?...?=' and the disposition type itself is swallowed into the encoded word, so downloads are misnamed and the attachment/inline distinction is lost.
Fix: the object-metadata response serializer — echo stored header values verbatim instead of MIME-encoding non-ASCII bytes.
Traces: s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3.

## Evidence
Replayed against trace set simparity-wire-aws-v1 (809 fixtures, 13527 steps, 95.1% pass). Six net-new divergence clusters, service=s3:

1. CreateMultipartUpload — s3-acl-grant-sets-and-documents#task#17, status expected 400, got 200: $.Error missing (expected Code 'AccessControlListNotSupported', Message 'The bucket does not allow ACLs'), got None.
2. GetObjectAcl — s3-acl-grant-sets-and-documents#task#31 (cluster also s3-object-acls#task#11), status 200->200: $.AccessControlPolicy.AccessControlList.Grant[0].Permission expected 'READ', got 'FULL_CONTROL'; Grant[1].Permission expected 'FULL_CONTROL', got 'READ'.
3. UploadPartCopy — s3-copy-source-conditions-2#task#17, status 412->412: $.Error.Condition expected 'x-amz-copy-source-If-Unmodified-Since', got 'x-amz-copy-source-If-None-Match'.
4. CopyObject — s3-copy-source-conditions-directives-and-part-ranges#task#10, status 200->200: $headers.x-amz-copy-source-version-id missing (expected 'null', got None).
5. CopyObject — s3-object-key-relative-path-segments#task#8, status expected 200, got 404: $.CopyObjectResult missing (expected LastModified/ETag/ChecksumCRC32/ChecksumType FULL_OBJECT); $headers.x-amz-server-side-encryption missing (expected 'AES256').
6. HeadObject — s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3, status 200->200: $headers.content-disposition expected the raw value 'attachment; filename="<non-ASCII name>"', got '=?UTF-8?Q?attachment;_filename=3D"r=C3=A9sum=C3=A9.txt"?=' — the whole header MIME-encoded.

The concrete bucket names, ETags, checksums and timestamps in the recordings are environment values; the statuses, the error code and fixed message, the grant ordering, the presence of x-amz-copy-source-version-id and x-amz-server-side-encryption, and the verbatim header echo are the requirements.

## Steps to Reproduce
1. git clone the repo and boot the emulator from this checkout.
2. Replay trace set simparity-wire-aws-v1.
3. Inspect the representative step s3-acl-grant-sets-and-documents#task#17 (CreateMultipartUpload against an ACL-disabled bucket) and the five further bindings in trace_ids: s3-acl-grant-sets-and-documents#task#31, s3-copy-source-conditions-2#task#17, s3-copy-source-conditions-directives-and-part-ranges#task#10, s3-object-key-relative-path-segments#task#8, s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3.
4. Each step compares the recorded S3 response with the emulator's; all six diverge in status, grant order or a response header. All six must pass before this issue is closed.
