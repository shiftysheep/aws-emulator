Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__sts.cfn-s3-bucket-policy-create-update-in-place-replace-retained-then-delete
Issue-Key: cloudformation__s3__sts.cfn-s3-bucket-policy-create-update-in-place-replace-retained-then-delete|run#14|AssertionError|assert created["StackStatus"] == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: b67c690bd9d8a6af22ad47c178534c0850b6c78c

# cloudformation__s3__sts: the AWS::S3::BucketPolicy lifecycle stack never creates — its AWS::S3::Bucket resources fail, so CreateStack ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `b67c690bd9d8a6af22ad47c178534c0850b6c78c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares two AWS::S3::Bucket resources with explicit BucketNames plus an AWS::S3::BucketPolicy over one of them (UpdateReplacePolicy Retain) settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the whole bucket-policy lifecycle — create, in-place PolicyDocument update, retained replacement and delete — is never reached. Failing check: cloudformation__s3__sts.cfn-s3-bucket-policy-create-update-in-place-replace-retained-then-delete.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own region (CreateBucketConfiguration.LocationConstraint set to that region outside us-east-1); each bucket resource reaches ResourceStatus CREATE_COMPLETE, Ref resolves to the bucket name and Fn::Sub on its Arn resolves, the AWS::S3::BucketPolicy is applied with PutBucketPolicy, and the stack reaches StackStatus CREATE_COMPLETE. GetBucketPolicy then reads back exactly the templated document, and the document's Deny refuses a real PutObject with 403 AccessDenied whose message is "User: <caller arn> is not authorized to perform: s3:PutObject on resource: \"arn:<partition>:s3:::<bucket>/<key>\" with an explicit deny in a resource-based policy" — fixed text apart from the caller ARN, partition, bucket and key, which come from the request and state. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose region does not match the addressed endpoint/bucket region and is not a correct answer for a CreateBucket addressed to and signed for the caller's own region. Smithy (cloudformation): StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE — the value is well-formed, the terminal state is wrong.

Emulator: DescribeStacks settles the stack at ROLLBACK_COMPLETE (StackStatusReason absent/None in the replayed response), so nothing downstream is observable: no physical id for the policy, no GetBucketPolicy read-back, no explicit-deny PutObject refusal, no in-place update and no retained replacement. Sibling checks of the same template shape, replayed in this same run, quote the per-resource reason verbatim: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The fixed text there is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the region pair are values (the region signed for and the region the emulator expects — us-west-2 and us-east-1 in this run) and the ids, token, attempt count and generated names are per-run.

Why: a client cannot deploy the documented AWS::S3::BucketPolicy pattern at all outside us-east-1 — the buckets it attaches to never exist and the stack tears itself down, so neither the policy's effect on real data-plane calls nor its update/replacement semantics (in-place PolicyDocument change, UpdateReplacePolicy Retain keeping the old bucket and its policy) are available.

Hypothesis (stated by neither the model nor the recording): the provisioner's in-process S3 client resolves an endpoint the emulator treats as us-east-1 while signing for the stack's region, or the S3 SigV4 credential-scope region gate fixes the expected region at us-east-1 for internally originated calls.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves — equivalently the S3 SigV4 credential-scope region check that insists on us-east-1 for a regional bucket. Once the stack creates, the AWS::S3::BucketPolicy arm's read-back, in-place update and retained-replacement handling are exercised for the first time.

Traces: cloudformation__s3__sts.cfn-s3-bucket-policy-create-update-in-place-replace-retained-then-delete.

Open issues that do NOT cover this check (none carries its replay key, and the suite did not mark it OWNED): 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md (its bucket cause is the BucketNamespace/BucketNamePrefix naming form, not an explicit BucketName) and 20261227T075453Z-cloudformation-s3-s3tables-an-aws-s3-bucket-declared.md — all are other service headings and other front doors onto the same region gate.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 382/435 passed; cloudformation__s3__sts scored 0/1.

Expected (AWS): DescribeStacks(...).Stacks[0].StackStatus == 'CREATE_COMPLETE' with both AWS::S3::Bucket resources and the AWS::S3::BucketPolicy CREATE_COMPLETE; GetBucketPolicy then returns the templated document verbatim, and a PutObject under the denied prefix is refused AccessDenied "User: <caller arn> is not authorized to perform: s3:PutObject on resource: \"arn:<partition>:s3:::<bucket>/<key>\" with an explicit deny in a resource-based policy".

Actual (emulator): AssertionError: create ended 'ROLLBACK_COMPLETE': None — the stack rolls back and DescribeStacks reports no StackStatusReason. Sibling checks deploying the same bucket shape in this run record the bucket row's reason as S3's 400 AuthorizationHeaderMalformed "the region 'us-west-2' is wrong; expecting 'us-east-1'" wrapped in CloudFormation's "Resource handler returned message: ... (RequestToken: <token>, HandlerErrorCode: InvalidRequest)" trailer.

The region pair, ids, token and generated stack/bucket names are this run's values; the requirement is that CloudFormation's CreateBucket for a bucket in the request's region succeeds and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running cloudformation__s3__sts.cfn-s3-bucket-policy-create-update-in-place-replace-retained-then-delete.
2. Or directly: CreateStack with Resources = {"BucketA": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique-a>"}}, "BucketB": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique-b>"}}, "Policy": {"Type": "AWS::S3::BucketPolicy", "UpdateReplacePolicy": "Retain", "Properties": {"Bucket": {"Ref": "BucketA"}, "PolicyDocument": {"Version": "2012-10-17", "Statement": [{"Effect": "Deny", "Principal": "*", "Action": "s3:PutObject", "Resource": {"Fn::Sub": "${BucketA.Arn}/locked/*"}}]}}}.
3. Poll DescribeStacks until no operation is in progress — observe StackStatus 'ROLLBACK_COMPLETE' with no StackStatusReason, and DescribeStackEvents showing the bucket logical ids CREATE_FAILED on S3's AuthorizationHeaderMalformed.
4. Requirement: CREATE_COMPLETE for both buckets, the policy and the stack; GetBucketPolicy reads the templated document back, a PutObject under the denied prefix is refused with S3's explicit-deny AccessDenied message, an UpdateStack that only changes PolicyDocument updates the policy in place keeping its physical id, and moving the policy's Bucket replaces it while UpdateReplacePolicy Retain keeps the old bucket and its policy.
