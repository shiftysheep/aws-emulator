// SPDX-License-Identifier: CC0-1.0

//! A cluster's master node: the address Amazon EMR gives it and the DNS name the cluster
//! reports for it.
//!
//! `Cluster$MasterPublicDnsName` is the DNS name of the master node — the private DNS
//! name while the cluster runs on a private subnet, the public one while it runs on a
//! public subnet. A master node is one Amazon EC2 instance, and WHICH of the two names a
//! cluster reports follows the node Amazon EC2 launched for it
//! ([`super::ClusterRecord::master_public_dns_name`]):
//!
//! * a node on a PRIVATE subnet holds a private address alone, and is named by the
//!   Amazon-provided private hostname of it — `ip-` followed by that address and the Region's
//!   private DNS domain, as AWS builds it, which is the very `PrivateDnsName` `ListInstances`
//!   reports for that node;
//! * a node on a PUBLIC subnet holds a public address too, and its public name is an address a
//!   client DIALS. No public address of this process is reachable, so the one address such a
//!   node can be reached at is the endpoint this emulator answers on
//!   ([`served_master_host`]) — a name, never an address literal.
//!
//! The private name is decided when the cluster is LAUNCHED and kept on its record
//! ([`super::ClusterRecord`]) for a cluster this emulator launched no instance for, so every
//! later read reports the same name and no two clusters of the account hold the same address.
//! WHEN a cluster reports a name at all: only once the clock has brought the master node up.

/// How many host addresses one `10.0.<subnet>.0/24` of the master network offers: the
/// first and the last address of an IPv4 subnet are its network and broadcast addresses,
/// so neither is given to a node.
const HOSTS_PER_SUBNET: u64 = 254;

/// The one Region whose Amazon-provided private hostnames carry the short private domain
/// rather than one built from the Region name.
const EC2_INTERNAL_REGION: &str = "us-east-1";

/// The private IPv4 address the master node of the `sequence`-th cluster of this account
/// holds.
///
/// The addresses are laid out over `10.0.0.0/16` — one of the ranges RFC 1918 reserves
/// for private use, which is what an Amazon EC2 instance holds a private address out of —
/// one host address per cluster in launch order, skipping each subnet's network and
/// broadcast address.
fn master_private_ip_address(sequence: u64) -> String {
    let host = sequence.saturating_sub(1);
    let subnet = (host / HOSTS_PER_SUBNET) % 256;
    let address = host % HOSTS_PER_SUBNET + 1;
    format!("10.0.{subnet}.{address}")
}

/// The private DNS domain of `region`: the suffix every Amazon-provided private hostname
/// in it carries.
///
/// AWS uses `ec2.internal` in `us-east-1` and `<region>.compute.internal` in every other
/// Region (Amazon VPC User Guide, "DHCP option sets").
fn private_dns_domain(region: &str) -> String {
    if region == EC2_INTERNAL_REGION {
        "ec2.internal".to_string()
    } else {
        format!("{region}.compute.internal")
    }
}

/// The DNS name the master node of the `sequence`-th cluster of this account carries in
/// `region`.
///
/// AWS builds the `ip-name` style hostname as `ip-` followed by the node's private
/// address with its dots replaced by dashes, then the Region's private DNS domain
/// ([`private_dns_domain`]) — Amazon EC2 User Guide, "Amazon EC2 instance hostname
/// types".
pub fn master_dns_name(region: &str, sequence: u64) -> String {
    let host = master_private_ip_address(sequence).replace('.', "-");
    format!("ip-{host}.{domain}", domain = private_dns_domain(region))
}

/// The host this emulator ANSWERS on for the request being served, as a NAME a client can
/// resolve, or `None` when it answers on none.
///
/// What a cluster on a PUBLIC subnet names its master node by: `Cluster$MasterPublicDnsName`
/// is "the public DNS name" there, an address a client DIALS, and no public address of this
/// process is reachable — so the one address such a node can be reached at is the endpoint
/// this emulator answers on ([`super::ClusterRecord::master_public_dns_name`]).
///
/// Both halves are the tree's one reading of their question
/// ([`::service_common::data_plane_addressing`]):
///
/// * WHICH authority this emulator answers on, in the order every announced address here
///   resolves it — the emulator's OWN endpoint when the request addressed it (a client that
///   resolves nothing else) and otherwise the address this process is served at, which is what
///   an in-process call of another service is told;
/// * how that authority is SPELLED for a member carrying a name
///   ([`::service_common::data_plane_addressing::announced_dialable_authority`]): an address
///   literal of the loopback interface becomes the name RFC 6761 reserves for that interface,
///   which is the same socket under a name a client can resolve and put in a host field. The
///   PORT is dropped, because what this member names is a host.
pub fn served_master_host(ctx: &::smithy_server_runtime::OperationContext<'_>) -> Option<String> {
    let parts = ctx.parts();
    let header = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|host| host.to_str().ok());
    let authority = ::service_common::data_plane_addressing::reached_emulator_endpoint(
        &parts.uri.to_string(),
        header,
    )
    .or_else(|| {
        ::service_common::data_plane_addressing::served_endpoint_authority(ctx.endpoint().as_str())
    })?;
    let dialable =
        ::service_common::data_plane_addressing::announced_dialable_authority(&authority);
    Some(::service_common::data_plane_addressing::host_only(&dialable).to_string())
}
