Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__s3__s3control.cfn-s3-access-point-empty-vpc-id-rejected-while-a-real-vpc-id-deploys
Issue-Key: cloudformation__ec2__s3__s3control.cfn-s3-access-point-empty-vpc-id-rejected-while-a-real-vpc-id-deploys|run#11|AssertionError|assert state == "CREATE_COMPLETE", f"the real-VPC twin settled as {state!r}"
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# cloudformation__ec2__s3__s3control: the VPC-scoped access-point twin stack ends ROLLBACK_COMPLETE — its AWS::S3::Bucket create is refused by S3 with AuthorizationHeaderMalformed ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack declaring an AWS::EC2::VPC, an AWS::S3::Bucket with a valid explicit BucketName and an AWS::S3::AccessPoint whose VpcConfiguration.VpcId Refs that VPC settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, because the bucket resource's create is refused. Failing check: cloudformation__ec2__s3__s3control.cfn-s3-access-point-empty-vpc-id-rejected-while-a-real-vpc-id-deploys.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own region (CreateBucketConfiguration.LocationConstraint = that region outside us-east-1); the resource reaches ResourceStatus CREATE_COMPLETE, the access point referencing the stack's VPC is created with NetworkOrigin 'VPC', and the stack reaches StackStatus CREATE_COMPLETE. Smithy (cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE, ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the values are well-formed, the terminal state is wrong. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose region does not match the addressed endpoint/bucket region, and AWS does not answer it for a CreateBucket addressed to and signed for the caller's own region. Recorded behavior: this check's own direct s3 calls, signed for the request region, are accepted by the emulator.

Emulator: DescribeStacks settles the twin stack at ROLLBACK_COMPLETE. This check's replay output carries only the terminal status; sibling checks deploying the same bucket+access-point shape quote the per-resource reason verbatim: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: …" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the region names are values (the region signed for, and the region the emulator expects — us-west-2 and us-east-1 in this run), and ids/token/attempt count are per-run. Hypothesis (neither modelled nor recorded): the provisioner's in-process S3 client addresses an endpoint the emulator resolves as us-east-1 while signing for the stack's region, or the S3 credential-scope region gate fixes the expected region at us-east-1 for internally originated calls.

Why: a client cannot deploy a VPC-scoped S3 access point the documented way — VPC, bucket and access point in one stack. The positive control never comes up, so the VPC network origin S3 derives is unobservable, and the negative half of the behavior (an empty VpcId clearing stack validation and then being refused at the access point's create) cannot be told apart from a bucket failure.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves — equivalently the S3 sigv4 credential-scope region check that insists on us-east-1 for a regional bucket; file and line citations are under Traces/Evidence.

Traces: cloudformation__ec2__s3__s3control.cfn-s3-access-point-empty-vpc-id-rejected-while-a-real-vpc-id-deploys.

Open issues that do NOT cover this: 20261226T021302Z-cloudformation-ec2-s3-s3control-a-stack-whose-aws.md (an AWS::S3::AccessPoint declared without a Name — this template names its access point — and it owns a different check's replay key) and 20261109T211344Z-cloudformation-ec2-s3-s3control-no-aws-s3express-resource.md (the missing AWS::S3Express resource type). 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md and 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md report the same S3 region gate behind other front doors.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 4/88 passed; cloudformation__ec2__s3__s3control scored 0/3, with 2 of the 3 failures OWNED by existing issues and skipped.

Expected (AWS): the twin stack (VPC + bucket + access point Ref-ing the VPC) reaches StackStatus 'CREATE_COMPLETE', DescribeVpcs resolves the VPC by its physical id, and GetAccessPoint reports NetworkOrigin 'VPC' with VpcConfiguration.VpcId equal to that VPC.

Actual (emulator):
  File "check_cloudformation__ec2__s3__s3control_cfn_s3_access_point_empty_vpc_id_rejected_while_a_real_vpc_id_deploys.py", line 98, in run
    assert state == "CREATE_COMPLETE", f"the real-VPC twin settled as {state!r}"
  AssertionError: the real-VPC twin settled as 'ROLLBACK_COMPLETE'

The reason sibling checks record on the bucket row: Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, …) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: …" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). Region pair, ids and generated names are this run's values; the requirement is that the bucket is created in the request's region and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running cloudformation__ec2__s3__s3control.cfn-s3-access-point-empty-vpc-id-rejected-while-a-real-vpc-id-deploys.
2. Or directly: CreateStack with Resources = {"Lan": {"Type": "AWS::EC2::VPC", "Properties": {"CidrBlock": "10.77.0.0/16"}}, "Objects": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name>"}}, "Door": {"Type": "AWS::S3::AccessPoint", "Properties": {"Bucket": {"Ref": "Objects"}, "Name": "<unique name>", "VpcConfiguration": {"VpcId": {"Ref": "Lan"}}}}}.
3. Poll DescribeStacks until terminal — observe ROLLBACK_COMPLETE, and DescribeStackEvents showing the bucket logical id CREATE_FAILED with S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'".
4. Requirement: CREATE_COMPLETE for the bucket, the access point and the stack, with GetAccessPoint reporting NetworkOrigin 'VPC' and the stack's VPC id.
