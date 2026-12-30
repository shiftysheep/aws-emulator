Issue-Source: trace-sweep-divergence
Issue-Trace: s3-explicit-deny-on-copy-destinations-and-well-formed-writes
Issue-Step: task#18
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-explicit-deny-on-copy-destinations-and-well-formed-writes s3-expected-owner-another-account-on-bucket-operations s3-expected-owner-another-account-on-object-and-multipart-operations s3-copy-source-owner-before-the-source-lookup-and-malformed-owner-values s3-copy-source-owner-version-branch-and-malformed-values
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketWebsite|4xx->2xx|$
Issue-Key: s3|PutBucketWebsite|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketWebsite|4xx->2xx|status
Issue-Key: s3|PutBucketLogging|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketLogging|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketLogging|4xx->4xx|status
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->2xx|$
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->2xx|$headers.content-length
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->2xx|status
Issue-Key: s3|GetBucketLocation|4xx->2xx|$.Error
Issue-Key: s3|GetBucketLocation|4xx->2xx|status
Issue-Key: s3|HeadBucket|4xx->4xx|$headers.x-amz-bucket-region
Issue-Key: s3|ListBuckets|4xx->2xx|$.Error
Issue-Key: s3|ListBuckets|4xx->2xx|status
Issue-Key: s3|CopyObject|4xx->4xx|status
Issue-Key: s3|UploadPartCopy|4xx->4xx|status
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 bucket-level deny and expected-bucket-owner checks answer the wrong status

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketWebsite

## Description
Bucket-level authorization - resource-policy Deny on bucket subresource writes/reads, and the x-amz-expected-bucket-owner / x-amz-source-expected-bucket-owner ownership gate - either does not run at all or is replaced by a request-shape validation. 8 causes.

Cause 1 of 8: PutBucketWebsite on a bucket whose policy explicitly Denies s3:PutBucketWebsite.
  AWS: recorded behavior only (resource-policy authorization is not expressed in the Smithy model). Recording: 403 with XML <Error> Code 'AccessDenied', Message 'User: <caller-arn> is not authorized to perform: s3:PutBucketWebsite on resource: "<bucket-arn>" with an explicit deny in a resource-based policy', plus RequestId/HostId, and Content-Type 'application/xml'.
  Emulator: 200 with an empty body and no Content-Type - the configuration is written.
  Why: a denied configuration write lands, so the bucket ends up with a website configuration the policy forbids.
  Fix: the bucket-policy authorization gate the bucket-subresource write handlers must call.
  Traces: s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#18

Cause 2 of 8: PutBucketLogging on an explicitly denied bucket.
  AWS: recorded behavior only. Recording: 403 AccessDenied with the same message template naming s3:PutBucketLogging.
  Emulator: 400 InvalidTargetBucketForLogging 'The target bucket for logging does not exist' - the target-bucket existence check runs before authorization.
  Why: wrong status class and a misleading diagnosis of the caller's own request body.
  Fix: policy gate ahead of the target-bucket resolution in the PutBucketLogging handler.
  Traces: s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#19

Cause 3 of 8: PutBucketInventoryConfiguration on an explicitly denied bucket.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:PutInventoryConfiguration, Content-Type 'application/xml' and a Content-Length for the XML envelope.
  Emulator: 204 with an empty body - the configuration is stored.
  Why: a denied inventory configuration is accepted.
  Fix: policy gate in the PutBucketInventoryConfiguration handler.
  Traces: s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#20

Cause 4 of 8: GetBucketLocation on an explicitly denied bucket.
  AWS: recorded behavior only. Recording: 403 AccessDenied naming s3:GetBucketLocation.
  Emulator: 200 with the LocationConstraint document.
  Why: a denied read is served.
  Fix: policy gate in the GetBucketLocation handler.
  Traces: s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#22

Cause 5 of 8: HeadBucket refused for a wrong x-amz-expected-bucket-owner omits x-amz-bucket-region.
  AWS: recorded behavior only. Recording: the 403 refusal still carries response header 'x-amz-bucket-region' set to the bucket's region (HeadBucket has no body, so the region header is the only region signal a client gets).
  Emulator: 403 without x-amz-bucket-region.
  Why: SDK region-redirect logic keyed on x-amz-bucket-region has nothing to read, so a cross-region client cannot re-target.
  Fix: the HeadBucket serializer must emit x-amz-bucket-region on refusal paths as well as on success.
  Traces: s3-expected-owner-another-account-on-bucket-operations#task#39 (also s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#21)

