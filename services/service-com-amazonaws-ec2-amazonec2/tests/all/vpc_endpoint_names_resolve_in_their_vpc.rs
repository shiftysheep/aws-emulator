// SPDX-License-Identifier: CC0-1.0

//! What the DNS names an interface VPC ENDPOINT publishes RESOLVE TO inside the VPC that holds
//! it, driven end to end: the endpoint is created over the wire the service speaks (`ec2Query`,
//! an `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol"), and the names it then reports are asked of the register every component
//! that carries an in-VPC DNS query reads a resource name out of
//! (`service_common::vpc_resource_names`).
//!
//! RULE: an interface endpoint IS the endpoint network interfaces it is served through, so each
//! name it publishes (`VpcEndpoint$DnsEntries`) stands, inside that VPC, for the addresses of the
//! interfaces that answer it: the endpoint-wide REGIONAL name for every interface the endpoint
//! has, a ZONAL name for the one interface in that Availability Zone — which is how a client pins
//! traffic to a zone — and a private DNS name the endpoint intercepts for every interface, that
//! name being what the endpoint's private hosted zone answers in the VPC. A name no endpoint of
//! the VPC publishes is a name this reading answers nothing for, in that VPC or in any other.
//!
//! The rows differ along what the rule generalises over: how many subnets (and so how many zones)
//! the endpoint is served through, and whether private DNS was asked for — and the spellings a
//! resolver may hand on (the trailing dot of a fully qualified name, upper case) are asked beside
//! the one the endpoint reported.
//!
//! What the siblings cover: `vpc_endpoint_announced_dns_entries.rs` owns WHICH names an endpoint
//! publishes, and `vpc_endpoint_dns_entries_follow_its_interfaces.rs` when it publishes any at
//! all. This suite is about what those names stand for.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, indexed};
use super::wire::{child, document, param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The Availability Zones the subnets below are created in, in the order they are used.
const ZONES: [&str; 2] = ["us-west-2a", "us-west-2b"];

/// The endpoint service every endpoint here is created to: one the Region offers interface
/// endpoints to, which publishes two private DNS names an endpoint can intercept.
const SERVICE_NAME: &str = "com.amazonaws.us-west-2.ssm";

/// Long enough past the span the clock owes a created endpoint that a move it owed is certainly
/// overdue: the deadline the poll below gives up at, generous because what is under test is the
/// state the endpoint reaches rather than how fast it reaches it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long each turn of that poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = super::ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// Every `dnsName` of the one `dnsEntrySet` a body carries, read through the XML parser so one
/// set's entries are never read as another's.
fn dns_names(case: &str, body: &str) -> Vec<String> {
    document(case, body)
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "dnsEntrySet")
        .map(|set| {
            set.children()
                .filter(|item| item.is_element() && item.tag_name().name() == "item")
                .filter_map(|item| child(item, "dnsName"))
                .map(|found| found.text().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The VPC and the subnets one row's endpoint is created in.
struct Network {
    vpc_id: String,
    /// One subnet per entry of [`ZONES`], in that order.
    subnets: Vec<String>,
}

/// Build the network through the API, so every endpoint below is created against resources this
/// emulator really stores. `octet` keeps each row's range — and so its private hosted zones — to
/// itself.
async fn network(case: &str, router: &MultiServiceRouter, octet: u8) -> Network {
    let body = ok(
        case,
        router,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{octet}.0.0/16"))],
    )
    .await;
    let vpc_id = member(case, &body, "vpcId");
    // "To use private DNS, the VPC must have DNS hostnames and DNS resolution enabled"
    // (`CreateVpcEndpointRequest$PrivateDnsEnabled`), and a VPC you create has hostnames off.
    ok(
        case,
        router,
        "ModifyVpcAttribute",
        &[
            param("VpcId", &vpc_id),
            param("EnableDnsHostnames.Value", "true"),
        ],
    )
    .await;
    let mut subnets = Vec::with_capacity(ZONES.len());
    for (index, zone) in ZONES.iter().enumerate() {
        let body = ok(
            case,
            router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", &format!("10.{octet}.{}.0/24", index + 1)),
                param("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(member(case, &body, "subnetId"));
    }
    Network { vpc_id, subnets }
}

/// The endpoint `endpoint_id` as `DescribeVpcEndpoints` reports it once the clock has carried it
/// into service: the state its interfaces answer in, which is when its names resolve.
async fn settled(case: &str, router: &MultiServiceRouter, endpoint_id: &str) -> String {
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = ok(
            case,
            router,
            "DescribeVpcEndpoints",
            &indexed("VpcEndpointId", &[endpoint_id]),
        )
        .await;
        if element(&described, "state").as_deref() == Some(ec2::state::VPC_ENDPOINT_STATE_AVAILABLE)
        {
            return described;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the clock owed {endpoint_id} its move into service and it never came, \
             last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The private IPv4 address of each endpoint network interface of `endpoint_id`, by the
/// Availability Zone it sits in — read back through `DescribeNetworkInterfaces`, so the addresses
/// the names are held to are the ones this emulator really assigned.
async fn interface_addresses(
    case: &str,
    router: &MultiServiceRouter,
    network_interface_ids: &[String],
) -> BTreeMap<String, String> {
    let named: Vec<&str> = network_interface_ids.iter().map(String::as_str).collect();
    let body = ok(
        case,
        router,
        "DescribeNetworkInterfaces",
        &indexed("NetworkInterfaceId", &named),
    )
    .await;
    // Read per ITEM rather than by element name: an interface reports its private address twice —
    // once of its own and once in the set of addresses it holds — so a walk of one element name
    // would pair the wrong address with a zone.
    let held: BTreeMap<String, String> = document(case, &body)
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "networkInterfaceSet")
        .map(|set| {
            set.children()
                .filter(|item| item.is_element() && item.tag_name().name() == "item")
                .filter_map(|item| {
                    let zone = child(item, "availabilityZone")?.text()?.to_string();
                    let address = child(item, "privateIpAddress")?.text()?.to_string();
                    Some((zone, address))
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        held.len(),
        network_interface_ids.len(),
        "case {case:?}: expected one interface with an address per id, got {body}"
    );
    held
}

/// What the register answers for `name` asked inside `vpc_id` — the reading every component that
/// carries an in-VPC DNS query takes.
fn resolved(
    register: &VpcResourceNameRegister,
    vpc_id: &str,
    name: &str,
) -> Option<InVpcNameAnswer> {
    register.answer(vpc_id, name)
}

/// The addresses the register answers for `name`, as strings in the order it reports them, and an
/// EMPTY vector for a name it answers nothing for.
fn resolved_addresses(register: &VpcResourceNameRegister, vpc_id: &str, name: &str) -> Vec<String> {
    match resolved(register, vpc_id, name) {
        Some(InVpcNameAnswer::Addresses(addresses)) => {
            addresses.iter().map(ToString::to_string).collect()
        }
        _ => Vec::new(),
    }
}

/// One row: how many subnets the endpoint is served through, and whether it intercepts the
/// service's own names.
struct Row {
    case: &'static str,
    subnets: usize,
    private_dns: bool,
}

/// The rows: one zone and two, with private DNS on and off, since a zonal name is one per zone
/// and an intercepted name exists only while the private hosted zone is held.
const ROWS: [Row; 3] = [
    Row {
        case: "one subnet, private DNS on",
        subnets: 1,
        private_dns: true,
    },
    Row {
        case: "two subnets, private DNS on",
        subnets: 2,
        private_dns: true,
    },
    Row {
        case: "two subnets, private DNS off",
        subnets: 2,
        private_dns: false,
    },
];

/// RULE: every name an interface endpoint publishes resolves, inside its VPC, to the addresses of
/// the endpoint network interfaces that answer it — the regional and the intercepted names to all
/// of them, a zonal name to the one interface of its zone.
#[tokio::test]
async fn an_endpoints_published_names_resolve_to_its_interfaces() {
    let (router, engine) = super::ec2_query::emulator();
    let register = VpcResourceNameRegister::of(&*engine)
        .expect("the mounted service records what answers its endpoints' names");

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let built = network(case, &router, 120 + u8::try_from(index).unwrap_or_default()).await;
        let named: Vec<&str> = built
            .subnets
            .iter()
            .take(row.subnets)
            .map(String::as_str)
            .collect();
        let mut params = vec![
            param("VpcId", &built.vpc_id),
            param("ServiceName", SERVICE_NAME),
            param("VpcEndpointType", "Interface"),
            param(
                "PrivateDnsEnabled",
                if row.private_dns { "true" } else { "false" },
            ),
        ];
        params.extend(indexed("SubnetId", &named));
        let created = ok(case, &router, "CreateVpcEndpoint", &params).await;
        let endpoint_id = member(case, &created, "vpcEndpointId");

        // An endpoint still being provisioned answers nothing: its interfaces are in service when
        // it is, which is when the clock has carried it there.
        for name in dns_names(case, &created) {
            assert!(
                resolved(&register, &built.vpc_id, &name).is_none(),
                "case {case:?}: expected {name:?} to resolve to nothing while the endpoint is \
                 still being provisioned, got {:?}",
                resolved(&register, &built.vpc_id, &name)
            );
        }

        let described = settled(case, &router, &endpoint_id).await;
        let names = dns_names(case, &described);
        let interface_ids: Vec<String> = document(case, &described)
            .descendants()
            .find(|node| node.is_element() && node.tag_name().name() == "networkInterfaceIdSet")
            .map(|set| {
                set.children()
                    .filter(|item| item.is_element() && item.tag_name().name() == "item")
                    .map(|item| item.text().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            interface_ids.len(),
            row.subnets,
            "case {case:?}: expected one endpoint network interface per subnet, got {described}"
        );
        let by_zone = interface_addresses(case, &router, &interface_ids).await;
        let every_address: BTreeSet<String> = by_zone.values().cloned().collect();

        assert_eq!(
            names.len(),
            row.subnets + 1 + if row.private_dns { 2 } else { 0 },
            "case {case:?}: expected the endpoint's own names and one per intercepted name, got \
             {names:?}"
        );
        for name in &names {
            // The zone a ZONAL name carries, which is the zone of the one interface that answers
            // it; the regional name and each intercepted name carry none and answer every
            // interface.
            let zone = ZONES
                .iter()
                .take(row.subnets)
                .find(|zone| {
                    name.split('.')
                        .next()
                        .is_some_and(|label| label.ends_with(&format!("-{zone}")))
                })
                .copied();
            let expected: BTreeSet<String> = match zone {
                Some(zone) => by_zone
                    .get(zone)
                    .cloned()
                    .into_iter()
                    .collect::<BTreeSet<String>>(),
                None => every_address.clone(),
            };
            assert!(
                !expected.is_empty(),
                "case {case:?}: no interface address to hold {name:?} to, got {by_zone:?}"
            );
            // Asked in each spelling a resolver may hand a name on in: as the endpoint reported
            // it, fully qualified with the root dot, and in upper case.
            for spelling in [name.clone(), format!("{name}."), name.to_ascii_uppercase()] {
                let answered: BTreeSet<String> =
                    resolved_addresses(&register, &built.vpc_id, &spelling)
                        .into_iter()
                        .collect();
                assert_eq!(
                    answered, expected,
                    "case {case:?}: expected {spelling:?} to resolve to the interfaces that \
                     answer it, got {answered:?}"
                );
            }
        }

        // A name no endpoint of the VPC publishes is answered for in no VPC: the service's own
        // name where the endpoint intercepts none of it, and a name of another endpoint id.
        let unpublished = format!("ssm.{REGION}.amazonaws.com");
        if !row.private_dns {
            assert!(
                resolved(&register, &built.vpc_id, &unpublished).is_none(),
                "case {case:?}: an endpoint that intercepts no name of the service answers none \
                 of them, got {:?}",
                resolved(&register, &built.vpc_id, &unpublished)
            );
        }
        let other_endpoint = names[0].replace(&endpoint_id, "vpce-00000000000000000");
        assert!(
            resolved(&register, &built.vpc_id, &other_endpoint).is_none(),
            "case {case:?}: expected {other_endpoint:?}, which names no endpoint of this VPC, to \
             resolve to nothing"
        );
        // And the same names resolve to nothing in a VPC that holds no endpoint of them.
        let elsewhere = network("another VPC", &router, 150 + u8::try_from(index).unwrap_or_default())
            .await;
        for name in &names {
            assert!(
                resolved(&register, &elsewhere.vpc_id, name).is_none(),
                "case {case:?}: expected {name:?} to resolve to nothing in a VPC that holds no \
                 endpoint publishing it"
            );
        }
    }
}
