Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-vpc-peering-multipath-mode-unknown-value-refused
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-vpc-peering-multipath-mode-unknown-value-refused ec2-vpc-peering-same-region-multipath-resilience-refused ec2-multicast-domain-igmpv2-support-enum
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateVpcPeeringConnection|4xx->2xx|$.Response
Issue-Key: ec2|CreateVpcPeeringConnection|4xx->2xx|status
Issue-Key: ec2|DescribeVpcPeeringConnections|2xx->2xx|$.DescribeVpcPeeringConnectionsResponse.vpcPeeringConnectionSet
Issue-Key: ec2|CreateVpcPeeringConnection|2xx->4xx|$.CreateVpcPeeringConnectionResponse
Issue-Key: ec2|CreateVpcPeeringConnection|2xx->4xx|status
Issue-Key: ec2|DescribeTransitGatewayMulticastDomains|4xx->2xx|$
Issue-Key: ec2|DescribeTransitGatewayMulticastDomains|4xx->2xx|$.Response
Issue-Key: ec2|DescribeTransitGatewayMulticastDomains|4xx->2xx|status
Issue-Related: 20261217T064940Z-ec2-dryrun-is-evaluated-after-input-validation-so.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 multipath-resilience peering requests and deleted-resource reads diverge from the recorded refusals

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcPeeringConnection

## Description
5 causes. Four concern CreateVpcPeeringConnection's multipath-resilience options, which the emulator admits, mis-words and leaves behind; the fifth is the same shape of state defect on a deleted transit-gateway multicast domain. All are grounded in the recorded responses; the operations declare errors: [] in the model, so every code and message below is recorded behavior only.

Cause 1 of 5: CreateVpcPeeringConnection accepts AllowMultipathResilience on a peering connection that does not support it. AWS: 400, 'InvalidParameter', 'AllowMultipathResilience is not supported for this VPC peering connection' (entirely fixed text). Emulator: 200, no $.Response error element, and the connection is created. Traces: ec2-vpc-peering-multipath-mode-unknown-value-refused#task#5 (cluster of 2).

Cause 2 of 5: when MultipathResilienceMode is given without AllowMultipathResilience=true, both sides refuse with 400 but the emulator writes its own sentence. AWS: 'MultipathResilienceMode may only be specified when AllowMultipathResilience is set to true.' Emulator: 'RequesterPeeringConnectionOptions.MultipathResilienceMode can only be specified when RequesterPeeringConnectionOptions.AllowMultipathResilience is true'. AWS's text is fixed and names the two members bare, without the RequesterPeeringConnectionOptions prefix and with 'may only be specified when ... is set to true.'; the emulator paraphrases it. Traces: ec2-vpc-peering-same-region-multipath-resilience-refused#task#5.

Cause 3 of 5: after the refused create, DescribeVpcPeeringConnections still reports a connection. AWS answers an empty vpcPeeringConnectionSet; the emulator returns a full item (state 'initiating-request', multipathResilienceStatus 'pending', allowMultipathResilience 'true', multipathResilienceMode 'always-on'), i.e. the request the service refused was nevertheless committed to state. The requirement is the empty set, not any particular generated pcx-/vpc- id in the body. Traces: ec2-vpc-peering-multipath-mode-unknown-value-refused#task#7 (cluster of 2).

Cause 4 of 5: the converse -- a CreateVpcPeeringConnection that AWS accepts is refused. AWS: 200 with a vpcPeeringConnection whose multipathResilienceStatus is 'disabled' and whose peeringOptions report allowMultipathResilience 'false'. Emulator: 400, no success body. Traces: ec2-vpc-peering-same-region-multipath-resilience-refused#task#7.

Cause 5 of 5: DescribeTransitGatewayMulticastDomains keeps answering 200 with a domain whose state is 'deleted' after the domain was deleted. AWS answers 400, 'InvalidTransitGatewayMulticastDomainId.NotFound', 'Transit Gateway Multicast Domain <id> was deleted or does not exist.' -- fixed text 'Transit Gateway Multicast Domain ', ' was deleted or does not exist.' with the id from the request. The fixture polls for that refusal and the emulator never produces it (poll capped at 180s, 37 attempts). Traces: ec2-multicast-domain-igmpv2-support-enum#teardown#8.

Why: causes 1, 3 and 4 mean the emulator's accept/refuse decision for multipath peering is inverted relative to AWS and its state is written even when it refuses -- a client that creates, reads back and tears down a peering connection sees a connection AWS would not have, and cannot create the one AWS would. Cause 5 means a deleted resource stays readable, so teardown/convergence loops that wait for the NotFound never terminate. Cause 2 costs operators AWS's exact guidance on the member dependency.

Fix: CreateVpcPeeringConnection's handler and validation in the ec2 crate (support check for AllowMultipathResilience, the member-dependency message, and not persisting a connection on a refusal), and the ec2 state layer's delete handling for transit-gateway multicast domains so a deleted domain is no longer resolvable by DescribeTransitGatewayMulticastDomains.

## Evidence
Cause 1 (ec2-vpc-peering-multipath-mode-unknown-value-refused#task#5): status expected 400, got 200; '$.Response: missing (expected {'Errors': {'Error': {'Code': 'InvalidParameter', 'Message': 'AllowMultipathResilience is not supported for this VPC peering connection'}}}, got None)'. Cause 2: Message expected 'MultipathResilienceMode may only be specified when AllowMultipathResilience is set to true.', got 'RequesterPeeringConnectionOptions.MultipathResilienceMode can only be specified when RequesterPeeringConnectionOptions.AllowMultipathResilience is true'. Cause 3: '$.DescribeVpcPeeringConnectionsResponse.vpcPeeringConnectionSet: type_mismatch (expected '', got {'item': {... 'multipathResilienceStatus': 'pending' ...}})'. Cause 4: status expected 200, got 400, '$.CreateVpcPeeringConnectionResponse: missing'. Cause 5: status expected 400, got 200, 'poll: error code None not in ['InvalidTransitGatewayMulticastDomainId.NotFound'] after 37 attempt(s)'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture ec2-vpc-peering-multipath-mode-unknown-value-refused: step task#5 creates a peering connection with AllowMultipathResilience on a connection that does not support it -> 200 instead of 400 'InvalidParameter'; step task#7 then describes it and finds a connection where the recording has an empty set.
3. Fixture ec2-vpc-peering-same-region-multipath-resilience-refused: step task#5 compares the member-dependency message; step task#7 sends the create AWS accepts and gets 400.
4. Fixture ec2-multicast-domain-igmpv2-support-enum, teardown#8: delete the multicast domain, then poll DescribeTransitGatewayMulticastDomains -- it keeps answering 200 with state 'deleted' instead of InvalidTransitGatewayMulticastDomainId.NotFound.
