Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2.cfn-cidr-computed-blocks-accepted-by-ec2-and-bad-count-rejected cloudformation__ec2.deploy-ec2-network-interface-and-volume-attachment-read-back-and-removed
Issue-Key: cloudformation__ec2.cfn-cidr-computed-blocks-accepted-by-ec2-and-bad-count-rejected|_error#30|AssertionError|raise AssertionError("call unexpectedly succeeded; expected it to raise a ClientError")
Issue-Key: cloudformation__ec2.deploy-ec2-network-interface-and-volume-attachment-read-back-and-removed|run#19|AssertionError|assert [e["NetworkInterfaceId"] for e in enis] == [eni_id], (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2
Issue-Commit: 81bea19b6f9f1c44d5664e812d6324873596ebf6

# cloudformation__ec2: 2 net-new causes — an Fn::Cidr count above 256 is accepted instead of refused, and a stack-created NetworkInterfaceAttachment is invisible to the DescribeNetworkInterfaces attachment.* filters

> _Note: this issue was identified against the code base at commit `81bea19b6f9f1c44d5664e812d6324873596ebf6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two independent net-new root causes in the cloudformation__ec2 surface, each grounded in one failing behavioral check. Each cause must be closed separately before this issue is submitted.

=== Cause 1 of 2: CreateStack accepts a template whose Fn::Cidr asks for more than 256 subnets instead of refusing it at the template interpreter ===

AWS: recorded behavior only — Fn::Cidr is a CloudFormation template intrinsic, not a modelled shape, so no Smithy trait governs it; the CloudFormation user guide fixes its count range at 1 to 256. A CreateStack whose template resolves `Fn::Cidr[<block>, 300, <cidrBits>]` is refused BEFORE any resource is provisioned, with HTTP 400, error code `ValidationError` and the message `Template error: Template error: invalid count (300) of subnets requested. Count must be 1 to 256`. The fixed text of that message is `Template error: Template error: invalid count (` ... `) of subnets requested. Count must be 1 to 256`; the only variable part is the count taken from the template (300 in the recording). Because the whole template is refused, no stack exists afterwards: DescribeStacks on that name answers `ValidationError` with `Stack with id <stack-name> does not exist`, where the stack name is the value from the request.

Emulator: `cloudformation.CreateStack` ACCEPTS the over-count template and returns a StackId — no ClientError is raised at all (the check's refusal helper reports `call unexpectedly succeeded; expected it to raise a ClientError`). So neither the status, the error code nor the message exists, and a stack is created from a template AWS rejects. The sibling arm of the same check — a computed /31 that EC2 itself must refuse — is never reached.

Why: a client that relies on CloudFormation to validate Fn::Cidr arithmetic up front (a CI template-lint gate, a `create-stack` wrapper that treats a ValidationError as "bad template, nothing changed") gets a StackId instead of a refusal. It then believes a template that AWS would never deploy is deployable, and whatever the emulator did create for the 300-subnet request is an artefact that has no counterpart on AWS; the subsequent DescribeStacks-must-be-absent contract is broken too.

Fix: the cloudformation service's template intrinsic evaluation for Fn::Cidr (its count-range pre-flight), which must refuse the request with ValidationError and the message above before any resource handler runs. The open issue 20261102T101202Z-cloudformation-9-net-new-root-causes-intrinsics-fn.md covers Fn::Cidr under the `cloudformation` service token for other arms of the intrinsic and does not carry this check's replay key or name the count-ceiling refusal; it does not cover this cause.

Traces: cloudformation__ec2.cfn-cidr-computed-blocks-accepted-by-ec2-and-bad-count-rejected.

=== Cause 2 of 2: an AWS::EC2::NetworkInterfaceAttachment created by a stack is not queryable through the DescribeNetworkInterfaces attachment.instance-id / attachment.device-index filters ===

AWS: Smithy `com.amazonaws.ec2#NetworkInterface.Attachment` targets `NetworkInterfaceAttachment`, whose members are `AttachmentId`, `InstanceId`, `DeviceIndex`, `DeleteOnTermination`, `Status`, `AttachTime`, `NetworkCardIndex`, `InstanceOwnerId`, `EnaSrdSpecification`, `EnaQueueCount`. The `attachment.instance-id` and `attachment.device-index` filter names of DescribeNetworkInterfaces are documented on that operation (recorded behavior for the filter semantics). Once a stack's `AWS::EC2::NetworkInterfaceAttachment` (InstanceId = the stack's instance, NetworkInterfaceId = the stack's ENI, DeviceIndex = 1) reaches CREATE_COMPLETE, DescribeNetworkInterfaces with `Filters=[{attachment.instance-id: <instance>}, {attachment.device-index: "1"}]` returns exactly that one interface, and its `Attachment` reports `AttachmentId` equal to the attachment resource's Ref value, `InstanceId` equal to the instance and `DeviceIndex` 1.

Emulator: the stack reaches CREATE_COMPLETE and publishes the ENI id as a stack output, but the filtered DescribeNetworkInterfaces returns an EMPTY list — the interface the stack attached is not matched by either attachment filter, so the attachment was never written to the ec2 service's interface state (or the attachment.* filters are not evaluated). The following assertions on `Attachment.AttachmentId`, `Attachment.InstanceId` and `Attachment.DeviceIndex` are therefore unreachable and in scope of the same cause.

Why: a client enumerates interfaces by `attachment.instance-id` to learn which ENIs an instance holds and at which device index — ENI rebalancing, secondary-interface teardown, "is this index free?" pre-flight, and any inventory that reconciles an instance against its interfaces. With the filters returning nothing, every such client concludes the device index is free and the ENI is unattached: it attaches a second interface at the same index or deletes an interface that is in use.

