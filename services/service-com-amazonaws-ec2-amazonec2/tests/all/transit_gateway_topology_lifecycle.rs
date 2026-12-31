// SPDX-License-Identifier: CC0-1.0

//! A client driving a whole transit-gateway topology UP and then DOWN again, over the wire the
//! service speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness).
//!
//! RULE under test, in two halves:
//!
//! * every hop of the chain a client builds — the gateway, its route table, a VPC attachment
//!   per VPC, each attachment's association with that table and each static route in it —
//!   settles in the TERMINAL member of its own modelled state catalog, so a client that polls
//!   the chain gets there and can then read which attachment the table's default route resolves
//!   to (`SearchTransitGatewayRoutes` with the `route-search.exact-match` filter);
//! * and a route table the client then DELETES ends in its catalog's terminal `deleted`
//!   ([`ec2::ops::types::TRANSIT_GATEWAY_ROUTE_TABLE_STATE_VALUES`]) rather than vanishing:
//!   `DescribeTransitGatewayRouteTables` still answers with it, the `state` filter that
//!   operation documents (`available | deleting | deleted | pending`) selects it, and a repeat
//!   delete is accepted and reports it — while every operation that would ACT on the table
//!   refuses the id as not found, and an id the account never held is a not-found to the
//!   describe too.
//!
//! The teardown rows differ along what that second half generalises over: the state the table is
//! in when the delete arrives (still `pending`, already `available`), what it holds at that
//! moment (nothing, two static routes, an association taken away first), and whether the delete
//! is made once or repeated.
//!
//! Nothing here waits a fixed time: every span is a stored due instant, so each step looks again
//! until the condition holds or [`DEADLINE`] passes, and no assertion is made about elapsed time.

use std::time::{Duration, Instant};

use ec2::ops::types::TRANSIT_GATEWAY_ROUTE_TABLE_STATE_VALUES;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, filters, indexed};
use super::wire::{Param, param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The two networks the gateway joins and the subnet each carries: the workload side, whose
/// subnet the instance is launched into, and the DMZ side, which the default route resolves to.
const WORKLOAD_VPC_CIDR: &str = "10.1.0.0/16";
const WORKLOAD_SUBNET_CIDR: &str = "10.1.1.0/24";
const DMZ_VPC_CIDR: &str = "10.2.0.0/16";
const DMZ_SUBNET_CIDR: &str = "10.2.1.0/24";

/// The route every host of the workload subnet leaves through.
const DEFAULT_ROUTE: &str = "0.0.0.0/0";

/// How long a step is given for a condition the store's own clock owes, and how often it looks
/// again. Generous on purpose: every span is a stored due instant and nothing sleeps for one, so
/// all this bound is for is that a move that never comes fails instead of hanging.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// The terminal state of `TransitGatewayRouteTableState`, and the transient one a delete puts a
/// table into: both read off the modelled catalog rather than written down here.
const DELETING: &str = "deleting";
const DELETED: &str = "deleted";

/// A well-formed transit gateway route table id no create ever minted.
const NEVER_MINTED: &str = "tgw-rtb-0fedcba9876543210";

/// One `action` call that must be served, answered as its response body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    body
}

/// The first `<name>` element of `body`, or a panic naming the case.
fn only(case: &str, action: &str, body: &str, name: &str) -> String {
    element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: {action} must report <{name}>, got {body}"))
}

/// Look again until `condition` holds of the body `action` answers, or [`DEADLINE`] passes;
/// answers the body the condition held of.
async fn settled<F>(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[Param],
    what: &str,
    condition: F,
) -> String
where
    F: Fn(&str) -> bool,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = ok(router, case, action, params).await;
        if condition(&body) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what} from {action}, last answer {body}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Whether the first `<state>` of `body` is `wanted`.
fn first_state_is(body: &str, wanted: &str) -> bool {
    elements(body, "state").first().map(String::as_str) == Some(wanted)
}

