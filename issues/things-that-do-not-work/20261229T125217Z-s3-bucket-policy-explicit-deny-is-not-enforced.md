Issue-Source: trace-sweep-divergence
Issue-Trace: s3-explicit-deny-on-copy-destinations-and-well-formed-writes
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-explicit-deny-on-copy-destinations-and-well-formed-writes s3-explicit-deny-on-object-and-multipart-operations s3-deny-with-condition-bucket-policies s3-deny-with-condition-remaining-branches
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UploadPartCopy|4xx->2xx|$.Error
Issue-Key: s3|UploadPartCopy|4xx->2xx|status
Issue-Key: s3|PutObjectLegalHold|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectLegalHold|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectLegalHold|4xx->4xx|status
Issue-Key: s3|PutObjectAcl|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectAcl|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectAcl|4xx->4xx|status
Issue-Key: s3|GetObjectAcl|4xx->2xx|$.Error
Issue-Key: s3|GetObjectAcl|4xx->2xx|status
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|status
Issue-Key: s3|GetObjectRetention|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectRetention|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectRetention|4xx->4xx|status
Issue-Key: s3|ListParts|4xx->4xx|$.Error.Code
Issue-Key: s3|ListParts|4xx->4xx|$.Error.Message
Issue-Key: s3|ListParts|4xx->4xx|status
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.Code
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObject|4xx->4xx|status
Issue-Related: 20261220T194417Z-s3-server-side-encryption-header-validation-answers-the.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 bucket-policy explicit deny is not enforced on object and multipart operations

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadPartCopy

## Description
A bucket policy statement that explicitly Denies the caller an s3:<Action> on an object or multipart resource is never consulted by the object/multipart handlers. Each operation instead runs its own feature pre-checks (object-lock configuration, ACL support, upload lookup, storage class, KMS key lookup), so the request either succeeds or is refused for an unrelated reason. 9 causes, all the same missing authorization gate.

AWS refusal shape shared by all nine: HTTP 403, Error.Code 'AccessDenied', Error.Message 'User: <caller-arn> is not authorized to perform: <s3:Action> on resource: "<resource-arn>" with an explicit deny in a resource-based policy'. Fixed text: 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in a resource-based policy'. Variable parts taken from the request and state: the caller's IAM ARN, the s3:<Action> name of the operation, and the quoted ARN of the bucket or object the request addresses (double-quoted in the message). The whole envelope is XML <Error> with RequestId and HostId.

Cause 1 of 9: UploadPartCopy against an explicitly denied destination.
  AWS: recorded behavior only - the Smithy model binds no AccessDenied to UploadPartCopy (S3 resource-policy authorization is not modelled). Recording: 403 AccessDenied with the message above naming s3:PutObject.
  Emulator: 200 with a normal copy result; no authorization performed.
  Why: a client that protects a prefix with an explicit Deny sees the copy land, so a denied write silently mutates object state.
  Fix: the shared bucket-policy authorization gate the multipart handlers must call before the copy.
  Traces: s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#13

Cause 2 of 9: PutObjectLegalHold against an explicitly denied object.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:PutObjectLegalHold.
  Emulator: 400 InvalidRequest 'Bucket is missing Object Lock Configuration' - the object-lock pre-check runs before authorization.
  Why: the client is told to configure object lock rather than that it is denied, so it retries a request that can never be allowed.
  Fix: run the policy gate in the PutObjectLegalHold handler before its object-lock state check.
  Traces: s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#15

Cause 3 of 9: PutObjectAcl against an explicitly denied object.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:PutObjectAcl.
  Emulator: 400 AccessControlListNotSupported 'The bucket does not allow ACLs' - the ownership pre-check runs before authorization.
  Why: same misdirection; a denied ACL write is reported as an ownership-configuration problem.
  Fix: policy gate ahead of the ACL-support check in the PutObjectAcl handler.
  Traces: s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#17

Cause 4 of 9: GetObjectAcl against an explicitly denied object.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:GetObjectAcl.
  Emulator: 200 with the ACL document - the read is served.
  Why: a denied read discloses the object's grants.
  Fix: policy gate in the GetObjectAcl handler.
  Traces: s3-explicit-deny-on-object-and-multipart-operations#task#18

Cause 5 of 9: GetObjectLegalHold against an explicitly denied object.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:GetObjectLegalHold.
  Emulator: 400 InvalidRequest 'Bucket is missing Object Lock Configuration'.
  Why: wrong status class (400 vs 403) and wrong code, so retry/permission handling in the client does not fire.
  Fix: policy gate ahead of the object-lock state check.
  Traces: s3-explicit-deny-on-object-and-multipart-operations#task#20

