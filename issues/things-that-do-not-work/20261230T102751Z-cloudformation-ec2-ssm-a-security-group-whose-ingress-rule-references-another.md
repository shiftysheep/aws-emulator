Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance
Issue-Key: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance|run#23|AssertionError|assert got == f"OPEN {token}", f"source guest could not fetch from the target before rename: {got!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: c5d1f2ebfb8c8fa146937414899dd58af3edf4fa

# A security group whose ingress rule references another security group does not admit traffic from instances in that group: the peer's connection times out

> _Note: this issue was identified against the code base at commit `c5d1f2ebfb8c8fa146937414899dd58af3edf4fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AuthorizeSecurityGroupIngress

## Description
This issue has 1 net-new root cause.

Cause 1 of 1 — source-group (UserIdGroupPairs) ingress is not applied to the data path between two running instances.
AWS: recorded behavior only; the EC2 model carries no documentation of packet forwarding. A security group rule whose source is another security group (IpPermissions[].UserIdGroupPairs[].GroupId, as produced by an AWS::EC2::SecurityGroupIngress / inline SecurityGroupIngress with SourceSecurityGroupId) admits traffic from every instance that is a member of that group: an instance in the source group can open a TCP connection to the target instance's PrivateIpAddress on the permitted port and read the response. An instance in an unrelated group is dropped, so its connect attempt times out rather than being reset.
Emulator: the probe run inside the source instance (SSM Run Command, python socket.create_connection to the target's PrivateIpAddress:8080) reports TIMEOUT — i.e. the flow is dropped exactly like the unrelated instance's. The same probe against 127.0.0.1 inside the target succeeds and returns the served token, so the listener is up and serving; only the inter-instance flow that the source-group rule permits is not carried.
Why: any template that isolates tiers by referencing one security group from another (load balancer -> app, app -> database, bastion -> private subnet) appears to deploy and read back correctly while no permitted traffic flows, so a client cannot validate connectivity, and a negative control (the unrelated group being dropped) is indistinguishable from the positive one.
Fix: the EC2 security-group rule evaluation on the emulated instance data path — resolve UserIdGroupPairs to the current members of the referenced group when deciding whether to admit a flow, not only CIDR-based IpRanges.
Traces: cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance.

## Evidence
Replayed the behavioral suite against the booted emulator: [mismatch] cloudformation__ec2__ssm.deploy-ec2-3-group-rename-replaces-the-group-and-source-group-rule-still-drops-an-unrelated-instance — AssertionError: source guest could not fetch from the target before rename: 'TIMEOUT' (assert got == f"OPEN {token}").

The step before it passed: the same probe executed inside the target against 127.0.0.1 returned 'OPEN <token>', proving the http.server listener on port 8080 serves. The failing probe is the baseline leg, before any stack update, with all three instances reported Online by SSM — so the divergence is the admitted flow itself, not instance or SSM readiness.

## Steps to Reproduce
1. Boot the emulator; point cloudformation, ec2 and ssm SDK clients at it.
2. CreateStack with three t3.micro instances in one VPC/subnet: a target in group T, a source in group S, an unrelated instance in group O; T's ingress permits TCP 8080 from SourceSecurityGroupId = S.
3. Wait until all three report Online as SSM managed nodes.
4. Through SSM Run Command on the target, serve a token on 0.0.0.0:8080 and confirm it with a probe to 127.0.0.1 (succeeds).
5. Through SSM Run Command on the source instance, connect to the target's PrivateIpAddress:8080: expect the token, observe TIMEOUT. The unrelated instance correctly times out.
6. Re-replay the check in trace_ids.
