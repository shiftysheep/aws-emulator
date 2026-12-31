// SPDX-License-Identifier: CC0-1.0

//! Which of two OVERLAPPING routes of one table carries a packet, driven over the wire the
//! service speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness) for the
//! control plane and from inside the machines themselves for the data plane.
//!
//! RULE: a subnet forwards a packet along the MATCHING ROUTE WITH THE LONGEST PREFIX, and only
//! THAT route's target decides whether the packet is delivered — "when determining how to route
//! traffic, we use the route with the most specific match" (`CreateRoute`). So a more specific
//! route whose target cannot deliver the address drops the packet even while a less specific
//! route whose target can is still in the same table, and a less specific route whose target
//! cannot deliver it is irrelevant to an address a more specific route covers.
//!
//! The rows differ along what the rule generalises over: the PREFIX LENGTH of the two matching
//! routes (`/16` against `/24`, and a `/32` host route against both), WHICH of them carries the
//! target that can deliver a private address (the peering connection) and which carries the one
//! that cannot (the internet gateway, which "carries nothing to an address outside its own
//! routable space"), and whether the more specific route is ADDED, DELETED or RE-POINTED.
//!
//! The two servers sit in DIFFERENT subnets of the peer VPC — one inside the `/24` under test
//! and one outside it — so each row grades the same table against two addresses at once: the one
//! the more specific route covers and the one only the less specific route covers.
//!
//! What each probe is graded on is what the client's own program observed: the status its
//! transfer program exited with (a dropped packet ends at the deadline it was given, which is
//! the one outcome that tells it from a refused connection), the document it read back, and
//! whether the answering server's own request log gained a line — so a packet reported as
//! dropped really reached nothing.
//!
//! Nothing here waits a fixed time: the spans it crosses — the launch's move to `running`, the
//! guest's first boot, the peering's move to `pending-acceptance` and then to `active` — are
//! stored due instants, so each step LOOKS AGAIN until the condition holds or the harness's own
//! [`poll_deadline`] passes, and no assertion is made about elapsed time.

use std::sync::Arc;
use std::time::Instant;

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_common::instance_metadata_service::OPERATION_TIMED_OUT;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    call, element, elements, guest_file_lines, poll_deadline, ran_in_guest, when_guest_booted,
    POLL_INTERVAL,
};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The client side: the VPC whose route table the rows rewrite, and the machine that probes.
const CLIENT_CIDR: &str = "10.140.0.0/16";
const CLIENT_SUBNET_CIDR: &str = "10.140.1.0/24";
const CLIENT_ADDRESS: &str = "10.140.1.10";

/// The peer side: one VPC with TWO subnets, so one server sits inside the `/24` the rows write
/// and the other outside it while both are covered by the same `/16`.
const SERVER_CIDR: &str = "10.141.0.0/16";
const INSIDE_SUBNET_CIDR: &str = "10.141.1.0/24";
const OUTSIDE_SUBNET_CIDR: &str = "10.141.2.0/24";
const INSIDE_ADDRESS: &str = "10.141.1.10";
const OUTSIDE_ADDRESS: &str = "10.141.2.10";

/// The destinations the rows write into the client's table: the block covering the whole peer
/// VPC, the block covering only the first of its subnets, and the host route of the machine in
/// the second.
const COVERING_BLOCK: &str = "10.141.0.0/16";
const SPECIFIC_BLOCK: &str = "10.141.1.0/24";
const HOST_ROUTE: &str = "10.141.2.10/32";

/// What each server serves, where it serves it from and where its own request log lands.
const PORT: &str = "8080";
const MODULE_ROOT: &str = "/srv/app";
const SERVED_PATH: &str = "nonce";
const REQUEST_LOG: &str = "/var/log/listener.log";
const INSIDE_NONCE: &str = "inside-the-specific-block";
const OUTSIDE_NONCE: &str = "outside-the-specific-block";

/// The status the client's transfer program exits with for a transfer that was ANSWERED.
const TRANSFER_SUCCEEDED: i32 = 0;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call that must be served, answered as the response body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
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
        .unwrap_or_else(|| panic!("case {case:?}: {action} must report {name}, got {body}"))
}

/// One VPC with its own route table, a security group admitting the peer's range on the served
/// port, and the subnets the machines are launched into.
struct Network {
    vpc: String,
    group: String,
    route_table: String,
    subnets: Vec<String>,
}

