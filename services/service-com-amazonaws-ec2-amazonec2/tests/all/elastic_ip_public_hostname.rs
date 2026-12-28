// SPDX-License-Identifier: CC0-1.0

//! The public hostname an instance and its network interface report for an ELASTIC IP, end to
//! end over the ec2Query wire, through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test: the public hostname reported for a public IPv4 address a resource HOLDS
//! is the HOST THIS EMULATOR IS REACHED AT — a name a client resolves and then dials has to lead
//! back to this process — while WHICH address the name belongs to is reported beside it, as the
//! `publicIp` of the association and the instance's own `ipAddress`. WHOSE address it is decides
//! WHERE the hostname is reported:
//!
//! * an address AWS itself ASSIGNED the interface is given its hostname by the VPC —
//!   `enableDnsHostnames` "indicates whether the instances launched in the VPC get public DNS
//!   hostnames" — so a VPC that hands none out leaves every one of those members empty, and one
//!   that does announces the host on all of them: the instance's own `dnsName` and
//!   `publicIpDnsNameOptions`, the interface's own `publicDnsName` and `publicIpDnsNameOptions`,
//!   and the associations on the interface and on the private address the public one is bound to;
//! * an ELASTIC IP the account allocated is named by that same attribute — "this name is only
//!   available if you've enabled DNS hostnames for your VPC" (`Instance$PublicDnsName`) states
//!   one condition for every public address a resource holds and no exception for an address the
//!   account allocated — and it is named WHERE that association is: the instance's `dnsName` and
//!   the interface's
//!   `association.publicDnsName`, while the interface has no Amazon-provided hostname at all (no
//!   `publicDnsName`, no `publicIpDnsNameOptions` on the
//!   interface or on the instance, and no hostname beside the private address it is bound to).
//!
//! And the report follows the ADDRESS: an Elastic IP associated in place of another moves every
//! address member onto the new address, and an address disassociated leaves the instance with
//! none — an instance reports neither an address it no longer holds nor a hostname for one.
//!
//! The rows span what the rule generalises over: whose address it is (Amazon's own and two
//! Elastic IPs of the account), the VPC the instance runs in (the account's default one, which
//! hands out public hostnames, and a VPC a caller created, which does not, before and after the
//! attribute is turned on), how the address is associated (by instance id and by network
//! interface id), and what happens to the name when the address moves or goes.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, primary_network_interface};
use super::wire::{Param, child, child_text, document, param, set_items};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The AMI every launch here names: which image a launch resolves is not the subject.
const AMI: &str = "ami-0123456789abcdef0";

/// The public hostname every public IPv4 address of this emulator is announced under: the host
/// this emulator is REACHED at, which every suite of this crate reads the same way
/// ([`super::ec2_query::announced_zone`]) — the one address a client handed the name could
/// resolve and dial, where a name in a zone Amazon Web Services serves resolves nowhere near this
/// process and a name composed under this emulator's own address resolves nowhere at all.
fn announced_hostname() -> &'static str {
    super::ec2_query::announced_zone()
}

/// How long a poll of this suite keeps looking: far past the service's own transition span, so a
/// loaded or slow host never decides an outcome. Nothing is waited out — the CONDITION is looked
/// for again until it holds.
fn poll_deadline() -> Duration {
    ec2::state::TRANSITION_DELAY * 40
}

/// How long one look waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One call that must answer HTTP 200, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Every member of one instance's report this rule reads.
///
/// `None` means the element was ABSENT; `Some("")` means present and empty — the two cases the
/// rule tells apart for the instance's own `dnsName` and the interface's `publicDnsName`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    state: Option<String>,
    public_ip: Option<String>,
    dns_name: Option<String>,
    options: Option<String>,
    interface_dns_name: Option<String>,
    interface_options: Option<String>,
    association_public_ip: Option<String>,
    association_dns_name: Option<String>,
    address_association_public_ip: Option<String>,
    address_association_dns_name: Option<String>,
}

/// The value at `path` inside `node`: each step a child element, the last one's text.
fn at(node: roxmltree::Node<'_, '_>, path: &[&str]) -> Option<String> {
    let (last, parents) = path.split_last()?;
    let mut current = node;
    for name in parents {
        current = child(current, name)?;
    }
    child_text(current, last)
}