Cause 6 of 8: ListBuckets carrying x-amz-expected-bucket-owner for an account that owns no such bucket.
  AWS: recorded behavior only. Recording: 404 with XML <Error> Code 'NoSuchBucket', Message 'The specified bucket does not exist' (fixed text; no variable part), RequestId/HostId.
  Emulator: 200 with a bucket listing - the expected-owner header is ignored on ListBuckets.
  Why: a caller pinning ownership gets another account's listing instead of a refusal.
  Fix: honour x-amz-expected-bucket-owner in the ListBuckets handler.
  Traces: s3-expected-owner-another-account-on-object-and-multipart-operations#task#6

Cause 7 of 8: CopyObject whose x-amz-source-expected-bucket-owner is not a well-formed account id.
  AWS: recorded behavior only. Recording: 403 Code 'AccessDenied', Message 'Access Denied' (fixed text, no variable part) - AWS resolves the ownership mismatch to a plain Access Denied rather than validating the header's syntax.
  Emulator: 400 Code 'InvalidBucketOwnerAWSAccountID', Message 'The value of the expected bucket owner parameter must be an AWS Account ID... [<value>]' - a syntactic validation that AWS does not perform at this point.
  Why: a 400 is not retried or surfaced as a permissions problem; the caller is told its header is malformed rather than that access is denied.
  Fix: the expected-bucket-owner comparison in the CopyObject handler must resolve any non-matching owner to AccessDenied/403 instead of validating the header shape.
  Traces: s3-copy-source-owner-before-the-source-lookup-and-malformed-owner-values#task#24 (6 affected steps, incl. s3-copy-source-owner-version-branch-and-malformed-values#task#20..#23)

Cause 8 of 8: UploadPartCopy with the same malformed x-amz-source-expected-bucket-owner.
  AWS: recorded behavior only. Recording: 403 AccessDenied 'Access Denied'.
  Emulator: 400 InvalidBucketOwnerAWSAccountID with the same malformed-header message.
  Why: as cause 7, on the multipart copy path.
  Fix: same gate, shared by UploadPartCopy.
  Traces: s3-copy-source-owner-before-the-source-lookup-and-malformed-owner-values#task#28 (5 affected steps)

## Evidence
Replay clusters index 89,90,91,92,84,85,33,34 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

PutBucketWebsite, s3-explicit-deny-on-copy-destinations-and-well-formed-writes#task#18: expected 403 + XML AccessDenied envelope + content-type 'application/xml', got 200 with {} and no content-type.
PutBucketLogging, ...#task#19: expected 403 AccessDenied, got 400 InvalidTargetBucketForLogging 'The target bucket for logging does not exist'.
PutBucketInventoryConfiguration, ...#task#20: expected 403 AccessDenied + content-type/content-length, got 204 empty.
GetBucketLocation, ...#task#22: expected 403 AccessDenied, got 200.
HeadBucket, s3-expected-owner-another-account-on-bucket-operations#task#39: $headers.x-amz-bucket-region missing (expected the bucket's region, got None).
ListBuckets, s3-expected-owner-another-account-on-object-and-multipart-operations#task#6: expected 404 NoSuchBucket 'The specified bucket does not exist', got 200.
CopyObject, s3-copy-source-owner-before-the-source-lookup-and-malformed-owner-values#task#24: expected 403 AccessDenied 'Access Denied', got 400 InvalidBucketOwnerAWSAccountID 'The value of the expected bucket owner parameter must be an AWS Account ID... [notanaccount]'.
UploadPartCopy, ...#task#28: same expected/actual pair.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay s3-explicit-deny-on-copy-destinations-and-well-formed-writes and compare steps task#18, task#19, task#20, task#22.
3. Replay s3-expected-owner-another-account-on-bucket-operations step task#39 and s3-expected-owner-another-account-on-object-and-multipart-operations step task#6.
4. Replay s3-copy-source-owner-before-the-source-lookup-and-malformed-owner-values steps task#24 and task#28.
