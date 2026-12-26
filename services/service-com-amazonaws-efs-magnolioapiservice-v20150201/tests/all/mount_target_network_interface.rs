// SPDX-License-Identifier: CC0-1.0

//! RULE: a mount target is reached through an elastic network interface Amazon EFS creates in
//! the requested subnet — "Also creates a new network interface in the subnet", and
//! `MountTargetDescription$NetworkInterfaceId` is "the ID of the network interface that Amazon
//! EFS created when it created the mount target" — so that identifier names a network
//! interface the account really has: the service that OWNS network interfaces reports exactly
//! one under it, sitting in the mount target's own subnet, VPC and Availability Zone, holding
//! the addresses the mount target reports and sitting in the security groups the request
//! named. `DeleteMountTarget` takes that interface away again, and a create this service
//! refuses leaves none behind.
//!
//! The SECOND rule this suite reads is the one that decides whether an address type can be
//! served at all: "The `IPAddressType` must match the IP type of the subnet"
//! (`CreateMountTarget$IpAddressType`), so a type that carries an IPv6 address is refused in a
//! subnet that has no IPv6 CIDR block — `BadRequest` (400) with one FIXED sentence, naming
//! nothing of the request.
//!
//! The rows differ along what those rules generalise over: the `IpAddressType` (absent, each
//! of the three modelled values), whether the request NAMES its address or leaves it to the
//! service, HOW MANY security groups it names, and which subnet it is placed in (an IPv4-only
//! subnet of the default VPC and a dual-stack one). Every expected value is read from the
//! answers of the two services themselves — never written out here.

use std::collections::BTreeSet;

use aws_sdk_ec2::error::ProvideErrorMetadata as _;
use serde_json::{json, Value};

use service_com_amazonaws_efs_magnolioapiservice_v20150201::state;

use crate::harness::{Emulator, SubnetFacts};

/// EC2's error code for an interface identifier it holds nothing under — what a client that
/// takes `NetworkInterfaceId` from a mount target is answered with once that mount target, and
/// the interface it was reached through, are gone.
const INTERFACE_NOT_FOUND_CODE: &str = "InvalidNetworkInterfaceID.NotFound";

/// The one network interface EC2 reports under `network_interface_id`, failing the case when
/// it reports none or more than one.
async fn interface_of(
    efs: &Emulator,
    case: &str,
    network_interface_id: &str,
) -> ::aws_sdk_ec2::types::NetworkInterface {
    let described = efs
        .ec2()
        .describe_network_interfaces()
        .network_interface_ids(network_interface_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: EC2 must report the interface {network_interface_id} a mount \
                 target was created with, got {:?}",
                error.code()
            )
        });
    let interfaces = described.network_interfaces();
    assert_eq!(
        interfaces.len(),
        1,
        "case {case:?}: expected exactly one interface under {network_interface_id}, got \
         {interfaces:?}"
    );
    interfaces[0].clone()
}

/// The ids of the security groups `interface` sits in.
fn group_ids(interface: &::aws_sdk_ec2::types::NetworkInterface) -> BTreeSet<String> {
    interface
        .groups()
        .iter()
        .filter_map(|group| group.group_id().map(str::to_string))
        .collect()
}

/// The IPv6 addresses `interface` holds, in the order EC2 reports them.
fn ipv6_addresses(interface: &::aws_sdk_ec2::types::NetworkInterface) -> Vec<String> {
    interface
        .ipv6_addresses()
        .iter()
        .filter_map(|address| address.ipv6_address().map(str::to_string))
        .collect()
}

/// Give `subnet` an IPv6 CIDR block of its own, through EC2 — the owner of VPC addressing — so
/// a row can place a mount target that carries an IPv6 address.
///
/// The VPC is given an Amazon-provided block first ("you can associate an
/// Amazon-provided IPv6 CIDR block with your VPC"), and the subnet one `/64` out of it, which
/// is the prefix length a subnet's IPv6 block has.
async fn make_dual_stack(efs: &Emulator, subnet: &SubnetFacts) -> String {
    let vpc_block = efs
        .ec2()
        .associate_vpc_cidr_block()
        .vpc_id(&subnet.vpc_id)
        .amazon_provided_ipv6_cidr_block(true)
        .send()
        .await
        .expect("setup: EC2 must give the VPC an Amazon-provided IPv6 block")
        .ipv6_cidr_block_association()
        .and_then(|association| association.ipv6_cidr_block().map(str::to_string))
        .expect("setup: EC2 must report the IPv6 block it gave the VPC");
    // The first /64 of the VPC's block, which no other subnet of it holds.
    let subnet_block = format!(
        "{}/64",
        vpc_block
            .split_once("::/")
            .map(|(prefix, _)| format!("{prefix}::"))
            .unwrap_or_else(|| vpc_block.clone())
    );
    efs.ec2()
        .associate_subnet_cidr_block()
        .subnet_id(&subnet.subnet_id)
        .ipv6_cidr_block(&subnet_block)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "setup: EC2 must associate {subnet_block} with {}: {error:?}",
                subnet.subnet_id
            )
        });
    subnet_block
}

