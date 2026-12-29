Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b4a6bdc44de4faa63044279b35b8fd6cb05dd644

# ec2: the transit-gateway default-route derivation scenario reaches no verdict — a hop in the VPC-attachment / TGW-route-table chain never settles and the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `b4a6bdc44de4faa63044279b35b8fd6cb05dd644`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTransitGatewayAttachments

## Description
Cause 1 of 1: the transit-gateway hop-by-hop derivation scenario never reaches any of its assertions — the check's process outlives its 60 s budget and is killed, so nothing in the chain is graded.
AWS: Smithy: CreateTransitGateway / DescribeTransitGateways (TransitGateway$State), CreateTransitGatewayRouteTable / DescribeTransitGatewayRouteTables (TransitGatewayRouteTable$State), CreateTransitGatewayVpcAttachment / DescribeTransitGatewayAttachments (TransitGatewayAttachment$State and TransitGatewayAttachment$Association, whose members are State and TransitGatewayRouteTableId), AssociateTransitGatewayRouteTable, CreateTransitGatewayRoute and SearchTransitGatewayRoutes (TransitGatewayRoute$State, TransitGatewayRoute$TransitGatewayAttachments), plus RunInstances/DescribeInstances. The model declares these as state members without stating a settling time, so recorded behavior only: on AWS each of these state machines reaches its terminal value — transit gateway 'available', TGW route table 'available', VPC attachment 'available', the attachment's Association.State 'associated', and a created TGW route 'active' and resolvable by the 'route-search.exact-match' filter — in seconds to a few minutes, and a newly run instance becomes visible to DescribeInstances shortly after RunInstances. Every call in the scenario succeeds; nothing in it is a refusal.
Emulator: the scenario produces no response to compare at all. The check polls each state to its terminal value with a 3 s interval and never gets there: its process is killed at the suite's 60 s budget with the harness reporting 'the check timed out: its process outlived its 60s budget and was killed'. One of the polled states — transit gateway available, TGW route table available, VPC attachment available, the attachment Association.State 'associated', the instance becoming visible to DescribeInstances, or the TGW route reaching 'active' and matching route-search.exact-match for 0.0.0.0/0 with the DMZ attachment — never settles, so the first assertion is never evaluated.
Why: a client cannot drive a transit-gateway topology at all: every wait-for-available loop a client or an SDK waiter runs against this chain hangs instead of returning, and no client can discover which attachment a TGW route table's default route resolves to. Because the scenario is cut off before its first assertion, all of the behaviour it covers (subnet -> route table -> transit gateway, attachment -> associated route table, the table's 0.0.0.0/0 route -> DMZ VPC attachment -> that VPC's CIDR) is entirely unverified rather than merely wrong.
Fix: the transit-gateway state machinery — whichever of the CreateTransitGateway / CreateTransitGatewayRouteTable / CreateTransitGatewayVpcAttachment / AssociateTransitGatewayRouteTable / CreateTransitGatewayRoute handlers and the shared transit-gateway state leaves its resource short of its terminal state, together with the DescribeTransitGatewayAttachments / DescribeTransitGatewayRouteTables / SearchTransitGatewayRoutes serializers that report State and Association, and RunInstances/DescribeInstances visibility.
Traces: failing check ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

## Evidence
Check ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment [mismatch]:
Error: the check timed out: its process outlived its 60s budget and was killed

The scenario builds two VPCs (10.1.0.0/16 workload, 10.2.0.0/16 DMZ) with one subnet each, a custom route table explicitly associated with the workload subnet, a transit gateway (DefaultRouteTableAssociation/Propagation disabled), a TGW route table, a VPC attachment per VPC, associates both attachments with the table, creates 0.0.0.0/0 -> DMZ attachment, 10.1.0.0/16 -> workload attachment and 10.2.0.0/16 -> DMZ attachment, adds 0.0.0.0/0 -> the TGW to the workload subnet's table, and launches a t3.micro into the workload subnet. Every intermediate state is polled at a 3 s interval against a 600 s deadline:
  - DescribeTransitGateways -> TransitGateways[0].State == 'available'
  - DescribeTransitGatewayRouteTables -> TransitGatewayRouteTables[0].State == 'available'
  - DescribeTransitGatewayAttachments -> TransitGatewayAttachments[0].State == 'available'
  - DescribeTransitGatewayAttachments (filters transit-gateway-id + resource-id) -> Association.State == 'associated'
  - DescribeInstances -> the instance visible (not InvalidInstanceID.NotFound)
  - SearchTransitGatewayRoutes (filter route-search.exact-match, 0.0.0.0/0) -> {('0.0.0.0/0', 'active', <dmz attachment id>)}
Expected: each poll returns its terminal value within seconds, the check then asserts the four hops and finishes. Actual: no assertion is ever reached — the process is killed at 60 s, so the suite records no status, code or body for the scenario.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-behavioral-aws-v1 suite (run_behavioral_suite).
3. Observe check ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment under the 'ec2' heading: it is killed at the 60 s process budget with no assertion reached.
4. Reproduce by hand: CreateTransitGateway (DefaultRouteTableAssociation/DefaultRouteTablePropagation disabled), CreateTransitGatewayRouteTable, CreateTransitGatewayVpcAttachment for two VPCs, AssociateTransitGatewayRouteTable for both, CreateTransitGatewayRoute for 0.0.0.0/0 to the DMZ attachment, then poll DescribeTransitGateways/DescribeTransitGatewayRouteTables/DescribeTransitGatewayAttachments for 'available', the attachment's Association.State for 'associated', and SearchTransitGatewayRoutes with Filters=[{'Name':'route-search.exact-match','Values':['0.0.0.0/0']}] for a route in state 'active' naming the DMZ attachment. One of these never reaches its terminal value.
