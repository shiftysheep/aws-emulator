Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration
Issue-Key: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control|run#10|AssertionError|assert desc["StackStatus"] == "CREATE_COMPLETE", f"stack ended {desc['StackStatus']!r}"
Issue-Key: cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration|run#12|AssertionError|assert desc["StackStatus"] == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# cloudformation__s3: a stack declaring an AWS::S3::Bucket plus an AWS::S3::AccessPoint ends ROLLBACK_COMPLETE — the bucket's create is refused by S3 with AuthorizationHeaderMalformed ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket with a valid explicit BucketName plus an AWS::S3::AccessPoint that Refs it settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, because the bucket resource's create is refused. Failing checks: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control, cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own region (CreateBucketConfiguration.LocationConstraint = that region outside us-east-1); the resource reaches ResourceStatus CREATE_COMPLETE and Ref resolves to the bucket name, the access point over it is created, and the stack reaches StackStatus CREATE_COMPLETE — at which point S3 derives NetworkOrigin VPC from the declared VpcConfiguration (Internet when none is declared), and a second stack or a direct s3control CreateAccessPoint for the same name is refused AccessPointAlreadyOwnedByYou "Your previous request to create the named accesspoint succeeded and you already own it." Smithy (cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE, ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the values are well-formed, the terminal state is wrong. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose region does not match the addressed endpoint/bucket region and is not a correct answer for a CreateBucket addressed to and signed for the caller's own region. Recorded behavior: the checks' own direct s3 calls signed for the request region are accepted by this emulator.

Emulator: DescribeStacks settles the stack at ROLLBACK_COMPLETE. The replay output of these two checks carries only the terminal status; sibling checks deploying the same bucket+access-point template under the cloudformation__s3control heading quote the per-resource reason verbatim: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: …" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). In that message the fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'" and the two region names are values (the region signed for and the region the emulator expects — us-west-2 and us-east-1 in this run); ids, token and attempt count are per-run. Hypothesis (stated by neither the model nor the recording): the provisioner's in-process S3 client addresses an endpoint the emulator resolves as us-east-1 while signing for the stack's region, or the S3 credential-scope region gate fixes the expected region at us-east-1 for internally originated calls.

Why: the documented way to deploy an S3 access point — the bucket and the access point in one stack — cannot be deployed at all outside us-east-1. The client receives ROLLBACK_COMPLETE with every resource torn down, so neither the VPC/Internet NetworkOrigin S3 derives nor the name-already-held refusal a second create must get can ever be observed.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves — equivalently the S3 sigv4 credential-scope region check that insists on us-east-1 for a regional bucket; file and line citations are under Traces/Evidence.

Traces: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control, cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration.

Open issues that do NOT cover this: 20261226T021302Z-cloudformation-s3-the-s3control-account-id-host-prefix.md (the unserved s3control account-id host prefix, a verification step reached only after the stack deploys) and 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md (its bucket cause is the BucketNamespace/BucketNamePrefix naming form, not an explicit BucketName, and it carries neither of these replay keys). 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md, 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md and 20261227T071252Z-servicecatalog-3-causes-every-template-backed-provision-plan.md report the same region gate behind other front doors.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 4/88 passed; cloudformation__s3 scored 0/2, both failures net-new.

Expected (AWS): DescribeStacks(...).Stacks[0].StackStatus == 'CREATE_COMPLETE', the bucket resource CREATE_COMPLETE, then GetAccessPoint reporting NetworkOrigin 'VPC' with the declared VpcConfiguration.VpcId (or 'Internet' with none), and a duplicate create refused AccessPointAlreadyOwnedByYou "Your previous request to create the named accesspoint succeeded and you already own it."

Actual (emulator):
- deploy-access-point-name-held-by-a-stack-rejected-by-s3-control: AssertionError: stack ended 'ROLLBACK_COMPLETE'
- deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration: AssertionError: stack declaring NetworkOrigin ended 'ROLLBACK_COMPLETE', expected CREATE_COMPLETE

The reason recorded on the bucket row by sibling checks of the same template shape: Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, …) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: …" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). The region pair, ids and generated names are this run's values; the requirement is that CreateBucket succeeds for a bucket in the request's region and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control and cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration.
2. Or directly: CreateStack with Resources = {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name>"}}, "Point": {"Type": "AWS::S3::AccessPoint", "Properties": {"Bucket": {"Ref": "Bucket"}, "Name": "<unique name>"}}}.
3. Poll DescribeStacks until terminal — observe ROLLBACK_COMPLETE, and DescribeStackEvents showing the bucket's logical id CREATE_FAILED with S3's AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'" as its ResourceStatusReason.
4. Requirement: CREATE_COMPLETE for the bucket and the stack; GetAccessPoint then reports the NetworkOrigin S3 derives from the template's VpcConfiguration, and a direct CreateAccessPoint for the same name is refused AccessPointAlreadyOwnedByYou.
