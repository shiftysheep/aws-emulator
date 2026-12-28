Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.deploy-s3-1-bucket-update-versioning-policy-rename s3.deploy-s3-1-rename-onto-owned-bucket-rejected s3.deploy-s3-bucket-default-encryption-applied s3.deploy-s3-bucket-public-access-block-enforced-rejected s3.deploy-s3-bucket-versioning-behavior s3.e2e-b2b-commerce-summary-and-reports-lifecycle s3.e2e-create-s3-bucket-with-config-lifecycle s3.e2e-move-s3-contents-within-bucket-lifecycle s3.e2e-s3-lcp-list-buckets-with-lifecycle-policy-lifecycle s3.e2e-s3-object-versions-and-metadata-lifecycle s3.e2e-sync-buckets-replace-metadata-lifecycle s3.s3-analytics-xacct-e2e-cross-account-exports-lifecycle s3.s3-bucket-compare-e2e-structure-sizes-lifecycle s3.s3-csvcols-e2e-download-identify-columns-lifecycle s3.s3-inventory-e2e-configs-with-prefix-lifecycle s3.s3-itc-e2e-numbered-buckets-missing-tiering-lifecycle s3.s3-metrics-cfg-e2e-tag-filter-buckets-lifecycle s3.s3-oc-e2e-get-bucket-ownership-controls-lifecycle s3.s3-old-buckets-e2e-count-old-buckets-lifecycle s3.s3-txtsim-e2e-most-similar-text-file-lifecycle s3.s3-website-hosting-e2e-buckets-lifecycle s3.acl-disabled-bucket-rejects-put-object-acl s3.s3-oc-enforced-accepts-owner-only-canned-acls-on-put-object s3.s3-oc-enforced-copy-and-multipart-accept-an-owner-only-canned-acl s3.s3-oc-enforced-put-object-acl-rejected-even-for-the-private-canned-acl s3.get-part-refuses-an-upload-completed-with-non-consecutive-part-numbers s3.head-bucket-and-get-object-scoped-to-another-region-rejected s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.deploy-s3-1-bucket-update-versioning-policy-rename|_wait_stack#10|AssertionError|raise AssertionError(
Issue-Key: s3.deploy-s3-1-rename-onto-owned-bucket-rejected|_wait_stack#17|AssertionError|raise AssertionError(
Issue-Key: s3.deploy-s3-bucket-default-encryption-applied|_deploy_stack#2|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 150})
Issue-Key: s3.deploy-s3-bucket-public-access-block-enforced-rejected|_deploy_stack#2|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 150})
Issue-Key: s3.deploy-s3-bucket-versioning-behavior|_deploy_stack#2|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 150})
Issue-Key: s3.e2e-b2b-commerce-summary-and-reports-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.e2e-create-s3-bucket-with-config-lifecycle|phase#7|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.e2e-move-s3-contents-within-bucket-lifecycle|phase#5|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.e2e-s3-lcp-list-buckets-with-lifecycle-policy-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.e2e-s3-object-versions-and-metadata-lifecycle|phase#5|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.e2e-sync-buckets-replace-metadata-lifecycle|phase#5|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-analytics-xacct-e2e-cross-account-exports-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-bucket-compare-e2e-structure-sizes-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-csvcols-e2e-download-identify-columns-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-inventory-e2e-configs-with-prefix-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-itc-e2e-numbered-buckets-missing-tiering-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-metrics-cfg-e2e-tag-filter-buckets-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-oc-e2e-get-bucket-ownership-controls-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-old-buckets-e2e-count-old-buckets-lifecycle|phase#9|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-txtsim-e2e-most-similar-text-file-lifecycle|phase#5|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3.s3-website-hosting-e2e-buckets-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Key: s3|PutObject|AccessControlListNotSupported
Issue-Key: s3|CopyObject|AccessControlListNotSupported
Issue-Key: s3.get-part-refuses-an-upload-completed-with-non-consecutive-part-numbers|run#11|AssertionError|assert got == _GAPPED_REFUSAL, f"GetPart of part {number} of the gapped upload answered {got!r}"
Issue-Key: s3.head-bucket-and-get-object-scoped-to-another-region-rejected|run#20|AssertionError|assert head_bad.status_code == 400, (
Issue-Key: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value|run#10|AssertionError|assert label["q-spelling"] == label["b-spelling"], (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 2396f6455a10da867f6627dcb8dc4f0da5d4ada9

