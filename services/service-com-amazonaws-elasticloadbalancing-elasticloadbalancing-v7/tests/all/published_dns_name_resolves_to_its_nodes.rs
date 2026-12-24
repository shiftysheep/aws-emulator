// SPDX-License-Identifier: CC0-1.0

//! What the resolvers of this emulator answer for the value a Classic load balancer PUBLISHES as
//! its `DNSName`, beside the NAME kept with it.
//!
//! RULE: **`DNSName` is "the DNS name of the load balancer" — the ONE value a Classic client is
//! handed and then RESOLVES — so the value the control plane published stands for that load
//! balancer's own NODES, exactly as the name kept beside it does: both are answered with the
//! addresses of the service-managed elastic network interfaces the load balancer holds in the
//! account's EC2 inventory, in the family its `Scheme` gives them ("an Internet-facing load
//! balancer with a DNS name that resolves to public IP addresses" against one "with a DNS name
//! that resolves to private IP addresses", `CreateLoadBalancer$Scheme`), and both state the same
//! condition for it. A value this emulator serves the load balancer at is never answered in place
//! of those interface addresses, and a value the load balancer never published — a label put in
//! front of what it did publish, its name under a port nothing of it answers on, another name
//! beside it in the same zone — resolves to nothing at all.**
//!
//! Why the value and not only the name: this emulator publishes as `DNSName` the name minted for
//! the load balancer ahead of the port of the socket it serves the load balancer at
//! (`state::load_balancer_endpoint`), because a client outside this process dials that value as it
//! stands. A client handed it — a Route 53 alias record set whose `AliasTarget.DNSName` carries it
//! among them — then resolves exactly that value, so it has to come back as the load balancer's
//! own node addresses rather than as the interface a listener of this process bound.
//!
//! The rows span what the rule generalises over: the scheme (`internal`, whose values stand for
//! the private addresses of the nodes, and `internet-facing`, whose nodes carry a public address),
//! how many subnets the load balancer is attached to (one, two), and a load balancer placed by
//! Availability Zone alone, which has no subnet to hold a node interface in; and the value asked
//! about varies over both published values and over the spellings a resolver may be handed each of
//! them in (as it stands, fully qualified, in another case). No row asserts a literal host, port
//! or generated id: the core assigns the socket and the service mints the name.
//!
//! The wire harness (`call`, `ec2_call`, `emulator_with_ec2`, `param`, `parse`, `find`,
//! `kid_text`, `published_name`) is `wire`'s; nothing here restates it.

use service_common::published_resource_names::PublishedResourceNameRegister;
use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    call, ec2_call, emulator_with_ec2, find, kid_text, param, parse, published_name, Element,
};

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The estate's subnets: one per Availability Zone, each a `/24` of the one VPC.
const SUBNET_BLOCKS: &[(&str, &str)] = &[("10.0.1.0/24", "us-west-2a"), ("10.0.2.0/24", "us-west-2b")];

/// A label of an Availability Zone, put in front of a value the way a zonal name is put in front
/// of a load balancer's own — one of the values no load balancer published.
const ZONE_LABEL: &str = "us-west-2a";

/// One row: the load balancer to create, its scheme, which of the estate's subnets it is attached
/// to (empty for a load balancer placed by Availability Zone alone) and whether its published
/// values stand for PUBLIC node addresses.
struct Row {
    case: &'static str,
    name: &'static str,
    scheme: &'static str,
    subnets: &'static [usize],
    public_addresses: bool,
}

/// The rows, spanning the scheme, the number of subnets and a placement with no subnet at all.
const ROWS: &[Row] = &[
    Row {
        case: "an internal load balancer attached to two subnets",
        name: "resolved-internal-two",
        scheme: "internal",
        subnets: &[0, 1],
        public_addresses: false,
    },
    Row {
        case: "an internal load balancer attached to one subnet",
        name: "resolved-internal-one",
        scheme: "internal",
        subnets: &[1],
        public_addresses: false,
    },
    Row {
        case: "an internet-facing load balancer attached to two subnets",
        name: "resolved-facing-two",
        scheme: "internet-facing",
        subnets: &[0, 1],
        public_addresses: true,
    },
    Row {
        case: "a load balancer placed by Availability Zone alone",
        name: "resolved-zone-placed",
        scheme: "internal",
        subnets: &[],
        public_addresses: false,
    },
];

/// One id out of an EC2 answer: the first element named `tag`, which is how EC2's own ec2Query
/// envelopes carry the id of the resource a create minted.
async fn ec2_id(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    tag: &str,
) -> String {
    let answer = ec2_call(router, REGION, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {action} must answer 200, got {}",
        answer.body
    );
    find(&parse(&answer.body), tag)
        .and_then(Element::text)
        .unwrap_or_else(|| panic!("case {case:?}: no {tag} in {}", answer.body))
        .to_string()
}

