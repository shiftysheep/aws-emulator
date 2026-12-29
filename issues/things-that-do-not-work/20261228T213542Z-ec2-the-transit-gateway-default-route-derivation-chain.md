Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 8974c22e711ce80c8a17d9b3c05708742c3e3d21

# ec2: the transit-gateway default-route derivation chain never settles — nfwr-workload-instance-default-route-resolves-dmz-attachment is killed at its 60 s budget with no verdict

> _Note: this issue was identified against the code base at commit `8974c22e711ce80c8a17d9b3c05708742c3e3d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchTransitGatewayRoutes

## Description
One net-new root cause (Cause 1 of 1), grounded in the failing check ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment, which the replay reports as `[mismatch] … Error: the check timed out: its process outlived its 60s budget and was killed`. The check is listed in the Issue-Trace-Ids of open issue 20261218T185735Z-ec2-10-causes-transit-gateway-attachment-route-table.md, but that issue carries no cause and no replay key for it (its ten causes are the peering-attachment filter, the VPN attachment, the attachment IPv6 interface, the subnet dependency, route-table read-back/tag filters, policy-table entry filters, the policy-table denial trailer, placement groups, region scoping and ENI/CIDR validation) — so this divergence is not covered there and is filed here.

Cause 1 of 1: a control-plane-only transit-gateway topology never reaches the state the next hop is derived from, so the whole derivation chain stalls and the check reaches no verdict.
AWS: the check derives each hop from the previous answer over a plain control-plane topology (two VPCs 10.1.0.0/16 and 10.2.0.0/16, one subnet each, one transit gateway, one TGW route table, a VPC attachment per VPC associated with that table, TGW routes 0.0.0.0/0 → DMZ attachment, 10.1.0.0/16 → workload attachment, 10.2.0.0/16 → DMZ attachment, a VPC route 0.0.0.0/0 → the gateway, and one t3.micro in the workload subnet). On AWS every state in that chain settles in seconds to a few minutes: RunInstances becomes visible to DescribeInstances; DescribeTransitGatewayAttachments filtered by transit-gateway-id + resource-id reports exactly one attachment whose `Association.State` is `associated` and whose `Association.TransitGatewayRouteTableId` is the associated table (Smithy: TransitGatewayAttachment$Association → TransitGatewayAttachmentAssociation, whose State is a TransitGatewayAssociationState of associating | associated | disassociating | disassociated); and SearchTransitGatewayRoutes with Filters=[{Name: route-search.exact-match, Values: [0.0.0.0/0]}] reports that one route with State `active` and a TransitGatewayAttachments entry naming the DMZ attachment, resource type `vpc` and resource id of the DMZ VPC. The suite's assertions encode exactly those settled values; there is no recorded refusal here — the recording succeeds on AWS, so this is a settling/read-back requirement, not an error-shape one.
Emulator: the check's process is killed at its 60 s budget with no verdict. Each wait in the check is a 3 s-interval poll against an internal 600 s deadline, so a polled predicate that is never satisfied consumes the whole process budget instead of raising: at least one of the polled conditions — the workload attachment reporting `Association.State == "associated"` under the transit-gateway-id + resource-id filters (hop 3), or the table's exact-match 0.0.0.0/0 route reporting state `active` toward the DMZ attachment (hop 4), or the instance becoming visible to DescribeInstances (hop 1) — never becomes true in this emulator, so no assertion is ever reached and nothing about the chain is observable. Hypothesis: the attachment's route-table association is minted `associating` (or the attachment itself stays `pending`) and the clock-owed move to `associated`/`available` either is never scheduled or is scheduled past any practical poll — note that AssociateTransitGatewayRouteTable (services/service-com-amazonaws-ec2-amazonec2/src/ops/associate_transit_gateway_route_table.rs) does not call `store.materialize_due_transitions()` at all before writing, unlike its neighbours, so an association written against stale state can never be advanced by a later read either; alternatively the static route inserted while its attachment is not yet available is recorded with a non-`active` state and never re-evaluated.
Why: a client that discovers a path the way AWS clients do — instance → subnet route table → transit gateway → attachment → its associated TGW route table → that table's default route → the attachment behind it → the VPC behind that — hangs forever instead of resolving the DMZ VPC. Every multi-hop network-derivation tool (reachability tooling, egress-path derivation, CDK/Terraform post-deploy verification) blocks on a state that never arrives, and because the call keeps answering 200 with an unsettled value there is no error for the client to react to.
Fix: the transit-gateway attachment / route-table association state machine and the route state it feeds — the association writer in crate::state reached from services/service-com-amazonaws-ec2-amazonec2/src/ops/associate_transit_gateway_route_table.rs (which must also materialize due transitions before it writes), the attachment state scheduled by services/service-com-amazonaws-ec2-amazonec2/src/ops/create_transit_gateway_vpc_attachment.rs, the route state minted by `insert_transit_gateway_route` for services/service-com-amazonaws-ec2-amazonec2/src/ops/create_transit_gateway_route.rs, and the projection of `Association` in services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_transit_gateway_attachments.rs / the route state reported by services/service-com-amazonaws-ec2-amazonec2/src/ops/search_transit_gateway_routes.rs.
Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

## Evidence
Failing check (service heading `### ec2`):
- [mismatch] ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), from the check body the report prints:
- hop 1: DescribeInstances(InstanceIds=[iid]) eventually reports the instance with SubnetId/VpcId of the workload subnet/VPC and no PublicIpAddress.
- hop 2: DescribeRouteTables(Filters=[association.subnet-id]) returns exactly the workload table, whose single 0.0.0.0/0 route carries TransitGatewayId = the gateway.
- hop 3: DescribeTransitGatewayAttachments(Filters=[transit-gateway-id, resource-id]) returns exactly one attachment with Association.State == "associated" and Association.TransitGatewayRouteTableId == the created TGW route table.
- hop 4: SearchTransitGatewayRoutes(route-search.exact-match = 0.0.0.0/0) returns exactly {("0.0.0.0/0", "active", <dmz attachment id>)}; describing that attachment gives (ResourceType, ResourceId) == ("vpc", <dmz vpc>), whose CidrBlock is 10.2.0.0/16.

