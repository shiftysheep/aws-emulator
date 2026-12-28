Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudfront__s3.cfn-deploy-cloudfront-s3-missing-oac-negative apigateway__cloudfront__s3.cfn-deploy-cloudfront-s3-oac-stack-positive apigateway__cloudfront__s3.cfn-stack-update-cloudfront-origin-positive apigateway__cloudfront__s3.deploy-apigateway-role-trust-policy-positive apigateway__cloudfront__s3.deploy-apigateway-s3-integration-stack-positive apigateway__cloudfront__s3.deploy-cloudfront-s3-oac-stack-positive apigateway__cloudfront__s3.deploy-s3-role-trust-policy-positive
Issue-Key: apigateway__cloudfront__s3.cfn-deploy-cloudfront-s3-missing-oac-negative|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: apigateway__cloudfront__s3.cfn-deploy-cloudfront-s3-oac-stack-positive|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: apigateway__cloudfront__s3.cfn-stack-update-cloudfront-origin-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: apigateway__cloudfront__s3.deploy-apigateway-role-trust-policy-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: apigateway__cloudfront__s3.deploy-apigateway-s3-integration-stack-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: apigateway__cloudfront__s3.deploy-cloudfront-s3-oac-stack-positive|_deploy_cfn#3|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: apigateway__cloudfront__s3.deploy-s3-role-trust-policy-positive|_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# apigateway__cloudfront__s3: every CloudFormation deploy in this group ends ROLLBACK_COMPLETE — the template's AWS::S3::Bucket is refused by the emulator's own S3 with 400 AuthorizationHeaderMalformed ("expecting 'us-east-1'")

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: every CreateStack in this service group whose template declares an AWS::S3::Bucket settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, because the bucket resource's create is refused. Failing check ids: apigateway__cloudfront__s3.cfn-deploy-cloudfront-s3-missing-oac-negative, apigateway__cloudfront__s3.cfn-deploy-cloudfront-s3-oac-stack-positive, apigateway__cloudfront__s3.cfn-stack-update-cloudfront-origin-positive, apigateway__cloudfront__s3.deploy-apigateway-role-trust-policy-positive, apigateway__cloudfront__s3.deploy-apigateway-s3-integration-stack-positive, apigateway__cloudfront__s3.deploy-cloudfront-s3-oac-stack-positive, apigateway__cloudfront__s3.deploy-s3-role-trust-policy-positive.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own Region (CreateBucketConfiguration.LocationConstraint = that Region when it is outside us-east-1). The resource reaches ResourceStatus CREATE_COMPLETE, Ref resolves to the bucket name, the CloudFront/API Gateway/IAM resources declared beside it are then created and DescribeStacks reports StackStatus CREATE_COMPLETE. Smithy (com.amazonaws.cloudformation): StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE and ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the status values are well-formed; the terminal state is the wrong one. Smithy (com.amazonaws.s3#CreateBucket) models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose Region does not match the addressed endpoint, and it is never a correct answer to a CreateBucket addressed to, and signed for, the caller's own Region. Recorded behavior: the same checks' own direct s3 calls, signed for the request Region, ARE accepted by this emulator — only the call CloudFormation makes for itself is refused.

Emulator: DescribeStacks settles these stacks at ROLLBACK_COMPLETE. DescribeStackEvents records the bucket's logical id CREATE_FAILED with ResourceStatusReason: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest). In that reason the fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the two Region names are values (the Region signed for and the Region the emulator expects — us-west-2 and us-east-1 in this run), and the ids, request token, attempt count and generated bucket/stack names are per-run values and not part of the requirement. Hypothesis (stated by neither the model nor the recording): CloudFormation's in-process S3 client signs for the stack's Region while the S3 front-end's credential-scope gate fixes the expected Region at us-east-1 for internally originated calls.

Why: a client cannot deploy ANY template in this group — the documented CloudFront+S3+OAC stack, the API Gateway S3-integration stack and both IAM trust-policy stacks — outside us-east-1. CloudFormation answers ROLLBACK_COMPLETE with every resource torn down, so the OAC bucket-policy gate, the stack-update origin swap, and the apigateway.amazonaws.com / s3 role-assumption contracts behind the deploy can never be observed at all.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the Region/endpoint its in-process S3 client resolves — equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a regional bucket. Open issues report this same Region gate behind other front doors and do NOT carry these replay keys: 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T074935Z-events-firehose-s3-every-cloudformation-deploy-in-this.md, 20261227T092052Z-athena-glue-s3-every-cloudformation-deploy-rolls-back.md.

Traces: the seven failing check ids above.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: service heading `apigateway__cloudfront__s3` scored 50/61 (82%), 11 failed; the seven failures listed here are the ones not already owned by an open issue.

Expected (AWS): DescribeStacks(StackName=<stack>).Stacks[0].StackStatus == 'CREATE_COMPLETE' with the bucket resource CREATE_COMPLETE.

Actual (emulator), identical for all seven:
- cfn-deploy-cloudfront-s3-missing-oac-negative: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE
- cfn-deploy-cloudfront-s3-oac-stack-positive: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE
- cfn-stack-update-cloudfront-origin-positive: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE
- deploy-apigateway-role-trust-policy-positive: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE
- deploy-apigateway-s3-integration-stack-positive: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE
- deploy-cloudfront-s3-oac-stack-positive: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE
- deploy-s3-role-trust-policy-positive: AssertionError: Stack <name> ended in ROLLBACK_COMPLETE

The per-resource reason, quoted verbatim by sibling checks of the same template shape in this replay: Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The Region pair, ids, token and generated names are this run's values; the requirement is that CreateBucket succeeds for a bucket in the request's Region and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 Region and replay simparity-behavioral-aws-v1, re-running the seven check ids in trace_ids.
2. Or directly: CreateStack with Resources = {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name>"}}} and any CloudFront distribution / API Gateway / IAM role resource that Refs or Fn::GetAtts it.
3. Poll DescribeStacks until terminal: observe ROLLBACK_COMPLETE, and DescribeStackEvents showing the bucket logical id CREATE_FAILED with S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'" as its ResourceStatusReason.
4. Requirement: the bucket resource and the stack both reach CREATE_COMPLETE, and the stack's Outputs (BucketName, DistributionDomainName) resolve.
