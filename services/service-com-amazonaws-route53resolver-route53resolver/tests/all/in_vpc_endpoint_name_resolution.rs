// SPDX-License-Identifier: CC0-1.0

//! What the DNS of a VPC answers a client that asks for a name an interface VPC ENDPOINT of that
//! VPC publishes, driven over the wire the account creates the endpoint on (Amazon EC2's
//! `ec2Query`, mounted on the same engine as this service) and asked of this service's own in-VPC
//! data plane (`state::vpc_dns`, the reading every carrier of an in-VPC query takes).
//!
//! The rule under test: an interface endpoint IS the endpoint network interfaces it is served
//! through, and the names it publishes (`VpcEndpoint$DnsEntries`) are the names a client resolves
//! to reach it — so inside the VPC that holds the endpoint each of those names stands for the
//! addresses of the interfaces that answer it: the endpoint-wide REGIONAL name for every interface
//! the endpoint has, and a ZONAL name for the one interface of its Availability Zone, which is how
//! a client keeps traffic inside one zone. A name no endpoint of the VPC publishes is still a query
//! this resolver could not answer, in that VPC or in another.
//!
//! WHICH names an endpoint publishes is Amazon EC2's own record, so this suite resolves the names
//! that service reported rather than any name of its own, and holds each answer to the SUBNET the
//! answering interface sits in — one subnet per zone, each with a range of its own, so which zone
//! an answer came from is read off the address itself.

use std::net::Ipv4Addr;
use std::sync::Arc;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_route53resolver_route53resolver::state::vpc_dns::{
    Resolution, ResponseCode, StoredVpcDns, PROTOCOL_UDP, TYPE_A,
};
use service_com_amazonaws_route53resolver_route53resolver::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{ec2_ok, element, elements};

/// The endpoint service the endpoint below is created to: one the Region offers interface
/// endpoints to.
const SERVICE_NAME: &str = "com.amazonaws.us-west-2.ssm";

/// The Availability Zones the subnets below sit in, in the order they are used — one subnet per
/// zone, so a zonal name has exactly one interface to answer with.
const ZONES: [&str; 2] = ["us-west-2a", "us-west-2b"];

/// The address range of the VPC the endpoint is created in, whose third octet tells the two
/// subnets — and so the two zones — apart.
const VPC_BLOCK: &str = "10.77.0.0/16";

/// The address a client of that VPC asks from.
const SOURCE_IP: &str = "10.77.1.10";

/// How long the poll below waits for the move the clock owes a created endpoint before giving up —
/// far past that span, so a loaded host cannot fail the assertion: the loop waits for the
/// CONDITION and this is only its ceiling.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// How long each turn of that poll waits before looking again.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);

/// One VPC of `block`, with one subnet per [`ZONES`] entry, as Amazon EC2 creates them.
async fn network(router: &MultiServiceRouter, block: &str) -> (String, Vec<String>) {
    let vpc = ec2_ok(router, "CreateVpc", &[("CidrBlock", block)]).await;
    let vpc_id = element(&vpc, "vpcId").expect("CreateVpc answers a vpcId");
    let prefix = block.split('.').take(2).collect::<Vec<&str>>().join(".");
    let mut subnet_ids: Vec<String> = Vec::new();
    for (index, zone) in ZONES.iter().enumerate() {
        let subnet = ec2_ok(
            router,
            "CreateSubnet",
            &[
                ("VpcId", &vpc_id),
                ("CidrBlock", &format!("{prefix}.{}.0/24", index + 1)),
                ("AvailabilityZone", zone),
            ],
        )
        .await;
        subnet_ids.push(element(&subnet, "subnetId").expect("CreateSubnet answers a subnetId"));
    }
    (vpc_id, subnet_ids)
}

