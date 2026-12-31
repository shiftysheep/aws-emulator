// SPDX-License-Identifier: CC0-1.0

//! WHERE the connection a load balancer opens to a registered target comes FROM — the address
//! that target OBSERVES for it.
//!
//! A load balancer does not hand a target the client's packet: it opens a connection of its own
//! to the address the registration names, and the end that accepts that connection reads an
//! address off it. WHICH address that is follows from one rule, which the target group states:
//!
//! * a group that PRESERVES the client's address is one whose targets observe the connection
//!   coming from the client itself — "indicates whether client IP preservation is enabled"
//!   (`TargetGroupAttribute$Key`, `preserve_client_ip.enabled`);
//! * a group that does not is one whose targets observe it coming from the LOAD BALANCER's own
//!   node — the service-managed network interface this service placed in the target's own subnet
//!   ([`super::service_interfaces`]), which is the end that opened the connection.
//!
//! WHICH groups preserve it is the family's ([`preserves_client_ip`]): an Application Load
//! Balancer terminates the client's connection and opens its own, so its targets never observe
//! the client — which is the whole reason `X-Forwarded-For` exists
//! ([`crate::service::forwarded_for`]) — a Network Load Balancer's targets observe whichever
//! that attribute names, and a Gateway Load Balancer's appliances are handed the client's own
//! packet.
//!
//! The node's address is READ off the account's EC2 inventory at the instant the connection is
//! opened — the same interface records `DescribeNetworkInterfaces` answers with and the same ones
//! the firewall governing that connection is read against ([`super::target_reachability`]) — and
//! never minted here. A load balancer whose interfaces this emulator holds nothing about names no
//! address, which is a connection whose source nothing can report rather than one from an address
//! invented for it.
//!
//! Every read here is made with NO guard of this service's store held and changes nothing.

use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use super::target_servers::INSTANCE_TARGET_TYPE;
use super::{LoadBalancerFamily, TargetGroupRecord};

/// The attribute that says whether a Network Load Balancer's targets observe the CLIENT's own
/// address on the connection they are reached by ([`super::attribute_catalogs`] carries its
/// domain and the value a group that never set it has).
pub const PRESERVE_CLIENT_IP: &str = "preserve_client_ip.enabled";

/// Whether the targets of `group` observe the CLIENT's address on the connection the load
/// balancer opens to them, rather than the load balancer node's own.
///
/// The family decides, as this module's header states it: never for an Application Load
/// Balancer, always for a Gateway Load Balancer, and whatever [`PRESERVE_CLIENT_IP`] says for a
/// Network Load Balancer — read through the group's own collection
/// ([`TargetGroupRecord::effective_attribute`]), so the value this answers is the value a read of
/// that attribute reports, defaults included.
#[must_use]
pub fn preserves_client_ip(group: &TargetGroupRecord) -> bool {
    match group.family() {
        // The load balancer terminates the client's connection and opens its own to the target.
        LoadBalancerFamily::Application => false,
        // The client's own packet reaches the appliance, encapsulated.
        LoadBalancerFamily::Gateway => true,
        // "The value is true or false" — and a group that set it to neither carries the default
        // its own catalog entry states.
        LoadBalancerFamily::Network => group
            .effective_attribute(PRESERVE_CLIENT_IP)
            .is_none_or(|value| !value.eq_ignore_ascii_case("false")),
    }
}

/// The address of the load balancer NODE that opens the connection to the registration
/// `target_id` of a `target_type` group, where `interface_ids` are the load balancer's own
/// interfaces ([`super::target_reachability::ConnectionSource::interface_ids`]).
///
/// The node in the TARGET's own subnet, because that is the interface a connection to an address
/// of that subnet leaves from; a load balancer holding no interface there is one whose connection
/// comes from the first interface it does hold, in the one order this store keeps them in, so two
/// reads of one registration answer the same address. `None` for a load balancer this emulator
/// holds no interface of, and for one whose interfaces hold no address at all.
#[must_use]
pub fn node_address_toward<Eng: Send + Sync + 'static>(
    engine: &Eng,
    target_type: &str,
    target_id: &str,
    interface_ids: &[String],
) -> Option<String> {
    if interface_ids.is_empty() {
        return None;
    }
    // Nothing of this emulator holds the account's network, so no interface can be read.
    let state = ec2::service_state(engine)?;
    let store = state.lock();
    let reached = target_subnets(&store, target_type, target_id);
    let mut anywhere: Option<String> = None;
    for interface_id in interface_ids {
        let Some(interface) = store.network_interfaces.get(interface_id) else {
            continue;
        };
        let Some(address) = private_address_of(interface) else {
            continue;
        };
        let in_the_targets_subnet = interface
            .subnet_id
            .as_deref()
            .is_some_and(|subnet_id| reached.iter().any(|held| held == subnet_id));
        if in_the_targets_subnet {
            return Some(address);
        }
        if anywhere.is_none() {
            anywhere = Some(address);
        }
    }
    anywhere
}

/// The first private IPv4 address one interface holds, which is the address a connection it
/// opens comes from.
fn private_address_of(interface: &ec2_types::NetworkInterface) -> Option<String> {
    interface.private_ip_address.clone().or_else(|| {
        interface
            .private_ip_addresses
            .iter()
            .flatten()
            .find_map(|address| address.private_ip_address.clone())
    })
}

/// The subnets the resource one registration names sits in: those of the interfaces attached to
/// an instance it names, and that of the interface holding an address it names.
///
/// Read the way the groups GOVERNING a registration are
/// ([`super::target_reachability`]), over the account's interfaces in the one order this store
/// holds them in.
fn target_subnets(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    target_type: &str,
    target_id: &str,
) -> Vec<String> {
    if target_type == INSTANCE_TARGET_TYPE {
        return store
            .network_interfaces
            .values()
            .filter(|interface| {
                interface
                    .attachment
                    .as_ref()
                    .and_then(|attachment| attachment.instance_id.as_deref())
                    == Some(target_id)
            })
            .filter_map(|interface| interface.subnet_id.clone())
            .collect();
    }
    store
        .network_interfaces
        .values()
        .find(|interface| {
            super::host_counts::interface_addresses_of(interface)
                .iter()
                .any(|held| held == target_id)
        })
        .and_then(|interface| interface.subnet_id.clone())
        .into_iter()
        .collect()
}
