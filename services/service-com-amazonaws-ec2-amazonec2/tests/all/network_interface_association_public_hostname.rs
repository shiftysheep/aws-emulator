// SPDX-License-Identifier: CC0-1.0

//! The public hostname `DescribeNetworkInterfaces` reports for the public IPv4 address a network
//! interface holds, driven over the wire this service speaks (`ec2Query`: an
//! `application/x-www-form-urlencoded` POST answered with XML, README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! ONE RULE is under test, in the two halves a client reads it in:
//!
//! * WHAT the name is: the VPC holding the interface hands it out — "this name is only available
//!   if you've enabled DNS hostnames for your VPC" (`Instance$PublicDnsName`) is the one
//!   condition the API states for a public hostname, and it states no exception for an address the
//!   account allocated — so an interface in a VPC that hands none out reports the EMPTY name for
//!   every public address it holds, an Elastic IP included, and one in a VPC that hands them out
//!   reports the host this emulator is reached at for each (a name a client RESOLVES and DIALS
//!   has to lead back to this process).
//! * WHERE it is reported: on EVERY association the interface's own shape answers with — its own
//!   `association` (`NetworkInterface$Association`) and the `association` of the private address
//!   the public one is bound to (`NetworkInterfacePrivateIpAddress$Association`) — as a member
//!   either way, present and empty rather than absent, so a client walking an interface's
//!   addresses and one reading the interface's own association find the same member with the same
//!   value.
//!
//! The rows span what the rule generalises over: whose address it is (an Elastic IP the account
//! allocated and one AWS assigned the interface), the VPC holding the interface (the account's
//! default one, which hands out public hostnames, and one a caller created, which does not), and
//! WHEN the attribute is set — before the address is associated, and turned on and off again
//! afterwards. Every interface here is attached to nothing, which is the resource the member is
//! read off when no instance is involved.
//!
//! Nothing here waits on the clock: an interface is reported as soon as it is created and an
//! association as soon as it is made, so every row reads the state it just wrote.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{announced_zone, call, element, filters};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The range the VPC a caller creates here covers, and the subnet taken out of it.
const CREATED_VPC_CIDR: &str = "10.80.0.0/16";
const CREATED_SUBNET_CIDR: &str = "10.80.1.0/24";

/// One call that must answer HTTP 200, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The `SubnetId` of a subnet of the account's DEFAULT VPC IN [`REGION`], which hands out public
/// hostnames and comes with an internet gateway attached.
///
/// Read over the wire, in the Region every call of this suite is signed for: the account's
/// default network is the Region's own, so the interface a row creates in this subnet lives where
/// the reads below resolve it.
async fn a_default_subnet(router: &MultiServiceRouter, case: &str) -> String {
    let body = ok(
        router,
        case,
        "DescribeSubnets",
        &filters(&[("defaultForAz", &["true"])]),
    )
    .await;
    element(&body, "subnetId").unwrap_or_else(|| {
        panic!("case {case:?}: the account's default VPC must report a default subnet: {body}")
    })
}

/// A VPC a CALLER creates, with a subnet and an internet gateway attached, as
/// `(vpc_id, subnet_id)`.
///
/// The gateway is the precondition `AssociateAddress` holds the VPC to: "the Elastic IP address
/// must be allocated in the same Region and the VPC must have an internet gateway attached".
async fn a_created_network(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let body = ok(router, case, "CreateVpc", &[param("CidrBlock", CREATED_VPC_CIDR)]).await;
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no VPC: {body}"));
    let body = ok(
        router,
        case,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", CREATED_SUBNET_CIDR),
        ],
    )
    .await;
    let subnet_id = element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet reported no subnet: {body}"));
    let body = ok(router, case, "CreateInternetGateway", &[]).await;
    let gateway_id = element(&body, "internetGatewayId")
        .unwrap_or_else(|| panic!("case {case:?}: no internetGatewayId in {body}"));
    ok(
        router,
        case,
        "AttachInternetGateway",
        &[
            param("InternetGatewayId", &gateway_id),
            param("VpcId", &vpc_id),
        ],
    )
    .await;
    (vpc_id, subnet_id)
}

/// Turn the `enableDnsHostnames` attribute of `vpc_id` on or off
/// (`ModifyVpcAttributeRequest$EnableDnsHostnames`).
async fn set_hands_out_hostnames(
    router: &MultiServiceRouter,
    case: &str,
    vpc_id: &str,
    hands_out: bool,
) {
    ok(
        router,
        case,
        "ModifyVpcAttribute",
        &[
            param("VpcId", vpc_id),
            param("EnableDnsHostnames.Value", &hands_out.to_string()),
        ],
    )
    .await;
}