Actual (emulator): no assertion is ever reached — the process is killed at 60 s while polling, i.e. one of the polled predicates above is never satisfied. The check's polls use interval 3 s against an internal 600 s deadline, so an unsettled state is indistinguishable from a hang; no status or error code is produced for the client at all (the calls answer 200 with an unsettled value).

Related but not covering: 20261218T185735Z-ec2-10-causes-transit-gateway-attachment-route-table.md lists this check id among its trace ids but carries no cause or replay key for it; the three open ec2__ssm 60 s-budget timeout issues (20261219T224535Z, 20261221T225314Z, 20261222T211211Z) are guest/data-plane scenarios in a different service heading and do not cover this control-plane-only chain.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite (run_behavioral_suite).
2. Replay check ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment, or reproduce by hand against the emulator's ec2 endpoint:
   a. CreateVpc 10.1.0.0/16 (workload) and 10.2.0.0/16 (dmz); CreateSubnet 10.1.0.0/24 and 10.2.0.0/24 in one AZ; CreateRouteTable in the workload VPC and associate it with the workload subnet.
   b. CreateTransitGateway; CreateTransitGatewayRouteTable on it; CreateTransitGatewayVpcAttachment for each VPC with its subnet.
   c. AssociateTransitGatewayRouteTable for both attachments, then CreateTransitGatewayRoute for 0.0.0.0/0 → dmz attachment, 10.1.0.0/16 → workload attachment, 10.2.0.0/16 → dmz attachment; CreateRoute 0.0.0.0/0 → the transit gateway in the workload table.
   d. RunInstances one t3.micro (latest Amazon-owned al2023 x86_64 AMI) into the workload subnet.
   e. Poll DescribeInstances until the instance is visible; poll DescribeTransitGatewayAttachments(Filters=[{transit-gateway-id},{resource-id=<workload vpc>}]) until the single attachment reports Association.State == "associated"; poll SearchTransitGatewayRoutes(TransitGatewayRouteTableId=<tgw rt>, Filters=[{route-search.exact-match: ["0.0.0.0/0"]}]) until it reports that route as "active" toward the dmz attachment.
3. Observe that one of the polls in step 2e never satisfies its predicate, so the scenario never reaches the final assertions (the DMZ attachment fronting vpc/<dmz vpc> with CIDR 10.2.0.0/16) and the check is killed at the 60 s budget.
