Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.droute-deleted-peering-target-blackholes-the-route-and-drops-traffic ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.droute-deleted-peering-target-blackholes-the-route-and-drops-traffic|_teardown#6|Timeout|return left
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b188f4a1b0954c29a40a760987f25eefe41e28f9

# ec2: 2 net-new causes — the blackholed-peering route flow and the transit-gateway default-route derivation chain never settle, so both checks are killed at their 60 s budget with no verdict

> _Note: this issue was identified against the code base at commit `b188f4a1b0954c29a40a760987f25eefe41e28f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRouteTables

## Description
Two route-table flows under the `### ec2` heading reach no observable state against the emulator: each check's process is killed at its 60 s replay budget while still polling, so no assertion is ever reached and there is no response body to diff. Both causes are numbered below and BOTH must be closed before this issue is submitted.

=== Cause 1 of 2: deleting a VPC peering connection never leaves its route in state `blackhole`, so the whole drop-vs-fallthrough flow is unobservable ===
AWS: Smithy — Route$State targets com.amazonaws.ec2#RouteState, an enum whose values are exactly `active | blackhole | filtered`; DeleteVpcPeeringConnection removes the connection but NOT the routes that name it, so DescribeRouteTables keeps reporting the 10.143.0.0/16 route with VpcPeeringConnectionId still set to the deleted connection id and State moved from `active` to `blackhole`, while the table's untouched 0.0.0.0/0 route stays `active`. Recorded behavior only for the packet half: a destination matched by a blackholed route is silently DROPPED (the guest's curl exits 28, "Operation timeout", never 7 "Failed to connect") and does not fall through to the less-specific 0.0.0.0/0 route, and the server logs no completed request; ReplaceRoute onto a new peering connection restores delivery. The ids, CIDRs and nonces in any one run are request/state values, not part of the requirement; the requirement is the state transition `active` -> `blackhole` with the target id retained, and the drop.
Emulator: the check never reaches any of those assertions. The replay reports `[mismatch] ec2.droute-deleted-peering-target-blackholes-the-route-and-drops-traffic / Error: Check timed out after 60.0s`. Every wait in the check is a 2–3 s-interval poll against internal 300–600 s deadlines, so an unsettled predicate consumes the whole process budget instead of raising: at least one of the polled conditions — the two guests' SSM agent reporting PingStatus `Online`, the server answering its own nonce on 127.0.0.1, DeleteVpcPeeringConnection's connection reporting `deleted`, or the 10.143.0.0/16 route in the client table reaching State `blackhole` — is never satisfied. No status, no error code and no route state are produced for the client at all; the calls keep answering 200 with an unsettled value.
Why: a client that models failure domains with peering (an overlay that must FAIL CLOSED when a peering is torn down) cannot tell "the route blackholed and the packet was dropped" from "nothing ever happened", and cannot prove the traffic did not silently fall through to the internet gateway default route — the exact safety property the flow exists to establish.
Fix: the route-state machine in the EC2 route-table state — the writer reached from DeleteVpcPeeringConnection must re-state every route naming the deleted connection as `blackhole` (keeping VpcPeeringConnectionId), DescribeRouteTables must project that state, and the guest/agent readiness and peering-connection `deleted` transitions this flow waits on must settle; plus the data-plane forwarding decision that must drop a blackhole-matched packet rather than fall through to 0.0.0.0/0.
Traces: ec2.droute-deleted-peering-target-blackholes-the-route-and-drops-traffic.

=== Cause 2 of 2: the control-plane-only transit-gateway default-route derivation chain never settles ===
AWS: Smithy — TransitGatewayAttachment$Association is a TransitGatewayAttachmentAssociation whose State is a com.amazonaws.ec2#TransitGatewayAssociationState (`associating | associated | disassociating | disassociated`), and a transit-gateway route's State is a com.amazonaws.ec2#TransitGatewayRouteState (`pending | active | blackhole | deleting | deleted`). Each hop of the chain is derived from the previous answer and every hop settles on AWS: DescribeInstances becomes consistent for a freshly run instance; DescribeTransitGatewayAttachments filtered by transit-gateway-id + resource-id returns exactly one attachment whose Association.State is `associated` and whose Association.TransitGatewayRouteTableId is the table it was associated with; SearchTransitGatewayRoutes with Filters=[{Name: route-search.exact-match, Values: ["0.0.0.0/0"]}] returns that one route with State `active` and a TransitGatewayAttachments entry naming the DMZ attachment, which describes back as ResourceType `vpc` with the DMZ VPC's id. There is no refusal anywhere on this path — the recording succeeds — so this is a settling/read-back requirement, not an error-shape one.
Emulator: the replay reports `[mismatch] ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment / Error: the check timed out: its process outlived its 60s budget and was killed`. The check's polls use a 3 s interval against an internal 600 s deadline, so a predicate that never becomes true burns the whole budget: either the workload attachment never reports Association.State `associated` under the transit-gateway-id + resource-id filters, or the table's exact-match 0.0.0.0/0 route never reports State `active` toward the DMZ attachment, or the instance never becomes visible to DescribeInstances. No assertion is reached, so nothing about the chain is observable.
Why: any client that discovers a path the way AWS clients do — instance -> subnet route table -> transit gateway -> attachment -> its associated TGW route table -> that table's default route -> the attachment behind it -> the VPC behind that — blocks forever instead of resolving the DMZ VPC, and because every call answers 200 with an unsettled value there is no error to react to.
Fix: the transit-gateway attachment / route-table association state machine and the route state it feeds — the association written for AssociateTransitGatewayRouteTable, the attachment state scheduled by CreateTransitGatewayVpcAttachment, the state minted for a static route by CreateTransitGatewayRoute, and the projection of Association/State in DescribeTransitGatewayAttachments and SearchTransitGatewayRoutes.
Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

