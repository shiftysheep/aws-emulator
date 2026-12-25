Issue-Source: trace-sweep-divergence
Issue-Trace: s3-lock-reads-context-and-bypass-without-lock
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-lock-reads-context-and-bypass-without-lock s3-low-coverage-deletes-torrents-and-tag-sets s3-restore-request-elements-on-a-standard-object s3-update-object-encryption-flags-order-and-missing-objects s3-update-object-encryption-sse-s3 s3-update-object-encryption-key-arns-and-documents s3-delete-bucket-torrent-and-tag-sets-in-other-states s3-subresource-deletes-torrents-and-delete-markers s3-version-addressed-tags-acls-retention-and-torrents
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObjectRetention|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|GetObjectRetention|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|GetObjectRetention|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectRetention|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteObjectTagging|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|DeleteObjectTagging|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|DeleteObjectTagging|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteObjectTagging|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteObjectTagging|4xx->4xx|status
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|GetObjectTorrent|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|GetObjectTorrent|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|GetObjectTorrent|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectTorrent|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectTorrent|4xx->4xx|status
Issue-Key: s3|DeleteBucket|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteBucket|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteBucket|4xx->4xx|$.Error.Method
Issue-Key: s3|DeleteBucket|4xx->4xx|$.Error.ResourceType
Issue-Key: s3|DeleteBucket|4xx->4xx|status
Issue-Key: s3|GetObjectAcl|4xx->4xx|$headers.x-amz-delete-marker
Issue-Key: s3|GetObjectAcl|4xx->4xx|$headers.x-amz-version-id
Issue-Related: 20261217T210340Z-s3-schema-validation-preempts-the-semantic-refusal-aws.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 version-id and subresource addressing answer the wrong refusal

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObjectTorrent

## Description
10 causes. A syntactically invalid versionId must be refused as an argument, a version-id on an operation that does not accept one must be refused as an argument, and a method applied to a subresource that does not support it must be refused as MethodNotAllowed — all three checks run before state lookup in AWS. The emulator resolves state first and reports what it finds. Related open issue '20261217T091649Z-s3-treats-a-malformed-versionid-as-a-missing.md' owns the clusters that carry its replay key; none of the ten below do.

Cause 1 of 10 (GetObjectRetention with a malformed versionId). AWS: recorded behavior only — 400 Code 'InvalidArgument', Message 'Invalid version id specified' (fixed text), ArgumentName 'versionId', ArgumentValue the supplied version id. Emulator: 400 InvalidRequest 'Bucket is missing Object Lock Configuration'. Fix: validate the versionId query member before the Object Lock state check. Traces: s3-lock-reads-context-and-bypass-without-lock#task#7.

Cause 2 of 10 (DeleteObjectTagging with a malformed versionId). AWS: 400 InvalidArgument 'Invalid version id specified' with ArgumentName/ArgumentValue. Emulator: 404 Code 'NoSuchVersion', Message 'The specified version does not exist.'. Fix: the versionId syntax check in DeleteObjectTagging. Traces: s3-low-coverage-deletes-torrents-and-tag-sets#task#39.

Cause 3 of 10 (RestoreObject with a malformed versionId). AWS/Emulator: as cause 2. Fix: the versionId syntax check in RestoreObject. Traces: s3-restore-request-elements-on-a-standard-object#task#19.

Cause 4 of 10 (UpdateObjectEncryption, versionId check order vs the target key check). AWS: 400 InvalidArgument 'Invalid version id specified' with ArgumentName 'versionId'. Emulator: 400 InvalidRequest about the target KMS key ARN — the document's key is validated first. Smithy: UpdateObjectEncryption.VersionId is httpQuery 'versionId'. Fix: UpdateObjectEncryption's check order. Traces: s3-update-object-encryption-flags-order-and-missing-objects#task#16.

Cause 5 of 10 (UpdateObjectEncryption, malformed versionId reported as a missing key). AWS: 400 InvalidArgument 'Invalid version id specified'. Emulator: 404 NoSuchKey. Fix: as cause 4. Traces: s3-update-object-encryption-flags-order-and-missing-objects#task#25.

Cause 6 of 10 (GetObjectTorrent with a versionId). AWS: recorded behavior only — 400 Code 'InvalidArgument', Message 'This operation does not accept a version-id.' (fixed text) with ArgumentName 'versionId' and ArgumentValue the supplied version id. Emulator: 405 Code 'MethodNotAllowed', Message 'The specified method is not allowed against this resource.'. Fix: GetObjectTorrent's parameter validation. Traces: s3-delete-bucket-torrent-and-tag-sets-in-other-states#task#19.

Cause 7 of 10 (GetObjectTorrent with a versionId against a missing bucket). AWS: 400 InvalidArgument 'This operation does not accept a version-id.' — the parameter check precedes bucket resolution. Emulator: 404 NoSuchBucket 'The specified bucket does not exist'. Fix: as cause 6, ordered before the bucket lookup. Traces: s3-subresource-deletes-torrents-and-delete-markers#task#25.

Cause 8 of 10 (DELETE on the ?versioning subresource). AWS: recorded behavior only — 405 Code 'MethodNotAllowed', Message 'The specified method is not allowed against this resource.' (fixed text) with Error.Method 'DELETE' and Error.ResourceType naming the subresource ('VERSIONING'). Emulator: 404 NoSuchBucket. Fix: the subresource router must answer MethodNotAllowed with Method and ResourceType before resolving the bucket. Traces: s3-delete-bucket-torrent-and-tag-sets-in-other-states#task#16.

Cause 9 of 10 (DELETE on the ?acl subresource). AWS: 405 MethodNotAllowed with Method 'DELETE' and ResourceType 'ACL'. Emulator: 409 Code 'BucketNotEmpty', Message 'The bucket you tried to delete is not empty' — the request was routed to DeleteBucket. Fix: as cause 8. Traces: s3-subresource-deletes-torrents-and-delete-markers#task#11.

Cause 10 of 10 (GetObjectAcl on a delete marker omits the marker headers). AWS: the 404 carries x-amz-delete-marker: true and x-amz-version-id set to the delete marker's version id. Emulator: neither header. Why: the client cannot tell a delete marker from a plain missing object. Fix: the GetObjectAcl error-response serializer. Traces: s3-subresource-deletes-torrents-and-delete-markers#task#40.

## Evidence
Representative: GetObjectRetention with versionId '3HL4kqtJlcpXroDTDmJ.rmSpXd3dIbrHY' — expected 400 InvalidArgument 'Invalid version id specified' with ArgumentName=versionId and ArgumentValue=the supplied id; got 400 InvalidRequest 'Bucket is missing Object Lock Configuration'. The bundle also shows 404 NoSuchVersion/NoSuchKey/NoSuchBucket and 405/409 answers where the recording has 400 InvalidArgument or 405 MethodNotAllowed with Method/ResourceType, and a 404 that drops x-amz-delete-marker/x-amz-version-id.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-lock-reads-context-and-bypass-without-lock#task#7 and the nine fixture#step pairs in trace_ids; assert the recorded status, Error.Code/Message, Error.ArgumentName/ArgumentValue, Error.Method/Error.ResourceType and the x-amz-delete-marker/x-amz-version-id headers.