Fix: the AWS::EC2::NetworkInterfaceAttachment resource handler in the cloudformation service plus the ec2 service's network-interface state it writes through (AttachNetworkInterface) and DescribeNetworkInterfaces' attachment.instance-id / attachment.device-index filter evaluation. The open issue 20261118T013945Z-cloudformation-ec2-3-net-new-causes-a-delete.md (cause 3) reports the same attachment never appearing on the interface for a DIFFERENT check (deploy-ec2-network-interface-attachment-delete-on-termination-round-trip-and-delete) and does not carry this check's replay key, so it does not cover this one; a fixer should treat them together.

Traces: cloudformation__ec2.deploy-ec2-network-interface-and-volume-attachment-read-back-and-removed.

## Evidence
Cause 1 — cloudformation__ec2.cfn-cidr-computed-blocks-accepted-by-ec2-and-bad-count-rejected [mismatch], at the check's line 251 (arm 1 of run()):
  AssertionError: call unexpectedly succeeded; expected it to raise a ClientError
  raised from the check's `_error(lambda: cfn.create_stack(StackName=<over-count stack>, TemplateBody=_one_subnet_template("10.45.0.0/16", 300, 8, 299), Tags=[...]))`.
  Expected (AWS): the call is refused — HTTP 400, Error.Code `ValidationError`, Error.Message `Template error: Template error: invalid count (300) of subnets requested. Count must be 1 to 256` (fixed text around the count, the count itself taken from the template), and DescribeStacks on that stack name then answers `ValidationError` / `Stack with id <stack-name> does not exist`.
  Actual (emulator): create_stack returned normally (a StackId), so no status, no error code and no message were produced.
  Earlier assertions in the same check pass: the happy-path Fn::Cidr blocks computed for 6 x /24 out of 10.44.0.0/16 and 4 x /28 out of 10.44.0.0/24 match the stdlib `ipaddress` reference and are recorded verbatim by EC2.

Cause 2 — cloudformation__ec2.deploy-ec2-network-interface-and-volume-attachment-read-back-and-removed [mismatch], at the check's line 267:
  AssertionError: interfaces at device index 1 of 'i-02feab78c16eb8dfd': [], Ref 'eni-00000000000000171'
  raised by `assert [e["NetworkInterfaceId"] for e in enis] == [eni_id]` where
  `enis = paginate(ec2, "describe_network_interfaces", "NetworkInterfaces", Filters=[{"Name": "attachment.instance-id", "Values": [instance_id]}, {"Name": "attachment.device-index", "Values": ["1"]}])`.
  Template: AWS::EC2::VPC + Subnet + SecurityGroup + Instance (SSM-resolved AMI) + NetworkInterface + NetworkInterfaceAttachment{DeviceIndex 1} + Volume + VolumeAttachment; the stack reached CREATE_COMPLETE and published InstanceId, EniId, EniPrivateIp, AttachmentId and VolumeId outputs, and the assertions on the instance's InstanceType/ImageId/SubnetId/SecurityGroups all passed.
  Expected (AWS): the filtered call returns exactly [<the stack's ENI id>], and that interface's `Attachment` carries AttachmentId == the stack's Ref value for the attachment, InstanceId == the stack's instance and DeviceIndex == 1.
  Actual (emulator): [] — no interface matches the attachment filters.
  The instance id 'i-02feab78c16eb8dfd' and the ENI id 'eni-00000000000000171' are this run's generated values and are not part of the requirement.
  Smithy: com.amazonaws.ec2#NetworkInterface.Attachment -> NetworkInterfaceAttachment{AttachmentId, InstanceId, DeviceIndex, DeleteOnTermination, Status, AttachTime, ...}.

## Steps to Reproduce
Cause 1:
1. Call cloudformation CreateStack with a template containing one AWS::EC2::VPC (CidrBlock 10.45.0.0/16) and one AWS::EC2::Subnet whose CidrBlock is `{"Fn::Cidr": [{"Fn::GetAtt": ["Vpc", "CidrBlock"]}, 300, 8]}` selected at index 299.
2. Observe: the call returns a StackId. AWS refuses it with HTTP 400 / ValidationError and the message `Template error: Template error: invalid count (300) of subnets requested. Count must be 1 to 256`.
3. Call DescribeStacks with that stack name: AWS answers ValidationError / `Stack with id <stack-name> does not exist` because nothing was created.

Cause 2:
1. CreateStack with AWS::EC2::VPC + Subnet + SecurityGroup + Instance + NetworkInterface + NetworkInterfaceAttachment{InstanceId: !Ref Instance, NetworkInterfaceId: !Ref Eni, DeviceIndex: '1'} + Volume + VolumeAttachment; wait for CREATE_COMPLETE.
2. Call ec2 DescribeNetworkInterfaces with Filters=[{Name: 'attachment.instance-id', Values: [<the stack's instance id>]}, {Name: 'attachment.device-index', Values: ['1']}].
3. Observe the response contains no interfaces. AWS returns the stack's ENI, with Attachment.AttachmentId equal to the attachment resource's Ref value, Attachment.InstanceId equal to the instance and Attachment.DeviceIndex equal to 1.

Re-replay: cloudformation__ec2.cfn-cidr-computed-blocks-accepted-by-ec2-and-bad-count-rejected, cloudformation__ec2.deploy-ec2-network-interface-and-volume-attachment-read-back-and-removed.
