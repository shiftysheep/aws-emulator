Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part|run#17|AssertionError|assert _checksums(full) == {"ChecksumCRC32C": expected}, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: db54bb5d10200bec2fa98ae560bdaffc8387ba7d

# s3: GetPart with ChecksumMode ENABLED returns a ChecksumCRC64NVME the part was never uploaded with, alongside its stored CRC32C

> _Note: this issue was identified against the code base at commit `db54bb5d10200bec2fa98ae560bdaffc8387ba7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPart

## Description
Cause 1 of 1: for a part uploaded under ChecksumAlgorithm CRC32C, GetPart with ChecksumMode=ENABLED returns both x-amz-checksum-crc32c and x-amz-checksum-crc64nvme; AWS returns only the checksum the part actually carries. Failing check: s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part.

AWS:      Smithy (s3 2006-03-01) GetPart (GET /{Bucket}/{Key+}?part, input ChecksumMode on header x-amz-checksum-mode) models every checksum member as an optional response header — ChecksumCRC32 (x-amz-checksum-crc32), ChecksumCRC32C (x-amz-checksum-crc32c), ChecksumCRC64NVME (x-amz-checksum-crc64nvme), ChecksumSHA1/SHA256/SHA512/MD5/XXHASH* — and carries @httpChecksum{requestValidationModeMember: ChecksumMode, responseAlgorithms: [...]}, i.e. the response names the algorithm the stored part was checksummed with, not every algorithm the service can compute. The part here was created by CreateMultipartUpload/UploadPart with ChecksumAlgorithm=CRC32C and completed with that part's ChecksumCRC32C, so exactly one checksum member — ChecksumCRC32C — is present on a read that covers the whole part, and none at all on a read covering only some of the part's bytes.
Emulator: the whole-part read returns two checksum members, the stored CRC32C and an additional ChecksumCRC64NVME the upload never declared: `the whole-part read reported checksums {'ChecksumCRC32C': 'ECJhmQ==', 'ChecksumCRC64NVME': 'URQO5zt7n1I='}, expected CRC32C 'ECJhmQ=='` (the CRC32C value is the check's own computation over the part bytes; the base64 digests themselves are per-object values, the defect is the presence of the second member).
Why:      a client that reads back a part to verify integrity cannot tell which algorithm the object was actually stored with. SDKs and tools that select a validation algorithm from the checksum headers present in the response (the x-amz-checksum-* set drives the SDK's response checksum validation) will validate against an algorithm the uploader never used, and any code asserting the object's declared ChecksumAlgorithm against the headers read back sees a second, unasked-for digest.
Fix:      the GetPart response serializer / the part checksum state it reads in the s3 crate — emit only the checksum member(s) the part was stored with (the algorithm named by UploadPart/CreateMultipartUpload) and omit the rest, including CRC64NVME, instead of computing and attaching a default whole-object algorithm.
Traces:   s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part.

## Evidence
Check s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part [mismatch]:
  File "check_s3_get_part_checksum_returned_only_when_the_range_covers_the_whole_part.py", line 84, in run
    assert _checksums(full) == {"ChecksumCRC32C": expected}
  AssertionError: the whole-part read reported checksums {'ChecksumCRC32C': 'ECJhmQ==', 'ChecksumCRC64NVME': 'URQO5zt7n1I='}, expected CRC32C 'ECJhmQ=='

Expected: GetPart(Bucket, Key, UploadId, PartNumber=1, ChecksumMode='ENABLED') on a part uploaded with ChecksumAlgorithm='CRC32C' returns exactly one checksum member, ChecksumCRC32C, equal to the base64 big-endian CRC32C of the part's bytes; a Range covering only part of the part returns no checksum member at all; a Range naming every byte of the part (or a suffix wider than the part) returns the same single ChecksumCRC32C.
Actual:   the whole-part read returns ChecksumCRC32C plus an extra ChecksumCRC64NVME that the upload never declared.

## Steps to Reproduce
1. CreateBucket, then CreateMultipartUpload(Bucket, Key, ChecksumAlgorithm='CRC32C').
2. UploadPart(Bucket, Key, UploadId, PartNumber=1, Body=<bytes>, ChecksumAlgorithm='CRC32C') and note the returned ChecksumCRC32C.
3. CompleteMultipartUpload with MultipartUpload={'Parts': [{'PartNumber': 1, 'ETag': <etag>, 'ChecksumCRC32C': <value>}]}.
4. GetPart(Bucket, Key, UploadId, PartNumber=1, ChecksumMode='ENABLED') and inspect the x-amz-checksum-* response headers. AWS returns only x-amz-checksum-crc32c; the emulator also returns x-amz-checksum-crc64nvme.
5. Repeat with Range='bytes=0-29' (no checksum header expected), Range='bytes=0-<last>' and Range='bytes=-<len+64>' (only x-amz-checksum-crc32c expected).
