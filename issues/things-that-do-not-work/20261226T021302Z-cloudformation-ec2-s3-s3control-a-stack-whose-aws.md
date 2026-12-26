Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__s3__s3control.cfn-s3-access-point-adding-vpc-configuration-replaces-it-under-a-new-name
Issue-Key: cloudformation__ec2__s3__s3control.cfn-s3-access-point-adding-vpc-configuration-replaces-it-under-a-new-name|run#9|AssertionError|assert row["StackStatus"] == "CREATE_COMPLETE", f"first deploy settled as {row['StackStatus']!r}"
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: ffc006cb70d9890ca2b728b4fd1e43b307699abb

# cloudformation__ec2__s3__s3control: a stack whose AWS::S3::AccessPoint omits the optional Name property fails creation and rolls back (ROLLBACK_COMPLETE)

> _Note: this issue was identified against the code base at commit `ffc006cb70d9890ca2b728b4fd1e43b307699abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: an AWS::S3::AccessPoint declared WITHOUT the optional `Name` property fails to create, so the whole stack settles ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
Failing check ids: cloudformation__ec2__s3__s3control.cfn-s3-access-point-adding-vpc-configuration-replaces-it-under-a-new-name.

AWS: `Name` is optional on AWS::S3::AccessPoint; when a template omits it, CloudFormation generates the physical resource id (the access point name) itself from the stack name, the logical id and a random suffix, and passes it to s3control CreateAccessPoint. Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820): CreateAccessPoint input Name is @required, @httpLabel, target AccessPointName @length min 3 max 255, bound to PUT /v20180820/accesspoint/{Name}; Bucket is @required; VpcConfiguration is optional. Nothing in the model or the recording makes the template-side Name mandatory, and a bucket+VPC+unnamed-access-point template is a legal stack: AWS settles it CREATE_COMPLETE and Ref on the access point resolves to the generated name. In this check the first deploy carries no VpcConfiguration at all (it is added by the second deploy), so the only thing distinguishing it from the stacks that do create in this run is the absent Name.
Emulator: the create never completes — DescribeStacks reports StackStatus 'ROLLBACK_COMPLETE' for the first deploy (AssertionError: first deploy settled as 'ROLLBACK_COMPLETE'). Stacks under the same suite that declare an explicit Name on the same resource type DO reach CREATE_COMPLETE in this same run, so the failing input is the omitted Name, not the access point resource type as such. Hypothesis: the resource provider forwards an empty/absent Name to CreateAccessPoint, which then fails the @required/@length(min 3) check and fails the resource.
Why: a client that templates an access point the ordinary way — letting CloudFormation name it, which is what every example that does not need a fixed name does — can never deploy the stack. The replacement semantics of create-only properties (adding VpcConfiguration must mint a new access point under a new generated name) can never be exercised either, and the rollback hides the real reason from the caller.
Fix: the CloudFormation resource provider for AWS::S3::AccessPoint — its physical-id generation for the create path — must synthesize a name when the template omits `Name` (stack name + logical id + unique suffix, truncated to the access point name rules) and use it both as the resource's physical id / Ref value and as CreateAccessPoint's Name.
Traces: cloudformation__ec2__s3__s3control.cfn-s3-access-point-adding-vpc-configuration-replaces-it-under-a-new-name.

Related but NOT covering this: open issue 20261127T121521Z-cloudformation-ec2-s3-s3control-the-s3control-accountid-host.md owns a different check under this heading (the unserved s3control host prefix); this failure happens earlier, at stack creation, and is a separate defect.

## Evidence
Behavioral suite: cloudformation__ec2__s3__s3control 0/3.

[mismatch] cloudformation__ec2__s3__s3control.cfn-s3-access-point-adding-vpc-configuration-replaces-it-under-a-new-name
  File "check_cloudformation__ec2__s3__s3control_cfn_s3_access_point_adding_vpc_configuration_replaces_it_under_a_new_name.py", line 86, in run
    assert row["StackStatus"] == "CREATE_COMPLETE", f"first deploy settled as {row['StackStatus']!r}"
  AssertionError: first deploy settled as 'ROLLBACK_COMPLETE'

Template of the first deploy (from the check):
  Resources:
    Data: AWS::S3::Bucket  {BucketName: <bucket>}
    Net:  AWS::EC2::VPC    {CidrBlock: 10.42.0.0/16, Tags: [...]}
    Gate: AWS::S3::AccessPoint {Bucket: {Ref: Data}}        <-- no Name property
  Outputs: GateName = {Ref: Gate}

Expected: DescribeStacks reports CREATE_COMPLETE and Ref Gate resolves to the CloudFormation-generated access point name (a 3-255 char name accepted by s3control CreateAccessPoint).
Actual: CREATE_COMPLETE is never reached; the stack settles ROLLBACK_COMPLETE.

Contrast inside the same run: cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket declares {"Bucket": {"Ref": "Store"}, "Name": <point>, "Tags": [...]} and its stack does create — it fails later, on a different cause.

## Steps to Reproduce
1. Boot the emulator.
2. create_stack with Resources {"Data": AWS::S3::Bucket with a BucketName, "Net": AWS::EC2::VPC with CidrBlock 10.42.0.0/16, "Gate": AWS::S3::AccessPoint with Properties {"Bucket": {"Ref": "Data"}} and NO "Name"} and Outputs {"GateName": {"Value": {"Ref": "Gate"}}}.
3. Poll describe_stacks until the status leaves *_IN_PROGRESS.
4. Observe StackStatus 'ROLLBACK_COMPLETE'; AWS reports 'CREATE_COMPLETE'.
5. After the fix the stack must reach CREATE_COMPLETE, Ref Gate must be the generated access point name, and s3control GetAccessPoint under that name must report the bucket.
6. Re-replay cloudformation__ec2__s3__s3control.cfn-s3-access-point-adding-vpc-configuration-replaces-it-under-a-new-name.