/// One `CreateNetworkInterface` in `subnet_id`, as the interface id it minted. The interface is
/// attached to nothing.
async fn create_interface(router: &MultiServiceRouter, case: &str, subnet_id: &str) -> String {
    let body = ok(
        router,
        case,
        "CreateNetworkInterface",
        &[param("SubnetId", subnet_id)],
    )
    .await;
    element(&body, "networkInterfaceId")
        .unwrap_or_else(|| panic!("case {case:?}: no networkInterfaceId in {body}"))
}

/// Whose public IPv4 address the interface of a row holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Address {
    /// An Elastic IP the ACCOUNT allocated, associated with the interface by its id.
    Elastic,
    /// An address AWS ASSIGNED the interface, through its own attribute
    /// (`ModifyNetworkInterfaceAttribute`'s `AssociatePublicIpAddress`).
    AmazonAssigned,
}

/// Give the interface `network_interface_id` the public IPv4 address `address` names.
async fn hold_public_address(
    router: &MultiServiceRouter,
    case: &str,
    network_interface_id: &str,
    address: Address,
) {
    match address {
        Address::Elastic => {
            let body = ok(router, case, "AllocateAddress", &[]).await;
            let allocation_id = element(&body, "allocationId")
                .unwrap_or_else(|| panic!("case {case:?}: no allocationId in {body}"));
            ok(
                router,
                case,
                "AssociateAddress",
                &[
                    param("AllocationId", &allocation_id),
                    param("NetworkInterfaceId", network_interface_id),
                ],
            )
            .await;
        }
        Address::AmazonAssigned => {
            ok(
                router,
                case,
                "ModifyNetworkInterfaceAttribute",
                &[
                    param("NetworkInterfaceId", network_interface_id),
                    param("AssociatePublicIpAddress", "true"),
                ],
            )
            .await;
        }
    }
}

/// Every member of one interface's report this rule reads.
///
/// `None` means the element was ABSENT; `Some("")` means present and empty — the difference the
/// rule turns on for every `publicDnsName` here.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    /// `networkInterfaceSet.item.publicDnsName`.
    interface_dns_name: Option<String>,
    /// `networkInterfaceSet.item.association.publicIp` and its `publicDnsName`.
    association_public_ip: Option<String>,
    association_dns_name: Option<String>,
    /// The private address of `privateIpAddressesSet` that carries an association at all, and
    /// that association's `publicIp` / `publicDnsName`.
    bound_private_ip: Option<String>,
    bound_association_public_ip: Option<String>,
    bound_association_dns_name: Option<String>,
}