/// The addresses EC2 reports for the node interfaces of the load balancer `name`, in the family
/// `public` selects — the records `DescribeNetworkInterfaces` answers with, selected by the
/// description this service gives an interface it created for one of its resources.
async fn reported_node_addresses(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    public: bool,
) -> Vec<String> {
    let answer = ec2_call(
        router,
        REGION,
        "DescribeNetworkInterfaces",
        &[
            param("Filter.1.Name", "description"),
            param("Filter.1.Value.1", &format!("ELB {name}")),
        ],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: DescribeNetworkInterfaces must answer 200, got {}",
        answer.body
    );
    let document = parse(&answer.body);
    let Some(reported) = find(&document, "networkInterfaceSet") else {
        return Vec::new();
    };
    let mut addresses: Vec<String> = reported
        .children()
        .filter(|node| node.name == "item")
        .filter_map(|node| match public {
            true => find(node, "association").and_then(|held| kid_text(held, "publicIp")),
            false => kid_text(node, "privateIpAddress"),
        })
        .collect();
    addresses.sort();
    addresses
}

/// Create the load balancer `row` asks for, placed on `subnets`, and answer the `DNSName` it
/// published.
async fn create(
    router: &MultiServiceRouter,
    row: &Row,
    subnets: &[String],
) -> String {
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", "TCP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstanceProtocol", "TCP"),
        param("Listeners.member.1.InstancePort", "22"),
        param("Scheme", row.scheme),
    ];
    match row.subnets.is_empty() {
        // The other placement a Classic load balancer has: a zone alone, which gives it no subnet
        // to hold a node interface in.
        true => params.push(param("AvailabilityZones.member.1", SUBNET_BLOCKS[0].1)),
        false => params.extend(row.subnets.iter().enumerate().map(|(slot, index)| {
            param(&format!("Subnets.member.{}", slot + 1), &subnets[*index])
        })),
    }
    let created = call(router, REGION, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateLoadBalancer must answer 200, got {}",
        row.case, created.body
    );
    let document = parse(&created.body);
    kid_text(created.result(&document), "DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, created.body))
}

/// The `DNSName` a later `DescribeLoadBalancers` reports for the load balancer `name`.
async fn described_dns_name(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let read = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", name)],
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: DescribeLoadBalancers must answer 200, got {}",
        read.body
    );
    let document = parse(&read.body);
    find(&document, "DNSName")
        .and_then(Element::text)
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body))
        .to_string()
}

/// Every spelling of one published value a resolver may be handed it in: as it stands, fully
/// qualified, and in another case — a name is compared without regard to case (RFC 4343).
fn spellings(value: &str) -> Vec<(String, String)> {
    vec![
        ("as it stands".to_string(), value.to_string()),
        ("fully qualified".to_string(), format!("{value}.")),
        ("in upper case".to_string(), value.to_ascii_uppercase()),
    ]
}

/// Every value made OUT of what this load balancer published, none of which it published: a zonal
/// label in front of the published value, the name under a port nothing of this load balancer
/// answers on, and another name beside it in the same zone.
fn never_published(published: &str, name: &str) -> Vec<(String, String)> {
    let host = service_common::data_plane_addressing::host_only(published);
    let port = service_common::data_plane_addressing::addressed_port(Some(published))
        .unwrap_or_else(|| panic!("the published value {published:?} carries no socket port"));
    let zone = name
        .split_once('.')
        .map_or(name, |(_label, zone)| zone)
        .to_string();
    vec![
        (
            "a zonal label in front of the published value".to_string(),
            format!("{ZONE_LABEL}.{published}"),
        ),
        (
            "the name under a port nothing of it answers on".to_string(),
            format!("{host}:{}", port.wrapping_add(1)),
        ),
        (
            "another name in the zone the published name sits in".to_string(),
            format!("no-such-load-balancer.{zone}"),
        ),
    ]
}

