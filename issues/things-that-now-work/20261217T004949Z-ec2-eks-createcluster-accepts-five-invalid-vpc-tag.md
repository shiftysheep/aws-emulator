Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.create-cluster-deleted-subnet-rejected-ahead-of-the-two-zone-rule ec2__eks.create-cluster-ipv6-family-on-ipv4-only-subnets-rejected ec2__eks.create-cluster-unknown-egress-mode-rejected-without-enis ec2__eks.create-cluster-with-aws-prefixed-tag-key-rejected ec2__eks.create-local-cluster-in-a-regional-subnet-rejected ec2__eks.remote-node-network-overlapping-the-vpc-secondary-cidr-rejected
Issue-Key: ec2__eks.create-cluster-deleted-subnet-rejected-ahead-of-the-two-zone-rule|run#31|AssertionError|assert got == want, f"one deleted subnet should be refused as missing {want!r}; got {got!r}"
Issue-Key: ec2__eks.create-cluster-ipv6-family-on-ipv4-only-subnets-rejected|_refused#26|AssertionError|raise AssertionError(f"CreateCluster was accepted: {result['cluster']['status']!r}")
Issue-Key: ec2__eks.create-cluster-unknown-egress-mode-rejected-without-enis|run#27|AssertionError|assert refused == want, f"an unknown egress mode should be refused with {want!r}; got {refused!r}"
Issue-Key: ec2__eks.create-cluster-with-aws-prefixed-tag-key-rejected|run#12|AssertionError|assert got == ("BadRequestException", _RESERVED_MESSAGE), (
Issue-Key: ec2__eks.create-local-cluster-in-a-regional-subnet-rejected|_refusal#21|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ec2__eks.remote-node-network-overlapping-the-vpc-secondary-cidr-rejected|_refusal#8|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {got!r}")
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# ec2__eks: CreateCluster accepts five invalid VPC/tag/outpost/remote-network configurations and reports the wrong refusal for a deleted subnet and an unknown controlPlaneEgressMode (6 causes)

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
SIX net-new root causes, all in the EKS CreateCluster request-validation pass that has to consult EC2 state (subnets, their VPC, their IP families, the VPC's CIDR set, Outposts) before a control plane is minted. Four are MISSING refusals; two are refusals with the wrong message/precedence. All six are the ec2__eks checks the suite report marks neither "ALREADY FILED" nor "OWNED by" that concern CreateCluster.

Cause 1 of 6: a subnet id that no longer exists is reported through the two-AZ rule instead of as a missing subnet.
AWS:      Smithy com.amazonaws.eks: CreateCluster -> InvalidParameterException (httpError 400). EKS resolves each id in resourcesVpcConfig.subnetIds against EC2 FIRST, so a deleted/unknown subnet is refused with InvalidParameterException and the message "The subnet ID '<subnet-id>' does not exist" — fixed text "The subnet ID '" ... "' does not exist", with the subnet id taken verbatim from the request. The two-different-AZs rule is only evaluated over subnets that resolved.
Emulator: InvalidParameterException with 'Subnets specified must be in at least two different AZs'. The code is right; the message and therefore the diagnosis are wrong — validation order puts the AZ-count rule ahead of subnet existence.
Why:      a client whose subnet was deleted out from under it is told to add a second availability zone. Retry logic keyed on the message (or a human reading it) fixes the wrong thing, and the real cause — a stale subnet id — is invisible.
Failing check: ec2__eks.create-cluster-deleted-subnet-rejected-ahead-of-the-two-zone-rule.

Cause 2 of 6: kubernetesNetworkConfig.ipFamily 'ipv6' is accepted on subnets that have no IPv6 CIDR.
AWS:      Smithy: CreateCluster.kubernetesNetworkConfig (KubernetesNetworkConfigRequest.ipFamily, enum ipv4|ipv6) -> InvalidParameterException (400). An IPv6 cluster requires every subnet in resourcesVpcConfig.subnetIds to carry an IPv6 CIDR association, so ipFamily 'ipv6' over IPv4-only subnets is refused at create time with InvalidParameterException naming the subnets that lack IPv6.
Emulator: HTTP 200, cluster status 'CREATING' ("CreateCluster was accepted: 'CREATING'").
Why:      the client gets a cluster that claims ipFamily ipv6 on a network that cannot carry it; the misconfiguration surfaces only once pods fail to get addresses, long after the irreversible choice (ipFamily is create-only) is locked in.
Failing check: ec2__eks.create-cluster-ipv6-family-on-ipv4-only-subnets-rejected.

Cause 3 of 6: an unknown controlPlaneEgressMode is refused with the wrong message and advertises a mode AWS does not offer.
AWS:      Smithy: CreateCluster resourcesVpcConfig.controlPlaneEgressMode -> InvalidParameterException (400) with the message 'Invalid controlPlaneEgressMode "<value>" specified. Valid options are "AWS_MANAGED" and "CUSTOMER_ROUTED"'. Fixed text: 'Invalid controlPlaneEgressMode "' ... '" specified. Valid options are "AWS_MANAGED" and "CUSTOMER_ROUTED"'; the only variable part is the rejected value echoed from the request. The refused create must also leave no ENIs behind in EC2.
Emulator: InvalidParameterException with 'controlPlaneEgressMode must be one of [AWS_MANAGED, CUSTOMER_ROUTED, CUSTOMER_ISOLATED]' — different wording AND it names a third mode, CUSTOMER_ISOLATED, that is not among the valid options.
Why:      the message is the enumeration a client uses to repair the request; it points at a value the service will not accept, and message-matching clients see an unrecognised refusal.
Failing check: ec2__eks.create-cluster-unknown-egress-mode-rejected-without-enis.

Cause 4 of 6: a reserved 'aws:'-prefixed tag key is accepted on CreateCluster.
AWS:      Smithy: CreateCluster.tags (TagMap) -> InvalidParameterException (400). The 'aws:' tag-key prefix is reserved for AWS and cannot be set by a caller on any taggable resource, so a CreateCluster carrying such a key is refused with InvalidParameterException naming the reserved key/prefix.
Emulator: the cluster is created ('<created>' with an empty error) — the reserved prefix is stored as an ordinary tag.
Why:      the emulator lets a caller mint tags in the namespace AWS owns, which is exactly the namespace the emulator itself uses elsewhere for system tags (e.g. aws:autoscaling:groupName). Tag-governance and tag-policy tooling validated against this emulator passes a request real AWS refuses.
Failing check: ec2__eks.create-cluster-with-aws-prefixed-tag-key-rejected.

Cause 5 of 6: a local (Outposts) cluster is accepted over ordinary Region subnets.
AWS:      Smithy: CreateCluster.outpostConfig (OutpostConfigRequest {outpostArns, controlPlaneInstanceType}) -> InvalidParameterException (400). A cluster with outpostConfig is an EKS local cluster and its resourcesVpcConfig.subnetIds must be Outpost subnets of the named Outpost; Region subnets are refused with InvalidParameterException naming the offending subnets/Outpost.
Emulator: HTTP 200, status 'CREATING', the response echoing outpostConfig.outpostArns alongside plain Region subnetIds.
Why:      a local cluster bound to Region subnets cannot exist; accepting it produces a resource whose topology is impossible and hides the one check that distinguishes a local cluster request from a regional one.
Failing check: ec2__eks.create-local-cluster-in-a-regional-subnet-rejected.

Cause 6 of 6: a remoteNodeNetwork CIDR that overlaps the cluster VPC's (secondary) CIDR is accepted.
AWS:      Smithy: CreateCluster.remoteNetworkConfig (RemoteNetworkConfigRequest.remoteNodeNetworks[].cidrs) -> InvalidParameterException (400). Hybrid-node remote networks must not overlap the cluster VPC's address space — including CIDRs added as SECONDARY associations — so an overlapping cidr is refused with InvalidParameterException naming the overlapping CIDR and the VPC CIDR it collides with.
Emulator: HTTP 200, status 'CREATING', remoteNetworkConfig echoed back with the overlapping cidr intact.
Why:      overlapping remote-node and VPC address space produces unroutable hybrid nodes; AWS refuses it up front precisely because remoteNetworkConfig cannot be repaired cheaply afterwards.
Failing check: ec2__eks.remote-node-network-overlapping-the-vpc-secondary-cidr-rejected.

Fix:      the EKS crate's CreateCluster handler and its validation module: resolve subnetIds against EC2 state BEFORE the AZ-count rule (cause 1); check each subnet's IPv6 association against kubernetesNetworkConfig.ipFamily (cause 2); correct the controlPlaneEgressMode refusal message and its valid-option set (cause 3); enforce the reserved 'aws:' tag-key prefix in the shared tag validation (cause 4); require Outpost subnets when outpostConfig is present (cause 5); and intersect remoteNetworkConfig CIDRs with all of the VPC's primary and secondary CIDR associations (cause 6).
Traces:   the six failing checks listed in trace_ids.

## Evidence
Suite simparity-behavioral-aws-v1: 365/441 passed; ec2__eks 8/22 (36%) with 14 failures. This issue bundles the six CreateCluster-validation causes; the node-group/update causes are filed separately for the same service, and three further failures (auto-mode-node-role-that-does-not-exist-rejected, create-cluster-security-group-outside-subnet-vpc-rejected, nodegroup-launch-template-user-data-carries-eks-node-labels) are budget/timeout starvation already owned by 20261214T192412Z-eks-the-certificate-authority-lifecycle-after-the-in--r2.md.

Cause 1 — [mismatch] create-cluster-deleted-subnet-rejected-ahead-of-the-two-zone-rule:
  AssertionError: one deleted subnet should be refused as missing ('InvalidParameterException', "The subnet ID 'subnet-...' does not exist"); got ('InvalidParameterException', 'Subnets specified must be in at least two different AZs')

Cause 2 — [mismatch] create-cluster-ipv6-family-on-ipv4-only-subnets-rejected, line 192:
  AssertionError: CreateCluster was accepted: 'CREATING'
  Expected: 400 InvalidParameterException naming the subnets with no IPv6 CIDR.

Cause 3 — [mismatch] create-cluster-unknown-egress-mode-rejected-without-enis:
  AssertionError: an unknown egress mode should be refused with ('InvalidParameterException', 'Invalid controlPlaneEgressMode "CUSTOMER_MANAGED" specified. Valid options are "AWS_MANAGED" and "CUSTOMER_ROUTED"'); got ('InvalidParameterException', 'controlPlaneEgressMode must be one of [AWS_MANAGED, CUSTOMER_ROUTED, CUSTOMER_ISOLATED]')
  (CUSTOMER_MANAGED is the value under test; the template is the sentence, not that value.)

Cause 4 — [mismatch] create-cluster-with-aws-prefixed-tag-key-rejected:
  AssertionError: a reserved tag key must be refused; got ('<created>', '')

Cause 5 — [mismatch] create-local-cluster-in-a-regional-subnet-rejected, line 256:
  AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'cluster': {..., 'resourcesVpcConfig': {'subnetIds': ['subnet-...', 'subnet-...'], 'vpcId': 'vpc-...'}, 'status': 'CREATING', 'outpostConfig': {'outpostArns': ['arn:aws:outposts:...:outpost/op-...'], 'controlPlaneInstanceType': 'm5.large'}, ...}}

