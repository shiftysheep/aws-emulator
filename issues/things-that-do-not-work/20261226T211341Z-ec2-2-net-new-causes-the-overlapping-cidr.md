Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic|_poll#5|Timeout|return last
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 4ea51bb52efdecffae4571af88e51f80dd37753d

# ec2: 2 net-new causes — the overlapping-CIDR VPC-peering failure path and the m8i-flex.2xlarge ENA-queue refusal both reach no verdict (killed at the 60 s check budget)

> _Note: this issue was identified against the code base at commit `4ea51bb52efdecffae4571af88e51f80dd37753d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcPeeringConnection

## Description
Two EC2 scenarios the replay report lists as failing without an ALREADY FILED or OWNED marker. Both end with the check process killed at its budget, so the emulator answered nothing conclusive on either path. They are two separate causes; both must be closed before this issue is submitted.

Cause 1 of 2: a VPC peering connection between two VPCs with overlapping CIDRs never reaches its terminal `failed` state.
AWS: recorded behavior only — CreateVpcPeeringConnection between two VPCs that share a CIDR block is accepted, and the connection then settles in VpcPeeringConnection.Status with Code `failed` and Message "Failed due to incorrect VPC-ID, Account ID, overlapping CIDR range, or VPC Encryption Control posture" (the whole sentence is fixed text; nothing in it comes from the request). The peering never carries traffic, while a disjoint-CIDR control peering is accepted and does carry it.
Emulator: the check reaches no verdict — its process outlives the 60 s budget and is killed, so neither the `failed` status with that message nor the negative data-plane result is ever observed.
Why: a client that polls DescribeVpcPeeringConnections for a terminal status after requesting a peering waits forever, and never learns that the overlap is the reason.
Fix: the VPC peering state machine in the EC2 handlers/state that must drive a requested peering to Status.Code `failed` with that StatusMessage, and whatever on that path fails to answer within the budget.
Traces: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic.

Cause 2 of 2: the m8i-flex.2xlarge per-interface ENA-queue refusal reaches no verdict.
AWS: recorded behavior only — a launch or interface attachment requesting an EnaQueueCount above the per-interface maximum published for m8i-flex.2xlarge is refused, while the maximum itself is applied; the sibling instance types in this suite show the same rule.
Emulator: the check is killed at its 60 s budget with nothing graded ("the check timed out: its process outlived its 60s budget and was killed"), unlike the other m8i-flex sizes in this suite, which do answer (wrongly, and are already filed elsewhere). So on this type the call does not answer at all rather than answering with the wrong refusal.
Why: a client sizing ENA queues on m8i-flex.2xlarge gets neither the refusal nor a successful launch — the request simply does not complete.
Fix: the ENA-queue validation path of RunInstances/AttachNetworkInterface for m8i-flex.2xlarge and whatever in it fails to answer within the budget.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

## Evidence
Cause 1 — Error: Check timed out after 60.0s. Expected (from the check's constants): the peering settles with StatusMessage "Failed due to incorrect VPC-ID, Account ID, overlapping CIDR range, or VPC Encryption Control posture" for VPCs both using 10.65.0.0/16, while the 10.66.0.0/16 control peering carries traffic.
Cause 2 — Error: the check timed out: its process outlived its 60s budget and was killed. Expected: EnaQueueCount above the m8i-flex.2xlarge per-interface maximum refused, the maximum accepted.

## Steps to Reproduce
1. Cause 1: create two VPCs with the same CIDR (10.65.0.0/16), CreateVpcPeeringConnection between them, then poll DescribeVpcPeeringConnections for a terminal Status.Code; observe that no terminal status arrives within the check budget.
2. Cause 2: RunInstances/AttachNetworkInterface on m8i-flex.2xlarge with EnaQueueCount one above the type's published per-interface maximum; observe that the call produces no verdict before the 60 s budget expires.