Related but not covering (named per instruction, since neither check is marked ALREADY FILED or OWNED in this replay): 20261228T213542Z-ec2-the-transit-gateway-default-route-derivation-chain.md and 20270101T021908Z-ec2-2-net-new-causes-route-table-data.md list the nfwr check id among their trace ids, and 20261231T004734Z-ec2-2-net-new-causes-a-tgw-attachment-route.md / 20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md describe the neighbouring symptom for other checks — none carries the replay key of either check filed here, so the replay did not mark them owned. No open issue names ec2.droute-deleted-peering-target-blackholes-the-route-and-drops-traffic at all.

## Evidence
Failing checks, exactly as the suite report lists them under `### ec2`:

- [mismatch] ec2.droute-deleted-peering-target-blackholes-the-route-and-drops-traffic
  Error: Check timed out after 60.0s
- [mismatch] ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment
  Error: the check timed out: its process outlived its 60s budget and was killed

Cause 1 — expected (AWS): after DeleteVpcPeeringConnection, DescribeRouteTables for the client subnet's custom table reports the peer-VPC /16 route with State == "blackhole" and VpcPeeringConnectionId still equal to the deleted connection id, while the table's 0.0.0.0/0 route stays State == "active"; the in-guest probe to the server's port is dropped (curl exit 28) and the server's access log gains no hit; ReplaceRoute onto a fresh peering connection restores a 200 carrying the server's nonce. Actual (emulator): no assertion is reached — the process is killed at 60 s while polling (agents Online / server serving its nonce / peering `deleted` / route `blackhole`). No HTTP status, error code or route State was produced to compare.

Cause 2 — expected (AWS): hop 1 DescribeInstances reports the instance in the workload subnet/VPC with no PublicIpAddress; hop 2 DescribeRouteTables(Filters=[association.subnet-id]) returns exactly the workload table whose single 0.0.0.0/0 route carries TransitGatewayId = the gateway; hop 3 DescribeTransitGatewayAttachments(Filters=[transit-gateway-id, resource-id]) returns exactly one attachment with Association.State == "associated" and Association.TransitGatewayRouteTableId == the created TGW route table; hop 4 SearchTransitGatewayRoutes(route-search.exact-match = 0.0.0.0/0) returns exactly one route with State == "active" naming the DMZ attachment, which describes back as (ResourceType, ResourceId) == ("vpc", <dmz vpc>). Actual (emulator): the process is killed at 60 s while polling; no hop past the build is ever graded.

Smithy grounding used: com.amazonaws.ec2#RouteState = [active, blackhole, filtered]; com.amazonaws.ec2#TransitGatewayRouteState = [pending, active, blackhole, deleting, deleted]; com.amazonaws.ec2#TransitGatewayAssociationState = [associating, associated, disassociating, disassociated].

## Steps to Reproduce
Cause 1 (ec2.droute-deleted-peering-target-blackholes-the-route-and-drops-traffic):
1. CreateVpc 10.142.0.0/16 (client) and 10.143.0.0/16 (peer), an internet gateway attached to each, one subnet each (10.142.1.0/24, 10.143.1.0/24) in one AZ.
2. In each VPC create a CUSTOM route table with a 0.0.0.0/0 route to its internet gateway and associate it with that VPC's subnet.
3. Launch an SSM-managed t3.micro in each subnet (the peer one pinned to 10.143.1.10, serving a nonce on port 8080); the server's security group admits tcp/8080 from 10.142.0.0/16.
4. CreateVpcPeeringConnection between the VPCs, accept it, and CreateRoute 10.143.0.0/16 -> the peering connection in the client table (and the mirror route peer-side). Probe from the client guest: it reaches the server and the server logs the hit.
5. DeleteVpcPeeringConnection, poll until it reports `deleted`, then poll DescribeRouteTables for the client table.
6. Observe: the flow never gets this far against the emulator — the check is killed at its 60 s budget while polling. Expected is the 10.143.0.0/16 route reported State `blackhole` with VpcPeeringConnectionId still naming the deleted connection, the 0.0.0.0/0 route still `active`, and the in-guest probe timing out (curl exit 28) with no new server log entry.

Cause 2 (ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment):
1. CreateVpc 10.1.0.0/16 (workload) and 10.2.0.0/16 (dmz); CreateSubnet 10.1.0.0/24 and 10.2.0.0/24 in one AZ; CreateRouteTable in the workload VPC and associate it with the workload subnet.
2. CreateTransitGateway (DefaultRouteTableAssociation/Propagation disabled); CreateTransitGatewayRouteTable on it; CreateTransitGatewayVpcAttachment for each VPC with its subnet.
3. AssociateTransitGatewayRouteTable for both attachments; CreateTransitGatewayRoute 0.0.0.0/0 -> dmz attachment, 10.1.0.0/16 -> workload attachment, 10.2.0.0/16 -> dmz attachment; CreateRoute 0.0.0.0/0 -> the transit gateway in the workload table.
4. RunInstances one t3.micro (latest Amazon-owned al2023 x86_64 AMI) into the workload subnet.
5. Poll DescribeInstances until visible; poll DescribeTransitGatewayAttachments(Filters=[transit-gateway-id, resource-id=<workload vpc>]) until Association.State == "associated"; poll SearchTransitGatewayRoutes(Filters=[{route-search.exact-match: ["0.0.0.0/0"]}]) until that route is "active" toward the dmz attachment.
6. Observe that one of the polls in step 5 never satisfies its predicate and the check is killed at the 60 s budget before the final assertions (dmz attachment fronting vpc/<dmz vpc> with CidrBlock 10.2.0.0/16).
