// SPDX-License-Identifier: CC0-1.0

//! Which IP addresses a PUBLIC health check may be pointed at, and the sentence
//! one that cannot be reached from the internet is refused with.
//!
//! `HealthCheckConfig$IPAddress`: "Constraints: For a public health check
//! (`EndpointType` of `PUBLIC`, the default), Route 53 can't check the health of
//! endpoints for which the IP address is in local, private, non-routable, or
//! multicast ranges", pointing at RFC 5735 (special-use IPv4 addresses), RFC
//! 6598 (the shared address space) and RFC 5156 (special-use IPv6 addresses). A
//! health check reaches a public endpoint from checkers out on the internet, so
//! an address those checkers cannot route to is one no check could ever report a
//! status for — and that is refused at the request rather than accepted into a
//! health check that can only ever be unhealthy.
//!
//! A PRIVATE health check is the other half of the same member's documentation —
//! "if you specify `IPAddress`, it must be a private IPv4 or IPv6 address",
//! reached from the health check source's own network interfaces — so none of
//! this applies to one.
//!
//! The rule is a property of the ADDRESS, so it is stated once here and asked by
//! every operation that persists a health check's configuration: a create cannot
//! accept an address an update would refuse, nor the other way round.

use ::std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::ops::types::HealthCheckConfig;
use crate::state::health_check_member_given;
use crate::state::health_check_source::ENDPOINT_TYPE_PRIVATE;

/// The FIXED text a private (RFC 1918 / RFC 4193) address pointed at by a
/// non-private health check is refused with, before the address itself.
///
/// The one variable part is the address the request sent, appended verbatim: the
/// sentence names the parameter class that was wrong and the value that was
/// wrong, and claims nothing about what the account holds.
const PRIVATE_ADDRESS_FIXED_TEXT: &str =
    "Invalid parameter : PrivateIP supplied for a non private endpoint health check: ";

/// What a health checker out on the internet can do with an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reachability {
    /// An address a checker can route to: a health check may be pointed at it.
    Routable,
    /// An address in one of the ranges reserved for private use — RFC 1918 for
    /// IPv4, the RFC 4193 unique-local prefix for IPv6. Reachable, but only from
    /// inside the network that uses it, which is what a PRIVATE health check is
    /// for.
    Private,
    /// An address reserved for something other than globally routable unicast —
    /// this network, loopback, link-local, the shared address space, multicast,
    /// broadcast or a reserved block. No endpoint a checker could reach carries
    /// one.
    Forbidden,
}

/// Why `config`'s `IPAddress` cannot be health-checked from the internet, worded
/// as the WHOLE `InvalidInput` (HTTP 400) message, or `None` when it can.
///
/// Answers `None` for a configuration that names no address at all (the check
/// then resolves `FullyQualifiedDomainName` instead) and for a PRIVATE health
/// check, whose address is meant to be a private one.
pub fn refusal(config: &HealthCheckConfig) -> Option<String> {
    if config.endpoint_type.as_deref() == Some(ENDPOINT_TYPE_PRIVATE) {
        return None;
    }
    let address = config.ip_address.as_deref().map(str::trim)?;
    if !health_check_member_given(Some(address)) {
        return None;
    }
    // `IPAddress` carries the pattern that spells an IPv4 or an IPv6 address, so
    // the request boundary has already refused anything else with its own 400;
    // a value this cannot read is left to that check rather than reported here.
    let parsed: IpAddr = address.parse().ok()?;
    match reachability(parsed) {
        Reachability::Routable => None,
        Reachability::Private => Some(format!("{PRIVATE_ADDRESS_FIXED_TEXT}{address}")),
        // The address family is named as the API spells it, and the address is
        // the one the request sent.
        Reachability::Forbidden => {
            let family = if parsed.is_ipv4() { "IPv4" } else { "IPv6" };
            Some(format!("{family} address {address} is forbidden"))
        }
    }
}

/// What a health checker can do with `address`.
fn reachability(address: IpAddr) -> Reachability {
    match address {
        IpAddr::V4(address) => ipv4_reachability(address),
        IpAddr::V6(address) => ipv6_reachability(address),
    }
}

