// SPDX-License-Identifier: CC0-1.0

//! The ELASTIC NETWORK INTERFACE a mount target is reached through, in the service that OWNS
//! network interfaces.
//!
//! `CreateMountTarget` "creates a new network interface in the subnet" beside the mount
//! target, and `MountTargetDescription$NetworkInterfaceId` is "the ID of the network
//! interface that Amazon EFS created when it created the mount target" — so that interface is
//! an Amazon EC2 resource of the caller's own account, not a value of this service's. It is
//! therefore CREATED there ([`create_mount_target_interface`]) and removed there again when
//! the mount target goes ([`release_mount_target_interface`]), over the same in-process
//! callback the subnet is resolved through ([`super::ec2_subnets`]), so this crate names no
//! other service's crate and nothing leaves the process.
//!
//! An identifier this service only minted would name no interface at all: a client that takes
//! `NetworkInterfaceId` and asks EC2 about it — the documented way to inspect or manage a
//! mount target's addressing, its groups and its permissions — would be told the interface
//! does not exist, and nothing would hold the mount target's address in the subnet.
//!
//! The ADDRESSES are the owner's to assign for the same reason: "Amazon EFS assigns a free
//! address in the subnet (in the same way that the Amazon EC2 CreateNetworkInterface call does
//! when a request does not specify a primary private IP address)". So an address the request
//! NAMED is passed through and any other is read back off the interface EC2 answered with,
//! which also makes the owner of the subnet — the one holder of every address in it — the one
//! that decides whether an address is free.

/// What a mount target's network interface is asked to carry out of its subnet's IPv6 range.
#[derive(Debug, Clone)]
pub enum RequestedIpv6 {
    /// The address the request named.
    Named(String),
    /// Whatever address the owner assigns out of the subnet's own range.
    Assigned,
}

/// One network interface this service created for a mount target, exactly as Amazon EC2
/// answered the create that made it.
///
/// Only what the OWNER reported is kept: the identifier `NetworkInterfaceId` reports and the
/// delete releases, and the addresses it assigned out of the subnet's ranges, which are the
/// addresses `IpAddress`/`Ipv6Address` report.
#[derive(Debug, Clone)]
pub struct MountTargetInterface {
    /// `eni-…`, as EC2 minted it.
    pub network_interface_id: String,
    /// The interface's primary private IPv4 address.
    pub ip_address: Option<String>,
    /// The first IPv6 address the interface holds.
    pub ipv6_address: Option<String>,
}

/// Why the owner of network interfaces created none, as its own answer says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterfaceNotCreated {
    /// The owner reports the address the request named as one something in the subnet's VPC
    /// already holds (`InvalidIPAddress.InUse`).
    AddressInUse,
    /// The subnet has fewer free addresses than the request asked for
    /// (`InsufficientFreeAddressesInSubnet`).
    NoFreeAddresses,
    /// The account has reached the number of network interfaces it may hold
    /// (`NetworkInterfaceLimitExceeded`).
    LimitExceeded,
    /// Nothing was created: the owner refused the create for another reason, or could not be
    /// asked at all.
    Unavailable,
}

/// EC2's error code for an address something in the account already holds.
const ADDRESS_IN_USE_CODE: &str = "InvalidIPAddress.InUse";

/// EC2's error code for a subnet with fewer free addresses than the request asked for.
const INSUFFICIENT_FREE_ADDRESSES_CODE: &str = "InsufficientFreeAddressesInSubnet";

/// EC2's error code for a create past the number of network interfaces the account may hold.
const INTERFACE_LIMIT_EXCEEDED_CODE: &str = "NetworkInterfaceLimitExceeded";

/// The description the network interface of a mount target carries: a sentence naming the
/// service that created the interface and the file system whose mount target answers on it,
/// which is what a client reconciling a file system against the owner of network interfaces
/// recognises its interfaces by.
#[must_use]
pub fn mount_target_interface_description(file_system_id: &str, mount_target_id: &str) -> String {
    format!("EFS mount target for {file_system_id} ({mount_target_id})")
}