/// What `DescribeNetworkInterfaces` reports for the interface `network_interface_id`.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    network_interface_id: &str,
) -> Reported {
    let body = ok(
        router,
        case,
        "DescribeNetworkInterfaces",
        &[param("NetworkInterfaceId.1", network_interface_id)],
    )
    .await;
    let parsed = document(case, &body);
    let interface = parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && child_text(*node, "networkInterfaceId").as_deref() == Some(network_interface_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no interface {network_interface_id} in {body}"));
    let association = child(interface, "association");
    let bound = set_items(interface, "privateIpAddressesSet")
        .into_iter()
        .find(|item| child(*item, "association").is_some());
    Reported {
        interface_dns_name: child_text(interface, "publicDnsName"),
        association_public_ip: association.and_then(|found| child_text(found, "publicIp")),
        association_dns_name: association.and_then(|found| child_text(found, "publicDnsName")),
        bound_private_ip: bound.and_then(|item| child_text(item, "privateIpAddress")),
        bound_association_public_ip: bound
            .and_then(|item| child(item, "association"))
            .and_then(|found| child_text(found, "publicIp")),
        bound_association_dns_name: bound
            .and_then(|item| child(item, "association"))
            .and_then(|found| child_text(found, "publicDnsName")),
    }
}

/// Assert `held` carries the rule's answer for an interface holding `address` in a VPC that hands
/// out public hostnames (`hands_out`) or does not.
fn assert_reports_the_hostname(case: &str, address: Address, hands_out: bool, held: &Reported) {
    let expected = match hands_out {
        true => announced_zone(),
        false => "",
    };
    let public_ip = held.association_public_ip.clone().unwrap_or_else(|| {
        panic!("case {case:?}: the interface must report the public address it holds, got {held:?}")
    });
    assert!(
        !public_ip.is_empty(),
        "case {case:?}: expected a public address on the association, got {held:?}"
    );
    assert_eq!(
        held.bound_association_public_ip.as_deref(),
        Some(public_ip.as_str()),
        "case {case:?}: expected the private address the public one is bound to to report \
         {public_ip:?}, got {held:?}"
    );
    assert!(
        held.bound_private_ip.is_some(),
        "case {case:?}: expected the association to be reported beside a private address of the \
         interface, got {held:?}"
    );
    for (member, reported) in [
        (
            "networkInterfaceSet.item.association.publicDnsName",
            &held.association_dns_name,
        ),
        (
            "networkInterfaceSet.item.privateIpAddressesSet.item.association.publicDnsName",
            &held.bound_association_dns_name,
        ),
    ] {
        assert_eq!(
            reported.as_deref(),
            Some(expected),
            "case {case:?}: expected {member} to be the hostname the VPC hands out for \
             {public_ip} ({expected:?}), got {reported:?} in {held:?}"
        );
    }
    // "A public hostname" (`NetworkInterface$PublicDnsName`) is the name of the address AWS
    // ASSIGNED the interface, so an interface holding only an Elastic IP reports the EMPTY name
    // there — reported either way, like every `publicDnsName` of this shape.
    let own = match address {
        Address::AmazonAssigned => expected,
        Address::Elastic => "",
    };
    assert_eq!(
        held.interface_dns_name.as_deref(),
        Some(own),
        "case {case:?}: expected networkInterfaceSet.item.publicDnsName {own:?}, got {held:?}"
    );
}

/// RULE: every association `DescribeNetworkInterfaces` reports carries the `publicDnsName` member
/// — on the interface and on the private address the public one is bound to — and its value is the
/// hostname the interface's VPC hands out for the address it holds, whichever kind of address
/// that is.
#[tokio::test]
async fn every_reported_association_carries_the_hostname_its_vpc_hands_out() {
    let (router, _engine) = super::ec2_query::emulator();
    let default_subnet = a_default_subnet(&router, "the account's default network").await;
    let (_created_vpc, created_subnet) =
        a_created_network(&router, "the network a caller created").await;

    // (case, the subnet the interface is created in, whether that VPC hands out public hostnames)
    let networks = [
        (
            "the account's default VPC, which hands out public hostnames",
            default_subnet.as_str(),
            true,
        ),
        (
            "a VPC a caller created, which hands out none",
            created_subnet.as_str(),
            false,
        ),
    ];
    for (network, subnet_id, hands_out) in networks {
        for address in [Address::Elastic, Address::AmazonAssigned] {
            let case = format!("{network}, holding {address:?}");
            let eni = create_interface(&router, &case, subnet_id).await;
            hold_public_address(&router, &case, &eni, address).await;
            let held = described(&router, &case, &eni).await;
            assert_reports_the_hostname(&case, address, hands_out, &held);
        }
    }
}

/// RULE, on the attribute set AFTER the association was made: turning `enableDnsHostnames` on
/// gives every public address already in the VPC the hostname it hands out, and turning it off
/// takes the name away again — on both associations of the interface, and for both kinds of
/// address.
#[tokio::test]
async fn the_vpcs_attribute_renames_the_associations_already_in_it() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the network a caller created";
    let (vpc_id, subnet_id) = a_created_network(&router, case).await;

    let mut interfaces: Vec<(Address, String)> = Vec::new();
    for address in [Address::Elastic, Address::AmazonAssigned] {
        let case = format!("an interface holding {address:?}");
        let eni = create_interface(&router, &case, &subnet_id).await;
        hold_public_address(&router, &case, &eni, address).await;
        interfaces.push((address, eni));
    }

    // (case, what the attribute is set to, whether the VPC then hands out public hostnames)
    let rows = [
        ("before the attribute is ever set", None, false),
        ("once the VPC hands out public hostnames", Some(true), true),
        ("and once it does not again", Some(false), false),
    ];
    for (row, attribute, hands_out) in rows {
        if let Some(value) = attribute {
            set_hands_out_hostnames(&router, row, &vpc_id, value).await;
        }
        for (address, eni) in &interfaces {
            let case = format!("{row}, for an interface holding {address:?}");
            let held = described(&router, &case, eni).await;
            assert_reports_the_hostname(&case, *address, hands_out, &held);
        }
    }
}