/// Build that network in `cidr`, with one subnet per entry of `subnet_cidrs` — every one of them
/// associated with the SAME route table, so one table decides for both machines.
async fn network(
    router: &MultiServiceRouter,
    case: &'static str,
    cidr: &str,
    subnet_cidrs: &[&str],
    peer_cidr: &str,
) -> Network {
    let body = ok(router, case, "CreateVpc", &[p("CidrBlock", cidr)]).await;
    let vpc = only(case, "CreateVpc", &body, "vpcId");
    let body = ok(router, case, "CreateRouteTable", &[p("VpcId", &vpc)]).await;
    let route_table = only(case, "CreateRouteTable", &body, "routeTableId");
    let mut subnets = Vec::new();
    for subnet_cidr in subnet_cidrs {
        let body = ok(
            router,
            case,
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", *subnet_cidr),
                p("AvailabilityZone", format!("{REGION}a")),
            ],
        )
        .await;
        let subnet = only(case, "CreateSubnet", &body, "subnetId");
        ok(
            router,
            case,
            "AssociateRouteTable",
            &[p("RouteTableId", &route_table), p("SubnetId", &subnet)],
        )
        .await;
        subnets.push(subnet);
    }
    let body = ok(
        router,
        case,
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", format!("{case}-overlapping-routes")),
            p("GroupDescription", "admits the peer on the served port"),
        ],
    )
    .await;
    let group = only(case, "CreateSecurityGroup", &body, "groupId");
    // "you must also ensure that the security groups … allow the traffic" (the Amazon VPC
    // peering guide): each machine is reached from the peer's range on the port its server
    // listens on, and on nothing else — so what a row observes is the ROUTE's decision rather
    // than a group's.
    ok(
        router,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", &group),
            p("IpPermissions.1.IpProtocol", "tcp"),
            p("IpPermissions.1.FromPort", PORT),
            p("IpPermissions.1.ToPort", PORT),
            p("IpPermissions.1.IpRanges.1.CidrIp", peer_cidr),
        ],
    )
    .await;
    Network {
        vpc,
        group,
        route_table,
        subnets,
    }
}

/// Launch one machine into `subnet` of `network` at `address`, and answer its instance id.
async fn launch(
    router: &MultiServiceRouter,
    case: &'static str,
    image_id: &str,
    network: &Network,
    subnet: &str,
    address: &str,
) -> String {
    let body = ok(
        router,
        case,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", "t3.micro"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", subnet),
            p("SecurityGroupId.1", &network.group),
            p("PrivateIpAddress", address),
        ],
    )
    .await;
    only(case, "RunInstances", &body, "instanceId")
}

