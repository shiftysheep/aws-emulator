// SPDX-License-Identifier: CC0-1.0

//! WHICH public address a load balancer's own NODE interfaces announce, against the address
//! the load balancer PUBLISHES for a client to reach it at.
//!
//! The rule under test: **"the nodes of an Internet-facing load balancer have public IP
//! addresses. The DNS name of an Internet-facing load balancer is publicly resolvable to the
//! public IP addresses of the nodes" (`LoadBalancer$Scheme`), and `LoadBalancer$DNSName` is
//! "the public DNS name of the load balancer" — so for a load balancer whose nodes carry
//! public addresses, each node interface announces ONE public address of its own
//! (`NetworkInterface$Association$PublicIp`, one interface per enabled Availability Zone,
//! described `ELB <family>/<name>/<id>`), no two of them announce the same one, and the set
//! those interfaces announce is EXACTLY the set the published value resolves to. The nodes of
//! an internal load balancer "have only private IP addresses", so they announce none, and a
//! family that carries no scheme at all announces none either.**
//!
//! The two values are read off ONE state: a client that resolves what the control plane
//! published and a client that reads the zonal entry points out of the account's EC2 inventory
//! — the documented way to find one — are pointed at the same addresses, and a client of this
//! emulator REACHES the load balancer at every one of them: each is an address of the loopback
//! interface the core binds its listeners on, and the register that resolves an address such a
//! client dialled (`service_common::dialable_data_planes`) answers every loopback spelling of
//! that interface on the plane's own port. So each row dials every announced address through
//! that register and the published value for real.
//!
//! The rows differ along what the rule generalises over: the FAMILY (Application, Network,
//! and Gateway, which carries no scheme), the SCHEME (`internet-facing`, `internal`, and a
//! request that spells no scheme out, whose documented default is the public one), and HOW
//! MANY Availability Zones the load balancer is placed across (one, two) — and the set a row
//! is judged on is the WHOLE set of its node interfaces, which is what tells one address per
//! node from one address shared by every node. Each of those interfaces is also judged to sit in
//! one of the load balancer's own subnets and to carry an address out of THAT subnet's range,
//! which is what makes it the node of that zone. A later `SetSubnets` is the same rule over a
//! zone added after the create.
//!
//! The interfaces are the account's EC2 records, so every read of them goes through EC2's
//! OWN `DescribeNetworkInterfaces` with that service mounted beside this one on one engine
//! (`target_security_group_health_check::emulator_with_ec2_engine`), filtered by the description
//! Elastic Load Balancing gives them; the wire harness (`action`, `call`, `p`) is
//! `provisioning_loop`'s and the ARN's dimension form is `alb_request_metrics`'s.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use service_common::published_resource_names::PublishedResourceNameRegister;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::alb_request_metrics::load_balancer_dimension;
use crate::provisioning_loop::{action, call, p, Reply, REGION};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2_engine, reported};

/// The network every row runs in: one VPC with an internet gateway attached — which AWS
/// requires of a public placement — and three subnets of it, one per zone, so a row can be
/// placed across one zone, two, or a third added later. The zones belong to the Region every
/// request of this crate's suites is signed for.
const VPC_CIDR: &str = "10.93.0.0/16";
const SUBNETS: [(&str, &str); 3] = [
    ("10.93.1.0/24", "us-west-2a"),
    ("10.93.2.0/24", "us-west-2b"),
    ("10.93.3.0/24", "us-west-2c"),
];

/// How long a dial of an announced address is waited for. Generous on purpose: the socket is
/// in this process and the connect returns the moment it is accepted, so the deadline is
/// only here to make a failure a failure rather than a hang.
const BUDGET: Duration = Duration::from_secs(60);

