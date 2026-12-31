// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the EGRESS PATH a workload VPC's default route is derived by: VPC route
//! table -> transit gateway -> that gateway's route table -> the attachment of the inspection
//! (DMZ) VPC, driven over the wire the service actually speaks: `ec2Query` (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rule under test is that EVERY state this derivation waits on is owed to the CLOCK and
//! reaches its terminal value, so a client that polls the derivation back converges: a transit
//! gateway reaches `available`, each VPC attachment on it reaches `available`, a route table of
//! the gateway reaches `available`, the attachment's association with it reaches `associated`,
//! a VPC route pointing at the gateway reports `active`, the gateway's own route to the DMZ
//! attachment reports `active`, and a workload instance in the routed subnet reaches `running`.
//! None of them is left in a transient word that nothing retires, so the read-back of the whole
//! path settles rather than being polled forever.
//!
//! What is waited on is always the CONDITION — the state the resource reports — looked at again
//! until it holds or the harness's shared deadline passes, never a span of time.

use std::time::Instant;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    POLL_INTERVAL, call, element, emulator, filters, poll_deadline, poll_until_instance_state,
};
use super::wire::{Param, child, child_text, document, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// An AMI id a launch names: the launch resolves it against the catalog, so any well-formed id
/// serves — this suite is about the route the instance's subnet carries, not about the image.
const AMI: &str = "ami-0123456789abcdef0";

/// The destination a default route carries.
const DEFAULT_ROUTE: &str = "0.0.0.0/0";

/// One successful call of `action`, as its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The text of `member` on the one element of `body` whose `id_member` child is `id`.
///
/// How every state below is read: a response carries one `<state>` per resource, so the element
/// the state belongs to is found by the id that identifies it rather than by position.
fn member_of(case: &str, body: &str, id_member: &str, id: &str, member: &str) -> Option<String> {
    let parsed = document(case, body);
    parsed
        .descendants()
        .filter(|node| node.is_element())
        .find(|node| child_text(*node, id_member).as_deref() == Some(id))
        .and_then(|node| child_text(node, member))
}

/// Look again until `read` answers `wanted`, or [`poll_deadline`] passes.
///
/// A macro rather than a function because each condition reads its own operation with its own
/// parameters: the loop is what is shared, not the call.
macro_rules! poll_until {
    ($case:expr, $what:expr, $wanted:expr, $read:expr) => {{
        let deadline = Instant::now() + poll_deadline();
        loop {
            let reported = $read;
            if reported.as_deref() == Some($wanted) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: {} never reached {:?}, last reported {:?}",
                $case,
                $what,
                $wanted,
                reported
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }};
}

/// THE RULE: every state the workload egress path waits on reaches its terminal value, and the
/// path then reads back as one derivation — the workload subnet's default route pointing at the
/// transit gateway, and the gateway's own default route pointing at the DMZ attachment.
#[tokio::test]
async fn the_workload_default_route_resolves_the_dmz_attachment_and_every_state_settles() {
    let case = "the workload egress path";
    let (router, _engine) = emulator();

    // The gateway the two VPCs meet on. Its automatic association is turned OFF, so the route
    // table below is the one its attachment is associated with: an inspection design puts each
    // attachment in a table of its own rather than in the gateway's default one.
    let body = ok(
        case,
        &router,
        "CreateTransitGateway",
        &[
            param("Options.DefaultRouteTableAssociation", ec2::state::OPTION_DISABLE),
            param("Options.DefaultRouteTablePropagation", ec2::state::OPTION_DISABLE),
        ],
    )
    .await;
    let transit_gateway_id = element(&body, "transitGatewayId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateTransitGateway answered no id: {body}"));
    poll_until!(
        case,
        format!("the transit gateway {transit_gateway_id}"),
        ec2::state::TRANSIT_GATEWAY_STATE_AVAILABLE,
        member_of(
            case,
            &ok(
                case,
                &router,
                "DescribeTransitGateways",
                &[param("TransitGatewayIds.1", &transit_gateway_id)],
            )
            .await,
            "transitGatewayId",
            &transit_gateway_id,
            "state",
        )
    );

    // The two networks: the workload VPC whose traffic is routed out, and the DMZ VPC the
    // gateway sends it to.
    let mut networks = Vec::new();
    for (label, vpc_cidr, subnet_cidr) in [
        ("workload", "10.80.0.0/16", "10.80.0.0/24"),
        ("dmz", "10.81.0.0/16", "10.81.0.0/24"),
    ] {
        let body = ok(case, &router, "CreateVpc", &[param("CidrBlock", vpc_cidr)]).await;
        let vpc_id = element(&body, "vpcId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateVpc answered no id: {body}"));
        let body = ok(
            case,
            &router,
            "CreateSubnet",
            &[param("VpcId", &vpc_id), param("CidrBlock", subnet_cidr)],
        )
        .await;
        let subnet_id = element(&body, "subnetId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet answered no id: {body}"));
        // The attachment that joins this VPC to the gateway.
        let body = ok(
            case,
            &router,
            "CreateTransitGatewayVpcAttachment",
            &[
                param("TransitGatewayId", &transit_gateway_id),
                param("VpcId", &vpc_id),
                param("SubnetIds.1", &subnet_id),
            ],
        )
        .await;
        let attachment_id = element(&body, "transitGatewayAttachmentId").unwrap_or_else(|| {
            panic!("case {case:?}: the {label} attachment answered no id: {body}")
        });
        networks.push((label, vpc_id, subnet_id, attachment_id));
    }

    // Each attachment reaches the one state in which it carries traffic — the state everything
    // downstream of it is conditional on.
    for (label, _, _, attachment_id) in &networks {
        poll_until!(
            case,
            format!("the {label} attachment {attachment_id}"),
            ec2::state::TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            member_of(
                case,
                &ok(
                    case,
                    &router,
                    "DescribeTransitGatewayAttachments",
                    &[param("TransitGatewayAttachmentIds.1", attachment_id)],
                )
                .await,
                "transitGatewayAttachmentId",
                attachment_id,
                "state",
            )
        );
    }
    let (_, workload_vpc, workload_subnet, workload_attachment) = networks[0].clone();
    let dmz_attachment = networks[1].3.clone();

    // The workload subnet's own route table, carrying a default route out through the gateway.
    let body = ok(
        case,
        &router,
        "CreateRouteTable",
        &[param("VpcId", &workload_vpc)],
    )
    .await;
    let route_table_id = element(&body, "routeTableId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRouteTable answered no id: {body}"));
    ok(
        case,
        &router,
        "AssociateRouteTable",
        &[
            param("RouteTableId", &route_table_id),
            param("SubnetId", &workload_subnet),
        ],
    )
    .await;
    ok(
        case,
        &router,
        "CreateRoute",
        &[
            param("RouteTableId", &route_table_id),
            param("DestinationCidrBlock", DEFAULT_ROUTE),
            param("TransitGatewayId", &transit_gateway_id),
        ],
    )
    .await;
    // The subnet's association reaches `associated`: a route table bound to nothing routes no
    // instance's traffic.
    poll_until!(
        case,
        format!("the association of {route_table_id} with {workload_subnet}"),
        ec2::state::ROUTE_TABLE_ASSOCIATION_STATE_ASSOCIATED,
        {
            let body = ok(
                case,
                &router,
                "DescribeRouteTables",
                &[param("RouteTableId.1", &route_table_id)],
            )
            .await;
            let parsed = document(case, &body);
            parsed
                .descendants()
                .filter(|node| node.is_element())
                .find(|node| child_text(*node, "subnetId").as_deref() == Some(&workload_subnet))
                .and_then(|association| child(association, "associationState"))
                .and_then(|state| child_text(state, "state"))
        }
    );

    // A route table of the gateway, the workload attachment associated with it, and the default
    // route it forwards by — to the DMZ attachment, which is what the derivation resolves.
    let body = ok(
        case,
        &router,
        "CreateTransitGatewayRouteTable",
        &[param("TransitGatewayId", &transit_gateway_id)],
    )
    .await;
    let gateway_route_table = element(&body, "transitGatewayRouteTableId").unwrap_or_else(|| {
        panic!("case {case:?}: CreateTransitGatewayRouteTable answered no id: {body}")
    });
    poll_until!(
        case,
        format!("the gateway route table {gateway_route_table}"),
        ec2::state::TRANSIT_GATEWAY_ROUTE_TABLE_STATE_AVAILABLE,
        member_of(
            case,
            &ok(
                case,
                &router,
                "DescribeTransitGatewayRouteTables",
                &[param("TransitGatewayRouteTableIds.1", &gateway_route_table)],
            )
            .await,
            "transitGatewayRouteTableId",
            &gateway_route_table,
            "state",
        )
    );
    ok(
        case,
        &router,
        "AssociateTransitGatewayRouteTable",
        &[
            param("TransitGatewayRouteTableId", &gateway_route_table),
            param("TransitGatewayAttachmentId", &workload_attachment),
        ],
    )
    .await;
    poll_until!(
        case,
        format!("the association of {workload_attachment} with {gateway_route_table}"),
        ec2::state::TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED,
        member_of(
            case,
            &ok(
                case,
                &router,
                "GetTransitGatewayRouteTableAssociations",
                &[param("TransitGatewayRouteTableId", &gateway_route_table)],
            )
            .await,
            "transitGatewayAttachmentId",
            &workload_attachment,
            "state",
        )
    );
    ok(
        case,
        &router,
        "CreateTransitGatewayRoute",
        &[
            param("TransitGatewayRouteTableId", &gateway_route_table),
            param("DestinationCidrBlock", DEFAULT_ROUTE),
            param("TransitGatewayAttachmentId", &dmz_attachment),
        ],
    )
    .await;

    // The workload instance whose default route this whole path is.
    let body = ok(
        case,
        &router,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", &workload_subnet),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances answered no id: {body}"));
    poll_until_instance_state(case, &router, REGION, &instance_id, "running").await;

    // THE READ-BACK. The subnet's default route carries traffic, and carries it to the gateway.
    let body = ok(
        case,
        &router,
        "DescribeRouteTables",
        &[param("RouteTableId.1", &route_table_id)],
    )
    .await;
    let parsed = document(case, &body);
    let route = parsed
        .descendants()
        .filter(|node| node.is_element())
        .find(|node| child_text(*node, "destinationCidrBlock").as_deref() == Some(DEFAULT_ROUTE))
        .unwrap_or_else(|| {
            panic!("case {case:?}: no default route in the workload table: {body}")
        });
    assert_eq!(
        (
            child_text(route, "transitGatewayId"),
            child_text(route, "state")
        ),
        (
            Some(transit_gateway_id.clone()),
            Some(ec2::state::ROUTE_STATE_ACTIVE.to_string())
        ),
        "case {case:?}: expected the default route to carry traffic to {transit_gateway_id}, \
         got {body}"
    );

    // And the gateway forwards that traffic to the DMZ attachment.
    let mut params = vec![param("TransitGatewayRouteTableId", &gateway_route_table)];
    params.extend(filters(&[("route-search.exact-match", &[DEFAULT_ROUTE])]));
    let body = ok(case, &router, "SearchTransitGatewayRoutes", &params).await;
    let parsed = document(case, &body);
    let route = parsed
        .descendants()
        .filter(|node| node.is_element())
        .find(|node| child_text(*node, "destinationCidrBlock").as_deref() == Some(DEFAULT_ROUTE))
        .unwrap_or_else(|| {
            panic!("case {case:?}: no default route in the gateway table: {body}")
        });
    assert_eq!(
        child_text(route, "state").as_deref(),
        Some(ec2::state::TRANSIT_GATEWAY_ROUTE_STATE_ACTIVE),
        "case {case:?}: expected the gateway's default route to carry traffic, got {body}"
    );
    let hops: Vec<String> = set_items(route, "transitGatewayAttachments")
        .into_iter()
        .filter_map(|hop| child_text(hop, "transitGatewayAttachmentId"))
        .collect();
    assert_eq!(
        hops,
        vec![dmz_attachment.clone()],
        "case {case:?}: expected the gateway's default route to resolve the DMZ attachment \
         {dmz_attachment}, got {body}"
    );
}
