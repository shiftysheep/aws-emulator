Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides
Issue-Key: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides|_poll#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: c8db51a0ec02484261a959454da29b37e28e0a56

# ec2__ssm: the two-sided VPC-peering data-plane walk driven through SSM run command still never completes — killed at the 60 s budget with no leg asserted

> _Note: this issue was identified against the code base at commit `c8db51a0ec02484261a959454da29b37e28e0a56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the cross-VPC peering reachability walk, whose every probe is issued in-guest with SSM run command, does not reach any assertion inside the check's budget. Failing check: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides (verdict mismatch, "Check timed out after 60.0s").

AWS: recorded behavior only — the recording shows the whole flow settling: two VPCs (10.81.0.0/16 client, 10.82.0.0/16 server with the server pinned at 10.82.1.10 listening on 8080 and 8081 admitted but closed), one t3.micro guest in each launched from the AL2023 SSM public-parameter AMI with AmazonSSMManagedInstanceCore on its instance profile, both reaching an Online managed-node state, and every reachability leg answered by an aws:runShellScript invocation that reaches a terminal status carrying the guest's probe output. TCP completes only with an ACTIVE peering AND a peer route in BOTH route tables; with no peering, or with the route on one side only, the connect times out; deleting the peering blackholes the routes and the connection stops completing. Reference: https://docs.aws.amazon.com/vpc/latest/peering/vpc-peering-routing.html

Emulator: the replay reports only "Check timed out after 60.0s" — the check process was killed before the first leg's outcome was asserted, so no status, error or body is attributable to a single operation. Hypothesis: the in-guest probe path (guest bring-up to an Online node, or the aws:runShellScript invocation that carries the probe) never returns, so the walk spends its entire budget waiting; sibling checks in this ec2__ssm run-command group fail for that reason and are owned by open issues 20261222T143203Z-ec2-ssm-2-causes-a-run-command-script.md and 20261221T090158Z-ec2-ssm-the-security-group-source-group-data.md, neither of which carries this check's replay key.

Why: a client that verifies cross-VPC reachability from inside its instances gets no answer at all — neither the positive leg (peering plus both routes carries packets) nor any of the three negative legs (no peering, one-sided route, deleted peering) can be observed, so a peering misconfiguration is indistinguishable from a working one.

Why (related, not covering): open issue 20261223T050836Z-ec2-ssm-vpc-peering-data-plane-check-over-ssm-run.md describes this same check timing out, but the replay reports this failure as UNOWNED (its recorded replay key, a Timeout inside _poll#5, no longer matches the failure this run produced), so it is filed here rather than assumed covered.

Fix: the SSM SendCommand / aws:runShellScript invocation path for managed EC2 guests together with the EC2 VPC-peering route/data-plane handling it probes — a probe invocation must reach a terminal status with the guest's output inside the budget instead of hanging, so each leg's timeout-vs-connect outcome becomes observable.

Traces: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides.

## Evidence
Replay report, service heading '### ec2__ssm' (not marked ALREADY FILED and not marked OWNED):

[mismatch] ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides
  Error: Check timed out after 60.0s

No assertion was reached, so no status code, error code or response body is attributable: the only evidence is that the scenario produced no observable leg inside its budget. The check builds the two VPCs/subnets/security groups, authorizes tcp 8080-8081 from 10.81.0.0/16 on the server group, creates the instance role with AmazonSSMManagedInstanceCore, resolves the AMI from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64, waits for both guests to come Online as managed nodes, and then drives L1..L4 through run command; it is tagged dp:endpoint / plane:data and carries the DATAPLANE_UNIMPLEMENTED marker reserved for legs that MUST complete. Generated instance/VPC/peering ids and the harness budget are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Create two VPCs (10.81.0.0/16 and 10.82.0.0/16), one public subnet each in the same AZ, and an internet gateway and main-route-table default route on each.
2. Launch one t3.micro in each subnet from the AL2023 SSM public-parameter AMI with an instance profile carrying AmazonSSMManagedInstanceCore; pin the server at 10.82.1.10 with user data starting a listener on 8080; allow tcp 8080-8081 from 10.81.0.0/16 on the server's security group.
3. Wait for both instances to be Online SSM managed nodes, then probe 10.82.1.10:8080 from the client with SendCommand AWS-RunShellScript. Expected: a terminal invocation reporting a timeout (no peering yet).
4. CreateVpcPeeringConnection, AcceptVpcPeeringConnection, add the peer route on the client side only, probe again (expect timeout), then add the route on the server side and probe (expect the TCP connection to complete).
5. DeleteVpcPeeringConnection and probe again (expect blackholed routes and a timeout).
Observed: the check is killed after 60.0 s without any leg's invocation returning, so none of these assertions is reached.
