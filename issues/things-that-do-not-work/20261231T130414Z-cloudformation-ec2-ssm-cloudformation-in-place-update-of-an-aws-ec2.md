Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance
Issue-Key: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance|run#28|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 228252d7974de642c5bbc1e7dde3ddf107b0d1ac

# CloudFormation in-place update of an AWS::EC2::Instance's security groups fails: ModifyInstanceAttribute with only Groups is refused as InvalidParameterCombination "No attributes specified."

> _Note: this issue was identified against the code base at commit `228252d7974de642c5bbc1e7dde3ddf107b0d1ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyInstanceAttribute

## Description
Cause 1 of 1: an UpdateStack that replaces an AWS::EC2::SecurityGroup (a GroupName change is a replacement property) must move the referencing AWS::EC2::Instance onto the new group in place. CloudFormation does that by calling EC2 ModifyInstanceAttribute with only the Groups member set. The emulator refuses that call, so the instance resource goes UPDATE_FAILED and the whole stack rolls back.

AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2) — ModifyInstanceAttribute input member `Groups` targets GroupIdStringList (xmlName "GroupId"), i.e. it IS one of the attributes the operation accepts; `Attribute`/`Value` are optional and are not required when a typed member such as Groups is supplied. A request naming InstanceId + Groups is accepted (empty output) and the instance's security-group membership becomes exactly that list; InvalidParameterCombination "No attributes specified." is what AWS returns only when NO attribute member at all is present. With the call accepted, the stack reaches UPDATE_COMPLETE, the replacement group is minted, the instance keeps its id and ends up in the new group alone, and the old group is deleted (DescribeSecurityGroups on it then returns InvalidGroup.NotFound "The security group '<group-id>' does not exist").

Emulator: the update ends UPDATE_ROLLBACK_COMPLETE with the instance resource (logical id "Target") UPDATE_FAILED and reason: Resource handler returned message: "No attributes specified. (Service: Ec2; Status Code: 400; Error Code: InvalidParameterCombination; Request ID: <id>; Proxy: null)". Fixed text of the message is "No attributes specified." with HTTP 400 and error code InvalidParameterCombination; the Service/Request ID parts are the SDK's per-run wrapper. The emulator therefore treats a Groups-only ModifyInstanceAttribute as a request with no attribute specified.

Why: a client that renames (or otherwise replaces) a security group referenced by an instance in the same stack can never complete the update — every such UpdateStack rolls back, and any CDK/CloudFormation estate that re-groups instances is stuck. The same refusal hits any direct SDK caller changing instance SG membership, the documented way to move an instance between groups.

Fix: EC2's ModifyInstanceAttribute handler and its "at least one attribute" validation — count the typed attribute members (Groups among them) when deciding whether any attribute was specified, and apply a Groups-only request to the instance's security-group membership.

Traces: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance.

## Evidence
Expected: group rename UpdateStack ends UPDATE_COMPLETE; the instance stays the same id, is attached only to the new group, and stays running.
Actual: UPDATE_ROLLBACK_COMPLETE; events: [('Target', 'UPDATE_FAILED', 'Resource handler returned message: "No attributes specified. (Service: Ec2; Status Code: 400; Error Code: InvalidParameterCombination; Request ID: 26f2f55d-55f9-3196-28bf-adb1e98f55af; Proxy: null)" (RequestToken: ..., HandlerErrorCode: InvalidRequest)')]
Assertion: check_cloudformation__ec2__ssm_deploy_ec2_3_group_rename_... line 118 — assert status == "UPDATE_COMPLETE".

## Steps to Reproduce
1. CreateStack with an AWS::EC2::SecurityGroup whose GroupName is a parameter, an AWS::EC2::Instance referencing it, plus a source group and an unrelated group; wait CREATE_COMPLETE.
2. UpdateStack with UsePreviousTemplate and a new TargetGroupName value so the group is replaced.
3. Poll DescribeStacks/DescribeStackEvents: the instance resource goes UPDATE_FAILED with InvalidParameterCombination "No attributes specified." and the stack rolls back.
Direct form: ec2.modify_instance_attribute(InstanceId=<id>, Groups=[<new-group-id>]) — refused with the same error instead of re-grouping the instance.
