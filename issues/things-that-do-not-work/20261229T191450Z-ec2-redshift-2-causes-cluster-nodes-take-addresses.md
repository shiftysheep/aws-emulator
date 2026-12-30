Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__redshift.cluster-node-private-address-is-held-by-an-interface-in-its-own-subnet ec2__redshift.restore-from-encrypted-snapshot-lands-encrypted-behind-the-requested-security-group ec2__redshift.modify-cluster-security-group-of-another-vpc-rejected
Issue-Key: ec2__redshift.cluster-node-private-address-is-held-by-an-interface-in-its-own-subnet|run#18|AssertionError|assert len(homes) == 1, (
Issue-Key: ec2__redshift.restore-from-encrypted-snapshot-lands-encrypted-behind-the-requested-security-group|_wait#36|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Key: ec2__redshift.modify-cluster-security-group-of-another-vpc-rejected|_refusal#25|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ec2__redshift: 2 causes — cluster nodes take addresses that belong to no subnet of their subnet group and hold no ENI, and ModifyCluster accepts a security group from another VPC

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyCluster

## Description
Two causes where Redshift's cluster records do not agree with the EC2 network they are supposed to live in.

Cause 1 of 2: a cluster node's private address is not an address of its subnet group, and no EC2 network interface holds it. AWS: a provisioned cluster places each node in one of the subnets of its ClusterSubnetGroup; the node's `ClusterNodes[].PrivateIPAddress` falls inside exactly one of those subnets' CIDR blocks, and that address is held by an EC2 network interface in that subnet which carries the cluster's requested VPC security group(s) — so DescribeNetworkInterfaces filtered on `group-id` lists an interface whose PrivateIpAddress is the node address, for a freshly created cluster and equally for one restored from an encrypted snapshot. Recorded behavior only. Emulator: the node address is drawn from outside the subnet group entirely — the recording shows node address `10.115.242.201` while the check's subnets are `10.72.1.0/24` and `10.72.2.0/24` (both values are per-run; the requirement is containment, not these numbers) — and for the snapshot-restored cluster the requested security group's interface list stays `[]` until the wait expires, i.e. no interface ever holds a node address. Why: a caller that locks a cluster down by security group, or that reasons about which subnet/zone a node sits in (routing, NACLs, on-premises firewall rules), finds the cluster's addresses in no subnet it owns and no ENI to attribute them to; the security group it attached provably governs nothing. Fix: Redshift cluster provisioning (and snapshot restore) must allocate each node's address from a subnet of its ClusterSubnetGroup via an EC2 network interface carrying the cluster's VpcSecurityGroupIds. Checks: ec2__redshift.cluster-node-private-address-is-held-by-an-interface-in-its-own-subnet, ec2__redshift.restore-from-encrypted-snapshot-lands-encrypted-behind-the-requested-security-group.

Cause 2 of 2: ModifyCluster accepts a VPC security group that lives in another VPC. AWS: ModifyCluster(VpcSecurityGroupIds=[<group in a different VPC>]) is refused `InvalidParameterValue` with `Security group <sg-id> does not exist in VPC <vpc-id>` — fixed text apart from the submitted group id and the cluster's VPC id — and the cluster keeps the group it already had. Recorded behavior only. Emulator: the call succeeds (HTTP 200) and returns the modified Cluster, so a group from a foreign VPC is attached to the cluster. Why: a caller can silently move a cluster behind a security group that cannot apply to it, believing the change took effect; the cluster is then governed by no effective rules and the mistake surfaces only as unexplained connectivity loss. Fix: ModifyCluster's VpcSecurityGroupIds validation — resolve each group and reject any whose VpcId differs from the cluster's. Check: ec2__redshift.modify-cluster-security-group-of-another-vpc-rejected.

## Evidence
Cause 1 — Expected: the node's PrivateIPAddress lies in exactly one subnet of the cluster subnet group and is held by an ENI carrying the requested group. Actual: "node address '10.115.242.201' lies in none of the check's subnets ['10.72.1.0/24', '10.72.2.0/24']"; and for the restore case "gave up waiting for the restored cluster's node addresses on the requested group's interfaces; last read []".
Cause 2 — Expected ('InvalidParameterValue','Security group <sg-id> does not exist in VPC <vpc-id>') and the cluster keeping its original group. Actual: "the call was expected to be refused but returned {'Cluster': {...'VpcSecurityGroups': [{'VpcSecurityGroupId': 'sg-0000002cf33df3233', 'Status': 'active'}]...}}" — HTTP 200.

## Steps to Reproduce
1. Create a VPC with subnets in zones that offer ra3.large, a Redshift ClusterSubnetGroup over them, and two security groups in that VPC plus one in a second VPC.
2. CreateCluster(single-node, ClusterSubnetGroupName=<group>, VpcSecurityGroupIds=[first]); wait for available and read ClusterNodes[].PrivateIPAddress — it is outside every subnet CIDR of the subnet group.
3. DescribeNetworkInterfaces(Filters=[{Name:'group-id',Values:[first]}]) — no interface holds the node address; the same is true for a cluster restored from an encrypted snapshot behind a requested group.
4. ModifyCluster(ClusterIdentifier=<cid>, VpcSecurityGroupIds=[<group in the other VPC>]) — AWS refuses with InvalidParameterValue; the emulator returns 200 and attaches it.
