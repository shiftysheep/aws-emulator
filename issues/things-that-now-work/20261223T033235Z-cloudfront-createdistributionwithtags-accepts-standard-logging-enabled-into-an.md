Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.distribution-disabled-logging-discards-bucket-and-prefix
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.distribution-disabled-logging-discards-bucket-and-prefix|run#6|AssertionError|raise AssertionError("enabled logging to a bucket without ACLs was accepted")
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 9a7f5c6ab5a26d3f463fd7a75a4081cd938b4453

# cloudfront: CreateDistributionWithTags accepts standard logging enabled into an S3 bucket whose ACLs are disabled instead of refusing 400 InvalidArgument

> _Note: this issue was identified against the code base at commit `9a7f5c6ab5a26d3f463fd7a75a4081cd938b4453`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionWithTags

## Description
This issue carries 1 net-new root cause of the cloudfront behavioral group. The failing check below is marked neither ALREADY FILED nor OWNED by an open issue in this replay, so no filed issue carries its replay key.

Cause 1 of 1: a DistributionConfig whose Logging.Enabled is true and whose Logging.Bucket names an S3 bucket that does not enable ACL access is created instead of being refused, so the ACL precondition CloudFront enforces for standard (legacy) access-log delivery is never applied on the CreateDistributionWithTags path. Failing check ids for this cause: cloudfront.distribution-disabled-logging-discards-bucket-and-prefix.

AWS: Smithy models the configuration but not this cross-service precondition — com.amazonaws.cloudfront#LoggingConfig {Enabled (boolean, default false), IncludeCookies, Bucket ("The Amazon S3 bucket to store the access logs in, for example, amzn-s3-demo-bucket.s3.amazonaws.com"), Prefix} on DistributionConfig, and CreateDistributionWithTags/CreateDistribution model InvalidArgument with httpError 400. For the refusal itself: recorded behavior only. What the recording shows: standard logging delivers its log objects as the awslogsdelivery account, which requires a FULL_CONTROL grant in the target bucket's ACL, so a bucket whose Object Ownership setting is BucketOwnerEnforced (ACLs disabled — the default for a bucket created without an explicit ObjectOwnership) can never carry that grant and the whole request is refused with HTTP 400, error code InvalidArgument and the message "The S3 bucket that you specified for CloudFront logs does not enable ACL access: <Logging.Bucket>". Fixed text of that message: "The S3 bucket that you specified for CloudFront logs does not enable ACL access: "; the only variable part is the value the request's own LoggingConfig.Bucket specified (the bucket's endpoint host, e.g. <bucket>.s3.amazonaws.com) — the bucket name of any one run fills that slot and is not part of the requirement. No distribution is created by the refused call.

Emulator: the identical CreateDistributionWithTags is ACCEPTED — HTTP 201 with a Distribution payload — against a bucket created with no ObjectOwnership (so ACLs disabled on AWS), and the check fails with 'AssertionError: enabled logging to a bucket without ACLs was accepted'. The refusal gate exists in the checkout (crate::state::standard_logging::resolve_access_logs_target / AccessLogsTarget::refusal, which words exactly the AWS sentence) and CreateDistribution calls it, yet nothing is refused for this request. Hypothesis: the read that establishes the target bucket's Object Ownership answers AccessLogsTarget::NotEnabled or ::Unestablished for a Logging.Bucket in the region-less `<bucket>.s3.amazonaws.com` form, or the emulator's S3 reports a bucket created without an explicit ObjectOwnership as something other than BucketOwnerEnforced, so neither the refusal nor the log-delivery grant is ever reached. Note: open issue 20261029T175823Z-cloudfront-s3-an-oac-protected-s3-origin-never.md covers the NEIGHBOURING defect on the same member (a disabled Logging block keeping its Bucket/Prefix) but not this ACL precondition, and it carries other replay keys.

Why: a client that points standard logging at a modern (ACL-disabled) bucket is told the distribution was created and that logging is enabled, while no access log can ever be delivered into that bucket. On AWS the mistake is reported synchronously at create time with a message that names the bucket; on the emulator it is silent, so an estate that is mis-wired for log delivery looks healthy and the negative test for it cannot be expressed at all.

Fix: the standard-logging admission on the distribution write path — the log-bucket resolution in services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/state/standard_logging.rs (resolve_access_logs_target / resolve_logging_target) must establish BucketOwnerEnforced for the bucket a Logging.Bucket in any published S3 endpoint form names, including the region-less global form, so AccessLogsTarget::AclsDisabled is reached and CreateDistributionWithTags (sharing CreateDistribution's gate at src/ops/create_distribution.rs lines 549-558) refuses with 400 InvalidArgument before anything is created.

Traces: cloudfront.distribution-disabled-logging-discards-bucket-and-prefix (the first assertion of the check; the later assertions about a disabled Logging block being stored with empty Bucket/Prefix were never reached).

## Evidence
Expected: CreateDistributionWithTags carrying Logging={Enabled: true, IncludeCookies: false, Bucket: "<bucket>.s3.amazonaws.com", Prefix: "edge-logs/"} against a bucket whose ACLs are disabled is refused with HTTP 400, Error.Code "InvalidArgument" and Error.Message "The S3 bucket that you specified for CloudFront logs does not enable ACL access: <bucket>.s3.amazonaws.com", and no distribution exists afterwards.
Actual: the call returns 201 Created with a Distribution payload; the check raises 'AssertionError: enabled logging to a bucket without ACLs was accepted' (check_cloudfront_distribution_disabled_logging_discards_bucket_and_prefix.py line 127) and registers the stray distribution for cleanup.
The bucket name and the generated distribution id are per-run values; the requirement is the status, the code and the message's fixed sentence with the request's own Logging.Bucket filled in.

## Steps to Reproduce
1. Create an S3 bucket with no explicit ObjectOwnership (AWS's default is BucketOwnerEnforced, i.e. ACLs disabled).
2. Call cloudfront CreateDistributionWithTags with DistributionConfigWithTags.DistributionConfig = {CallerReference, Comment, Enabled: false, Origins: one S3 origin over that bucket, DefaultCacheBehavior with CachePolicyId 4135ea2d-6df8-44a3-9df3-4b5a84be39ad, Logging: {Enabled: true, IncludeCookies: false, Bucket: "<bucket>.s3.amazonaws.com", Prefix: "edge-logs/"}}.
3. Expected: 400 InvalidArgument "The S3 bucket that you specified for CloudFront logs does not enable ACL access: <bucket>.s3.amazonaws.com" and no distribution created. Observed: 201 Created and a distribution stored with logging enabled.
4. Repeat with Logging.Enabled false: the create is accepted (as AWS does), confirming only the enabled-logging branch diverges.