/// RULE: every name an interface endpoint of the VPC publishes is answered, to a client of that
/// VPC, with the addresses of the endpoint network interfaces that answer it — and a name no
/// endpoint of the VPC publishes is one this resolver could not answer.
#[tokio::test]
async fn an_endpoints_published_names_answer_with_its_interface_addresses() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Pinned off so the suite does not depend on how the emulator process was started: what is
    // asserted here is what the Resolver answers, not the emulator's SigV4 check.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));

    let (vpc_id, subnet_ids) = network(&router, VPC_BLOCK).await;
    let created = ec2_ok(
        &router,
        "CreateVpcEndpoint",
        &[
            ("VpcId", &vpc_id),
            ("ServiceName", SERVICE_NAME),
            ("VpcEndpointType", "Interface"),
            // The names its own two kinds of entry carry are what this suite resolves, so it asks
            // for no private hosted zone: a VPC a caller creates has the DNS hostnames one needs
            // turned off.
            ("PrivateDnsEnabled", "false"),
            ("SubnetId.1", &subnet_ids[0]),
            ("SubnetId.2", &subnet_ids[1]),
        ],
    )
    .await;
    let endpoint_id =
        element(&created, "vpcEndpointId").expect("CreateVpcEndpoint answers a vpcEndpointId");

    // The endpoint answers once the clock has carried it into service, which is the state its
    // interfaces are in service in.
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    let described = loop {
        let described = ec2_ok(
            &router,
            "DescribeVpcEndpoints",
            &[("VpcEndpointId.1", &endpoint_id)],
        )
        .await;
        if element(&described, "state").as_deref() == Some(ec2::state::VPC_ENDPOINT_STATE_AVAILABLE)
        {
            break described;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the clock owed {endpoint_id} its move into service and it never came, last read \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    let names: Vec<String> = elements(&described, "dnsName");
    assert_eq!(
        names.len(),
        3,
        "an endpoint in two subnets publishes its regional name and one per zone, got {names:?}"
    );

    let plane = StoredVpcDns::of(&*engine).expect("the engine carries this service's DNS plane");
    let view = plane.view_for_client(&vpc_id, SOURCE_IP, &[]);
    let server = view.nameserver();

    for name in &names {
        // The zone a ZONAL name carries, which is the zone of the one interface that answers it;
        // the regional name carries none and answers every interface of the endpoint. Each zone's
        // subnet has a range of its own, so the addresses the name must answer with are the ones
        // out of that range.
        let zone = ZONES.iter().position(|zone| {
            name.split('.')
                .next()
                .is_some_and(|label| label.ends_with(&format!("-{zone}")))
        });
        let ranges: Vec<String> = match zone {
            Some(index) => vec![format!("10.77.{}.", index + 1)],
            None => (0..ZONES.len())
                .map(|index| format!("10.77.{}.", index + 1))
                .collect(),
        };
        let Resolution::Answered(answer) = view.answer(&server, name, TYPE_A, PROTOCOL_UDP) else {
            panic!("case {name:?}: expected the VPC's own resolver to answer");
        };
        assert_eq!(
            answer.code,
            ResponseCode::NoError,
            "case {name:?}: expected the name to resolve, got {answer:?}"
        );
        let answered: Vec<String> = answer
            .records
            .iter()
            .map(|record| record.value.clone())
            .collect();
        assert_eq!(
            answered.len(),
            ranges.len(),
            "case {name:?}: expected one address per interface that answers it, got {answered:?}"
        );
        for (address, range) in answered.iter().zip(&ranges) {
            assert!(
                address.starts_with(range)
                    && address.parse::<Ipv4Addr>().is_ok()
                    && answer
                        .records
                        .iter()
                        .all(|record| record.record_type == TYPE_A),
                "case {name:?}: expected an address of the subnet in {range}0/24 that answers it, \
                 got {answered:?}"
            );
        }
    }

    // A name no endpoint of a VPC publishes is one that VPC's resolver could not answer: the same
    // names asked by a client of another VPC resolve to nothing there.
    let (other_vpc_id, _subnets) = network(&router, "10.78.0.0/16").await;
    let elsewhere = plane.view_for_client(&other_vpc_id, "10.78.1.10", &[]);
    let elsewhere_server = elsewhere.nameserver();
    for name in &names {
        let Resolution::Answered(answer) =
            elsewhere.answer(&elsewhere_server, name, TYPE_A, PROTOCOL_UDP)
        else {
            panic!("case {name:?}: expected the other VPC's resolver to answer at all");
        };
        assert_eq!(
            answer.code,
            ResponseCode::ServFail,
            "case {name:?}: a VPC holding no endpoint that publishes the name could not answer \
             it, got {answer:?}"
        );
    }
}
