Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides
Issue-Key: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides|<lambda>#5|Timeout|_step(f"vpc {vpc}", lambda v=vpc: _retry_dependency(lambda: ec2.delete_vpc(VpcId=v)))
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: a4041f082e81f190b5d31fe25f8b1cb3f2b20aea

# ec2__ssm: the two-sided VPC-peering reachability walk driven through SSM run command reaches no verdict — killed at the 60 s replay budget with no leg asserted

> _Note: this issue was identified against the code base at commit `a4041f082e81f190b5d31fe25f8b1cb3f2b20aea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the cross-VPC peering reachability walk, whose every probe is issued inside a guest with SSM run command, never reaches a single leg assertion. Failing check: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides (verdict mismatch, detail "Check timed out after 60.0s"). The check was marked neither ALREADY FILED nor OWNED in this replay, so no open issue carries its replay key.

AWS: recorded behavior only for the settle; the graded behavior is EC2's peering routing plus SSM run command. Smithy (com-amazonaws-ssm-amazonssm): DescribeInstanceInformation returns InstanceInformationList entries whose PingStatus becomes Online for a registered managed node; SendCommand returns Command (no modeled error for a healthy node), and GetCommandInvocation must reach a terminal CommandInvocationStatus carrying StandardOutputContent (@length max 24000) and ResponseCode. The recording shows the whole flow settling: two VPCs (client 10.81.0.0/16, server 10.82.0.0/16 with the server pinned at its fixed private address listening on the probed port and a second port admitted but with no listener), one t3.micro guest in each subnet launched from the AL2023 SSM public-parameter AMI with AmazonSSMManagedInstanceCore on its instance profile, both guests reaching PingStatus Online, and each reachability leg answered by an aws:runShellScript invocation that reaches a terminal status carrying the guest's probe JSON. TCP completes only with an ACTIVE peering AND a peer route in BOTH route tables; with no peering, or a route on one side only, the connect times out; after DeleteVpcPeeringConnection both routes go to State blackhole and the connection stops completing (https://docs.aws.amazon.com/vpc/latest/peering/vpc-peering-routing.html).

Emulator: the replay reports only "Check timed out after 60.0s". The check process was killed before the first leg's outcome was asserted, so no HTTP status, error code or response body is attributable to one operation. Hypothesis: the in-guest probe path never returns — either a launched guest never becomes an Online managed node in DescribeInstanceInformation, or the aws:runShellScript invocation that carries the probe never reaches a terminal GetCommandInvocation status — so the walk spends its whole budget waiting.

Why: a client that verifies cross-VPC reachability from inside its instances gets no answer at all — neither the positive leg (active peering plus routes on both sides carries packets and a closed port is REFUSED) nor the three negative legs (no peering, one-sided route, deleted peering all TIME OUT) is observable, so a peering misconfiguration is indistinguishable from a working estate.

Fix: the SSM SendCommand / GetCommandInvocation handler and the managed-node registration state DescribeInstanceInformation reads, together with the EC2 VPC-peering route/data-plane handling those probes exercise — a probe invocation must reach a terminal status with the guest's output inside the budget instead of hanging, so each leg's timeout-vs-connect-vs-refused outcome becomes observable.

Related, not covering: open issues 20261223T050836Z-ec2-ssm-vpc-peering-data-plane-check-over-ssm-run.md and 20261226T232717Z-ec2-ssm-the-two-sided-vpc-peering-data.md describe this same check timing out, but this replay reports the failure as UNOWNED (their recorded replay keys, Timeouts at specific poll sites, no longer match the failure this run produced), so it is filed here rather than assumed covered. Sibling run-command failures in this group are owned by 20261222T143203Z-ec2-ssm-2-causes-a-run-command-script.md and 20261221T090158Z-ec2-ssm-the-security-group-source-group-data.md, neither of which lists this check.

Traces: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides.

## Evidence
Replay report, service heading '### ec2__ssm' (not marked ALREADY FILED, not marked OWNED):

[mismatch] ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides
  Error: Check timed out after 60.0s

Expected (the recording): after both guests are Online managed nodes, L1 (no peering) -> the in-guest connect to the server's port reports outcome "timeout" and the server's access log is unchanged; L2 (ACTIVE peering + client-side route only) -> still "timeout", DescribeRouteTables shows exactly one route to the server CIDR targeting the peering id on the client table and none on the server table; L3 (route added on the server side) -> the connect reports "ok" and reads the server's nonce, the port with no listener reports "refused", and the server's own access log gains a hit from the client address; L4 (DeleteVpcPeeringConnection) -> both routes reach State "blackhole" while keeping the peering id as their target, and both ports report "timeout".

Actual: no assertion was reached — the process was killed at the harness's wall budget with no invocation returning, so there is no status, error code or body to compare. Generated instance/VPC/peering ids, addresses and the harness budget value are per-run values and are not part of the requirement; the requirement is that each leg's invocation settles and reports the outcome above.

## Steps to Reproduce
1. Create two VPCs (e.g. 10.81.0.0/16 client and 10.82.0.0/16 server), one public subnet each in the same AZ, an internet gateway per VPC and a 0.0.0.0/0 route to it on each main route table.
2. Create an instance role with AmazonSSMManagedInstanceCore and its instance profile; resolve the AMI from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 with ssm:GetParameter.
3. RunInstances one t3.micro in each subnet; pin the server at a fixed private address with user data starting an HTTP listener on the probed port, and authorize tcp <listen>-<closed> from the client VPC CIDR on the server's security group.
4. Poll ssm:DescribeInstanceInformation until both instances report PingStatus Online.
5. SendCommand AWS-RunShellScript on the client to connect to the server address and classify the outcome (ok/timeout/refused); expect a terminal GetCommandInvocation reporting "timeout" (no peering yet).
6. CreateVpcPeeringConnection, AcceptVpcPeeringConnection, add the peer route on the client table only and probe again (expect "timeout"); add the peer route on the server table and probe (expect "ok" plus "refused" on the port with no listener).
7. DeleteVpcPeeringConnection, wait for both routes to become blackhole and probe again (expect "timeout" on both ports).
Observed: the check is killed after 60.0 s without any probe invocation returning, so none of these assertions is reached.
