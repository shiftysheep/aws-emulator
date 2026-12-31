// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the SECONDARY PRIVATE IPv4 ADDRESSES a `CreateNatGateway` gives the
//! gateway it creates, driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=…`, answered with XML
//! (README.md / OPERATIONS.md "Wire protocol").
//!
//! RULE under test: a PRIVATE NAT gateway is created with the private addresses its request
//! asks for — the primary one `PrivateIpAddress` names and then the secondary addresses
//! `SecondaryPrivateIpAddresses` names or `SecondaryPrivateIpAddressCount` asks the service to
//! choose, every one of them an address of the gateway's own subnet — and the very next
//! `DescribeNatGateways` reports exactly those addresses, one primary and the rest secondary.
//! A request that names and counts them together, one that asks a PUBLIC gateway for them
//! (whose other addresses come with its Elastic IP addresses, one each), one naming an address
//! the subnet cannot give and one past the per-gateway ceiling are refused with EC2's own error
//! code and create nothing.
//!
//! Each row is a distinct input along what the rule generalises over — how many addresses,
//! whether they are named or counted, each published bound of the count, and the connectivity
//! type of the gateway — so no single row is the specification. Everything each row needs is
//! real: the VPC, the subnet and the gateway are all created over the wire.

use std::collections::BTreeSet;

use ec2::state::{
    CONNECTIVITY_TYPE_PRIVATE, CONNECTIVITY_TYPE_PUBLIC, MAX_SECONDARY_PRIVATE_IPS_PER_NAT_GATEWAY,
    is_assignable_subnet_address,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, indexed};
