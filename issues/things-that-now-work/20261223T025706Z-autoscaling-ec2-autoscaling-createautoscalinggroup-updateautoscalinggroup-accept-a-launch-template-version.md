Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2.launch-template-with-a-missing-image-accepted-but-group-create-rejected
Issue-Key: autoscaling__ec2.launch-template-with-a-missing-image-accepted-but-group-create-rejected|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# autoscaling: CreateAutoScalingGroup/UpdateAutoScalingGroup accept a launch-template version whose ImageId names no AMI

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
One root cause, grounded in one failing behavioural check listed under `### autoscaling__ec2`.

Cause 1 of 1: Auto Scaling never validates the AMI referenced by the launch-template version a group is created on or moved to.

AWS: Smithy (autoscaling) — CreateAutoScalingGroup/UpdateAutoScalingGroup take `LaunchTemplate: LaunchTemplateSpecification{LaunchTemplateId, LaunchTemplateName, Version}` and declare the common `ValidationError` (`ValidationErrorException`, HTTP 400). EC2 itself stores a launch template naming a nonexistent image without complaint (that half of the recording succeeds, and DescribeImages on the id answers `InvalidAMIID.NotFound`), but Auto Scaling resolves the template version when the group is created or updated and refuses it. Recorded refusal: HTTP 400, error code `ValidationError`, message `You must use a valid fully-formed launch template. The image id '[<image id>]' does not exist`. Fixed text: `You must use a valid fully-formed launch template. The image id '[` … `]' does not exist`; the only variable part is the ImageId taken from the resolved launch-template version. AWS also leaves no group behind, and a refused UpdateAutoScalingGroup leaves the group on its previous version.

Emulator: accepts the create. `CreateAutoScalingGroup` on version 1 of a template whose `LaunchTemplateData.ImageId` is a nonexistent AMI answers HTTP 200 with an empty body (only ResponseMetadata), so the group is actually created; the same omission means `UpdateAutoScalingGroup` back onto that version is also accepted. No AMI resolution happens on either path.

Why: a client that relies on Auto Scaling catching a bad AMI at group-create time gets a group it believes is healthy. The group will then never be able to launch an instance, and the caller never sees the `ValidationError` that tells it which image id is wrong — the failure surfaces much later, as scaling activities that cannot fulfil capacity, or not at all when desired capacity is 0.

Fix: the CreateAutoScalingGroup and UpdateAutoScalingGroup handlers' validation of `LaunchTemplate` — resolve the named template version and refuse with `ValidationError` and the message above when its ImageId names no image; the refusal must be effect-free (no group created, and no version change on an existing group).

Traces: autoscaling__ec2.launch-template-with-a-missing-image-accepted-but-group-create-rejected.

## Evidence
Check autoscaling__ec2.launch-template-with-a-missing-image-accepted-but-group-create-rejected:

Expected (real AWS), for both CreateAutoScalingGroup on version 1 and UpdateAutoScalingGroup back to version 1:
  code    = 'ValidationError'
  message = "You must use a valid fully-formed launch template. The image id '[ami-12345678]' does not exist"
  effect  = no group left behind by the refused create; the refused update leaves the group on version 2

Actual (emulator), on the create:
  AssertionError: the call was expected to be refused but was accepted: {'ResponseMetadata': {'RequestId': '<id>', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '279', ...}, 'RetryAttempts': 0}}

The preconditions the check asserts before that point all held against the emulator: DescribeImages on the image id answered InvalidAMIID.NotFound, and DescribeLaunchTemplateVersions read version 1 back with that ImageId — so the group was created on a template version whose AMI demonstrably does not exist.

## Steps to Reproduce
1. ec2 DescribeImages(ImageIds=['ami-12345678']) -> confirm InvalidAMIID.NotFound.
2. ec2 CreateVpc(CidrBlock='10.47.0.0/16'); CreateSubnet in an AZ that offers t3.micro.
3. ec2 CreateLaunchTemplate(LaunchTemplateName=<name>, LaunchTemplateData={'ImageId':'ami-12345678','InstanceType':'t3.micro'}); confirm DescribeLaunchTemplateVersions(Versions=['1']) reads that ImageId back.
4. autoscaling CreateAutoScalingGroup(AutoScalingGroupName=<g>, MinSize=0, MaxSize=1, DesiredCapacity=0, VPCZoneIdentifier=<subnet>, LaunchTemplate={'LaunchTemplateId':<lt id>,'Version':'1'}).
   Expect ValidationError "You must use a valid fully-formed launch template. The image id '[ami-12345678]' does not exist"; observe HTTP 200 and a created group.
5. ec2 CreateLaunchTemplateVersion(SourceVersion='1', LaunchTemplateData={'ImageId':'resolve:ssm:/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64'}) -> version 2; CreateAutoScalingGroup on version 2 succeeds.
6. autoscaling UpdateAutoScalingGroup(AutoScalingGroupName=<g>, LaunchTemplate={'LaunchTemplateId':<lt id>,'Version':'1'}) -> expect the same ValidationError and the group still on version 2.
