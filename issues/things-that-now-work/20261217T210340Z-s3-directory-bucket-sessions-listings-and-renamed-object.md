Issue-Source: trace-sweep-divergence
Issue-Trace: s3-directory-bucket-configuration-order-and-session-modes
Issue-Step: task#20
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-directory-bucket-configuration-order-and-session-modes s3-directory-bucket-header-refusals-and-missing-elements s3-directory-bucket-create-4 s3-directory-bucket-zone-and-configuration-elements s3-directory-bucket-delimiter-session-mode-and-token-refusals s3-directory-bucket-listing-bounds-writes-and-rename s3-directory-bucket-session-writes-listing-and-class-refusals s3-directory-bucket-zones-2 s3-directory-sessions-and-objects s3-directory-bucket-create-3 s3-directory-rename-and-objects s3-directory-rename-and-objects-2 s3-rename-object-conditions-on-a-directory-bucket s3-rename-object-source-header-and-matching-conditions
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CreateSession|2xx->2xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|ListDirectoryBuckets|2xx->2xx|$.ListAllMyDirectoryBucketsResult.Buckets.Bucket
Issue-Key: s3|CreateSession|2xx->4xx|$.CreateSessionResult
Issue-Key: s3|CreateSession|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|CreateSession|2xx->4xx|status
Issue-Key: s3|PutObject|2xx->2xx|$headers.x-amz-expiration
Issue-Key: s3|CopyObject|2xx->2xx|$headers.x-amz-expiration
Issue-Key: s3|CreateBucket|4xx->4xx|status
Issue-Key: s3|RenameObject|4xx->2xx|$
Issue-Key: s3|RenameObject|4xx->2xx|$headers.content-type
Issue-Key: s3|RenameObject|4xx->2xx|status
Issue-Key: s3|HeadObject|4xx->2xx|$headers.content-type
Issue-Key: s3|HeadObject|4xx->2xx|status
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-expiration
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-storage-class
Issue-Key: s3|RenameObject|4xx->4xx|$.Error.Key
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261217T091649Z-s3-bucket-scoped-reads-answer-the-wrong-not.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 directory bucket sessions listings and renamed object paths diverge

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSession

## Description
10 causes on the S3 Express One Zone (directory bucket) surface: session responses omit the encryption header, the directory-bucket listing is serialized with the wrong member cardinality, directory writes omit the expiration header, and the rename path loses the object it renamed.

Cause 1 of 10 (CreateSession omits x-amz-server-side-encryption). AWS: recorded behavior only — 200 carrying x-amz-server-side-encryption: AES256 alongside the CreateSessionResult credentials. Emulator: 200 without the header. Why: a client reading the session's encryption mode from the response sees none. Fix: CreateSession's response serializer. Traces: s3-directory-bucket-configuration-order-and-session-modes#task#20.

Cause 2 of 10 (ListDirectoryBuckets member cardinality). AWS: recorded behavior only — the ListAllMyDirectoryBucketsResult/Buckets element contains a Bucket child per bucket, each with BucketArn, Name and CreationDate; with one bucket the child is a single element. Smithy: ListDirectoryBucketsOutput.Buckets targets a list rendered under xmlName ListAllMyDirectoryBucketsResult. Emulator: emits an array-shaped Buckets.Bucket where the recording has a single element, so an XML client binding Buckets.Bucket to one struct mis-parses it. Fix: the ListDirectoryBuckets XML serializer's list wrapping. Traces: s3-directory-bucket-create-4#task#13.

Cause 3 of 10 (CreateSession with a session mode refused). AWS: 200 with CreateSessionResult.Credentials (SessionToken, SecretAccessKey, AccessKeyId, Expiration) and x-amz-server-side-encryption: AES256. Emulator: 400 and no result. Why: no session can be established, so every session-scoped request against the bucket fails. Fix: CreateSession's x-amz-create-session-mode handling. Traces: s3-directory-bucket-delimiter-session-mode-and-token-refusals#task#9.

Cause 4 of 10 (PutObject to a directory bucket omits x-amz-expiration). AWS: recorded behavior only — 200 carrying x-amz-expiration whose value on this surface is the fixed token NotImplemented. Emulator: the header is absent. Fix: the directory-bucket PutObject response serializer. Traces: s3-directory-bucket-listing-bounds-writes-and-rename#task#5.

Cause 5 of 10 (CopyObject to a directory bucket omits x-amz-expiration). AWS/Emulator: as cause 4 on the copy path. Fix: the directory-bucket CopyObject response serializer. Traces: s3-directory-bucket-session-writes-listing-and-class-refusals#task#12.

Cause 6 of 10 (CreateBucket with a malformed directory CreateBucketConfiguration). AWS: recorded behavior only — 400 MalformedXML 'The XML you provided was not well-formed or did not validate against our published schema'. Emulator: 409 Code 'BucketAlreadyOwnedByYou', Message 'Your previous request to create the named bucket succeeded and you already own it.' — the existence check runs before the document check. Fix: CreateBucket's check order for directory buckets. Traces: s3-directory-bucket-create-3#task#10.

Cause 7 of 10 (RenameObject on an absent source answers success). AWS: 404 Code 'NoSuchKey', Message 'The specified key does not exist.' with Error.Key set to the fully-qualified source path '/<bucket>/<key>', Content-Type application/xml. Emulator: 200 with an empty body. Why: the client believes a rename happened that did not. Fix: RenameObject's source lookup. Traces: s3-directory-rename-and-objects#task#5.

Cause 8 of 10 (HeadObject after a rename that should have failed). AWS: 404 with Content-Type application/xml. Emulator: 200 with Content-Type text/plain — the destination exists in emulator state because cause 7 performed the rename. Fix: the directory-bucket rename state transition. Traces: s3-directory-rename-and-objects#task#6.

Cause 9 of 10 (HeadObject on the key a successful rename produced). AWS: 200 with ETag, Accept-Ranges: bytes, Last-Modified, x-amz-storage-class: EXPRESS_ONEZONE, the stored Content-Type, x-amz-server-side-encryption: AES256 and x-amz-expiration: NotImplemented. Emulator: 404 with application/xml. Why: the renamed object is unreachable. Fix: the rename's effect on the directory-bucket object index. Traces: s3-directory-rename-and-objects#task#7.

Cause 10 of 10 (RenameObject NoSuchKey Error.Key is not fully qualified). AWS: recorded behavior only — Error.Key is '/<bucket>/<key>' for this operation. Emulator: emits the bare key. Fix: the RenameObject error serializer. Traces: s3-directory-rename-and-objects#task#8.

## Evidence
Representative: CreateSession on a directory bucket — expected 200 with x-amz-server-side-encryption: AES256; got 200 with the header absent. Also in the bundle: ListDirectoryBuckets serializes Buckets.Bucket as a list where a single element is recorded; CreateSession answers 400 where 200 + credentials is recorded; directory PutObject/CopyObject omit x-amz-expiration; CreateBucket answers 409 BucketAlreadyOwnedByYou instead of 400 MalformedXML; and the rename path answers 200/200/404 where AWS answers 404/404/200.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-directory-bucket-configuration-order-and-session-modes#task#20 and the nine fixture#step pairs in trace_ids; assert the recorded statuses, the x-amz-server-side-encryption / x-amz-expiration / x-amz-storage-class headers, the ListDirectoryBuckets XML shape and the Error.Key form.
