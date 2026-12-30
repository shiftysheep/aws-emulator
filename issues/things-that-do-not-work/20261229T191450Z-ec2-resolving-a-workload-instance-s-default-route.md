Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ec2: resolving a workload instance's default route to its DMZ transit gateway attachment never completes and the check is killed at its budget

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTransitGatewayAttachments

## Description
One cause.

Cause 1 of 1: deriving which transit gateway attachment a workload instance's default route resolves to makes no observable progress and the check process outlives its 60 s budget.

AWS: a workload subnet whose route table carries `0.0.0.0/0` with a TransitGatewayId target resolves, through DescribeRouteTables plus DescribeTransitGatewayAttachments/DescribeTransitGatewayRouteTables, to exactly one attachment — the DMZ VPC attachment that owns the propagated/static default route — and every read in that chain returns promptly. Recorded behavior only.

Emulator: the check reports `Error: the check timed out: its process outlived its 60s budget and was killed`. One of the reads in the egress-derivation chain never settles, so the attachment the default route resolves to can never be determined.

Why: a caller that derives an instance's egress path (the standard inspection-VPC topology audit) hangs instead of getting an answer, and nothing in the response tells it the derivation is impossible.

Fix: the transit-gateway route/attachment read path used by the egress derivation — the DescribeTransitGatewayAttachments / DescribeTransitGatewayRouteTables handlers and whatever state transition they wait on must reach a settled answer.

Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

## Evidence
Expected: the workload subnet's 0.0.0.0/0 transit-gateway route resolves to exactly one (the DMZ) transit gateway attachment, with every describe call answering promptly.
Actual: `Error: the check timed out: its process outlived its 60s budget and was killed` — the derivation never completes.

## Steps to Reproduce
1. Build a transit gateway with a workload VPC attachment and a DMZ VPC attachment.
2. Point the workload subnet's route table default route (0.0.0.0/0) at the transit gateway.
3. From the workload instance's subnet, walk DescribeRouteTables → DescribeTransitGatewayRouteTables → DescribeTransitGatewayAttachments to resolve the default route to its attachment — the walk never settles within the budget.
