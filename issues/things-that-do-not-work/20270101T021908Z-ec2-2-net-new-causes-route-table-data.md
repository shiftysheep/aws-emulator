Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets|_legs#5|Timeout|l3 = _probe(ssm, st, s1_ok=True, s2_ok=True, what="L3 after the /24 was deleted")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 894e813625729d6a69f0d9a0151529e0496ddc4e

# ec2: 2 net-new causes — route-table data-plane flows never settle, so the longest-prefix-match and the firewall default-route checks are killed at their 60 s budget with no observable progress

> _Note: this issue was identified against the code base at commit `894e813625729d6a69f0d9a0151529e0496ddc4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRoute

## Description
Two route-table data-plane scenarios never reach any observable state against the emulator; each check's process is killed at its 60 s budget with no response to grade. Both causes are numbered below and both must be closed before this issue is submitted.

=== Cause 1 of 2: an overlapping /16 and /24 route never produces an observable longest-prefix-match decision ===
AWS: when two active routes in one route table cover the same destination with different targets, the more specific prefix decides where a packet goes — both when that target silently drops the packet (curl exits 28, operation timeout) and when it delivers (curl succeeds). Recorded behavior only: the EC2 Smithy model describes CreateRoute/ReplaceRoute inputs but not packet forwarding; the recording shows a guest reaching one of two peer subnets according to which prefix is installed.
Emulator: the scenario never advances to any graded assertion. The harness reports `Check timed out after 60.0s` — the build (two VPCs, a peering connection, subnets, an SSM-managed guest, overlapping /16 and /24 routes) plus the first in-guest probe produce no settled reading inside the budget, so no forwarding decision is ever observable.
Why: a client that relies on route specificity to steer traffic (an appliance VPC, a peered overlay, a split-horizon egress) cannot observe any forwarding at all, so it cannot tell a correct longest-prefix decision from no routing at all.
Fix: the route-table forwarding path in the EC2 data plane, plus whatever keeps the build (peering/route/guest readiness) from settling.
Traces: ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets.

=== Cause 2 of 2: a workload instance's default route never resolves to its DMZ transit-gateway attachment ===
AWS: a 0.0.0.0/0 route whose target is a transit-gateway attachment resolves, and traffic from the workload instance leaves through that attachment. Recorded behavior only.
Emulator: the check's process outlives its 60 s budget and is killed — the default route never resolves to the DMZ attachment and nothing is observable.
Why: a client building an inspection topology (workload VPC → transit gateway → firewall VPC) gets no observable egress and no error, so the topology cannot be validated.
Fix: transit-gateway attachment route resolution in the EC2 route-table/data-plane component.
Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

Note: these two checks produced no response body to diff — the divergence is that the emulator never reaches a gradeable state, not a wrong field. They are reported because both are failing checks attributed to ec2 and neither is marked ALREADY FILED or OWNED by an open issue; several open issues describe the neighbouring symptom for other checks (e.g. 20261221T061941Z-ec2-ssm-in-guest-network-flows-never-settle-inside-a-clients-budget.md, 20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md), but none carries either replay key.

## Evidence
ec2.droute-longest-prefix-match-decides-between-overlapping-route-targets:
  Error: Check timed out after 60.0s

ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment:
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected in both: the scenario reaches its assertions — a guest curl that exits 28 (silently dropped) when the deciding route points at a non-delivering target and succeeds when it points at the live peer, and a workload instance whose 0.0.0.0/0 route resolves to the DMZ transit-gateway attachment.

## Steps to Reproduce
Cause 1: create a client VPC (10.140.0.0/16) with a subnet 10.140.1.0/24 and an SSM-managed t3.micro guest; create a peer VPC (10.141.0.0/16) with subnets 10.141.1.0/24 and 10.141.2.0/24 and a listener on port 8080 at 10.141.1.10 and 10.141.2.10; peer the VPCs; install into the client subnet's route table both 10.141.0.0/16 and 10.141.2.0/24 with different targets, then curl 10.141.2.10:8080 from the guest and observe which target answered. Nothing settles within the check's budget.

Cause 2: build a workload VPC and a DMZ/firewall VPC attached to one transit gateway, install 0.0.0.0/0 in the workload subnet's route table with the transit-gateway attachment as target, and observe the workload instance's egress. The check is killed at 60 s with no observable resolution.