/// What one row asks `CreateMountTarget` for.
struct Row {
    case: &'static str,
    /// The `IpAddressType` the request names, or `None` for a request that names none — "If
    /// you don't specify an `IpAddressType`, then `IPV4_ONLY` is used".
    ip_address_type: Option<&'static str>,
    /// How many security groups of the subnet's VPC the request names.
    groups: usize,
    /// Whether the request names the IPv4 address itself rather than leaving it to the
    /// service.
    names_ipv4: bool,
    /// Whether the row is placed in the dual-stack subnet.
    dual_stack: bool,
}

#[tokio::test]
async fn a_mount_targets_network_interface_is_one_ec2_holds() {
    let efs = Emulator::new();
    let subnets = efs.account_subnets().await;
    assert!(
        subnets.len() >= 2,
        "the account must have at least two subnets, got {subnets:?}"
    );
    let plain = subnets[0].clone();
    let dual = subnets[1].clone();
    let dual_block = make_dual_stack(&efs, &dual).await;

    let rows = [
        Row {
            case: "no IpAddressType, one group, the service choosing the address",
            ip_address_type: None,
            groups: 1,
            names_ipv4: false,
            dual_stack: false,
        },
        Row {
            case: "IPV4_ONLY with three groups and an address the request names",
            ip_address_type: Some(state::IP_ADDRESS_TYPE_IPV4_ONLY),
            groups: 3,
            names_ipv4: true,
            dual_stack: false,
        },
        Row {
            case: "DUAL_STACK in a dual-stack subnet, two groups",
            ip_address_type: Some(state::IP_ADDRESS_TYPE_DUAL_STACK),
            groups: 2,
            names_ipv4: false,
            dual_stack: true,
        },
        Row {
            case: "IPV6_ONLY in a dual-stack subnet, one group",
            ip_address_type: Some(state::IP_ADDRESS_TYPE_IPV6_ONLY),
            groups: 1,
            names_ipv4: false,
            dual_stack: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let subnet = if row.dual_stack { &dual } else { &plain };
        let file_system_id = efs.available_file_system(&format!("eni-row-{index}")).await;
        // Every group named is one EC2 minted in the VPC the mount target is placed in.
        let groups = efs
            .account_security_groups(&subnet.vpc_id, &format!("eni-row-{index}"), row.groups)
            .await;

        let mut body = json!({
            "FileSystemId": file_system_id,
            "SubnetId": subnet.subnet_id,
            "SecurityGroups": groups,
        });
        if let Some(ip_address_type) = row.ip_address_type {
            body["IpAddressType"] = json!(ip_address_type);
        }
        if row.names_ipv4 {
            // The 40th address of the subnet's own block, read off what EC2 reported for it.
            body["IpAddress"] = json!(subnet.address_at(40));
        }
        let created = efs.create_mount_target(body.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200, got {} {:?}",
            created.status, created.body
        );
        let network_interface_id = created.string("NetworkInterfaceId");

        // The interface the response names is one the owner of network interfaces holds.
        let interface = interface_of(&efs, case, &network_interface_id).await;
        assert_eq!(
            interface.subnet_id(),
            Some(subnet.subnet_id.as_str()),
            "case {case:?}: the interface sits in the mount target's subnet, got {:?}",
            interface.subnet_id()
        );
        assert_eq!(
            interface.vpc_id(),
            Some(created.string("VpcId")).as_deref(),
            "case {case:?}: the interface sits in the mount target's VPC, got {:?}",
            interface.vpc_id()
        );
        assert_eq!(
            interface.availability_zone(),
            Some(created.string("AvailabilityZoneName")).as_deref(),
            "case {case:?}: the interface sits in the mount target's zone, got {:?}",
            interface.availability_zone()
        );
        assert_eq!(
            group_ids(&interface),
            groups.iter().cloned().collect::<BTreeSet<String>>(),
            "case {case:?}: the interface sits in exactly the groups the request named"
        );

        // The addresses the mount target reports are the interface's own.
        let carries_ipv4 = row.ip_address_type != Some(state::IP_ADDRESS_TYPE_IPV6_ONLY);
        if carries_ipv4 {
            let address = created.string("IpAddress");
            assert_eq!(
                interface.private_ip_address(),
                Some(address.as_str()),
                "case {case:?}: the interface's private address is the mount target's \
                 {address:?}, got {:?}",
                interface.private_ip_address()
            );
            if row.names_ipv4 {
                assert_eq!(
                    address,
                    subnet.address_at(40),
                    "case {case:?}: a named IpAddress must be the one assigned, got {address:?}"
                );
            }
            assert!(
                subnet.holds(&address),
                "case {case:?}: the address lies inside the subnet's block {}, got {address:?}",
                subnet.cidr_block
            );
        }
        let carries_ipv6 = matches!(
            row.ip_address_type,
            Some(value)
                if value == state::IP_ADDRESS_TYPE_DUAL_STACK
                    || value == state::IP_ADDRESS_TYPE_IPV6_ONLY
        );
        if carries_ipv6 {
            let address = created.string("Ipv6Address");
            assert_eq!(
                ipv6_addresses(&interface),
                vec![address.clone()],
                "case {case:?}: the interface holds exactly the mount target's IPv6 address \
                 {address:?}"
            );
            let prefix = dual_block
                .split_once("::/")
                .map(|(head, _)| head.to_string())
                .unwrap_or_default();
            assert!(
                address.starts_with(&prefix),
                "case {case:?}: the IPv6 address comes out of the subnet's block \
                 {dual_block}, got {address:?}"
            );
        } else {
            assert_eq!(
                created.get("Ipv6Address"),
                &Value::Null,
                "case {case:?}: an address type carrying no IPv6 address reports none, got {:?}",
                created.get("Ipv6Address")
            );
        }

        // ROUND TRIP: the reader serves the same interface identifier, so the value under
        // test is the stored one and not one the create's answer alone carried.
        let described = efs
            .describe_mount_targets(&format!("FileSystemId={file_system_id}"))
            .await;
        assert_eq!(
            described.get("MountTargets")[0]["NetworkInterfaceId"].as_str(),
            Some(network_interface_id.as_str()),
            "case {case:?}: DescribeMountTargets must serve the created NetworkInterfaceId, \
             got {:?}",
            described.get("MountTargets")[0]
        );

        // And the delete takes the interface away with the mount target: the identifier the
        // response carried now names nothing in the account's network.
        let removed = efs
            .delete_mount_target(&created.string("MountTargetId"))
            .await;
        assert_eq!(
            removed.status, 204,
            "case {case:?}: DeleteMountTarget expected 204, got {} {:?}",
            removed.status, removed.body
        );
        let refused = efs
            .ec2()
            .describe_network_interfaces()
            .network_interface_ids(&network_interface_id)
            .send()
            .await
            .err()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: EC2 must hold no interface {network_interface_id} once \
                     the mount target is deleted"
                )
            });
        assert_eq!(
            refused.code(),
            Some(INTERFACE_NOT_FOUND_CODE),
            "case {case:?}: expected {INTERFACE_NOT_FOUND_CODE}, got {:?}",
            refused.code()
        );
    }
}