/// RULE: see the module docs — every value a Classic load balancer publishes resolves, through the
/// register the resolvers of this emulator ask, to exactly the addresses of that load balancer's
/// own node interfaces as EC2 reports them, in every spelling it may be asked about; the two
/// values state one condition for the load balancer; and nothing made out of them resolves at all.
#[tokio::test]
async fn every_published_value_resolves_to_the_load_balancers_own_nodes() {
    let (router, engine) = emulator_with_ec2();
    let register =
        PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");
    let vpc = ec2_id(
        &router,
        "the estate",
        "CreateVpc",
        &[param("CidrBlock", "10.0.0.0/16")],
        "vpcId",
    )
    .await;
    let mut subnets: Vec<String> = Vec::new();
    for (block, zone) in SUBNET_BLOCKS {
        subnets.push(
            ec2_id(
                &router,
                "the estate",
                "CreateSubnet",
                &[
                    param("VpcId", &vpc),
                    param("CidrBlock", block),
                    param("AvailabilityZone", zone),
                ],
                "subnetId",
            )
            .await,
        );
    }

    for row in ROWS {
        let case = row.case;
        let published = create(&router, row, &subnets).await;
        // The value a later read reports is the same one, so what resolves is what every reader of
        // this load balancer is handed.
        let reported = described_dns_name(&router, case, row.name).await;
        assert_eq!(
            reported, published,
            "case {case:?}: a read must report the value the create published"
        );
        let name = published_name(&engine, REGION, row.name);
        let nodes = reported_node_addresses(&router, case, row.name, row.public_addresses).await;
        assert_eq!(
            nodes.len(),
            row.subnets.len(),
            "case {case:?}: expected one node interface per attached subnet, got {nodes:?}"
        );

        // Both published values — the value the control plane handed the client and the name kept
        // beside it — resolve to this load balancer's own nodes, whichever spelling they are asked
        // about in.
        for (value_is, value) in [("the published DNSName", &published), ("the name beside it", &name)]
        {
            for (spelled, asked) in spellings(value) {
                let mut answered: Vec<String> = register
                    .addresses_of(&asked)
                    .into_iter()
                    .map(|address| address.to_string())
                    .collect();
                answered.sort();
                match nodes.is_empty() {
                    // A load balancer the inventory holds no interface for has no node address to
                    // read, and is answered at the one address this emulator serves it at — the
                    // same answer for both values, which is what makes them one load balancer's.
                    true => assert_eq!(
                        answered,
                        register
                            .addresses_of(&published)
                            .into_iter()
                            .map(|address| address.to_string())
                            .collect::<Vec<String>>(),
                        "case {case:?} ({value_is}, {spelled}): expected {asked:?} to be answered \
                         as the published value is"
                    ),
                    false => assert_eq!(
                        answered, nodes,
                        "case {case:?} ({value_is}, {spelled}): expected {asked:?} to resolve to \
                         this load balancer's node addresses {nodes:?}, got {answered:?}"
                    ),
                }
            }
            // And the condition the service states for the load balancer is the same read off
            // either value: nothing is registered, so no instance behind it is in service.
            let serving = register.health_of(value);
            assert_eq!(
                serving,
                Some(false),
                "case {case:?} ({value_is}): expected the load balancer with no registration to \
                 be reported as serving nothing, got {serving:?}"
            );
        }

        // The loopback interface this emulator binds its listeners on is NOT an answer for a load
        // balancer whose nodes the inventory holds interfaces for: those interfaces' addresses are.
        if !nodes.is_empty() {
            for address in register.addresses_of(&published) {
                assert!(
                    !address.is_loopback(),
                    "case {case:?}: expected a node address of {published:?}, got the loopback \
                     address {address}"
                );
            }
        }

        // And nothing made out of the published values is a value this load balancer published.
        for (asked_as, asked) in never_published(&published, &name) {
            let answered = register.addresses_of(&asked);
            assert!(
                answered.is_empty(),
                "case {case:?} ({asked_as}): expected {asked:?} to resolve to no address, got \
                 {answered:?}"
            );
        }
    }
}

/// RULE, at the end of a load balancer's life: a deleted load balancer publishes nothing, so
/// neither value it published resolves to an address or is assessed by this service any more.
#[tokio::test]
async fn a_deleted_load_balancer_publishes_neither_value() {
    const CASE: &str = "a deleted load balancer";
    const NAME: &str = "resolved-deleted";
    let (router, engine) = emulator_with_ec2();
    let register =
        PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");
    let vpc = ec2_id(
        &router,
        CASE,
        "CreateVpc",
        &[param("CidrBlock", "10.0.0.0/16")],
        "vpcId",
    )
    .await;
    let subnet = ec2_id(
        &router,
        CASE,
        "CreateSubnet",
        &[
            param("VpcId", &vpc),
            param("CidrBlock", SUBNET_BLOCKS[0].0),
            param("AvailabilityZone", SUBNET_BLOCKS[0].1),
        ],
        "subnetId",
    )
    .await;
    let row = Row {
        case: CASE,
        name: NAME,
        scheme: "internal",
        subnets: &[0],
        public_addresses: false,
    };
    let published = create(&router, &row, &[subnet]).await;
    let name = published_name(&engine, REGION, NAME);
    assert!(
        !register.addresses_of(&published).is_empty(),
        "case {CASE:?}: expected the published value {published:?} to resolve while the load \
         balancer lives"
    );

    let deleted = call(
        &router,
        REGION,
        "DeleteLoadBalancer",
        &[param("LoadBalancerName", NAME)],
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {CASE:?}: DeleteLoadBalancer must answer 200, got {}",
        deleted.body
    );
    for (value_is, value) in [("the published DNSName", &published), ("the name beside it", &name)] {
        let answered = register.addresses_of(value);
        assert!(
            answered.is_empty(),
            "case {CASE:?} ({value_is}): expected {value:?} to resolve to no address, got \
             {answered:?}"
        );
        let serving = register.health_of(value);
        assert_eq!(
            serving, None,
            "case {CASE:?} ({value_is}): expected a deleted load balancer to be assessed by \
             nothing, got {serving:?}"
        );
    }
}