use super::wire::{child_text, document, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The Availability Zone the gateways of this suite sit in.
const ZONE: &str = "us-east-1a";

/// The VPC every row's network is cut out of, and the subnet the gateway sits in: a block of
/// its own, so a private address this suite sees can only have come out of it.
const VPC_CIDR: &str = "10.52.0.0/16";
const SUBNET_CIDR: &str = "10.52.1.0/24";

/// Addresses of [`SUBNET_CIDR`] well above the ones the service hands out from the bottom of
/// the block, so a row that names them names addresses nothing holds.
const NAMED_ADDRESSES: [&str; 3] = ["10.52.1.200", "10.52.1.201", "10.52.1.202"];

/// An address of another block altogether: not one the gateway's subnet can give.
const OUTSIDE_SUBNET: &str = "10.99.99.99";

/// EC2's code for two members that cannot be given together.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// EC2's code for a member whose value is wrong in itself.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for an ask past a per-resource ceiling.
const RESOURCE_COUNT_EXCEEDED: &str = "ResourceCountExceeded";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One call of `action` carrying `params`.
async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// A VPC and one subnet in it, both created over the wire, as the subnet's id.
async fn subnet(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = ec2(router, "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVpc({VPC_CIDR}) must answer 200, got {status} with body {body}"
    );
    let vpc_id = element(&body, "vpcId").unwrap_or_default();
    let (status, body) = ec2(
        router,
        "CreateSubnet",
        &[
            p("VpcId", vpc_id),
            p("CidrBlock", SUBNET_CIDR),
            p("AvailabilityZone", ZONE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSubnet({SUBNET_CIDR}) must answer 200, got {status} with body \
         {body}"
    );
    element(&body, "subnetId").unwrap_or_default()
}

/// An Elastic IP address of the account, as its allocation id.
async fn allocation(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = ec2(router, "AllocateAddress", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: AllocateAddress must answer 200, got {status} with body {body}"
    );
    element(&body, "allocationId").unwrap_or_default()
}

/// The private addresses `DescribeNatGateways` reports for `nat_gateway_id`, as
/// `(primary, every address)` — the round trip through an implemented reader, so what is
/// asserted is what a later caller is told.
async fn described_addresses(
    case: &str,
    router: &MultiServiceRouter,
    nat_gateway_id: &str,
) -> (String, BTreeSet<String>) {
    let (status, body) = ec2(
        router,
        "DescribeNatGateways",
        &indexed("NatGatewayId", &[nat_gateway_id]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeNatGateways must answer 200, got {status} with body {body}"
    );
    let parsed = document(case, &body);
    let gateway = set_items(parsed.root_element(), "natGatewaySet")
        .into_iter()
        .find(|item| child_text(*item, "natGatewayId").as_deref() == Some(nat_gateway_id))
        .unwrap_or_else(|| panic!("case {case:?}: {nat_gateway_id} is not in {body}"));
    let mut primary = String::new();
    let mut every = BTreeSet::new();
    for address in set_items(gateway, "natGatewayAddressSet") {
        let private_ip = child_text(address, "privateIp").unwrap_or_default();
        if child_text(address, "isPrimary").as_deref() == Some("true") {
            primary = private_ip.clone();
        }
        every.insert(private_ip);
    }
    (primary, every)
}

/// RULE: a private NAT gateway holds the private addresses its create asked for — the named
/// primary, then the named or counted secondary addresses — and a describe reports exactly
/// those, one of them primary and each an address of the gateway's own subnet.
///
/// The rows span how the secondary addresses are asked for and how many: none at all, one
/// named, three named, the smallest count the member admits and the largest
/// (`SecondaryPrivateIpAddressCount` is modelled `@range(min: 1, max: 31)`).
#[tokio::test]
async fn a_private_gateway_is_created_with_the_addresses_its_request_asks_for() {
    struct Case {
        name: &'static str,
        /// The secondary addresses the request NAMES.
        named: &'static [&'static str],
        /// The secondary addresses it asks the service to CHOOSE.
        counted: Option<usize>,
        /// How many private addresses the gateway must then hold, the primary included.
        held: usize,
    }
    let cases = [
        Case {
            name: "no secondary address at all",
            named: &[],
            counted: None,
            held: 1,
        },
        Case {
            name: "one named secondary address",
            named: &NAMED_ADDRESSES[..1],
            counted: None,
            held: 2,
        },
        Case {
            name: "three named secondary addresses",
            named: &NAMED_ADDRESSES,
            counted: None,
            held: 4,
        },
        Case {
            name: "the smallest count the member admits",
            named: &[],
            counted: Some(1),
            held: 2,
        },
        Case {
            name: "the largest count the member admits",
            named: &[],
            counted: Some(MAX_SECONDARY_PRIVATE_IPS_PER_NAT_GATEWAY),
            held: MAX_SECONDARY_PRIVATE_IPS_PER_NAT_GATEWAY + 1,
        },
    ];

    for case in cases {
        let router = emulator();
        let subnet_id = subnet(&router, case.name).await;
        let primary_address = NAMED_ADDRESSES[0].replace(".200", ".100");
        let mut params = vec![
            p("SubnetId", subnet_id.clone()),
            p("ConnectivityType", CONNECTIVITY_TYPE_PRIVATE.to_string()),
            p("PrivateIpAddress", primary_address.clone()),
        ];
        params.extend(indexed("SecondaryPrivateIpAddress", case.named));
        if let Some(count) = case.counted {
            params.push(p("SecondaryPrivateIpAddressCount", count.to_string()));
        }
        let (status, created) = ec2(&router, "CreateNatGateway", &params).await;
        assert_eq!(
            status, 200,
            "case {name:?}: CreateNatGateway must answer 200, got {status} with body {created}",
            name = case.name
        );
        let nat_gateway_id = element(&created, "natGatewayId").unwrap_or_default();

        let (primary, every) = described_addresses(case.name, &router, &nat_gateway_id).await;
        assert_eq!(
            (primary.as_str(), every.len()),
            (primary_address.as_str(), case.held),
            "case {name:?}: expected {held} addresses with {primary_address} primary, got \
             {every:?}",
            name = case.name,
            held = case.held
        );
        for named in case.named {
            assert!(
                every.contains(*named),
                "case {name:?}: expected the named address {named} on the gateway, got {every:?}",
                name = case.name
            );
        }
        for address in &every {
            assert!(
                is_assignable_subnet_address(SUBNET_CIDR, address),
                "case {name:?}: expected every address out of {SUBNET_CIDR}, got {address:?}",
                name = case.name
            );
        }
    }
}

/// RULE (the refusals of the same member): a create that both names and counts its secondary
/// private addresses, one that asks a PUBLIC gateway for them, one naming an address the
/// gateway's subnet cannot give, and one past the per-gateway ceiling are each refused with
/// EC2's own error code, and no NAT gateway is created.
#[tokio::test]
async fn a_create_that_cannot_give_those_addresses_is_refused() {
    /// Which refusal a row asks for.
    enum Ask {
        /// Both members together.
        NamedAndCounted,
        /// A public gateway, which has no secondary private address of its own.
        PublicGateway,
        /// An address of another block.
        OutsideTheSubnet,
        /// One address past the per-gateway ceiling.
        PastTheCeiling,
    }
    let cases: [(&str, Ask, &str); 4] = [
        (
            "named and counted together",
            Ask::NamedAndCounted,
            INVALID_PARAMETER_COMBINATION,
        ),
        (
            "a public gateway",
            Ask::PublicGateway,
            INVALID_PARAMETER_COMBINATION,
        ),
        (
            "an address of another block",
            Ask::OutsideTheSubnet,
            INVALID_PARAMETER_VALUE,
        ),
        (
            "one past the per-gateway ceiling",
            Ask::PastTheCeiling,
            RESOURCE_COUNT_EXCEEDED,
        ),
    ];

    for (case, ask, expected_code) in cases {
        let router = emulator();
        let subnet_id = subnet(&router, case).await;
        let mut params = vec![p("SubnetId", subnet_id.clone())];
        match ask {
            Ask::NamedAndCounted => {
                params.push(p("ConnectivityType", CONNECTIVITY_TYPE_PRIVATE.to_string()));
                params.extend(indexed("SecondaryPrivateIpAddress", &NAMED_ADDRESSES[..1]));
                params.push(p("SecondaryPrivateIpAddressCount", "1"));
            }
            Ask::PublicGateway => {
                params.push(p("ConnectivityType", CONNECTIVITY_TYPE_PUBLIC.to_string()));
                params.push(p("AllocationId", allocation(&router, case).await));
                params.extend(indexed("SecondaryPrivateIpAddress", &NAMED_ADDRESSES[..1]));
            }
            Ask::OutsideTheSubnet => {
                params.push(p("ConnectivityType", CONNECTIVITY_TYPE_PRIVATE.to_string()));
                params.extend(indexed("SecondaryPrivateIpAddress", &[OUTSIDE_SUBNET]));
            }
            Ask::PastTheCeiling => {
                params.push(p("ConnectivityType", CONNECTIVITY_TYPE_PRIVATE.to_string()));
                // One more than the ceiling, each a distinct address of the subnet's block.
                let addresses: Vec<String> = (0..=MAX_SECONDARY_PRIVATE_IPS_PER_NAT_GATEWAY)
                    .map(|index| format!("10.52.1.{}", 100 + index))
                    .collect();
                let named: Vec<&str> = addresses.iter().map(String::as_str).collect();
                params.extend(indexed("SecondaryPrivateIpAddress", &named));
            }
        }

        let (status, refused) = ec2(&router, "CreateNatGateway", &params).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, expected_code),
            "case {case:?}: expected the create refused, got {status} with body {refused}"
        );

        // Nothing was created: EC2 holds no NAT gateway at all.
        let (status, described) = ec2(&router, "DescribeNatGateways", &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeNatGateways must answer 200, got {status} with body \
             {described}"
        );
        let parsed = document(case, &described);
        assert!(
            set_items(parsed.root_element(), "natGatewaySet").is_empty(),
            "case {case:?}: expected the refusal to create no gateway, got {described}"
        );
    }
}