/// RULE: "The `IPAddressType` must match the IP type of the subnet", so an address type that
/// carries an IPv6 address cannot be served by a subnet with no IPv6 CIDR block: the create is
/// refused with `BadRequest` (400) and the one fixed sentence, nothing is stored for it, and
/// the subnet is left holding no network interface the refused create created.
#[tokio::test]
async fn an_address_type_the_subnet_cannot_serve_is_refused_with_one_fixed_sentence() {
    let efs = Emulator::new();
    let plain = efs.account_subnet(0).await;
    // A second IPv4-only subnet, in a VPC of this account's own, so the rows differ in the
    // subnet and in the VPC as well as in what they ask for.
    let other_vpc = efs
        .ec2()
        .create_vpc()
        .cidr_block("10.123.0.0/16")
        .send()
        .await
        .expect("setup: EC2 must create the VPC")
        .vpc
        .and_then(|vpc| vpc.vpc_id)
        .expect("setup: the created VPC must report its id");
    let elsewhere = efs
        .ec2()
        .create_subnet()
        .vpc_id(&other_vpc)
        .cidr_block("10.123.4.0/24")
        .availability_zone(&plain.zone_name)
        .send()
        .await
        .expect("setup: EC2 must create the subnet")
        .subnet
        .and_then(|subnet| subnet.subnet_id)
        .expect("setup: the created subnet must report its id");

    // (case, the subnet the request names, the body it adds to a create of that subnet)
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "DUAL_STACK in an IPv4-only subnet of the default VPC",
            plain.subnet_id.clone(),
            json!({ "IpAddressType": state::IP_ADDRESS_TYPE_DUAL_STACK }),
        ),
        (
            "DUAL_STACK in an IPv4-only subnet of another VPC",
            elsewhere.clone(),
            json!({ "IpAddressType": state::IP_ADDRESS_TYPE_DUAL_STACK }),
        ),
        (
            "IPV6_ONLY in an IPv4-only subnet",
            plain.subnet_id.clone(),
            json!({ "IpAddressType": state::IP_ADDRESS_TYPE_IPV6_ONLY }),
        ),
        (
            "DUAL_STACK naming an IPv6 address of its own",
            plain.subnet_id.clone(),
            json!({
                "IpAddressType": state::IP_ADDRESS_TYPE_DUAL_STACK,
                "Ipv6Address": "2600:1f14:abcd:ef01::5",
            }),
        ),
    ];

    for (index, (case, subnet_id, extra)) in rows.into_iter().enumerate() {
        let file_system_id = efs
            .available_file_system(&format!("no-dual-stack-{index}"))
            .await;
        let mut body = json!({
            "FileSystemId": file_system_id,
            "SubnetId": subnet_id,
        });
        for (member, value) in extra.as_object().expect("the row's members") {
            body[member] = value.clone();
        }
        let refused = efs.create_mount_target(body).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("BadRequest"),
            "case {case:?}: expected the BadRequest error type, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.string("ErrorCode"),
            "BadRequest",
            "case {case:?}: expected the BadRequest code, got {:?}",
            refused.get("ErrorCode")
        );
        assert_eq!(
            refused.string("Message"),
            state::SUBNET_WITHOUT_DUAL_STACK_MESSAGE,
            "case {case:?}: the refusal carries one fixed sentence, got {:?}",
            refused.get("Message")
        );

        // Nothing was stored, and nothing was created in the account's network either.
        let described = efs
            .describe_mount_targets(&format!("FileSystemId={file_system_id}"))
            .await;
        assert_eq!(
            described.get("MountTargets"),
            &json!([]),
            "case {case:?}: a refused create must store no mount target, got {:?}",
            described.get("MountTargets")
        );
        let in_subnet = efs
            .ec2()
            .describe_network_interfaces()
            .filters(
                ::aws_sdk_ec2::types::Filter::builder()
                    .name("subnet-id")
                    .values(&subnet_id)
                    .build(),
            )
            .send()
            .await
            .expect("EC2 must report the interfaces of the subnet");
        assert_eq!(
            in_subnet.network_interfaces().len(),
            0,
            "case {case:?}: a refused create must create no network interface, got {:?}",
            in_subnet.network_interfaces()
        );
    }

    // The SAME request is served once the subnet has an IPv6 block of its own, so the refusal
    // is about the subnet's addressing and not about the address type.
    let dual = efs.account_subnet(1).await;
    make_dual_stack(&efs, &dual).await;
    let file_system_id = efs.available_file_system("dual-stack-served").await;
    let served = efs
        .create_mount_target(json!({
            "FileSystemId": file_system_id,
            "SubnetId": dual.subnet_id,
            "IpAddressType": state::IP_ADDRESS_TYPE_DUAL_STACK,
        }))
        .await;
    assert_eq!(
        served.status, 200,
        "DUAL_STACK in a dual-stack subnet: expected 200, got {} {:?}",
        served.status, served.body
    );
    assert!(
        served.get("Ipv6Address").is_string(),
        "DUAL_STACK in a dual-stack subnet must report an IPv6 address, got {:?}",
        served.body
    );
}