/// Create the elastic network interface a mount target is reached through, in the service that
/// OWNS network interfaces, and report the identifier and addresses it answered with.
///
/// The interface is given the subnet the mount target is placed in, the security groups the
/// request named — "If the request provides SecurityGroups, this network interface is
/// associated with those security groups" — and the addresses below; everything else about it
/// is the owner's to decide.
///
/// Called with this service's store RELEASED, so no guard is held across the hop, and only
/// once every refusal that does not depend on the owner has been applied, so a request this
/// service already refuses creates nothing.
pub async fn create_mount_target_interface(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    subnet_id: &str,
    description: &str,
    security_groups: &[String],
    ip_address: Option<&str>,
    ipv6: Option<RequestedIpv6>,
) -> Result<MountTargetInterface, InterfaceNotCreated> {
    let Some(client) = super::ec2_subnets::ec2(ctx, region) else {
        ::tracing::warn!(
            "the request names no Region label, so no network interface can be created for \
             the mount target"
        );
        return Err(InterfaceNotCreated::Unavailable);
    };
    let mut request = client
        .create_network_interface()
        .subnet_id(subnet_id)
        .description(description)
        .set_groups(Some(security_groups.to_vec()));
    if let Some(address) = ip_address {
        request = request.private_ip_address(address);
    }
    match ipv6 {
        Some(RequestedIpv6::Named(address)) => {
            request = request.ipv6_addresses(
                ::aws_sdk_ec2::types::InstanceIpv6Address::builder()
                    .ipv6_address(address)
                    .build(),
            );
        }
        // One address, which the owner picks out of the subnet's IPv6 range.
        Some(RequestedIpv6::Assigned) => request = request.ipv6_address_count(1),
        None => {}
    }
    match request.send().await {
        Ok(created) => {
            let interface = created
                .network_interface
                .ok_or(InterfaceNotCreated::Unavailable)?;
            let network_interface_id = interface
                .network_interface_id
                .ok_or(InterfaceNotCreated::Unavailable)?;
            Ok(MountTargetInterface {
                network_interface_id,
                ip_address: interface.private_ip_address,
                ipv6_address: interface
                    .ipv6_addresses
                    .iter()
                    .flatten()
                    .find_map(|address| address.ipv6_address.clone()),
            })
        }
        Err(error) => {
            let code = ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error)
                .unwrap_or_default()
                .to_string();
            // At `warn`: a mount target that cannot be given an interface cannot be created
            // at all, and this IS why.
            ::tracing::warn!(
                %region,
                %subnet_id,
                %code,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the network interface for a mount target could not be created in EC2"
            );
            // The owner's own verdict decides which refusal the caller is answered with.
            Err(match code.as_str() {
                ADDRESS_IN_USE_CODE => InterfaceNotCreated::AddressInUse,
                INSUFFICIENT_FREE_ADDRESSES_CODE => InterfaceNotCreated::NoFreeAddresses,
                INTERFACE_LIMIT_EXCEEDED_CODE => InterfaceNotCreated::LimitExceeded,
                _ => InterfaceNotCreated::Unavailable,
            })
        }
    }
}

/// Release the network interface this service created for a mount target: delete it in the
/// service that OWNS network interfaces.
///
/// The interface exists FOR that one mount target — nothing else of the account was ever given
/// it — so the delete that takes the mount target away takes its interface with it. One left
/// behind would go on holding an address of the caller's subnet, go on answering
/// `DescribeNetworkInterfaces` for a mount target that no longer exists and go on blocking the
/// caller's own `DeleteSubnet`. The identifier is the one the create recorded off EC2's own
/// answer, so this deletes the interface EC2 minted and never an identifier of this service's
/// own.
///
/// Called with this service's store RELEASED, so no guard is held across the hop. A hop the
/// owner refused is reported at `warn`: the mount target is gone either way and nothing of
/// this service still claims the interface.
pub async fn release_mount_target_interface(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    network_interface_id: &str,
) {
    if network_interface_id.is_empty() {
        return;
    }
    let Some(client) = super::ec2_subnets::ec2(ctx, region) else {
        ::tracing::warn!(
            "the request names no Region label, so the mount target's network interface \
             cannot be released"
        );
        return;
    };
    if let Err(error) = client
        .delete_network_interface()
        .network_interface_id(network_interface_id)
        .send()
        .await
    {
        ::tracing::warn!(
            %region,
            %network_interface_id,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the network interface of a deleted mount target could not be released in EC2"
        );
    }
}

/// Put the mount target's network interface in `security_groups`, in the service that OWNS
/// that interface.
///
/// `ModifyMountTargetSecurityGroups` "replaces the security groups in effect for the network
/// interface associated with a mount target", so the set is an attribute of an EC2 resource
/// and the replacement is applied THERE (`ec2:ModifyNetworkInterfaceAttribute`, whose own
/// `Groups` is "the new set of groups you specify replaces the current set").
///
/// An EMPTY set is never asked of the owner: "You must specify at least one group"
/// (`ModifyNetworkInterfaceAttribute$Groups`), so there is nothing it could apply and the
/// interface keeps the groups it carries.
///
/// Called with this service's store RELEASED, so no guard is held across the hop.
pub async fn apply_mount_target_interface_groups(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    network_interface_id: &str,
    security_groups: &[String],
) {
    if security_groups.is_empty() || network_interface_id.is_empty() {
        return;
    }
    let Some(client) = super::ec2_subnets::ec2(ctx, region) else {
        ::tracing::warn!(
            "the request names no Region label, so the mount target's security groups cannot \
             be applied to its network interface"
        );
        return;
    };
    if let Err(error) = client
        .modify_network_interface_attribute()
        .network_interface_id(network_interface_id)
        .set_groups(Some(security_groups.to_vec()))
        .send()
        .await
    {
        ::tracing::warn!(
            %region,
            %network_interface_id,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the mount target's security groups could not be applied to its network \
             interface in EC2"
        );
    }
}