/// One row: the load balancer to create and whether its nodes carry public addresses.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The `Type` the create names (`LoadBalancerTypeEnum`).
    lb_type: &'static str,
    /// The `Scheme` the create names, or `None` for a request that spells none out.
    scheme: Option<&'static str>,
    /// How many of [`SUBNETS`] the load balancer is placed across, which is how many nodes —
    /// and therefore how many interfaces — it holds.
    zones: usize,
    /// Whether this load balancer's nodes carry public addresses at all.
    public_nodes: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing network load balancer in one zone",
        name: "node-addr-net-public-one",
        lb_type: "network",
        scheme: Some("internet-facing"),
        zones: 1,
        public_nodes: true,
    },
    Row {
        case: "an internet-facing network load balancer across two zones",
        name: "node-addr-net-public-two",
        lb_type: "network",
        scheme: Some("internet-facing"),
        zones: 2,
        public_nodes: true,
    },
    Row {
        case: "an internet-facing application load balancer across two zones",
        name: "node-addr-app-public",
        lb_type: "application",
        scheme: Some("internet-facing"),
        zones: 2,
        public_nodes: true,
    },
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`), so this asks for a public placement too.
        case: "an application load balancer naming no scheme",
        name: "node-addr-app-default",
        lb_type: "application",
        scheme: None,
        zones: 2,
        public_nodes: true,
    },
    Row {
        case: "an internal network load balancer across two zones",
        name: "node-addr-net-private",
        lb_type: "network",
        scheme: Some("internal"),
        zones: 2,
        public_nodes: false,
    },
    Row {
        case: "an internal application load balancer across two zones",
        name: "node-addr-app-private",
        lb_type: "application",
        scheme: Some("internal"),
        zones: 2,
        public_nodes: false,
    },
    Row {
        // "You can't specify a scheme for a Gateway Load Balancer": that family's nodes
        // carry no public address whatever a request spelled out.
        case: "a gateway load balancer across two zones",
        name: "node-addr-gwy",
        lb_type: "gateway",
        scheme: None,
        zones: 2,
        public_nodes: false,
    },
];

/// The account's network: the VPC, its subnets and the security group a load balancer of it
/// is associated with, all made through EC2's own API.
struct Network {
    /// The VPC the subnets and the groups belong to, which is where a FURTHER group of the same
    /// VPC is created ([`a_security_group_change_reaches_the_nodes_own_interfaces`]).
    vpc: String,
    subnets: Vec<String>,
    security_group: String,
}

async fn seed_network(router: &MultiServiceRouter) -> Network {
    let created = ec2_ok(router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let gateway = ec2_ok(router, "setup", "CreateInternetGateway", &[]).await;
    let gateway = reported("setup", &gateway, "internetGatewayId");
    ec2_ok(
        router,
        "setup",
        "AttachInternetGateway",
        &[p("InternetGatewayId", &gateway), p("VpcId", &vpc)],
    )
    .await;
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let created = ec2_ok(
            router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }
    let created = ec2_ok(
        router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", "node-address-group"),
            // `CreateSecurityGroupRequest$Description` travels under its own `xmlName`,
            // `GroupDescription`.
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    let security_group = reported("setup", &created, "groupId");
    Network {
        vpc,
        subnets,
        security_group,
    }
}

/// What one row's load balancer published: its ARN and the `DNSName` a client is handed.
struct Published {
    arn: String,
    dns_name: String,
}

/// Create the load balancer `row` describes in `network` and answer what it published.
async fn create(router: &MultiServiceRouter, row: &Row, network: &Network) -> Published {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    if let Some(scheme) = row.scheme {
        form.push(p("Scheme", scheme));
    }
    for (index, subnet) in network.subnets.iter().take(row.zones).enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    // A Gateway Load Balancer carries no security group at all.
    if row.lb_type != "gateway" {
        form.push(p("SecurityGroups.member.1", &network.security_group));
    }
    let created = call(router, &form).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected the create to be served, got {} body {}",
        row.case, created.status, created.body
    );
    published(row.case, &created)
}

/// The ARN and the `DNSName` of one reply, both of which a created load balancer reports.
fn published(case: &str, reply: &Reply) -> Published {
    Published {
        arn: reply
            .text("LoadBalancerArn")
            .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", reply.body)),
        dns_name: reply
            .text("DNSName")
            .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", reply.body)),
    }
}

/// How the account's EC2 inventory describes an interface of the load balancer `arn` names:
/// `ELB` and the `<family>/<name>/<id>` resource path of its own ARN, which is also how a
/// client filters a describe for it.
///
/// `pub(crate)` because the sibling suite whose rule is about the LIFETIME of those same
/// interfaces (`all/managed_interface_release.rs`) finds them the same way: one description
/// form and one reader for the crate, so no suite can drift on how a load balancer's own
/// interfaces are picked out of the account's inventory.
pub(crate) fn interface_description(arn: &str) -> String {
    format!("ELB {}", load_balancer_dimension(arn))
}

/// An EC2 client over the in-process callback this emulator routes on: no socket is opened
/// and the endpoint URL is only the address that transport routes by.
///
/// `pub(crate)` for the reason [`interface_description`] is.
pub(crate) fn ec2_client(router: &MultiServiceRouter) -> ::aws_sdk_ec2::Client {
    let callback = EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

/// The node interfaces of the load balancer `arn` names, as EC2 reports them to a client
/// filtering by their description.
///
/// `pub(crate)` for the reason [`interface_description`] is.
pub(crate) async fn node_interfaces(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    arn: &str,
) -> Vec<::aws_sdk_ec2::types::NetworkInterface> {
    let described = ec2
        .describe_network_interfaces()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name("description")
                .values(interface_description(arn))
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's network interfaces: {error:?}")
        });
    described.network_interfaces.unwrap_or_default()
}

/// Every public address those interfaces ANNOUNCE, as a set: one address per node of the
/// load balancer, and nothing for a node that announces none.
fn announced(interfaces: &[::aws_sdk_ec2::types::NetworkInterface]) -> BTreeSet<String> {
    interfaces
        .iter()
        .filter_map(|interface| {
            interface
                .association()
                .and_then(|association| association.public_ip())
        })
        .map(str::to_string)
        .collect()
}

/// The port the socket this emulator serves the load balancer on answers at, read off the
/// value it published — `None` for a published value carrying no port at all, which is what a
/// load balancer this emulator opened no socket for publishes.
fn served_port(dns_name: &str) -> Option<u16> {
    let (_host, port) = crate::load_balancer_dns_name_form::published_host_and_port(dns_name);
    port.filter(|port| *port > 0)
}

/// Assert that EVERY address a node announces is one a client of this emulator really reaches
/// that load balancer at, and that the value the load balancer published accepts a connection.
///
/// A client inside the emulated network opens its connection through the register of the planes
/// this emulator serves, which is what resolves an address it dialled
/// (`service_common::dialable_data_planes`): every announced node address, on the port the
/// published value carries, must resolve there to the load balancer's OWN socket — so a node
/// address no plane of this emulator answers at fails the row. The published value itself is
/// dialled for real, on the interface the core binds its listeners on, which is where a client
/// OUTSIDE this process reaches it.
async fn accepts_a_connection(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
    announced: &BTreeSet<String>,
    served: &str,
    port: u16,
) {
    let planes = ::service_common::dialable_data_planes::DialablePlanes::of(&**engine)
        .expect("the shared engine vends the register of the planes it serves");
    for address in announced {
        let dialed = planes.dialable(address, port).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a client of this emulator dialling the announced node \
                 address {address}:{port} to reach a plane this emulator serves, got nothing"
            )
        });
        assert_eq!(
            (dialed.authority.as_str(), dialed.served_by.as_str()),
            (
                served,
                service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::SERVICE_NAMESPACE
            ),
            "case {case:?}: expected {address}:{port} to reach this load balancer's own socket"
        );
    }
    let dialed = tokio::time::timeout(
        BUDGET,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await;
    assert!(
        matches!(dialed, Ok(Ok(_))),
        "case {case:?}: expected the published address to accept a connection on port {port}, got \
         {dialed:?}"
    );
}

/// Judge the PRIVATE address each node carries: an interface sits in one of the subnets the
/// load balancer is attached to and carries an address out of THAT subnet's own range, which is
/// what makes it a node of the load balancer in that zone rather than an interface placed
/// anywhere.
///
/// `NetworkInterface$PrivateIpAddress` is "the IPv4 address of the network interface within the
/// subnet", so the range is the subnet's own ([`SUBNETS`], which pairs each subnet of the
/// network with the block it was created with).
fn assert_each_node_sits_in_its_own_subnet(
    case: &str,
    network: &Network,
    interfaces: &[::aws_sdk_ec2::types::NetworkInterface],
) {
    for interface in interfaces {
        let subnet = interface.subnet_id().unwrap_or_else(|| {
            panic!("case {case:?}: expected the node interface to name its subnet, got {interface:?}")
        });
        let placed = network
            .subnets
            .iter()
            .position(|held| held == subnet)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the node to sit in a subnet of the network, got \
                     {subnet:?}"
                )
            });
        let (cidr, _zone) = SUBNETS[placed];
        let prefix = cidr
            .split_once(".0/")
            .map(|(network_part, _)| format!("{network_part}."))
            .expect("each subnet of this suite is created with a /24 block");
        let address = interface.private_ip_address().unwrap_or_else(|| {
            panic!("case {case:?}: expected the node to carry a private address, got {interface:?}")
        });
        assert!(
            address.starts_with(&prefix),
            "case {case:?}: expected the node's private address to come out of its own subnet \
             ({cidr}), got {address:?}"
        );
    }
}

/// Everything a row is judged against that is the same for every row: the wire, the engine the
/// two services share, the EC2 client the interfaces are read through, and the network they are
/// placed in.
struct Fixture {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    ec2: ::aws_sdk_ec2::Client,
    network: Network,
}

/// Judge one row's interfaces: how many there are, where each sits, the addresses they announce,
/// and the set the value the load balancer published resolves to.
async fn assert_nodes_announce_their_own_addresses(
    fixture: &Fixture,
    case: &str,
    publication: &Published,
    zones: usize,
    public_nodes: bool,
) {
    let Fixture {
        router,
        engine,
        ec2,
        network,
    } = fixture;
    let interfaces = node_interfaces(ec2, case, &publication.arn).await;
    assert_eq!(
        interfaces.len(),
        zones,
        "case {case:?}: expected one node interface per enabled zone, got {} described {:?}",
        interfaces.len(),
        interface_description(&publication.arn)
    );
    assert_each_node_sits_in_its_own_subnet(case, network, &interfaces);
    let announced = announced(&interfaces);
    let port = served_port(&publication.dns_name);
    match (public_nodes, port) {
        // A load balancer whose nodes carry public addresses announces ONE address per node and
        // none shared, each an address of the interface this emulator answers it on — and the
        // value it published resolves to exactly that set.
        (true, Some(port)) => {
            assert_eq!(
                announced.len(),
                zones,
                "case {case:?}: expected one announced address per node, got {announced:?}"
            );
            for address in &announced {
                assert!(
                    ::service_common::data_plane_addressing::names_the_loopback_interface(address),
                    "case {case:?}: expected the node to announce an address of the interface the \
                     core binds its listeners on, got {address:?}"
                );
            }
            let resolved: BTreeSet<String> =
                PublishedResourceNameRegister::of(&**engine)
                    .expect("the shared engine vends the published-name register")
                    .addresses_of(&publication.dns_name)
                    .into_iter()
                    .map(|address| address.to_string())
                    .collect();
            assert_eq!(
                resolved, announced,
                "case {case:?}: expected the published value {:?} to resolve to the addresses its \
                 nodes announce {announced:?}, got {resolved:?}",
                publication.dns_name
            );
            accepts_a_connection(case, engine, &announced, &publication.dns_name, port).await;
        }
        // A public placement this emulator serves at no address of its own would resolve to
        // the addresses of Amazon's pool its nodes were given, which a client cannot reach:
        // no row of this suite is in that position, so the published value is held to naming
        // the port this emulator answers it on.
        (true, None) => panic!(
            "case {case:?}: expected the published value to carry the port this emulator \
             serves it on, got {:?}",
            publication.dns_name
        ),
        // "The nodes of an internal load balancer have only private IP addresses", and a
        // Gateway Load Balancer's carry none either.
        (false, _) => assert!(
            announced.is_empty(),
            "case {case:?}: expected the nodes to announce no public address, got {announced:?}"
        ),
    }
    // The published value is one value: a later read of the load balancer reports the same
    // name the nodes were judged against.
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", &publication.arn));
    let read = call(router, &form).await;
    assert_eq!(
        read.text("DNSName").as_deref(),
        Some(publication.dns_name.as_str()),
        "case {case:?}: expected the stored load balancer to report the published name, got {}",
        read.body
    );
}

/// RULE: for every load balancer whose nodes carry public addresses, those nodes announce ONE
/// address each and none shared — every one of them an address of the interface this emulator
/// answers the load balancer on — and the value it published resolves to exactly that set, while
/// a load balancer whose nodes carry no public address announces none.
#[tokio::test]
async fn a_nodes_announced_address_is_the_one_the_published_name_resolves_to() {
    let (router, engine) = emulator_with_ec2_engine();
    let network = seed_network(&router).await;
    let ec2 = ec2_client(&router);
    let fixture = Fixture {
        router,
        engine,
        ec2,
        network,
    };

    for row in ROWS {
        let publication = create(&fixture.router, row, &fixture.network).await;
        assert_nodes_announce_their_own_addresses(
            &fixture,
            row.case,
            &publication,
            row.zones,
            row.public_nodes,
        )
        .await;
    }
}

/// RULE, over a zone added AFTER the create: a `SetSubnets` that attaches the load balancer
/// to a further subnet places a node there too, and that node announces an address of its own
/// beside the ones already placed — so the value the load balancer publishes, which the call
/// leaves where it was, resolves to the whole set again.
#[tokio::test]
async fn a_zone_added_later_announces_the_same_published_address() {
    let case = "an internet-facing application load balancer given a third zone";
    let (router, engine) = emulator_with_ec2_engine();
    let network = seed_network(&router).await;
    let ec2 = ec2_client(&router);
    let fixture = Fixture {
        router,
        engine,
        ec2,
        network,
    };

    let row = Row {
        case,
        name: "node-addr-app-resubnetted",
        lb_type: "application",
        scheme: Some("internet-facing"),
        zones: 2,
        public_nodes: true,
    };
    let publication = create(&fixture.router, &row, &fixture.network).await;
    assert_nodes_announce_their_own_addresses(&fixture, case, &publication, row.zones, true).await;

    let mut form = action("SetSubnets");
    form.push(p("LoadBalancerArn", &publication.arn));
    for (index, subnet) in fixture.network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    let resubnetted = call(&fixture.router, &form).await;
    assert_eq!(
        resubnetted.status, 200,
        "case {case:?}: expected SetSubnets to be served, got {} body {}",
        resubnetted.status, resubnetted.body
    );

    assert_nodes_announce_their_own_addresses(
        &fixture,
        case,
        &publication,
        fixture.network.subnets.len(),
        true,
    )
    .await;
}

/// RULE, over the GROUPS the load balancer carries: a load balancer's security groups govern
/// traffic to exactly its own node interfaces, so `SetSecurityGroups` — which "associates the
/// specified security groups with the specified Application Load Balancer … the specified
/// security groups override the previously associated security groups" — is reflected on each of
/// those interfaces in the account's inventory, while every interface keeps the address it holds.
///
/// Read over the same two services on one engine as the rules above, because the groups are what
/// a client diagnosing its own network reads off `DescribeNetworkInterfaces`.
#[tokio::test]
async fn a_security_group_change_reaches_the_nodes_own_interfaces() {
    let case = "an internet-facing application load balancer across two zones";
    let (router, engine) = emulator_with_ec2_engine();
    let network = seed_network(&router).await;
    let ec2 = ec2_client(&router);
    let fixture = Fixture {
        router,
        engine,
        ec2,
        network,
    };

    let row = Row {
        case,
        name: "node-addr-app-regrouped",
        lb_type: "application",
        scheme: Some("internet-facing"),
        zones: 2,
        public_nodes: true,
    };
    let publication = create(&fixture.router, &row, &fixture.network).await;
    let placed = node_interfaces(&fixture.ec2, case, &publication.arn).await;
    assert_eq!(
        placed.len(),
        row.zones,
        "case {case:?}: expected one node interface per enabled zone, got {placed:?}"
    );
    for interface in &placed {
        assert_eq!(
            interface
                .groups()
                .iter()
                .filter_map(|group| group.group_id())
                .collect::<Vec<&str>>(),
            vec![fixture.network.security_group.as_str()],
            "case {case:?}: expected the group the load balancer was created with on its node, \
             got {interface:?}"
        );
    }

    // A second group of the same VPC, made through EC2 itself, which the load balancer is then
    // associated with instead.
    let created = ec2_ok(
        &fixture.router,
        case,
        "CreateSecurityGroup",
        &[
            p("VpcId", &fixture.network.vpc),
            p("GroupName", "node-address-second-group"),
            p("GroupDescription", "a second group of the same VPC"),
        ],
    )
    .await;
    let second = reported(case, &created, "groupId");
    let mut form = action("SetSecurityGroups");
    form.push(p("LoadBalancerArn", &publication.arn));
    form.push(p("SecurityGroups.member.1", &second));
    let regrouped = call(&fixture.router, &form).await;
    assert_eq!(
        regrouped.status, 200,
        "case {case:?}: expected SetSecurityGroups to be served, got {} body {}",
        regrouped.status, regrouped.body
    );

    let held = node_interfaces(&fixture.ec2, case, &publication.arn).await;
    assert_eq!(
        held.len(),
        placed.len(),
        "case {case:?}: a group change places no interface and releases none, got {held:?}"
    );
    for interface in &held {
        assert_eq!(
            interface
                .groups()
                .iter()
                .filter_map(|group| group.group_id())
                .collect::<Vec<&str>>(),
            vec![second.as_str()],
            "case {case:?}: expected the group the load balancer carries now on its node, got \
             {interface:?}"
        );
        let before = placed
            .iter()
            .find(|placed| placed.network_interface_id() == interface.network_interface_id())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the same interfaces, got {interface:?}")
            });
        assert_eq!(
            interface.private_ip_address(),
            before.private_ip_address(),
            "case {case:?}: expected the node to keep the address it holds, got {interface:?}"
        );
    }
}