/// What the one instance of a `DescribeInstances` body reports — read off the element carrying
/// both an `<instanceId>` and an `<instanceState>`, so a member is never read out of a shape
/// that merely shares its name.
fn reported(case: &str, body: &str) -> Reported {
    let parsed = document(case, body);
    let instance = parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && child(*node, "instanceId").is_some()
                && child(*node, "instanceState").is_some()
        })
        .unwrap_or_else(|| panic!("case {case:?}: no reported instance in {body}"));
    let interface = child(instance, "networkInterfaceSet").and_then(|set| child(set, "item"));
    let nested = |path: &[&str]| -> Option<String> { interface.and_then(|item| at(item, path)) };
    // The association of the PRIMARY private address, which is the one a public address AWS
    // assigns an interface maps onto and the one the rows below bind an Elastic IP to.
    let bound = interface
        .map(|item| set_items(item, "privateIpAddressesSet"))
        .unwrap_or_default()
        .into_iter()
        .find(|address| child_text(*address, "primary").as_deref() == Some("true"))
        .and_then(|address| child(address, "association"));
    Reported {
        state: at(instance, &["instanceState", "name"]),
        public_ip: child_text(instance, "ipAddress"),
        dns_name: child_text(instance, "dnsName"),
        options: at(instance, &["publicIpDnsNameOptions", "publicIpv4DnsName"]),
        interface_dns_name: nested(&["publicDnsName"]),
        interface_options: nested(&["publicIpDnsNameOptions", "publicIpv4DnsName"]),
        association_public_ip: nested(&["association", "publicIp"]),
        association_dns_name: nested(&["association", "publicDnsName"]),
        address_association_public_ip: bound.and_then(|held| child_text(held, "publicIp")),
        address_association_dns_name: bound.and_then(|held| child_text(held, "publicDnsName")),
    }
}

/// `DescribeInstances` for one instance, as what it reports.
async fn describe(router: &MultiServiceRouter, case: &str, instance_id: &str) -> Reported {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    reported(case, &body)
}

