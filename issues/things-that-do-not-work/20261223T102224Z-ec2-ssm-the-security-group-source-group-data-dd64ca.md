Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal
Issue-Key: ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal|_poll#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: ce5e1edb5a91a67742100d9352b44e068eaaf979

# ec2__ssm: the security-group source-group data-plane scenario never reaches its first observation — the check ends in a 60 s harness timeout before any leg runs

> _Note: this issue was identified against the code base at commit `ce5e1edb5a91a67742100d9352b44e068eaaf979`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceInformation

## Description
Cause 1 of 1: the EC2 guest data plane for a security-group source-group scenario never becomes observable, so the whole check expires on the harness budget without a single leg being graded.

Related-but-not-covering: open issue 20261111T133150Z-ec2-ssm-4-net-new-causes-guests-never.md describes guests that never come Online and MTU checks that never complete, and it names this check id, but its recorded replay key for this check is the in-check `_poll#5|TimeoutError` ("the run budget ended first; not graded"). This run fails EARLIER and differently — the whole check is killed by the 60 s harness timeout, before `_poll` is ever reached — so that issue's key does not match this failure and the replay report did not mark this check owned. It is filed here as its own work item; a fixer should read it together with that issue.

AWS: recorded behavior only — the EC2 Smithy model declares no modeled errors for AuthorizeSecurityGroupIngress, DescribeSecurityGroupRules or ModifyNetworkInterfaceAttribute (errors: [] on all three), so the requirement is the documented VPC security-group semantics (https://docs.aws.amazon.com/vpc/latest/userguide/security-group-rules.html). On real AWS: (a) two instances launched from an SSM-enabled AMI with an instance profile granting AmazonSSMManagedInstanceCore in a public subnet register with SSM, DescribeInstanceInformation reports PingStatus `Online`, and SendCommand runs a script in each guest; (b) with NO ingress rule on the server group, a TCP connect from the client to any port on the server's private address is silently DROPPED, so the client's connect TIMES OUT even on a port where nothing listens, and the SYN never appears in the server's own access log; (c) after an ingress rule whose only source is a UserIdGroupPair naming the client's security group, a member of that group connects successfully to the listening port and gets a CONNECTION REFUSED (RST) on an admitted port with no listener — the drop/refuse distinction is the observable proof the rule is applied by the group, not by CIDR; (d) a source-group rule matches MEMBERSHIP, so moving the client ENI out of the referenced group (ModifyNetworkInterfaceAttribute Groups=[other group]) at the SAME private address makes the connect time out again, and moving it back admits it again; (e) revoking the rule returns both ports to timeout, never refused.

Emulator: nothing in that sequence is reached. The replay reports only `Check timed out after 60.0s` — the check is killed by the harness budget during its build/first-observation phase (create VPC/subnet/security groups, create the instance role and profile, GetParameter for the AL2023 AMI, launch the server and client, then wait for each to report PingStatus Online). No security-group leg, no guest probe and no server-side access-log read ever executes, so the emulator produced no data-plane answer at all.

Why: a client cannot observe or rely on any security-group behavior against this emulator. The two outcomes AWS distinguishes — a dropped packet (connect timeout) versus an admitted packet to a closed port (connection refused) — are the signal real code uses to tell "the security group blocks me" from "the service is down". With no reachable guest, membership-based source-group rules, their revocation, and the drop-vs-refuse distinction are all unverifiable, and infrastructure validated against this emulator can pass while being wrong on real AWS.

Fix: the EC2 instance boot path and its SSM registration (the agent's reachability to the ssm/ssmmessages/ec2messages endpoints and the instance-information state DescribeInstanceInformation reads), and the guest TCP data plane that must apply security-group ingress rules — resolving UserIdGroupPair sources to current ENI group membership, dropping non-admitted SYNs silently rather than resetting them, and letting the guest kernel reset admitted connections to ports with no listener. Whatever currently makes the build/first-observation phase exceed the harness budget belongs in that same boot path.

## Evidence
Expected: the check builds VPC 10.83.0.0/16, subnet 10.83.1.0/24, three security groups (client/other/server), launches a server at the fixed private address 10.83.1.10 serving a nonce over HTTP on port 8080 and a client in the referenced group, sees both report PingStatus 'Online', and then grades five legs — L1 both ports 'timeout' with no new hits in the server access log; L2 port 8080 'ok' returning the nonce and port 8081 'refused' with the hit count increasing; L3 same client IP outside the referenced group 'timeout'; L4 back in the group 'ok'; L5 after revoke both ports 'timeout'.

Actual: `Error: Check timed out after 60.0s` — no leg result, no probe output and no error from any AWS call were produced. The harness killed the check before its first observation, i.e. during build/"wait Online". (Addresses, port numbers, generated names and instance ids above are the check's fixture values, not requirements; the requirement is the drop-vs-refuse and membership semantics.)

## Steps to Reproduce
Replay the behavioral suite and re-run ec2__ssm.sep-network-truth-sg-source-group-rule-admits-members-only-and-drops-as-timeout-not-refusal. Manually:
1. CreateVpc 10.83.0.0/16 with an internet gateway and a public subnet 10.83.1.0/24; create three security groups in it (client, other, server).
2. Create an instance role/profile granting arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore; GetParameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64.
3. RunInstances a server (user data starts `python3 -m http.server 8080` serving a nonce) at a fixed private address in the server group, and a client in the client group; poll DescribeInstanceInformation until both report PingStatus Online.
4. Via SendCommand on the client, TCP-connect to the server's private address on the listening port and on a port with no listener, classifying each as ok/timeout/refused. With no ingress rule both must be 'timeout'.
5. AuthorizeSecurityGroupIngress on the server group with IpPermissions=[{IpProtocol:tcp, FromPort:<listen>, ToPort:<closed>, UserIdGroupPairs:[{GroupId:<client group>}]}] (no IpRanges); re-probe: the listening port must be 'ok' and return the nonce, the closed port must be 'refused', and the server's access log must show the new hit.
6. ModifyNetworkInterfaceAttribute on the client ENI with Groups=[<other group>] (address unchanged); re-probe: the listening port must be 'timeout' and the server must log no hit. Move it back to the client group: 'ok' again.
7. RevokeSecurityGroupIngress the same permission; re-probe: both ports must be 'timeout', never 'refused'.
