Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__s3.e2e-cloudfront-oac-s-forbidden-troubleshoot-lifecycle
Issue-Key: cloudfront__s3.e2e-cloudfront-oac-s-forbidden-troubleshoot-lifecycle|phase#7|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudfront__s3: the OAC-403 troubleshooting lifecycle stops in its deploy phase — the stack's AWS::S3::Bucket ends CREATE_FAILED with S3 AuthorizationHeaderMalformed ("expecting 'us-east-1'") and the stack rolls back

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the five-phase CloudFront-OAC forbidden-troubleshoot lifecycle (deploy, setup, solve, cleanup, destroy) never leaves phase 1 — CreateStack settles ROLLBACK_COMPLETE because the template's AWS::S3::Bucket resource ends CREATE_FAILED. Failing check id: cloudfront__s3.e2e-cloudfront-oac-s-forbidden-troubleshoot-lifecycle.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own Region (CreateBucketConfiguration.LocationConstraint = that Region outside us-east-1); the bucket resource reaches ResourceStatus CREATE_COMPLETE and the stack reaches StackStatus CREATE_COMPLETE, after which the distribution with its origin access control can be exercised — the un-granted bucket answering 403 through the edge, the bucket policy added to fix it, and the teardown. Smithy (com.amazonaws.cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE; ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED. Smithy (com.amazonaws.s3#CreateBucket) models only BucketAlreadyExists and BucketAlreadyOwnedByYou — AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose Region does not match the addressed endpoint and is never a correct answer to a CreateBucket addressed to and signed for the caller's own Region. Recorded behavior: the check's own direct s3 calls, signed for the request Region, ARE accepted by this emulator; only the call CloudFormation makes for itself is refused.

Emulator: the bucket resource (logical id TenantServicesBucket) ends CREATE_FAILED with ResourceStatusReason: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest), and the stack reaches ROLLBACK_COMPLETE. The fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the two Region names are values (the Region signed for and the Region the emulator expects — us-west-2 and us-east-1 in this run), and ids, token, attempt count and generated names are per-run values. Hypothesis (stated by neither the model nor the recording): CloudFormation's in-process S3 client signs for the stack's Region while the S3 front-end's credential-scope gate fixes the expected Region at us-east-1 for internally originated calls.

Why: the client cannot deploy the reference estate at all, so none of the OAC behavior the lifecycle exists to exercise — the 403 an un-granted bucket returns through the distribution, the bucket-policy remedy that turns it into a 200, and the ordered teardown — is reachable. Four of the five phases are never attempted and the single observable outcome is a rolled-back stack.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the Region/endpoint its in-process S3 client resolves — equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a regional bucket. Open issues report the same Region gate behind other front doors and do NOT carry this replay key, e.g. 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md and 20261227T082950Z-cloudformation-s3-sts-the-aws-s3-bucketpolicy-lifecycle.md.

Traces: cloudfront__s3.e2e-cloudfront-oac-s-forbidden-troubleshoot-lifecycle.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: service heading `cloudfront__s3` scored 35/36 (97%), 1 failed, and that failure is net-new.

Expected (AWS): phase 1 deploy reaches StackStatus 'CREATE_COMPLETE' with the bucket resource CREATE_COMPLETE, and phases 2-5 then run.

Actual (emulator): AssertionError: [phase 1/5 deploy] stack <name> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE: ['TenantServicesBucket: Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)']

The Region pair, request ids, token and generated names are this run's values; the requirement is that CreateBucket succeeds for a bucket in the request's Region and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 Region and replay simparity-behavioral-aws-v1, re-running cloudfront__s3.e2e-cloudfront-oac-s-forbidden-troubleshoot-lifecycle.
2. Or directly: CreateStack with Resources containing an AWS::S3::Bucket with an explicit BucketName plus an AWS::CloudFront::OriginAccessControl and an AWS::CloudFront::Distribution whose S3 origin uses that OAC (the CloudFront control plane addressed in us-east-1, the stack and the bucket in the caller's Region).
3. Poll DescribeStacks until terminal and read DescribeStackEvents: observe the bucket logical id CREATE_FAILED with S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'", then ROLLBACK_COMPLETE.
4. Requirement: the bucket resource and the stack reach CREATE_COMPLETE so the OAC lifecycle (403 without a bucket policy, 200 after the OAC statement is added, then teardown) can be exercised.