/// One VPC with one subnet in it: their ids.
async fn network(
    router: &MultiServiceRouter,
    case: &str,
    vpc_cidr: &str,
    subnet_cidr: &str,
) -> (String, String) {
    let vpc = only(
        case,
        "CreateVpc",
        &ok(router, case, "CreateVpc", &[param("CidrBlock", vpc_cidr)]).await,
        "vpcId",
    );
    let subnet = only(
        case,
        "CreateSubnet",
        &ok(
            router,
            case,
            "CreateSubnet",
            &[
                param("VpcId", &vpc),
                param("CidrBlock", subnet_cidr),
                param("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    );
    (vpc, subnet)
}

/// A transit gateway with both default-route-table roles DISABLED, so every association and
/// every route in this suite is one the client itself asked for.
async fn gateway_without_default_roles(router: &MultiServiceRouter, case: &str) -> String {
    only(
        case,
        "CreateTransitGateway",
        &ok(
            router,
            case,
            "CreateTransitGateway",
            &[
                param("Options.DefaultRouteTableAssociation", "disable"),
                param("Options.DefaultRouteTablePropagation", "disable"),
            ],
        )
        .await,
        "transitGatewayId",
    )
}

/// RULE (first half): every hop of the chain settles in the terminal member of its own state
/// catalog, and the table's default route then resolves to the DMZ attachment — which resolves
/// to the DMZ VPC, whose CIDR is the range the workload's traffic leaves for.
#[tokio::test]
async fn a_transit_gateway_topology_settles_and_its_default_route_resolves_to_its_attachment() {
    let case = "the hop-by-hop chain";
    let (router, _engine) = super::ec2_query::emulator();

    let (workload_vpc, workload_subnet) =
        network(&router, case, WORKLOAD_VPC_CIDR, WORKLOAD_SUBNET_CIDR).await;
    let (dmz_vpc, dmz_subnet) = network(&router, case, DMZ_VPC_CIDR, DMZ_SUBNET_CIDR).await;

    // The workload subnet's own route table, explicitly associated with it.
    let subnet_route_table = only(
        case,
        "CreateRouteTable",
        &ok(
            &router,
            case,
            "CreateRouteTable",
            &[param("VpcId", &workload_vpc)],
        )
        .await,
        "routeTableId",
    );
    ok(
        &router,
        case,
        "AssociateRouteTable",
        &[
            param("RouteTableId", &subnet_route_table),
            param("SubnetId", &workload_subnet),
        ],
    )
    .await;

    let gateway = gateway_without_default_roles(&router, case).await;
    let route_table = only(
        case,
        "CreateTransitGatewayRouteTable",
        &ok(
            &router,
            case,
            "CreateTransitGatewayRouteTable",
            &[param("TransitGatewayId", &gateway)],
        )
        .await,
        "transitGatewayRouteTableId",
    );

    // One attachment per VPC, each associated with that table, and the gateway's own routes:
    // the default route to the DMZ side and each VPC's own range to its own attachment.
    let mut attachments = Vec::new();
    for (vpc, subnet) in [(&workload_vpc, &workload_subnet), (&dmz_vpc, &dmz_subnet)] {
        attachments.push(only(
            case,
            "CreateTransitGatewayVpcAttachment",
            &ok(
                &router,
                case,
                "CreateTransitGatewayVpcAttachment",
                &[
                    param("TransitGatewayId", &gateway),
                    param("VpcId", vpc),
                    param("SubnetIds.1", subnet),
                ],
            )
            .await,
            "transitGatewayAttachmentId",
        ));
    }
    let workload_attachment = attachments[0].clone();
    let dmz_attachment = attachments[1].clone();
    for attachment in &attachments {
        ok(
            &router,
            case,
            "AssociateTransitGatewayRouteTable",
            &[
                param("TransitGatewayRouteTableId", &route_table),
                param("TransitGatewayAttachmentId", attachment),
            ],
        )
        .await;
    }
    for (destination, attachment) in [
        (DEFAULT_ROUTE, &dmz_attachment),
        (WORKLOAD_VPC_CIDR, &workload_attachment),
        (DMZ_VPC_CIDR, &dmz_attachment),
    ] {
        ok(
            &router,
            case,
            "CreateTransitGatewayRoute",
            &[
                param("TransitGatewayRouteTableId", &route_table),
                param("DestinationCidrBlock", destination),
                param("TransitGatewayAttachmentId", attachment),
            ],
        )
        .await;
    }
    // ... and the hop the workload subnet itself takes: everything to the gateway.
    ok(
        &router,
        case,
        "CreateRoute",
        &[
            param("RouteTableId", &subnet_route_table),
            param("DestinationCidrBlock", DEFAULT_ROUTE),
            param("TransitGatewayId", &gateway),
        ],
    )
    .await;

    // Every polled hop reaches the terminal member of its own catalog.
    settled(
        &router,
        case,
        "DescribeTransitGateways",
        &indexed("TransitGatewayIds", &[gateway.as_str()]),
        "the gateway available",
        |body| first_state_is(body, "available"),
    )
    .await;
    settled(
        &router,
        case,
        "DescribeTransitGatewayRouteTables",
        &indexed("TransitGatewayRouteTableIds", &[route_table.as_str()]),
        "the route table available",
        |body| first_state_is(body, "available"),
    )
    .await;
    for attachment in &attachments {
        settled(
            &router,
            case,
            "DescribeTransitGatewayAttachments",
            &indexed("TransitGatewayAttachmentIds", &[attachment.as_str()]),
            "the attachment available and its association associated",
            |body| {
                let states = elements(body, "state");
                states.first().map(String::as_str) == Some("available")
                    && states.get(1).map(String::as_str) == Some("associated")
            },
        )
        .await;
    }

    // The attachment a client finds by the two filters it knows the resource by — the gateway
    // and the VPC — is the attachment of that VPC, associated with the table the client made.
    for (attachment, vpc) in [
        (&workload_attachment, &workload_vpc),
        (&dmz_attachment, &dmz_vpc),
    ] {
        let body = settled(
            &router,
            case,
            "DescribeTransitGatewayAttachments",
            &filters(&[
                ("transit-gateway-id", &[gateway.as_str()][..]),
                ("resource-id", &[vpc.as_str()][..]),
            ]),
            "the attachment of that VPC with its association in force",
            |body| {
                elements(body, "state").get(1).map(String::as_str) == Some("associated")
            },
        )
        .await;
        assert_eq!(
            element(&body, "transitGatewayAttachmentId").as_deref(),
            Some(attachment.as_str()),
            "case {case:?}: the filters must select the attachment of {vpc}, got {body}"
        );
        assert_eq!(
            element(&body, "transitGatewayRouteTableId").as_deref(),
            Some(route_table.as_str()),
            "case {case:?}: the attachment must report the table it is associated with, got \
             {body}"
        );
    }

    // ... and the default route of that table resolves to the DMZ attachment, which resolves to
    // the DMZ VPC: the hop a packet leaving the workload subnet takes.
    let mut search = vec![param("TransitGatewayRouteTableId", &route_table)];
    search.extend(filters(&[("route-search.exact-match", &[DEFAULT_ROUTE][..])]));
    let body = settled(
        &router,
        case,
        "SearchTransitGatewayRoutes",
        &search,
        "the default route active and carrying traffic to the DMZ attachment",
        |body| {
            elements(body, "destinationCidrBlock") == vec![DEFAULT_ROUTE.to_string()]
                && first_state_is(body, "active")
        },
    )
    .await;
    assert_eq!(
        elements(&body, "transitGatewayAttachmentId"),
        vec![dmz_attachment.clone()],
        "case {case:?}: the default route must carry traffic to the DMZ attachment, got {body}"
    );
    let resolved = ok(
        &router,
        case,
        "DescribeTransitGatewayAttachments",
        &indexed("TransitGatewayAttachmentIds", &[dmz_attachment.as_str()]),
    )
    .await;
    assert_eq!(
        element(&resolved, "resourceId").as_deref(),
        Some(dmz_vpc.as_str()),
        "case {case:?}: the DMZ attachment must resolve to the DMZ VPC, got {resolved}"
    );
    let described_vpc = ok(
        &router,
        case,
        "DescribeVpcs",
        &indexed("VpcId", &[dmz_vpc.as_str()]),
    )
    .await;
    assert_eq!(
        element(&described_vpc, "cidrBlock").as_deref(),
        Some(DMZ_VPC_CIDR),
        "case {case:?}: that VPC must carry the DMZ range, got {described_vpc}"
    );
}

/// One teardown row: a route table deleted in a particular situation.
struct Teardown {
    /// The case name every assertion of the row quotes.
    name: &'static str,
    /// Whether the table is left to reach `available` before the delete arrives.
    deleted_once_available: bool,
    /// The static routes the table holds when the delete arrives.
    routes: &'static [&'static str],
    /// Whether an attachment is associated with the table and disassociated again first.
    associated_then_freed: bool,
    /// How many times the delete is made.
    deletes: usize,
}

/// RULE (second half): a deleted transit gateway route table ends in the terminal `deleted` of
/// its own catalog and stays readable there, whatever state it was in and whatever it held.
#[tokio::test]
async fn a_deleted_transit_gateway_route_table_settles_in_its_terminal_state() {
    assert!(
        TRANSIT_GATEWAY_ROUTE_TABLE_STATE_VALUES.contains(&DELETING)
            && TRANSIT_GATEWAY_ROUTE_TABLE_STATE_VALUES.contains(&DELETED),
        "both states must be members of the modelled catalog, which publishes {:?}",
        TRANSIT_GATEWAY_ROUTE_TABLE_STATE_VALUES
    );

    let rows = [
        Teardown {
            name: "deleted while still pending, holding nothing",
            deleted_once_available: false,
            routes: &[],
            associated_then_freed: false,
            deletes: 1,
        },
        Teardown {
            name: "deleted once available, holding two static routes",
            deleted_once_available: true,
            routes: &[DEFAULT_ROUTE, DMZ_VPC_CIDR],
            associated_then_freed: false,
            deletes: 1,
        },
        Teardown {
            name: "deleted once its association was taken away",
            deleted_once_available: true,
            routes: &[WORKLOAD_VPC_CIDR],
            associated_then_freed: true,
            deletes: 1,
        },
        Teardown {
            name: "deleted twice, the repeat accepted",
            deleted_once_available: false,
            routes: &[],
            associated_then_freed: false,
            deletes: 3,
        },
    ];

    for row in rows {
        let Teardown {
            name,
            deleted_once_available,
            routes,
            associated_then_freed,
            deletes,
        } = row;
        let (router, _engine) = super::ec2_query::emulator();
        let (vpc, subnet) = network(&router, name, WORKLOAD_VPC_CIDR, WORKLOAD_SUBNET_CIDR).await;
        let gateway = gateway_without_default_roles(&router, name).await;
        let route_table = only(
            name,
            "CreateTransitGatewayRouteTable",
            &ok(
                &router,
                name,
                "CreateTransitGatewayRouteTable",
                &[param("TransitGatewayId", &gateway)],
            )
            .await,
            "transitGatewayRouteTableId",
        );
        let attachment = only(
            name,
            "CreateTransitGatewayVpcAttachment",
            &ok(
                &router,
                name,
                "CreateTransitGatewayVpcAttachment",
                &[
                    param("TransitGatewayId", &gateway),
                    param("VpcId", &vpc),
                    param("SubnetIds.1", &subnet),
                ],
            )
            .await,
            "transitGatewayAttachmentId",
        );
        for destination in routes {
            ok(
                &router,
                name,
                "CreateTransitGatewayRoute",
                &[
                    param("TransitGatewayRouteTableId", &route_table),
                    param("DestinationCidrBlock", destination),
                    param("TransitGatewayAttachmentId", &attachment),
                ],
            )
            .await;
        }
        if associated_then_freed {
            ok(
                &router,
                name,
                "AssociateTransitGatewayRouteTable",
                &[
                    param("TransitGatewayRouteTableId", &route_table),
                    param("TransitGatewayAttachmentId", &attachment),
                ],
            )
            .await;
            ok(
                &router,
                name,
                "DisassociateTransitGatewayRouteTable",
                &[
                    param("TransitGatewayRouteTableId", &route_table),
                    param("TransitGatewayAttachmentId", &attachment),
                ],
            )
            .await;
            // The delete is refused while the association is still in force, so the row waits
            // for the disassociation the clock owes to land before asking for it.
            settled(
                &router,
                name,
                "GetTransitGatewayRouteTableAssociations",
                &[param("TransitGatewayRouteTableId", &route_table)],
                "the association gone",
                |body| elements(body, "transitGatewayAttachmentId").is_empty(),
            )
            .await;
        }
        if deleted_once_available {
            settled(
                &router,
                name,
                "DescribeTransitGatewayRouteTables",
                &indexed("TransitGatewayRouteTableIds", &[route_table.as_str()]),
                "the table available before the delete",
                |body| first_state_is(body, "available"),
            )
            .await;
        }

        // Every delete of the row is served and reports the table on its way out: a repeat is
        // accepted rather than refused, because the work it asks for is under way or done.
        for nth in 1..=deletes {
            let body = ok(
                &router,
                name,
                "DeleteTransitGatewayRouteTable",
                &[param("TransitGatewayRouteTableId", &route_table)],
            )
            .await;
            let state = element(&body, "state").unwrap_or_default();
            assert!(
                state == DELETING || state == DELETED,
                "case {name:?}: delete {nth} must report the table on its way out, got {body}"
            );
            assert_eq!(
                element(&body, "transitGatewayRouteTableId").as_deref(),
                Some(route_table.as_str()),
                "case {name:?}: delete {nth} must answer with the table the request named, got \
                 {body}"
            );
        }

        // It reaches the TERMINAL state whether or not anybody calls again, stays readable in
        // it, and is selected by the `state` filter the describe documents for that value.
        settled(
            &router,
            name,
            "DescribeTransitGatewayRouteTables",
            &indexed("TransitGatewayRouteTableIds", &[route_table.as_str()]),
            "the table in its terminal state",
            |body| first_state_is(body, DELETED),
        )
        .await;
        let selected = ok(
            &router,
            name,
            "DescribeTransitGatewayRouteTables",
            &filters(&[("state", &[DELETED][..])]),
        )
        .await;
        assert_eq!(
            elements(&selected, "transitGatewayRouteTableId"),
            vec![route_table.clone()],
            "case {name:?}: the documented state filter must select the deleted table, got \
             {selected}"
        );

        // ... while everything that would ACT on it refuses the id, and an id the account never
        // held is refused by the describe too.
        for (action, extra) in [
            ("CreateTransitGatewayRoute", true),
            ("GetTransitGatewayRouteTablePropagations", false),
            ("AssociateTransitGatewayRouteTable", false),
        ] {
            let mut params = vec![param("TransitGatewayRouteTableId", &route_table)];
            if extra {
                params.push(param("DestinationCidrBlock", "10.7.0.0/16"));
                params.push(param("Blackhole", "true"));
            } else if action == "AssociateTransitGatewayRouteTable" {
                params.push(param("TransitGatewayAttachmentId", &attachment));
            }
            let (status, body) = call(&router, REGION, action, &params).await;
            assert_eq!(
                status, 400,
                "case {name:?}: {action} must refuse a table in its terminal state, got \
                 {status}: {body}"
            );
        }
        let (status, body) = call(
            &router,
            REGION,
            "DescribeTransitGatewayRouteTables",
            &indexed("TransitGatewayRouteTableIds", &[NEVER_MINTED]),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {name:?}: an id the account never held must stay a not-found, got {status}: \
             {body}"
        );
    }
}
