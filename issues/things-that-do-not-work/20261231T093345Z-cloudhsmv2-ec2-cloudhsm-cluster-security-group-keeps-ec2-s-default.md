Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudhsmv2__ec2.cluster-security-group-admits-only-itself-on-hsm-ports-and-goes-with-cluster
Issue-Key: cloudhsmv2__ec2.cluster-security-group-admits-only-itself-on-hsm-ports-and-goes-with-cluster|run#22|AssertionError|assert _rules(group["IpPermissionsEgress"]) == own_only, (
Issue-Finder-Service: com.amazonaws.cloudhsmv2#BaldrApiService
Issue-Trace-Services: com.amazonaws.cloudhsmv2#BaldrApiService com.amazonaws.ec2#AmazonEC2
Issue-Commit: d82ff362113055f3958e327e4f5cd855ba67bdd4

# CloudHSM cluster security group keeps EC2's default allow-all egress instead of the self-referencing TCP 2223-2225 outbound rule

> _Note: this issue was identified against the code base at commit `d82ff362113055f3958e327e4f5cd855ba67bdd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the security group CloudHSM provisions for a new cluster is created with the correct self-referencing INBOUND rule but its OUTBOUND side is left as EC2 seeds every new group (allow-all), so the group does not restrict egress to the cluster's own HSM client ports. Failing check: cloudhsmv2__ec2.cluster-security-group-admits-only-itself-on-hsm-ports-and-goes-with-cluster.

AWS: the CloudHSM Smithy model documents Cluster$SecurityGroup only as "The identifier (ID) of the cluster's security group" and says nothing about its rules, so this is recorded/documented behavior only. AWS's CloudHSM User Guide (https://docs.aws.amazon.com/cloudhsm/latest/userguide/configure-sg.html) and the recorded behaviour the check replays state that the group CloudHSM creates for a cluster carries exactly ONE rule on EACH side: protocol tcp, FromPort 2223, ToPort 2225, whose only peer is a UserIdGroupPair naming the group itself, with no IpRanges and no Ipv6Ranges. The variable part of each rule is the group's own id (the sg- id EC2 minted for this cluster); the fixed parts are the protocol and the port range. Concretely, DescribeSecurityGroups on the id the cluster reports answers with IpPermissions == IpPermissionsEgress == one rule ('tcp', 2223, 2225, UserIdGroupPairs=[that group id], IpRanges=[], Ipv6Ranges=[]).

Emulator: IpPermissions matches, but IpPermissionsEgress is the group's seeded default — the replay reports it as [('-1', None, None, 0, ('0.0.0.0/0',))]: protocol '-1' (all), no port range, no group peer, and the CIDR 0.0.0.0/0. The emulator neither revokes that default egress nor authorizes the self-referencing outbound rule. The handler says so itself: services/service-com-amazonaws-cloudhsmv2-baldrapiservice/src/state/ec2_security_group.rs documents in its module header that "Its OUTBOUND side is left as the owner of security groups seeds every new group" and provision_cluster_security_group calls only authorize_hsm_client_rules (ingress).

Why: a client that reads Cluster$SecurityGroup to audit or reuse the cluster's group sees an egress posture AWS never produces — unrestricted outbound to the whole internet instead of self-only on 2223-2225. Tooling that asserts the group's rule set (compliance checks, Config/SecurityHub-style rule evaluation, IaC drift detection, or any client copying the group's rules onto its own HSM-client group) reads a false, far more permissive network contract and either fails or silently propagates it.

Fix: in CreateCluster's security-group provisioning hop — services/service-com-amazonaws-cloudhsmv2-baldrapiservice/src/state/ec2_security_group.rs (provision_cluster_security_group / authorize_hsm_client_rules). After the group is created in EC2, revoke the seeded allow-all egress rule and authorize the same self-referencing tcp 2223-2225 permission on the egress side, so both directions of the group carry one rule whose only peer is the group itself.

Traces: cloudhsmv2__ec2.cluster-security-group-admits-only-itself-on-hsm-ports-and-goes-with-cluster (assertion at line 158 of the check, after the inbound assertion at line 154 passed).

Note: no open issue covers this; the three open cloudhsmv2 issues concern access-key id classes (20261229T132054Z-..., 20261229T143122Z-...) and cluster-id alphabet (20261229T190617Z-...), none of them the group's rules.

## Evidence
Check cloudhsmv2__ec2.cluster-security-group-admits-only-itself-on-hsm-ports-and-goes-with-cluster, mismatch:

  AssertionError: expected one outbound rule, TCP 2223-2225 to the group itself; got [('-1', None, None, 0, ('0.0.0.0/0',))]

Expected (AWS): DescribeSecurityGroups(GroupIds=[<cluster's SecurityGroup>]).SecurityGroups[0].IpPermissionsEgress ==
  [{IpProtocol: 'tcp', FromPort: 2223, ToPort: 2225, UserIdGroupPairs: [{GroupId: <that same group id>}], IpRanges: [], Ipv6Ranges: []}]
(the group id is the variable part; 'tcp'/2223/2225 and the empty address ranges are fixed)

Actual (emulator): IpPermissionsEgress ==
  [{IpProtocol: '-1', FromPort: absent, ToPort: absent, UserIdGroupPairs: [], IpRanges: [{CidrIp: '0.0.0.0/0'}]}]

IpPermissions (inbound) matched the expected self-only tcp 2223-2225 rule, so only the egress side diverges. Source corroboration: services/service-com-amazonaws-cloudhsmv2-baldrapiservice/src/state/ec2_security_group.rs lines 23-32 (module header: outbound side deliberately left as seeded) and lines 149-172 (only AuthorizeSecurityGroupIngress is called).

## Steps to Reproduce
1. Boot the emulator with the cloudhsmv2 and ec2 services mounted.
2. cloudhsmv2 CreateCluster(HsmType='hsm2m.medium', Mode='FIPS', SubnetIds=[two subnets in two AZs of one VPC]).
3. Poll DescribeClusters until the cluster reads UNINITIALIZED and read Cluster.SecurityGroup (an sg- id).
4. ec2 DescribeSecurityGroups(GroupIds=[that sg- id]).
5. Observe IpPermissions carries the expected single tcp 2223-2225 self-referencing rule, but IpPermissionsEgress carries the default allow-all rule (IpProtocol '-1', 0.0.0.0/0) instead of the matching self-referencing tcp 2223-2225 outbound rule.