Cause 6 of 9: GetObjectRetention against an explicitly denied object.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:GetObjectRetention.
  Emulator: 400 InvalidRequest 'Bucket is missing Object Lock Configuration'.
  Why: as above.
  Fix: policy gate ahead of the object-lock state check.
  Traces: s3-explicit-deny-on-object-and-multipart-operations#task#22

Cause 7 of 9: ListParts against an explicitly denied multipart upload.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:ListMultipartUploadParts.
  Emulator: 404 NoSuchUpload 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or completed.' - the upload lookup runs first and the denied upload is treated as absent.
  Why: 404 vs 403 makes a denied listing indistinguishable from a completed upload.
  Fix: policy gate ahead of the upload lookup in the ListParts handler.
  Traces: s3-explicit-deny-on-object-and-multipart-operations#task#24

Cause 8 of 9: RestoreObject against an explicitly denied object.
  AWS: recorded behavior only - Smithy binds only ObjectAlreadyInActiveTierError (403) to RestoreObject, not AccessDenied. Recording: 403 AccessDenied naming s3:RestoreObject.
  Emulator: 403 InvalidObjectState "Restore is not allowed for the object's current storage class" - right status, wrong code and message, because the storage-class check precedes authorization.
  Why: the client reads a storage-class problem where the real cause is a policy deny.
  Fix: policy gate ahead of the storage-class check in the RestoreObject handler.
  Traces: s3-explicit-deny-on-object-and-multipart-operations#task#25

Cause 9 of 9: PutObject under a conditioned Deny statement, with SSE-KMS headers on the request.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:PutObject on the destination object ARN.
  Emulator: 400 'KMS.NotFoundException' with message "Key '<kms-key-arn>' does not exist" - the KMS key lookup runs before the policy evaluation, and the condition-bearing Deny is never reached.
  Why: the request is reported as a KMS configuration failure, hiding the deny entirely.
  Fix: evaluate the bucket policy (including its Condition block) in the PutObject handler before resolving the encryption key.
  Traces: s3-deny-with-condition-bucket-policies#task#53 (same cause also covers s3-deny-with-condition-remaining-branches#task#45..#48)

Related but distinct open issue, which does NOT cover these: 20261228T183551Z-s3-acl-and-object-ownership-enforcement-answers-wrong.md (ACL/ownership enforcement, not resource-policy authorization).

## Evidence
Replay of the wire corpus (trace set simparity-wire-aws-v1), clusters index 86,87,88,96,98,99,100,101,67 - all service 's3', verdict 'mismatch', stub_path empty, owned_by empty.

UploadPartCopy, s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#13: expected 403, got 200; $.Error missing (expected Code 'AccessDenied', Message 'User: arn:aws:iam::...:user/... is not authorized to perform: s3:PutObject on resource: "arn:aws:s3:::<bucket>/<key>" with an explicit deny in a resource-based policy').
PutObjectLegalHold, ...#task#15: expected 403 AccessDenied, got 400 InvalidRequest 'Bucket is missing Object Lock Configuration'.
PutObjectAcl, ...#task#17: expected 403 AccessDenied, got 400 AccessControlListNotSupported 'The bucket does not allow ACLs'.
GetObjectAcl, s3-explicit-deny-on-object-and-multipart-operations#task#18: expected 403 AccessDenied, got 200.
GetObjectLegalHold, ...#task#20 and GetObjectRetention, ...#task#22: expected 403 AccessDenied, got 400 InvalidRequest 'Bucket is missing Object Lock Configuration'.
ListParts, ...#task#24: expected 403 AccessDenied, got 404 NoSuchUpload.
RestoreObject, ...#task#25: expected 403 AccessDenied, got 403 InvalidObjectState "Restore is not allowed for the object's current storage class".
PutObject, s3-deny-with-condition-bucket-policies#task#53: expected 403 AccessDenied, got 400 KMS.NotFoundException "Key '<kms-key-arn>' does not exist" (5 affected steps).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture s3-explicit-deny-on-copy-destinations-and-well-formed-writes and compare steps task#13, task#15, task#17.
3. Replay fixture s3-explicit-deny-on-object-and-multipart-operations and compare steps task#18, task#20, task#22, task#24, task#25.
4. Replay fixture s3-deny-with-condition-bucket-policies and compare step task#53.
Each fixture first puts a bucket policy carrying an explicit Deny for the caller, then issues the operation; the replayed response status/code/message are compared with the recorded AWS response.