/// Look again until `instance_id` reports `running`, or [`poll_deadline`] passes: the launch owes
/// that move to the clock, so what is waited on is the STATE and never a span of time.
async fn poll_until_running(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let held = describe(router, case, instance_id).await;
        if held.state.as_deref() == Some("running") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} never reached running, last report {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Launch one instance into `subnet_id` — or into the account's default network when none is
/// named — and answer its id once the launch has finished.
async fn launch(router: &MultiServiceRouter, case: &str, subnet_id: Option<&str>) -> String {
    let mut params = vec![
        param("ImageId", AMI),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    if let Some(subnet_id) = subnet_id {
        params.push(param("SubnetId", subnet_id));
    }
    let body = ok(router, case, "RunInstances", &params).await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances reported no instance: {body}"));
    poll_until_running(router, case, &instance_id).await;
    instance_id
}

/// Allocate one Elastic IP address, as `(allocation id, public ip)`.
async fn allocate(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let body = ok(router, case, "AllocateAddress", &[]).await;
    (
        element(&body, "allocationId")
            .unwrap_or_else(|| panic!("case {case:?}: no allocationId in {body}")),
        element(&body, "publicIp")
            .unwrap_or_else(|| panic!("case {case:?}: no publicIp in {body}")),
    )
}

/// What a report must carry for the Elastic IP `public_ip`: that address on the instance and on
/// its interface's association, the hostname the VPC hands out for it on the instance's own
/// `dnsName` and on that association (`named`, the EMPTY name for a VPC that hands none out),
/// and no Amazon-provided hostname anywhere — no interface `publicDnsName`, no options on
/// either, and no hostname beside the private address the public one is bound to.
fn assert_names_the_elastic_ip(case: &str, public_ip: &str, held: &Reported, named: bool) {
    let hostname = match named {
        true => announced_hostname(),
        false => "",
    };
    assert_eq!(
        held.public_ip.as_deref(),
        Some(public_ip),
        "case {case:?}: expected the instance to hold {public_ip}, got {held:?}"
    );
    assert_eq!(
        held.association_public_ip.as_deref(),
        Some(public_ip),
        "case {case:?}: expected the interface's association to hold {public_ip}, got {held:?}"
    );
    for (member, reported) in [
        ("dnsName", &held.dns_name),
        (
            "networkInterfaceSet.item.association.publicDnsName",
            &held.association_dns_name,
        ),
    ] {
        assert_eq!(
            reported.as_deref(),
            Some(hostname),
            "case {case:?}: expected {member} to be the hostname the VPC hands out for \
             {public_ip} ({hostname:?}), got {reported:?} in {held:?}"
        );
    }
    assert_eq!(
        held.interface_dns_name.as_deref(),
        Some(""),
        "case {case:?}: an interface holding an Elastic IP has no Amazon-provided hostname, so \
         its publicDnsName is the empty one, got {held:?}"
    );
    for (member, reported) in [
        ("publicIpDnsNameOptions.publicIpv4DnsName", &held.options),
        (
            "networkInterfaceSet.item.publicIpDnsNameOptions.publicIpv4DnsName",
            &held.interface_options,
        ),
        (
            "networkInterfaceSet.item.privateIpAddressesSet.item.association.publicDnsName",
            &held.address_association_dns_name,
        ),
    ] {
        assert_eq!(
            reported.as_deref(),
            None,
            "case {case:?}: expected {member} to be absent for an Elastic IP, got {reported:?} \
             in {held:?}"
        );
    }
}

/// What a report must carry for an address AWS itself assigned the interface in a VPC that hands
/// out public hostnames: the announced hostname on every member naming one.
fn assert_names_the_assigned_address(case: &str, public_ip: &str, held: &Reported) {
    let hostname = announced_hostname();
    for (member, reported) in [
        ("dnsName", &held.dns_name),
        ("publicIpDnsNameOptions.publicIpv4DnsName", &held.options),
        (
            "networkInterfaceSet.item.publicDnsName",
            &held.interface_dns_name,
        ),
        (
            "networkInterfaceSet.item.publicIpDnsNameOptions.publicIpv4DnsName",
            &held.interface_options,
        ),
        (
            "networkInterfaceSet.item.association.publicDnsName",
            &held.association_dns_name,
        ),
        (
            "networkInterfaceSet.item.privateIpAddressesSet.item.association.publicDnsName",
            &held.address_association_dns_name,
        ),
    ] {
        assert_eq!(
            reported.as_deref(),
            Some(hostname),
            "case {case:?}: expected {member} to announce the host this emulator is reached at \
             ({hostname:?}) for {public_ip}, got {reported:?} in {held:?}"
        );
    }
}

/// In the account's DEFAULT network, which hands out public hostnames: the address an instance
/// reports follows what it holds through an Elastic IP taking the address AWS assigned it,
/// a second Elastic IP taking the first one's place, and the last one being taken off again.
#[tokio::test]
async fn the_public_hostname_follows_the_address_the_instance_holds() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the address the launch assigned";
    let instance_id = launch(&router, case, None).await;
    let held = describe(&router, case, &instance_id).await;
    let assigned = held
        .public_ip
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: the default network assigns one, got {held:?}"));
    assert_names_the_assigned_address(case, &assigned, &held);

    // The first Elastic IP, associated by INSTANCE id: every name follows that address, and the
    // interface reports no Amazon-provided hostname once the address it had is gone.
    let case = "an Elastic IP associated by instance id";
    let (first_allocation, first_address) = allocate(&router, case).await;
    ok(
        &router,
        case,
        "AssociateAddress",
        &[
            param("AllocationId", &first_allocation),
            param("InstanceId", &instance_id),
        ],
    )
    .await;
    let held = describe(&router, case, &instance_id).await;
    assert_names_the_elastic_ip(case, &first_address, &held, true);
    assert_ne!(
        held.public_ip.as_deref(),
        Some(assigned.as_str()),
        "case {case:?}: the address the instance no longer holds is not reported, got {held:?}"
    );

    // A SECOND Elastic IP in the first one's place: "if you associate an Elastic IP address with
    // an instance that has an existing Elastic IP address, the existing address is
    // disassociated" (`AssociateAddress`), so every name moves onto the new address.
    let case = "a second Elastic IP swapped onto the same instance";
    let (second_allocation, second_address) = allocate(&router, case).await;
    assert_ne!(
        first_address, second_address,
        "case {case:?}: the store hands out two different addresses"
    );
    ok(
        &router,
        case,
        "AssociateAddress",
        &[
            param("AllocationId", &second_allocation),
            param("InstanceId", &instance_id),
        ],
    )
    .await;
    let held = describe(&router, case, &instance_id).await;
    assert_names_the_elastic_ip(case, &second_address, &held, true);
    for stale in [&assigned, &first_address] {
        assert!(
            ![&held.public_ip, &held.association_public_ip]
                .into_iter()
                .any(|reported| reported.as_deref() == Some(stale.as_str())),
            "case {case:?}: {stale:?} is an address the instance no longer holds, got {held:?}"
        );
    }

    // And the address taken off again: an instance holding no public address has no hostname to
    // report, so its own `dnsName` is the EMPTY name and its interface reports no association.
    let case = "the Elastic IP disassociated";
    let association_id = {
        let body = ok(
            &router,
            case,
            "DescribeAddresses",
            &[param("AllocationId.1", &second_allocation)],
        )
        .await;
        element(&body, "associationId")
            .unwrap_or_else(|| panic!("case {case:?}: no associationId in {body}"))
    };
    ok(
        &router,
        case,
        "DisassociateAddress",
        &[param("AssociationId", &association_id)],
    )
    .await;
    let held = describe(&router, case, &instance_id).await;
    assert_eq!(
        (held.public_ip.as_deref(), held.dns_name.as_deref()),
        (None, Some("")),
        "case {case:?}: an instance holding no public address reports the empty hostname, got \
         {held:?}"
    );
    for (member, reported) in [
        ("publicIpDnsNameOptions.publicIpv4DnsName", &held.options),
        (
            "networkInterfaceSet.item.publicIpDnsNameOptions.publicIpv4DnsName",
            &held.interface_options,
        ),
        (
            "networkInterfaceSet.item.association.publicDnsName",
            &held.association_dns_name,
        ),
        (
            "networkInterfaceSet.item.privateIpAddressesSet.item.association.publicDnsName",
            &held.address_association_dns_name,
        ),
    ] {
        assert_eq!(
            reported.as_deref(),
            None,
            "case {case:?}: expected {member} to be absent with no address to name, got \
             {reported:?} in {held:?}"
        );
    }
}

/// A VPC the caller created, which hands out no public hostnames: an Elastic IP associated by
/// NETWORK INTERFACE id carries the EMPTY hostname while that VPC's `enableDnsHostnames`
/// attribute is off, the announced host once the attribute is turned on, and the empty name again
/// once it is turned off — "this name is only available if you've enabled DNS hostnames for your
/// VPC" (`Instance$PublicDnsName`) states that one condition for every public address a resource
/// holds, the account's own Elastic IP included — while no Amazon-provided hostname is reported
/// either way.
#[tokio::test]
async fn an_elastic_ips_hostname_follows_the_vpcs_dns_hostnames_attribute() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a VPC a caller created";
    let body = ok(&router, case, "CreateVpc", &[param("CidrBlock", "10.70.0.0/16")]).await;
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no VPC: {body}"));
    let body = ok(
        &router,
        case,
        "CreateSubnet",
        &[param("VpcId", &vpc_id), param("CidrBlock", "10.70.1.0/24")],
    )
    .await;
    let subnet_id = element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet reported no subnet: {body}"));
    // "The Elastic IP address must be allocated in the same Region and the VPC must have an
    // internet gateway attached" — the precondition `AssociateAddress` holds the VPC to.
    let body = ok(&router, case, "CreateInternetGateway", &[]).await;
    let gateway_id = element(&body, "internetGatewayId")
        .unwrap_or_else(|| panic!("case {case:?}: no internetGatewayId in {body}"));
    ok(
        &router,
        case,
        "AttachInternetGateway",
        &[
            param("InternetGatewayId", &gateway_id),
            param("VpcId", &vpc_id),
        ],
    )
    .await;

    let instance_id = launch(&router, case, Some(&subnet_id)).await;
    let held = describe(&router, case, &instance_id).await;
    assert_eq!(
        (held.public_ip.as_deref(), held.dns_name.as_deref()),
        (None, Some("")),
        "case {case:?}: a subnet that maps no public address on launch gives the instance none, \
         got {held:?}"
    );
    let network_interface_id = primary_network_interface(&router, REGION, case, &instance_id).await;
    let (allocation_id, address) = allocate(&router, case).await;
    ok(
        &router,
        case,
        "AssociateAddress",
        &[
            param("AllocationId", &allocation_id),
            param("NetworkInterfaceId", &network_interface_id),
        ],
    )
    .await;

    // (case, what the VPC's `enableDnsHostnames` attribute is set to first, whether the Elastic
    // IP is then named)
    let rows = [
        (
            "an Elastic IP in a VPC that hands out no public hostnames",
            None,
            false,
        ),
        (
            "the same address once that VPC hands them out",
            Some("true"),
            true,
        ),
        ("and once it does not again", Some("false"), false),
    ];
    for (row, attribute, named) in rows {
        if let Some(value) = attribute {
            ok(
                &router,
                row,
                "ModifyVpcAttribute",
                &[
                    param("VpcId", &vpc_id),
                    param("EnableDnsHostnames.Value", value),
                ],
            )
            .await;
        }
        let held = describe(&router, row, &instance_id).await;
        assert_names_the_elastic_ip(row, &address, &held, named);
    }
}
