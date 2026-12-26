Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__efs.dual-stack-mount-target-addresses-match-its-network-interface ec2__efs.dual-stack-mount-target-in-ipv4-only-subnet-rejected
Issue-Key: ec2|DescribeNetworkInterfaces|InvalidNetworkInterfaceID.NotFound
Issue-Key: ec2__efs.dual-stack-mount-target-in-ipv4-only-subnet-rejected|run#20|AssertionError|assert got == ("BadRequest", "The provided subnet does not have dual stack support"), (
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# ec2__efs: 2 net-new causes — a mount target's NetworkInterfaceId names no EC2 network interface, and the IPv4-only-subnet DUAL_STACK refusal is re-worded

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMountTarget

## Description
Two net-new root causes where EFS mount targets meet EC2.

Cause 1 of 2: CreateMountTarget reports a NetworkInterfaceId that EC2 does not know about.
AWS: Smithy (com.amazonaws.efs) CreateMountTarget returns MountTargetDescription with NetworkInterfaceId, and AWS creates a real elastic network interface in the requested subnet for every mount target: DescribeNetworkInterfaces(NetworkInterfaceIds=[<that id>]) returns exactly one interface, sitting in the mount target's SubnetId/VpcId, whose PrivateIpAddress equals the mount target's IpAddress, whose Ipv6Addresses hold exactly the mount target's Ipv6Address for a DUAL_STACK target, and whose Groups are exactly the SecurityGroups the call requested (recorded behavior: the check reads that interface back through EC2).
Emulator: the mount target is created and reports an eni-… id, but EC2 has no such interface — DescribeNetworkInterfaces refuses with 400 InvalidNetworkInterfaceID.NotFound "The networkInterface ID '<eni-id>' does not exist" (fixed text "The networkInterface ID '" + the requested id + "' does not exist"). The id is minted by EFS without ever being materialised in EC2 state.
Why: the mount target's interface is the client's handle for the mount: security-group changes, IP inspection, ENI-level permissions and cleanup all go through EC2. A client that takes NetworkInterfaceId from CreateMountTarget and passes it to EC2 — the documented flow — gets a not-found for a resource AWS says exists, and cannot verify or manage the mount target's addressing or groups at all.
Fix: EFS CreateMountTarget's state component must create the backing network interface in the shared EC2 state (subnet, VPC, private IPv4, any IPv6 address, requested security groups) and DeleteMountTarget must remove it, rather than only generating an id.
Traces: ec2__efs.dual-stack-mount-target-addresses-match-its-network-interface.

Cause 2 of 2: the DUAL_STACK-in-an-IPv4-only-subnet refusal carries the emulator's own sentence.
AWS: CreateMountTarget with IpAddressType DUAL_STACK in a subnet that has no IPv6 CIDR block is refused with 400 BadRequest (Smithy: CreateMountTarget errors include BadRequest @httpError 400) and the fixed message "The provided subnet does not have dual stack support" — the whole sentence is fixed text, with no value interpolated from the request.
Emulator: the code is right (BadRequest) but the message reads "IpAddressType DUAL_STACK needs an IPv6 CIDR block, and subnet <subnet-id> has none" — the emulator's own wording, with the requested subnet id interpolated into a sentence AWS does not parameterise.
Why: clients and operators branch on this message to distinguish "subnet is not dual-stack" from other BadRequest causes of CreateMountTarget (bad address, bad address type); a reworded, value-bearing message breaks that branching and leaks a different diagnosis than AWS's.
Fix: EFS CreateMountTarget's IpAddressType/subnet validation — the BadRequest message it emits.
Traces: ec2__efs.dual-stack-mount-target-in-ipv4-only-subnet-rejected.

## Evidence
Cause 1 — Expected: DescribeNetworkInterfaces(NetworkInterfaceIds=[<CreateMountTarget NetworkInterfaceId>]) returns one interface in the mount target's subnet/VPC with PrivateIpAddress == the mount target's IpAddress, Ipv6Addresses == [the mount target's Ipv6Address] and Groups == the requested security groups. Actual: botocore.exceptions.ClientError: An error occurred (InvalidNetworkInterfaceID.NotFound) when calling the DescribeNetworkInterfaces operation: The networkInterface ID '<eni-id>' does not exist.
Cause 2 — Expected (code, message): ('BadRequest', 'The provided subnet does not have dual stack support'). Actual: ('BadRequest', 'IpAddressType DUAL_STACK needs an IPv6 CIDR block, and subnet <subnet-id> has none').

## Steps to Reproduce
Cause 1: create a VPC with an IPv6 block and a dual-stack subnet, a security group, and an available EFS file system; call CreateMountTarget(FileSystemId, SubnetId, SecurityGroups=[sg], IpAddressType='DUAL_STACK'); take NetworkInterfaceId from the response and call ec2 DescribeNetworkInterfaces(NetworkInterfaceIds=[it]) — it is refused as not found.
Cause 2: create a VPC/subnet with an IPv4 CIDR only and an available file system; call CreateMountTarget(..., IpAddressType='DUAL_STACK') and read the error code and message.
