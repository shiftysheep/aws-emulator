Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides
Issue-Key: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides|_poll#5|Timeout|time.sleep(min(interval_s, max(0.0, deadline - time.monotonic())))
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: a97e3c8ac465feab2481e8e4309f7a1e2175d2a4

# VPC-peering data-plane check over SSM run command never completes: killed at its 60s budget

> _Note: this issue was identified against the code base at commit `a97e3c8ac465feab2481e8e4309f7a1e2175d2a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the cross-VPC peering data-plane flow driven through SSM run command does not complete inside the check's budget.
AWS: recorded behavior only — the recording shows the whole flow settling: two VPCs (10.81.0.0/16 and 10.82.0.0/16) with one instance each, an accepted VPC peering connection, and in-guest TCP probes issued with SSM SendCommand (aws:runShellScript) that complete; a connection succeeds only with an active peering AND a route on both route tables, times out with no peering or a one-sided route, and is blackholed again once the peering is deleted.
Emulator: the replay reports "Check timed out after 60.0s" — the check's process was killed and no leg's outcome was ever asserted. Hypothesis: the in-guest probe path never returns (the sibling checks in this group fail for that reason and are owned by the open issues 20261222T143203Z-ec2-ssm-2-causes-a-run-command-script.md and 20261221T090158Z-ec2-ssm-the-security-group-source-group-data.md, neither of which carries this check's replay key), so the flow spends its whole budget waiting on SendCommand invocations or on the instances reaching a managed/running state.
Why: a client that uses run command to verify cross-VPC reachability gets no answer at all, so neither the positive leg (peering + both routes carries packets) nor the negative legs (no peering, one-sided route, deleted peering) can be observed.
Fix: the SSM SendCommand / aws:runShellScript invocation path for managed EC2 guests and the EC2 VPC-peering route handling it probes — the invocation must reach a terminal status with the guest's output instead of hanging.
Traces: ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides.

## Evidence
Replay report, service heading '### ec2__ssm' (not marked ALREADY FILED or OWNED):

[mismatch] ec2__ssm.sep-network-truth-vpc-peering-carries-packets-only-with-routes-on-both-sides
  Error: Check timed out after 60.0s

The check builds two VPCs (10.81.0.0/16 client, 10.82.0.0/16 server with the server at 10.82.1.10 listening on 8080, port 8081 admitted but closed), attaches AmazonSSMManagedInstanceCore to the instance profile, and drives every reachability leg through SSM run command; it is tagged dp:endpoint / plane:data with the DATAPLANE_UNIMPLEMENTED marker reserved for legs that MUST complete.

## Steps to Reproduce
1. Create two VPCs (10.81.0.0/16, 10.82.0.0/16) each with one subnet, and launch a t3.micro in each from the AL2023 SSM parameter AMI with an instance profile carrying AmazonSSMManagedInstanceCore.
2. Start a listener on 8080 on the server instance and allow 8080/8081 from the client CIDR in its security group.
3. Probe the server's private address from the client with ssm SendCommand aws:runShellScript before any peering -> expect a timeout result.
4. Create and accept a VPC peering connection, add the peer route on one side only -> expect a timeout; add it on both sides -> expect the TCP connection to complete.
5. Delete the peering -> expect the routes to read blackhole and the connection to stop completing.
Observed: the check is killed after 60.0s without reaching any of these assertions.
