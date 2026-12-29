Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-vpc-encryption-control-exclusion-outside-enum
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-vpc-encryption-control-exclusion-outside-enum ec2-security-group-ingress-protocol-cidr-and-duplicate-validation
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeVpcEncryptionControls|2xx->2xx|$.DescribeVpcEncryptionControlsResponse.vpcEncryptionControlSet.item.tagSet
Issue-Key: ec2|DescribeSecurityGroups|2xx->2xx|$.DescribeSecurityGroupsResponse.securityGroupInfo.item.ipPermissions.item
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: cd3c760d2390c754314869504ae2f15727c13fe5

# ec2 response state: VPC encryption control tags dropped and an extra security-group rule persisted (2 causes)

> _Note: this issue was identified against the code base at commit `cd3c760d2390c754314869504ae2f15727c13fe5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVpcEncryptionControls

## Description
Two net-new causes where a 200 response describes state that differs from AWS's: tags are not carried on a VPC encryption control, and a security group holds a rule AWS never accepted. Both are ec2; a fixer must close BOTH before submitting.

Cause 1 of 2: DescribeVpcEncryptionControls returns an empty tagSet for a control created with tags.
AWS: Smithy: VpcEncryptionControl.Tags -> TagList, xmlName 'tagSet', inside DescribeVpcEncryptionControlsResult.VpcEncryptionControls (xmlName 'vpcEncryptionControlSet'). Recorded behavior: a control created with TagSpecifications is described with a tagSet holding one item per tag, each with the key and value supplied on the create request.
Emulator: HTTP 200, but $.DescribeVpcEncryptionControlsResponse.vpcEncryptionControlSet.item.tagSet is serialized as an empty value instead of the item list - the tags supplied at create time are absent.
Why: a client that tags resources and then discovers or filters them by tag finds none; tag-driven inventory, cost allocation and tag filters all read an untagged resource where AWS reports a tagged one.
Fix: the VPC-encryption-control state and DescribeVpcEncryptionControls' serializer - the tags passed on create must be stored on the control and emitted as tagSet items.
Traces: ec2-create-vpc-encryption-control-exclusion-outside-enum#task#5.

Cause 2 of 2: DescribeSecurityGroups reports an ingress rule the group should not hold.
AWS: Smithy: DescribeSecurityGroups -> SecurityGroup.IpPermissions (xmlName 'ipPermissions', IpPermission items). Recorded behavior: after the fixture's sequence of authorize calls, the group holds exactly one ingress permission - tcp 80-80 with the one IPv4 range and the one IPv6 range it was authorized with; the later tcp 22 authorization carrying an IPv4-mapped IPv6 CIDR is refused, so it leaves no rule behind.
Emulator: HTTP 200 with two ipPermissions entries - the expected tcp/80 permission plus a second tcp 22-22 permission with an IPv4 range and an IPv4-mapped IPv6 CIDR. Hypothesis: the emulator accepted the authorize AWS refuses and persisted its rule.
Why: the group's effective ingress is wider than AWS would allow; a client reading back its rules sees a permission AWS never created, so rule reconciliation, drift detection and any security review of the group are wrong, and a subsequent revoke of that rule has no AWS counterpart.
Fix: AuthorizeSecurityGroupIngress' validation and the security-group state - reject the rule AWS rejects so it is never added to the group's ipPermissions.
Traces: ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#12.

## Evidence
Cause 1 - ec2-create-vpc-encryption-control-exclusion-outside-enum#task#5 (DescribeVpcEncryptionControls, 200 vs 200): $.DescribeVpcEncryptionControlsResponse.vpcEncryptionControlSet.item.tagSet type_mismatch - expected {'item': [{key,value}, {key,value}]} (the two tags supplied at create), got '' (empty).
Cause 2 - ec2-security-group-ingress-protocol-cidr-and-duplicate-validation#task#12 (DescribeSecurityGroups, 200 vs 200): $.DescribeSecurityGroupsResponse.securityGroupInfo.item.ipPermissions.item type_mismatch - expected the single tcp/80 permission, got a two-element list whose second element is tcp 22-22 with ipRanges 10.0.3.0/24 and ipv6Ranges ::ffff:10.0.0.0/104.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture ec2-create-vpc-encryption-control-exclusion-outside-enum step task#5: the described control carries no tagSet items.
4. Inspect fixture ec2-security-group-ingress-protocol-cidr-and-duplicate-validation step task#12: DescribeSecurityGroups returns two ipPermissions entries where the recording has one.