/// Look again until that peering connection reports `wanted` as its state.
async fn peering_reaches(router: &MultiServiceRouter, case: &str, connection: &str, wanted: &str) {
    let until = Instant::now() + poll_deadline();
    loop {
        let body = ok(
            router,
            case,
            "DescribeVpcPeeringConnections",
            &[p("VpcPeeringConnectionId.1", connection)],
        )
        .await;
        if elements(&body, "code").iter().any(|code| code == wanted) {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {connection} to reach {wanted:?}, last read {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What one program run in a guest answered: the lines it wrote and the status it exited with.
struct Answered {
    output: String,
    status: i32,
}

/// Perform `script` in the guest of `instance_id` as one script, through the crate's shared
/// guest harness ([`ran_in_guest`]).
fn ran(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    instance_id: &str,
    script: &[String],
) -> Answered {
    let run = ran_in_guest(engine, case, instance_id, script);
    Answered {
        output: run.output.join("\n"),
        status: run.status,
    }
}

/// How many lines the guest of `instance_id` holds at [`REQUEST_LOG`] — zero for a machine
/// holding nothing there.
fn logged_lines(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) -> usize {
    guest_file_lines(engine, instance_id, REQUEST_LOG).len()
}

/// One change a row makes to the CLIENT's route table before it is graded.
enum Change {
    /// `CreateRoute` for that destination, with the peering connection as its target.
    AddThroughPeering(&'static str),
    /// `CreateRoute` for that destination, with the internet gateway as its target.
    AddThroughGateway(&'static str),
    /// `ReplaceRoute` pointing the route that destination already has at the internet gateway.
    RepointToGateway(&'static str),
    /// `DeleteRoute` for that destination.
    Remove(&'static str),
}

/// One row: what the client's table is changed to, and which of the two servers its machine then
/// reaches.
struct Leg {
    case: &'static str,
    changes: &'static [Change],
    /// Whether the machine INSIDE [`SPECIFIC_BLOCK`] answers the client.
    reaches_inside: bool,
    /// Whether the machine OUTSIDE it, covered only by [`COVERING_BLOCK`] and by
    /// [`HOST_ROUTE`], answers it.
    reaches_outside: bool,
}

/// One server of the peer VPC, as the rows name it.
struct Server {
    name: &'static str,
    instance: String,
    address: &'static str,
    nonce: &'static str,
}

/// The rule, over the rows above.
#[tokio::test]
async fn the_most_specific_matching_route_decides_which_target_carries_the_packet() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };

    let client = network(
        &router,
        "client",
        CLIENT_CIDR,
        &[CLIENT_SUBNET_CIDR],
        SERVER_CIDR,
    )
    .await;
    let peer = network(
        &router,
        "peer",
        SERVER_CIDR,
        &[INSIDE_SUBNET_CIDR, OUTSIDE_SUBNET_CIDR],
        CLIENT_CIDR,
    )
    .await;

    // The peering itself: requested, waiting for its accepter, then accepted — read back through
    // the describe each time.
    let body = ok(
        &router,
        "peering",
        "CreateVpcPeeringConnection",
        &[p("VpcId", &client.vpc), p("PeerVpcId", &peer.vpc)],
    )
    .await;
    let connection = only(
        "peering",
        "CreateVpcPeeringConnection",
        &body,
        "vpcPeeringConnectionId",
    );
    peering_reaches(&router, "peering", &connection, "pending-acceptance").await;
    ok(
        &router,
        "peering",
        "AcceptVpcPeeringConnection",
        &[p("VpcPeeringConnectionId", &connection)],
    )
    .await;
    peering_reaches(&router, "peering", &connection, "active").await;

    // The internet gateway the rows point a route at: "the ID of an internet gateway … attached
    // to your VPC" (`CreateRouteRequest$GatewayId`), so it is attached before any route names it.
    let body = ok(&router, "client", "CreateInternetGateway", &[]).await;
    let internet_gateway = only(
        "client",
        "CreateInternetGateway",
        &body,
        "internetGatewayId",
    );
    ok(
        &router,
        "client",
        "AttachInternetGateway",
        &[
            p("InternetGatewayId", &internet_gateway),
            p("VpcId", &client.vpc),
        ],
    )
    .await;

    // "to send private IPv4 traffic from your instance to an instance in a peer VPC, you must add
    // a route to the route table" (`CreateRoute`) — and the traffic is carried only while BOTH
    // tables hold one, so the PEER's table keeps its route to the client's range for every row,
    // which is what leaves the client's own table as the only thing a row changes.
    ok(
        &router,
        "peer",
        "CreateRoute",
        &[
            p("RouteTableId", &peer.route_table),
            p("DestinationCidrBlock", CLIENT_CIDR),
            p("VpcPeeringConnectionId", &connection),
        ],
    )
    .await;
    // The client's own starting table: the block covering the whole peer VPC, through the
    // peering — the less specific of the two routes every row is written around.
    ok(
        &router,
        "client",
        "CreateRoute",
        &[
            p("RouteTableId", &client.route_table),
            p("DestinationCidrBlock", COVERING_BLOCK),
            p("VpcPeeringConnectionId", &connection),
        ],
    )
    .await;

    let client_instance = launch(
        &router,
        "client",
        &image_id,
        &client,
        &client.subnets[0],
        CLIENT_ADDRESS,
    )
    .await;
    let inside_instance = launch(
        &router,
        "peer",
        &image_id,
        &peer,
        &peer.subnets[0],
        INSIDE_ADDRESS,
    )
    .await;
    let outside_instance = launch(
        &router,
        "peer",
        &image_id,
        &peer,
        &peer.subnets[1],
        OUTSIDE_ADDRESS,
    )
    .await;
    // Every machine comes up on its own clock, so each is waited for after all three were
    // launched.
    for (case, instance) in [
        ("client", &client_instance),
        ("inside", &inside_instance),
        ("outside", &outside_instance),
    ] {
        when_guest_booted(&engine, case, instance).await;
    }

    let servers = [
        Server {
            name: "the machine inside the more specific block",
            instance: inside_instance,
            address: INSIDE_ADDRESS,
            nonce: INSIDE_NONCE,
        },
        Server {
            name: "the machine outside it",
            instance: outside_instance,
            address: OUTSIDE_ADDRESS,
            nonce: OUTSIDE_NONCE,
        },
    ];
    // What each machine SERVES: the interpreter's HTTP server module over a directory its own
    // program wrote its own document into, with the whole of the server's output sent to a file
    // of that machine — which is the request log a row reads to tell a packet that arrived from
    // one that did not.
    for server in &servers {
        ran(
            &engine,
            server.name,
            &server.instance,
            &[
                format!("mkdir -p {MODULE_ROOT}"),
                format!("echo {} > {MODULE_ROOT}/{SERVED_PATH}", server.nonce),
                format!(
                    "python3 -m http.server {PORT} --directory {MODULE_ROOT} >> {REQUEST_LOG} 2>&1 &"
                ),
            ],
        );
    }

    let legs = [
        Leg {
            case: "only the less specific route, through the peering",
            changes: &[],
            reaches_inside: true,
            reaches_outside: true,
        },
        Leg {
            case: "a more specific route added, through a target that cannot carry a private \
                   address",
            changes: &[Change::AddThroughGateway(SPECIFIC_BLOCK)],
            reaches_inside: false,
            reaches_outside: true,
        },
        Leg {
            case: "the more specific route deleted again",
            changes: &[Change::Remove(SPECIFIC_BLOCK)],
            reaches_inside: true,
            reaches_outside: true,
        },
        Leg {
            case: "the two targets the other way round",
            changes: &[
                Change::RepointToGateway(COVERING_BLOCK),
                Change::AddThroughPeering(SPECIFIC_BLOCK),
            ],
            reaches_inside: true,
            reaches_outside: false,
        },
        Leg {
            case: "a host route through the peering, more specific than the covering route to \
                   the gateway",
            changes: &[Change::AddThroughPeering(HOST_ROUTE)],
            reaches_inside: true,
            reaches_outside: true,
        },
        Leg {
            case: "that host route re-pointed at the gateway",
            changes: &[Change::RepointToGateway(HOST_ROUTE)],
            reaches_inside: true,
            reaches_outside: false,
        },
    ];

    for leg in &legs {
        for change in leg.changes {
            let (action, destination, target) = match change {
                Change::AddThroughPeering(destination) => (
                    "CreateRoute",
                    *destination,
                    Some(p("VpcPeeringConnectionId", &connection)),
                ),
                Change::AddThroughGateway(destination) => (
                    "CreateRoute",
                    *destination,
                    Some(p("GatewayId", &internet_gateway)),
                ),
                Change::RepointToGateway(destination) => (
                    "ReplaceRoute",
                    *destination,
                    Some(p("GatewayId", &internet_gateway)),
                ),
                // A delete names the route by its destination alone: it has no target to
                // state.
                Change::Remove(destination) => ("DeleteRoute", *destination, None),
            };
            let mut params = vec![
                p("RouteTableId", &client.route_table),
                p("DestinationCidrBlock", destination),
            ];
            params.extend(target);
            ok(&router, leg.case, action, &params).await;
        }

        for (server, reaches) in servers
            .iter()
            .zip([leg.reaches_inside, leg.reaches_outside])
        {
            let before = logged_lines(&engine, &server.instance);
            let probe = format!(
                "curl -s -m 5 -w '%{{http_code}}' http://{}:{}/{}",
                server.address, PORT, SERVED_PATH
            );
            let answered = ran(&engine, leg.case, &client_instance, &[probe]);
            let after = logged_lines(&engine, &server.instance);
            if reaches {
                assert_eq!(
                    answered.status, TRANSFER_SUCCEEDED,
                    "case {:?}: {} must answer the client, got exit status {} with {:?}",
                    leg.case, server.name, answered.status, answered.output
                );
                assert!(
                    answered.output.contains(server.nonce),
                    "case {:?}: expected {} to serve its own document ({:?}), got {:?}",
                    leg.case,
                    server.name,
                    server.nonce,
                    answered.output
                );
                assert_eq!(
                    after,
                    before + 1,
                    "case {:?}: {}'s own request log must gain exactly one line for the \
                     request it answered, went from {before} to {after}",
                    leg.case,
                    server.name
                );
            } else {
                assert_eq!(
                    answered.status, OPERATION_TIMED_OUT,
                    "case {:?}: the packets to {} must be carried nowhere, so the client's \
                     transfer ends at the deadline it was given, got exit status {} with {:?}",
                    leg.case, server.name, answered.status, answered.output
                );
                assert!(
                    !answered.output.contains(server.nonce),
                    "case {:?}: expected the client to read nothing from {}, got {:?}",
                    leg.case,
                    server.name,
                    answered.output
                );
                assert_eq!(
                    after, before,
                    "case {:?}: {}'s own request log must be unchanged by a packet nothing \
                     carried, went from {before} to {after}",
                    leg.case, server.name
                );
            }
        }
    }
}
