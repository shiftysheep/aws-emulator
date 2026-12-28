Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda__s3__secretsmanager.deploy-cfn-role-trusts-s3-service-for-batch-operations
Issue-Key: dynamodb__lambda__s3__secretsmanager.deploy-cfn-role-trusts-s3-service-for-batch-operations|_deploy_cfn#8|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# dynamodb__lambda__s3__secretsmanager: the S3 Batch Operations deploy stack ends ROLLBACK_COMPLETE — its AWS::S3::Bucket create is refused by S3 with AuthorizationHeaderMalformed ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack declaring an AWS::S3::Bucket with a valid explicit BucketName alongside two AWS::IAM::Role resources and an AWS::Lambda::Function settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, because the bucket resource's create is refused. Failing check: dynamodb__lambda__s3__secretsmanager.deploy-cfn-role-trusts-s3-service-for-batch-operations.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own region (CreateBucketConfiguration.LocationConstraint = that region outside us-east-1); the resource reaches ResourceStatus CREATE_COMPLETE, Ref resolves to the bucket name — which the sibling roles' inline policies interpolate through Fn::Sub "arn:aws:s3:::${Bucket}" — and the stack reaches StackStatus CREATE_COMPLETE with Outputs BucketName/FunctionArn/BatchRoleArn resolved. Smithy (cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE, ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the values are well-formed, the terminal state is wrong. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose region does not match the addressed endpoint/bucket region, and AWS does not answer it for a CreateBucket addressed to and signed for the caller's own region. Recorded behavior: the check's own direct s3 PutObject/CreateBucket calls signed for the request region are accepted by this emulator.

Emulator: the stack settles at ROLLBACK_COMPLETE, so _deploy_cfn never returns the stack Outputs. This check's replay output carries only the terminal status; sibling CloudFormation checks that declare the same plain AWS::S3::Bucket quote the per-resource reason verbatim: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: …" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the region names are values (the region signed for and the region the emulator expects — us-west-2 and us-east-1 in this run) and ids/token/attempt count are per-run. Hypothesis (neither modelled nor recorded): the provisioner's in-process S3 client addresses an endpoint the emulator resolves as us-east-1 while signing for the stack's region, or the S3 credential-scope region gate fixes the expected region at us-east-1 for internally originated calls.

Why: the documented S3 Batch Operations bootstrap — bucket, Lambda execution role, tagging function and a role trusting batchoperations.s3.amazonaws.com in one stack — cannot be deployed at all outside us-east-1, and every behavior behind it (the batch job assuming that role, invoking the function per object and the resulting object tags) is unreachable.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves — equivalently the S3 sigv4 credential-scope region check that insists on us-east-1 for a regional bucket; file and line citations are under Traces/Evidence.

Traces: dynamodb__lambda__s3__secretsmanager.deploy-cfn-role-trusts-s3-service-for-batch-operations.

Open issues that do NOT cover this: 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md, 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md and 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md describe the same S3 region gate behind other service headings and carry none of this check's replay keys.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 4/88 passed; dynamodb__lambda__s3__secretsmanager scored 0/1, the one failure net-new.

Expected (AWS): the stack reaches StackStatus 'CREATE_COMPLETE' and its Outputs resolve BucketName (Ref Bucket), FunctionArn and BatchRoleArn, after which the S3 Batch Operations job created with that role completes and the Lambda-applied object tag processed=true is readable on every manifest object.

Actual (emulator):
  File "check_dynamodb__lambda__s3__secretsmanager_deploy_cfn_role_trusts_s3_service_for_batch_operations.py", line 311, in _deploy_cfn
    raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
  AssertionError: Stack sim2real-xsvc-stk-4469b2692e00 ended in ROLLBACK_COMPLETE

The reason sibling checks record on the bucket row: Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, …) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: …" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The stack name, region pair and ids are this run's values; the requirement is that the bucket is created in the request's region and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running dynamodb__lambda__s3__secretsmanager.deploy-cfn-role-trusts-s3-service-for-batch-operations.
2. Or directly: CreateStack with Resources = {"Bucket": AWS::S3::Bucket {BucketName: <unique lower-case name>}, "LambdaExecRole": AWS::IAM::Role trusting lambda.amazonaws.com with an inline policy over Fn::Sub "arn:aws:s3:::${Bucket}/*", "TaggerFn": AWS::Lambda::Function (python3.12, inline ZipFile), "BatchOpsRole": AWS::IAM::Role trusting batchoperations.s3.amazonaws.com} and Outputs Ref Bucket / Fn::GetAtt TaggerFn.Arn / Fn::GetAtt BatchOpsRole.Arn.
3. Poll DescribeStacks until terminal — observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE, and read the bucket row's ResourceStatusReason in DescribeStackEvents (S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'"), although the same client's s3.create_bucket for that region succeeds against the same emulator.
4. Requirement: the bucket resource and the stack reach CREATE_COMPLETE with the three Outputs resolved, so the s3control CreateJob/LambdaInvoke batch job can run to Complete and tag the manifest objects.
