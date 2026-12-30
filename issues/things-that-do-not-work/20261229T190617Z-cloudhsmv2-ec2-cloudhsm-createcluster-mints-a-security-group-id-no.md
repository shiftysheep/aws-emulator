Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudhsmv2__ec2.cluster-security-group-admits-only-itself-on-hsm-ports-and-goes-with-cluster cloudhsmv2__ec2.create-cluster-subnets-from-two-vpcs-rejected
Issue-Key: ec2|DescribeSecurityGroups|InvalidGroupId.Malformed
Issue-Key: cloudhsmv2__ec2.create-cluster-subnets-from-two-vpcs-rejected|run#20|AssertionError|assert refusal == (
Issue-Finder-Service: com.amazonaws.cloudhsmv2#BaldrApiService
Issue-Trace-Services: com.amazonaws.cloudhsmv2#BaldrApiService com.amazonaws.ec2#AmazonEC2
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# CloudHSM CreateCluster mints a security-group id no EC2 group exists for, and refuses two-VPC subnets with the wrong sentence

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Two root causes in the cloudhsmv2 emulator's CreateCluster, both observed through EC2 (the service heading the checks are listed under is `cloudhsmv2__ec2`).

Cause 1 of 2: the cluster's security group is a minted id only — no EC2 security group is ever created.
AWS: CreateCluster creates a real Amazon EC2 security group in the cluster's VPC and reports its id in Cluster$SecurityGroup (Smithy: Cluster.SecurityGroup, pattern ^sg-[0-9a-fA-F]{8,17}$). Recorded behavior (https://docs.aws.amazon.com/cloudhsm/latest/userguide/configure-sg.html): the group is named `cloudhsm-<ClusterId>-sg`, described as `Security group for CloudHSM cluster <ClusterId>` (fixed text; the variable part is the cluster id the request minted), sits in the VPC the cluster's subnets belong to, carries exactly one inbound and one outbound rule — TCP 2223-2225 whose only source/target is the group itself — can be attached to an ENI, and is deleted together with the cluster, after which DescribeSecurityGroups for that id answers InvalidGroup.NotFound with the message `The security group '<group-id>' does not exist` (fixed text, the id taken from the request).
Emulator: cloudhsmv2 state.rs `mint_security_group()` only formats `sg-<17 lowercase hex of a local digest>` and stores that string on the cluster record; nothing is created in the EC2 service. EC2 therefore never issued that id, so `DescribeSecurityGroups(GroupIds=[<cluster SecurityGroup>])` falls into EC2's "id this service never issued" reading and answers 400 `InvalidGroupId.Malformed` with `Invalid id: "sg-219eea446c317fa53"` (the id value is this run's; the fixed text is `Invalid id: "<id>"`) instead of returning the group. No group name, description, VPC placement, self-referencing TCP 2223-2225 rules, ENI attachment, or deletion-with-cluster behavior exists at all.
Why: a client that reads Cluster$SecurityGroup and then configures its HSM clients — describing the group, attaching it to an instance/ENI, or auditing its rules — cannot resolve the id at all; EC2 declares it malformed, so every downstream networking step fails, and nothing ever cleans the group up because there is none.
Fix: cloudhsmv2 CreateCluster's handler/state must create the group through the EC2 service that owns security groups (the same cross-service path `crate::state::resolve_requested_subnets` already uses for subnets), with AWS's name, description and self-referencing TCP 2223-2225 ingress/egress rules, and DeleteCluster must remove it.
Traces: services/service-com-amazonaws-cloudhsmv2-baldrapiservice/src/ops/create_cluster.rs:286 (mint_security_group) and src/state.rs:679-683; EC2's reading at services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_security_groups.rs:322-327. Failing check: cloudhsmv2__ec2.cluster-security-group-admits-only-itself-on-hsm-ports-and-goes-with-cluster.

Cause 2 of 2: the refusal for subnets spanning two VPCs carries a sentence AWS does not use.
AWS: Smithy: CreateCluster.SubnetIds doc — "All subnets must be in the same virtual private cloud (VPC)"; the refusal is CloudHsmInvalidRequestException (HTTP 400). Recorded behavior: the message is exactly `All the subnets provided must be in the same VPC.` — entirely fixed text, with no part of the request in it.
Emulator: the error code is right but the message is `All subnets must be in the same virtual private cloud (VPC).` (the member documentation's prose, not the service's error sentence).
Why: a client or test that matches on the error message to distinguish a cross-VPC request from the other CloudHsmInvalidRequestException classes (unsupported HsmType, two subnets in one zone, bad retention policy) sees an unrecognized sentence and cannot classify the refusal.
Fix: CreateCluster's validation — the cross-VPC branch's message text.
Traces: services/service-com-amazonaws-cloudhsmv2-baldrapiservice/src/ops/create_cluster.rs:262-266. Failing check: cloudhsmv2__ec2.create-cluster-subnets-from-two-vpcs-rejected.

Neither cause is covered by the two open cloudhsmv2 issues (20261229T132054Z-cloudhsmv2-iam-sts-... and 20261229T143122Z-cloudhsmv2-iam-iam-createaccesskey-...), which are about STS/IAM credential id classes.

## Evidence
Cause 1 — expected: DescribeSecurityGroups(GroupIds=[cluster.SecurityGroup]) returns one group with GroupName `cloudhsm-<ClusterId>-sg`, Description `Security group for CloudHSM cluster <ClusterId>`, VpcId = the subnets' VPC, IpPermissions == IpPermissionsEgress == one rule (tcp, 2223, 2225, UserIdGroupPairs=[the group itself], no CIDRs); after DeleteCluster the group disappears and the same call answers InvalidGroup.NotFound / `The security group '<group-id>' does not exist`. Actual: botocore.exceptions.ClientError: An error occurred (InvalidGroupId.Malformed) when calling the DescribeSecurityGroups operation: Invalid id: "sg-219eea446c317fa53" — the id reported on the cluster was never created in EC2.

Cause 2 — expected refusal ('CloudHsmInvalidRequestException', 'All the subnets provided must be in the same VPC.'); actual ('CloudHsmInvalidRequestException', 'All subnets must be in the same virtual private cloud (VPC).') (AssertionError: unexpected refusal for subnets of two VPCs).

## Steps to Reproduce
Cause 1: CreateCluster(HsmType='hsm2m.medium', Mode='FIPS', SubnetIds=[two subnets in two AZs of one VPC]); wait for UNINITIALIZED; read Cluster.SecurityGroup; call ec2:DescribeSecurityGroups(GroupIds=[that id]) — it is refused as malformed instead of returning the cluster's group. Then DeleteCluster and observe no group is ever created or removed.
Cause 2: create a second VPC with two subnets, then CreateCluster(HsmType='hsm2m.medium', Mode='FIPS', SubnetIds=[subnet of VPC A, subnet of VPC B]) and read the error message.
