Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides
Issue-Key: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides|_poll#5|Timeout|last = probe()
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 9a5de0b126861ac3adffaa66e31ec6b322a9d72e

# ec2__ssm: the two-sided VPC-peering reachability walk driven through SSM Run Command still reaches no verdict — killed at the 60 s replay budget before any leg is asserted

> _Note: this issue was identified against the code base at commit `9a5de0b126861ac3adffaa66e31ec6b322a9d72e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the cross-VPC peering reachability walk, whose every reachability probe is issued inside a guest with SSM Run Command, never reaches a single leg assertion. Failing check: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides (verdict mismatch, detail "Check timed out after 60.0s"). This replay marked the check neither ALREADY FILED nor OWNED, so no open issue carries its replay key.

AWS: Smithy (services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json): DescribeInstanceInformation returns InstanceInformationList entries whose PingStatus reaches Online for a registered managed node (errors are only InvalidInstanceId/InvalidFilterKey/InvalidNextToken/InvalidInstanceInformationFilterValue/InternalServerError — a healthy node is not an error case); SendCommand(DocumentName required, pattern ^[a-zA-Z0-9_\-.:/]{3,128}$) returns Command and models no error for a healthy, Online node; GetCommandInvocation(CommandId @length 36, InstanceId pattern ^(^i-(\w{8}|\w{17})$)|(^mi-\w{17}$)$) must reach a terminal Status (CommandInvocationStatus) carrying StandardOutputContent (@length max 24000) and ResponseCode (default 0). The settle itself is recorded behavior only: the recording shows the whole flow completing — two VPCs (a client CIDR and a server CIDR), one public subnet each in one AZ with an internet gateway and a default route, an instance role carrying AmazonSSMManagedInstanceCore, one t3.micro per subnet launched from the AL2023 AMI resolved through ssm:GetParameter, both guests reporting PingStatus Online, the server pinned at a fixed private address serving a nonce on the listen port while a second port is admitted by the security group with nothing listening, and each leg answered by an aws:runShellScript invocation that reaches a terminal status carrying the guest's probe JSON. EC2 peering routing is documented at https://docs.aws.amazon.com/vpc/latest/peering/vpc-peering-routing.html: TCP completes only with an ACTIVE peering AND a peer route in BOTH route tables; with no peering, or a route on one side only, the connect times out; after DeleteVpcPeeringConnection both routes reach State blackhole (keeping the peering id as their target) and the connection stops completing.

Emulator: the replay reports only "Check timed out after 60.0s". The process was killed before the first leg's outcome was asserted, so no HTTP status, error code or response body is attributable to a single operation. Hypothesis: the in-guest probe path never returns — either a launched guest never becomes an Online managed node in DescribeInstanceInformation, or the aws:runShellScript invocation carrying the probe never reaches a terminal GetCommandInvocation Status — so the walk spends its whole budget waiting inside a poll whose own budget (120–180 s per leg) exceeds the harness's wall clock.

Why: a client that verifies cross-VPC reachability from inside its instances gets no answer at all. Neither the positive leg (active peering plus routes on both sides carries packets, and a port with no listener is REFUSED) nor the three negative legs (no peering, one-sided route, deleted peering all TIME OUT) is observable, so a peering misconfiguration is indistinguishable from a correctly wired estate.

Fix: the SSM SendCommand / GetCommandInvocation handler and the managed-node registration state DescribeInstanceInformation reads, together with the EC2 VPC-peering route and data-plane handling those probes exercise — a probe invocation must reach a terminal status carrying the guest's output well inside a client's budget instead of hanging, so each leg's timeout-vs-connect-vs-refused outcome becomes observable.

Related, not covering: open issues 20261223T050836Z-ec2-ssm-vpc-peering-data-plane-check-over-ssm-run.md, 20261226T232717Z-ec2-ssm-the-two-sided-vpc-peering-data.md and 20261229T161011Z-ec2-ssm-the-two-sided-vpc-peering-reachability.md describe this same check timing out, but this replay reports the failure as UNOWNED (their recorded replay keys pin Timeouts at specific poll sites that no longer match the failure this run produced), so it is filed here rather than assumed covered. Sibling Run Command failures in this group are owned by 20261222T143203Z-ec2-ssm-2-causes-a-run-command-script.md and 20261221T090158Z-ec2-ssm-the-security-group-source-group-data.md, neither of which lists this check.

Traces: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides.

## Evidence
Replay report, service heading '### ec2__ssm' (not marked ALREADY FILED, not marked OWNED):

[mismatch] ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides
  Error: Check timed out after 60.0s

Expected (the recording): after both guests are Online managed nodes, L1 (no peering) -> the in-guest connect to the server address reports outcome "timeout" and the server's access log is unchanged; L2 (ACTIVE peering plus a client-side route only) -> still "timeout", and DescribeRouteTables shows exactly one route to the server CIDR targeting the peering id on the client table and none on the server table; L3 (peer route added on the server side) -> the connect reports "ok" and reads back the server's nonce, the port with no listener reports "refused", and the server's own access log gains a hit from the client address; L4 (DeleteVpcPeeringConnection) -> both routes reach State "blackhole" while keeping the peering id as their target, and both probed ports report "timeout".

Actual: no assertion was reached — the check process was killed at the harness wall budget with no invocation returning, so there is no status, error code or body to compare. The generated instance/VPC/peering ids, the private addresses, the AMI id and the harness budget value are per-run values and are not part of the requirement; the requirement is that each leg's invocation settles and reports the outcomes above.

## Steps to Reproduce
1. Create two VPCs with non-overlapping CIDRs (a client VPC and a server VPC), one public subnet each in the same AZ, an internet gateway per VPC and a 0.0.0.0/0 route to it on each main route table.
2. Create an instance role with AmazonSSMManagedInstanceCore attached and its instance profile; resolve the AMI from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 with ssm:GetParameter.
3. RunInstances one t3.micro in each subnet; pin the server at a fixed private address with user data that starts an HTTP listener serving a nonce on the listen port, and authorize tcp <listen>-<closed> from the client VPC CIDR on the server's security group.
4. Poll ssm:DescribeInstanceInformation until both instances report PingStatus Online.
5. SendCommand AWS-RunShellScript on the client to connect to the server address and classify the outcome (ok/timeout/refused); expect GetCommandInvocation to reach a terminal Status carrying that probe JSON reporting "timeout" (no peering yet).
6. CreateVpcPeeringConnection, AcceptVpcPeeringConnection, add the peer route on the client route table only and probe again (expect "timeout"); add the peer route on the server route table and probe again (expect "ok" with the nonce, plus "refused" on the port with no listener).
7. DeleteVpcPeeringConnection, wait for both routes to become blackhole and probe again (expect "timeout" on both ports).
Observed: the check is killed after 60.0 s without any probe invocation returning, so none of these assertions is reached.