# s3: 5 net-new causes — every stack declaring an AWS::S3::Bucket rolls back on a SigV4 'expecting us-east-1' gate, BucketOwnerEnforced refuses owner-only canned ACLs on PutObject/CopyObject, and three more S3 data-plane divergences

> _Note: this issue was identified against the code base at commit `2396f6455a10da867f6627dcb8dc4f0da5d4ada9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket

## Description
5 net-new root causes in this service, grounded in 28 failing checks.

Cause 1 of 5: the emulator's S3 refuses every SigV4 request whose credential scope names the caller's own Region, so no AWS::S3::Bucket resource ever creates and every stack declaring one rolls back.
AWS: S3 authorizes a SigV4 request when the credential-scope Region equals the Region of the addressed bucket. CreateBucket against a Regional endpoint with CreateBucketConfiguration.LocationConstraint equal to that endpoint's Region places the bucket in that Region, so every later request scoped to the same Region is authorized and CloudFormation's AWS::S3::Bucket resource reaches CREATE_COMPLETE. AuthorizationHeaderMalformed (HTTP 400, <Code>AuthorizationHeaderMalformed</Code>, message "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'" — that text is fixed, and the two Region values are taken from the request's credential scope and from the bucket's stored location) is AWS's answer ONLY when the two differ. Smithy: s3 CreateBucket carries no us-east-1-only constraint; CreateBucketConfiguration.LocationConstraint is the Region selector, and AuthorizationHeaderMalformed is not in CreateBucket's modeled error list (recorded behavior for the wire shape).
Emulator: every such request is refused 400 AuthorizationHeaderMalformed with "the region '<caller-region>' is wrong; expecting 'us-east-1'". Consequence recorded in this service: the AWS::S3::Bucket row ends CREATE_FAILED with 'Resource handler returned message: "The authorization header is malformed; the region ... is wrong; expecting us-east-1 (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)' and the stack settles ROLLBACK_COMPLETE instead of CREATE_COMPLETE; the compensating DeleteBucket is refused with the same error, so the partially created bucket is also reported as undeletable. Negative checks that should see a resource-specific refusal see this signing error instead.
Why: outside us-east-1 no client can create an S3 bucket at all, and every CloudFormation template, CDK app or scenario that declares one fails at deploy with an unrelated signing error rather than the behavior under test.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison — the Region recorded for a bucket at create time and the comparison the request authorizer makes — plus CloudFormation's AWS::S3::Bucket resource handler, which propagates it. Related open issue 20261227T121157Z-cloudformation-s3-every-s3-call-the-emulator-makes.md records this same cause but its replay list carries only cloudformation__s3.* check ids; none of the s3-service checks below are on it, so it does not cover them.
Traces: s3.deploy-s3-1-bucket-update-versioning-policy-rename, s3.deploy-s3-1-rename-onto-owned-bucket-rejected, s3.deploy-s3-bucket-default-encryption-applied, s3.deploy-s3-bucket-public-access-block-enforced-rejected, s3.deploy-s3-bucket-versioning-behavior, s3.e2e-b2b-commerce-summary-and-reports-lifecycle, s3.e2e-create-s3-bucket-with-config-lifecycle, s3.e2e-move-s3-contents-within-bucket-lifecycle, s3.e2e-s3-lcp-list-buckets-with-lifecycle-policy-lifecycle, s3.e2e-s3-object-versions-and-metadata-lifecycle, s3.e2e-sync-buckets-replace-metadata-lifecycle, s3.s3-analytics-xacct-e2e-cross-account-exports-lifecycle, s3.s3-bucket-compare-e2e-structure-sizes-lifecycle, s3.s3-csvcols-e2e-download-identify-columns-lifecycle, s3.s3-inventory-e2e-configs-with-prefix-lifecycle, s3.s3-itc-e2e-numbered-buckets-missing-tiering-lifecycle, s3.s3-metrics-cfg-e2e-tag-filter-buckets-lifecycle, s3.s3-oc-e2e-get-bucket-ownership-controls-lifecycle, s3.s3-old-buckets-e2e-count-old-buckets-lifecycle, s3.s3-txtsim-e2e-most-similar-text-file-lifecycle, s3.s3-website-hosting-e2e-buckets-lifecycle

Cause 2 of 5: on a BucketOwnerEnforced bucket the emulator refuses PutObject and CopyObject that carry a canned ACL granting nothing beyond the bucket owner.
AWS: ObjectOwnership=BucketOwnerEnforced disables ACLs, but it does not refuse every x-amz-acl header. PutObject, CopyObject and CreateMultipartUpload still ACCEPT the canned ACLs that grant only the bucket owner — private, bucket-owner-read and bucket-owner-full-control — and store the object with the owner's FULL_CONTROL grant alone. Only the calls whose purpose is to set an ACL (PutObjectAcl, PutBucketAcl) and ACLs naming another grantee are refused, with AccessControlListNotSupported (HTTP 400, <Code>AccessControlListNotSupported</Code>, message "The bucket does not allow ACLs" — fixed text, no variable part); a public ACL on PutObjectAcl is refused earlier by Block Public Access with AccessDenied. Smithy: PutObject.ACL and CopyObject.ACL target ObjectCannedACL on header x-amz-acl; AccessControlListNotSupported is not in either operation's modeled error list, so the refusal itself is recorded behavior only.
Emulator: PutObject with ACL=private (and CopyObject with an owner-only canned ACL) is refused 400 AccessControlListNotSupported "The bucket does not allow ACLs", so the write never lands and the checks cannot even reach the PutObjectAcl assertions they exist for.
Why: a client that uploads with ACL=bucket-owner-full-control — the long-standing cross-account upload idiom, and what many SDK helpers and CDK constructs still send — cannot write any object into an ACL-disabled bucket, and sees an ACL error for a request that sets no ACL.
Fix: the ownership-controls check in the PutObject / CopyObject / CreateMultipartUpload handlers — refuse only a canned ACL or grant header that names a grantee other than the bucket owner, and keep the refusal on PutObjectAcl / PutBucketAcl.
Traces: s3.acl-disabled-bucket-rejects-put-object-acl, s3.s3-oc-enforced-accepts-owner-only-canned-acls-on-put-object, s3.s3-oc-enforced-copy-and-multipart-accept-an-owner-only-canned-acl, s3.s3-oc-enforced-put-object-acl-rejected-even-for-the-private-canned-acl

Cause 3 of 5: GetPart against an object whose multipart upload completed with non-consecutive part numbers answers the wrong refusal.
AWS: once an upload is completed with a gap in its part numbers the object cannot be served part-wise, and GetPart is refused with HTTP 405, <Code>UnsupportedOperation</Code> and the message "GetPart is not supported for this object because its multipart upload was completed with non-consecutive part numbers. Use GetObject instead." — that whole sentence is fixed text with no variable part. Smithy: GetPart's modeled errors are InvalidObjectState (403), NoSuchBucket (404), NoSuchPart (404) and NoSuchUpload (404); UnsupportedOperation is not modeled, so this refusal is recorded behavior only.
Emulator: GetPart answers ('NoSuchPart', 'The specified part does not exist.', 404) — a 404 naming a missing part, for a part that was uploaded and completed.
Why: a client cannot tell "this object is not part-addressable" (retry with GetObject) from "that part number does not exist" (a real miss), so it retries the same GetPart instead of falling back to GetObject.
Fix: the GetPart handler's part-addressability check and its error serializer (status, code and message for the gapped-upload case).
Traces: s3.get-part-refuses-an-upload-completed-with-non-consecutive-part-numbers

Cause 4 of 5: a request whose SigV4 credential scope names a different Region than the endpoint is redirected instead of refused.
AWS: when a request's credential-scope Region differs from the Region of the addressed bucket, S3 refuses it with HTTP 400 and <Code>AuthorizationHeaderMalformed</Code> (message "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'", fixed text with both Regions taken from the request and the bucket). A 301 PermanentRedirect is the answer to an endpoint/host mismatch, not to a credential-scope mismatch.
Emulator: HeadBucket scoped to us-east-1 against the us-west-2 endpoint answers HTTP 301. This is the mirror image of Cause 1: the comparison is anchored on a fixed us-east-1 instead of on the bucket's stored Region, so the correctly scoped request is refused and the wrongly scoped one is redirected.
Why: a client that classifies 400/AuthorizationHeaderMalformed as "re-sign for the right Region" instead follows a redirect loop, and a signing bug in caller code is reported as a routing problem.
Fix: the S3 request authorizer's credential-scope Region comparison and the status/code it emits, shared with Cause 1.
Traces: s3.head-bucket-and-get-object-scoped-to-another-region-rejected

Cause 5 of 5: RFC 2047 encoded-word user metadata is stored and read back verbatim instead of decoded.
AWS: an x-amz-meta-* value that arrives as an RFC 2047 encoded word is decoded by S3, so the Q spelling and the B spelling of the same text read back as one and the same value on HeadObject/GetObject. Smithy: PutObject.Metadata is an httpPrefixHeaders map on prefix "x-amz-meta-"; the model says nothing about encoded words, so this is recorded behavior only.
Emulator: each spelling reads back exactly as sent — the Q spelling as its '=?UTF-8?Q?...?=' bytes and the B spelling as its '=?UTF-8?B?...?=' bytes — so two writes of the same metadata value read back as two different values.
Why: a client that sets non-ASCII user metadata and compares it on read (for dedupe, ETag-adjacent checks or round-trip assertions) sees a mismatch purely from which encoded-word spelling its HTTP stack chose.
Fix: the PutObject/CopyObject metadata ingestion path (encoded-word decoding before the value is stored) and the HeadObject/GetObject metadata serializer.
Traces: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value

## Evidence
Cause 1 — s3.deploy-s3-1-bucket-update-versioning-policy-rename:
  expected: stack CREATE_COMPLETE
  actual:   AssertionError: stack ... reached 'ROLLBACK_COMPLETE', expected 'CREATE_COMPLETE'; failures: [('Bucket', 'CREATE_FAILED', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...)"; the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ... (HandlerErrorCode: InvalidRequest)')]
Same reason text reported for s3.cfn/e2e siblings; the e2e lifecycle checks report only '[phase 1/N deploy] stack ... reached ROLLBACK_COMPLETE, not CREATE_COMPLETE' and the deploy-s3-bucket-* checks only 'Waiter StackCreateComplete ... matched expected path: "ROLLBACK_COMPLETE"'.

Cause 2 — s3.s3-oc-enforced-accepts-owner-only-canned-acls-on-put-object:
  expected: PutObject with ACL in (private, bucket-owner-full-control, bucket-owner-read) stores the object; GetObjectAcl shows [(owner, FULL_CONTROL)]
  actual:   ClientError (AccessControlListNotSupported) when calling the PutObject operation: The bucket does not allow ACLs
s3.s3-oc-enforced-copy-and-multipart-accept-an-owner-only-canned-acl: same error on the CopyObject operation.
s3.acl-disabled-bucket-rejects-put-object-acl: fails at the `put_object(..., ACL="private")` step that the PutObjectAcl assertions build on, with the same error.

Cause 3 — s3.get-part-refuses-an-upload-completed-with-non-consecutive-part-numbers:
  expected: ('UnsupportedOperation', 'GetPart is not supported for this object because its multipart upload was completed with non-consecutive part numbers. Use GetObject instead.', 405)
  actual:   ('NoSuchPart', 'The specified part does not exist.', 404)

Cause 4 — s3.head-bucket-and-get-object-scoped-to-another-region-rejected:
  expected: HTTP 400 (AuthorizationHeaderMalformed)
  actual:   AssertionError: HeadBucket scoped to 'us-east-1' at the 'us-west-2' endpoint answered 301, expected 400

Cause 5 — s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value:
  expected: both spellings read back as one decoded value
  actual:   AssertionError: the Q spelling read back as '=?UTF-8?Q?caf=C3=A9?=' and the B spelling of the same text as '=?UTF-8?B?Y2Fmw6k=?='; expected one value for both

## Steps to Reproduce
Cause 1: in a Region other than us-east-1, CreateStack on a template whose only resource is an AWS::S3::Bucket; DescribeStackEvents shows the Bucket CREATE_FAILED with AuthorizationHeaderMalformed "expecting 'us-east-1'" and the stack ends ROLLBACK_COMPLETE.
Cause 2: CreateBucket with OwnershipControls ObjectOwnership=BucketOwnerEnforced (or the default), then PutObject with ACL=private — it is refused 400 AccessControlListNotSupported "The bucket does not allow ACLs" instead of storing the object; repeat with CopyObject and ACL=bucket-owner-full-control.
Cause 3: CreateMultipartUpload, UploadPart as part 1 (>5 MiB) and part 3, CompleteMultipartUpload listing parts 1 and 3, then GetPart with partNumber=1 — it answers 404 NoSuchPart instead of 405 UnsupportedOperation with the gapped-upload sentence.
Cause 4: create a bucket in us-west-2, then sign a HeadBucket for the us-west-2 endpoint with a credential scope naming us-east-1 — the answer is 301 instead of 400.
Cause 5: PutObject with x-amz-meta-label set to the RFC 2047 Q spelling of a non-ASCII word, and a second object with the B spelling of the same word; HeadObject on both returns the two raw encoded-word strings instead of one decoded value.