/// Every IPv4 block the member's own documentation points at as one a public
/// health check cannot be created for: the special-use blocks RFC 5735 § 4
/// registers, with the shared address space RFC 6598 reserves, each as its
/// network address and the length of its prefix.
///
/// The PRIVATE-use blocks of that registry are the [`Reachability::Private`]
/// class instead (`Ipv4Addr::is_private`), because the member's documentation
/// gives them a refusal of their own; everything below is registered for
/// something other than globally routable unicast, so no endpoint a checker out
/// on the internet could reach carries one of these addresses — not the
/// infrastructure blocks ("this" network, loopback, the link, the protocol
/// assignments, the relay anycast, multicast, the reserved block with the
/// limited-broadcast address among it, the shared space), and not the blocks
/// reserved for writing about addresses rather than for using them (the
/// benchmarking block and the three TEST-NET blocks, whose addresses are what
/// documentation and test material name).
const RESERVED_IPV4_BLOCKS: &[(Ipv4Addr, u32)] = &[
    // "This" network, the unspecified address among it.
    (Ipv4Addr::new(0, 0, 0, 0), 8),
    // Shared address space (RFC 6598).
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    // Loopback.
    (Ipv4Addr::new(127, 0, 0, 0), 8),
    // Link local.
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    // IETF protocol assignments.
    (Ipv4Addr::new(192, 0, 0, 0), 24),
    // TEST-NET-1.
    (Ipv4Addr::new(192, 0, 2, 0), 24),
    // 6to4 relay anycast.
    (Ipv4Addr::new(192, 88, 99, 0), 24),
    // Network interconnect device benchmark testing.
    (Ipv4Addr::new(198, 18, 0, 0), 15),
    // TEST-NET-2.
    (Ipv4Addr::new(198, 51, 100, 0), 24),
    // TEST-NET-3.
    (Ipv4Addr::new(203, 0, 113, 0), 24),
    // Multicast.
    (Ipv4Addr::new(224, 0, 0, 0), 4),
    // Reserved, the limited-broadcast address among it.
    (Ipv4Addr::new(240, 0, 0, 0), 4),
];

/// The same registry for IPv6: the special-use addresses RFC 5156 lists that are
/// not globally routable unicast, each as its prefix and that prefix's length.
///
/// The unique-local prefix is the [`Reachability::Private`] class instead, as
/// RFC 1918's blocks are on the IPv4 side. The IPv4-mapped block is not here
/// because such an address names an IPv4 endpoint and is judged as one
/// ([`ipv6_reachability`]).
const RESERVED_IPV6_BLOCKS: &[(Ipv6Addr, u32)] = &[
    // The unspecified address, and loopback.
    (Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 0), 127),
    // Teredo.
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 32),
    // ORCHID.
    (Ipv6Addr::new(0x2001, 0x10, 0, 0, 0, 0, 0, 0), 28),
    // Documentation.
    (Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 0), 32),
    // 6to4.
    (Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16),
    // The deprecated 6bone block.
    (Ipv6Addr::new(0x3ffe, 0, 0, 0, 0, 0, 0, 0), 16),
    // Link local unicast.
    (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),
    // Multicast.
    (Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0), 8),
];

/// Whether `address` lies in the block `network/prefix` names.
fn in_ipv4_block(address: Ipv4Addr, network: Ipv4Addr, prefix: u32) -> bool {
    let mask = u32::MAX.checked_shl(u32::BITS - prefix).unwrap_or(0);
    (address.to_bits() & mask) == network.to_bits()
}

/// Whether `address` lies in the block `network/prefix` names.
fn in_ipv6_block(address: Ipv6Addr, network: Ipv6Addr, prefix: u32) -> bool {
    let mask = u128::MAX.checked_shl(u128::BITS - prefix).unwrap_or(0);
    (address.to_bits() & mask) == network.to_bits()
}

/// The IPv4 half: RFC 1918 private use, and the RFC 5735 / RFC 6598 blocks that
/// are not globally routable unicast ([`RESERVED_IPV4_BLOCKS`]).
fn ipv4_reachability(address: Ipv4Addr) -> Reachability {
    if address.is_private() {
        return Reachability::Private;
    }
    if RESERVED_IPV4_BLOCKS
        .iter()
        .any(|(network, prefix)| in_ipv4_block(address, *network, *prefix))
    {
        return Reachability::Forbidden;
    }
    Reachability::Routable
}

/// The IPv6 half: the RFC 4193 unique-local prefix, and the RFC 5156 addresses
/// that are not globally routable unicast ([`RESERVED_IPV6_BLOCKS`]).
fn ipv6_reachability(address: Ipv6Addr) -> Reachability {
    // An IPv4-mapped address (`::ffff:10.0.0.1`), which the member's pattern
    // spells out, names an IPv4 endpoint: the range it lies in is the IPv4 one.
    if let Some(address) = address.to_ipv4_mapped() {
        return ipv4_reachability(address);
    }
    let segments = address.segments();
    // fc00::/7, "unique local addresses", has no stable predicate yet.
    if (segments[0] & 0xfe00) == 0xfc00 {
        return Reachability::Private;
    }
    if RESERVED_IPV6_BLOCKS
        .iter()
        .any(|(network, prefix)| in_ipv6_block(address, *network, *prefix))
    {
        return Reachability::Forbidden;
    }
    Reachability::Routable
}
