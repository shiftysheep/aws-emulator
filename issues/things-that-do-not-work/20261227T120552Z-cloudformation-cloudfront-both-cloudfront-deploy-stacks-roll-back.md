Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront.deploy-cloudfront-distribution-and-monitoring-subscription-round-trip-and-delete cloudformation__cloudfront.deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected
Issue-Key: cloudformation__cloudfront.deploy-cloudfront-distribution-and-monitoring-subscription-round-trip-and-delete|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cloudfront.deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected|run#15|AssertionError|assert edge_rows == ["CREATE_FAILED", "DELETE_COMPLETE"], (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__cloudfront: both CloudFront deploy stacks roll back on their AWS::S3::Bucket (CREATE_FAILED, S3 AuthorizationHeaderMalformed "expecting 'us-east-1'"), so the distribution resource is never even attempted

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket as the distribution's content origin fails that resource and rolls the whole stack back, so the AWS::CloudFront::Distribution beside it is never provisioned and never records a resource event of its own. Failing check ids: cloudformation__cloudfront.deploy-cloudfront-distribution-and-monitoring-subscription-round-trip-and-delete, cloudformation__cloudfront.deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own Region (CreateBucketConfiguration.LocationConstraint = that Region outside us-east-1); that resource reaches CREATE_COMPLETE, and the stack then proceeds to the distribution. In the round-trip check the stack reaches StackStatus CREATE_COMPLETE and the AWS::CloudFront::MonitoringSubscription reads back. In the rejection check the stack DOES end ROLLBACK_COMPLETE, but for the modelled reason: the distribution behaviour carrying neither ForwardedValues nor CachePolicyId is refused by CloudFront, and the distribution's logical id therefore records exactly the decisive rows ['CREATE_FAILED', 'DELETE_COMPLETE'] with the handler reason carrying CloudFront's own 400 refusal. Smithy (com.amazonaws.cloudformation): ResourceStatus carries CREATE_FAILED/DELETE_COMPLETE and StackStatus carries CREATE_COMPLETE/ROLLBACK_COMPLETE; Smithy (com.amazonaws.cloudfront#DefaultCacheBehavior): "A DefaultCacheBehavior must include either a CachePolicyId or ForwardedValues". Smithy (com.amazonaws.s3#CreateBucket) models only BucketAlreadyExists / BucketAlreadyOwnedByYou — AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose Region does not match the addressed endpoint and is never a correct answer to a CreateBucket addressed to and signed for the caller's own Region.

Emulator: the bucket resource ends CREATE_FAILED with ResourceStatusReason: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the two Region names are values (the Region signed for and the Region the emulator expects), and ids, token, attempt count and generated names are per-run values. The round-trip check records events [('ContentBucket','CREATE_FAILED'), ('ContentBucket','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')]; the rejection check reaches ROLLBACK_COMPLETE with the distribution's decisive rows [] — the stack rolled back before CloudFront was ever asked, so the right terminal status is reached for the wrong reason.

Why: no CloudFront distribution can be deployed from a template that also creates its S3 content bucket. The positive path (distribution + monitoring subscription round-trip and delete) is unreachable, and the negative path reports a plausible-looking ROLLBACK_COMPLETE that a client would read as "CloudFront refused my behaviour" when in fact CloudFront never saw the request — the resource that failed, and its remedy, are different ones.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the Region/endpoint its in-process S3 client resolves — equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a regional bucket. Open issue 20261209T095855Z-cloudformation-cloudfront-s3-2-net-new-causes-a.md sits under a different service heading and carries neither of these replay keys; 20261217T122856Z-cloudformation-cloudfront-the-aws-cloudfront-distribution-handler-applies.md owns the schema-default-TTL check in this group, not these two.

Traces: cloudformation__cloudfront.deploy-cloudfront-distribution-and-monitoring-subscription-round-trip-and-delete, cloudformation__cloudfront.deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: service heading `cloudformation__cloudfront` scored 7/10 (70%), 3 failed; the two failures here are the ones not already owned by an open issue.

Expected (AWS):
- round-trip check: StackStatus 'CREATE_COMPLETE'.
- rejection check: the refused distribution's decisive resource rows == ['CREATE_FAILED', 'DELETE_COMPLETE'], with the handler reason carrying CloudFront's 400 refusal for a behaviour with neither ForwardedValues nor CachePolicyId.

Actual (emulator):
- deploy-cloudfront-distribution-and-monitoring-subscription-round-trip-and-delete: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('ContentBucket', 'CREATE_FAILED'), ('ContentBucket', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')]
- deploy-distribution-behavior-without-forwarded-values-or-cache-policy-rejected: AssertionError: refused distribution's decisive rows [] (the stack reached ROLLBACK_COMPLETE, early-validation rows were empty, but the 'Edge' logical id recorded no CREATE_FAILED/DELETE_COMPLETE at all)

The bucket row's reason, quoted verbatim by sibling checks of the same template shape in this replay: Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, ...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest).

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 Region and replay simparity-behavioral-aws-v1, re-running the two check ids in trace_ids.
2. Or directly: CreateStack with an AWS::S3::Bucket (explicit BucketName) plus an AWS::CloudFront::Distribution whose origin Fn::GetAtts that bucket's RegionalDomainName, and an AWS::CloudFront::MonitoringSubscription over the distribution.
3. Poll DescribeStacks until terminal and read DescribeStackEvents: observe the bucket CREATE_FAILED with S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'", then ROLLBACK_COMPLETE.
4. Requirement: the bucket and the stack reach CREATE_COMPLETE. Then, with a DefaultCacheBehavior that declares neither ForwardedValues nor CachePolicyId, the stack must roll back with the DISTRIBUTION's logical id recording CREATE_FAILED then DELETE_COMPLETE and the handler reason carrying CloudFront's own 400 refusal.