Cause 6 — [mismatch] remote-node-network-overlapping-the-vpc-secondary-cidr-rejected, line 170:
  AssertionError: the request was accepted, expected a refusal: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'cluster': {..., 'status': 'CREATING', 'remoteNetworkConfig': {'remoteNodeNetworks': [{'cidrs': ['10.82.0.0/16']}]}, ...}} — where 10.82.0.0/16 overlaps a secondary CIDR association of the cluster's VPC.

## Steps to Reproduce
Boot the emulator and point boto3 eks, ec2 and iam clients at it. For each cause build a VPC with two subnets in two distinct AZs and an EKS cluster role (trust eks.amazonaws.com + AmazonEKSClusterPolicy), then:
1. Cause 1: ec2.delete_subnet one of the two subnets, then eks.create_cluster(resourcesVpcConfig={'subnetIds': [<deleted>, <live>]}) -> expect InvalidParameterException "The subnet ID '<deleted id>' does not exist"; observed 'Subnets specified must be in at least two different AZs'.
2. Cause 2: with IPv4-only subnets, eks.create_cluster(kubernetesNetworkConfig={'ipFamily': 'ipv6'}, ...) -> expect 400 InvalidParameterException; observed 200 / status CREATING.
3. Cause 3: eks.create_cluster(resourcesVpcConfig={..., 'controlPlaneEgressMode': 'CUSTOMER_MANAGED'}) -> expect InvalidParameterException 'Invalid controlPlaneEgressMode "CUSTOMER_MANAGED" specified. Valid options are "AWS_MANAGED" and "CUSTOMER_ROUTED"'; observed a different sentence that also offers CUSTOMER_ISOLATED. Then confirm no ENIs were created for the refused cluster.
4. Cause 4: eks.create_cluster(tags={'aws:something': 'x', ...}) -> expect 400 InvalidParameterException for the reserved 'aws:' prefix; observed the cluster is created.
5. Cause 5: create an Outpost (or use ec2's outpost fixture) and call eks.create_cluster(outpostConfig={'outpostArns': ['arn:aws:outposts:<region>:<account>:outpost/op-...'], 'controlPlaneInstanceType': 'm5.large'}, resourcesVpcConfig={'subnetIds': [<ordinary Region subnets>]}) -> expect 400 InvalidParameterException; observed 200 / CREATING.
6. Cause 6: ec2.associate_vpc_cidr_block to add a secondary CIDR (e.g. 10.82.0.0/16) to the cluster VPC, then eks.create_cluster(remoteNetworkConfig={'remoteNodeNetworks': [{'cidrs': ['10.82.0.0/16']}]}, ...) -> expect 400 InvalidParameterException naming the overlap; observed 200 / CREATING.
Replay the six checks in trace_ids to confirm.
