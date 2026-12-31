// SPDX-License-Identifier: CC0-1.0

//! Which NETWORK TYPES a subnet, and a group of subnets, supports — read off the address
//! families the subnets are addressed in.
//!
//! `Subnet$SupportedNetworkTypes` is "the network types supported by this subnet. Returns
//! an array of strings that can include 'ipv4', 'ipv6', or both, indicating whether the
//! subnet supports IPv4 only, IPv6 only, or dual-stack deployments", and
//! `SubnetGroup$SupportedNetworkTypes` is "the network types supported by this subnet
//! group ... indicating the IP address types that can be used for clusters deployed in
//! this subnet group". So which types a subnet offers FOLLOWS from the address families it
//! is addressed in, and each type it reports is one DEPLOYMENT its blocks can carry — the
//! three the member's own documentation lists, which are the three values the modelled
//! `NetworkType` enum declares: 'ipv4' for an IPv4-only deployment, 'ipv6' for an IPv6-only
//! one, and 'dual_stack' for a dual-stack one, which only a subnet addressed in BOTH families
//! can carry (and which is what such a subnet reports beside its IPv4 deployment). A cluster's
//! own addressing is reported with those same values (`Cluster$NetworkType`: "Returns 'ipv4'
//! for IPv4 only, 'ipv6' for IPv6 only, or 'dual-stack' if the cluster supports both"), so
//! what a group says it can carry and what a cluster says it is are read in one vocabulary.
//!
//! Those blocks belong to Amazon EC2's record of the subnet, so they are read off what that
//! service answered ([`super::subnet_placement`]) and nothing is chosen here — which is why
//! the member is reported at all rather than invented. They are read off it AT ANSWER TIME:
//! a block associated with a subnet after the group naming it was written changes what the
//! group can carry, so every answer refreshes them ([`addressed_now`]).
//!
//! The same AWS rule is implemented for the sibling services whose own subnet groups publish
//! the member — `service-com-amazonaws-elasticache-amazonelasticachev9`'s
//! `src/state/network_types.rs` and `service-com-amazonaws-docdb-amazonrdsv19`'s
//! `src/state/ec2_subnets.rs`. A service crate does not depend on another service crate, and
//! the shared contract this crate does share with them
//! (`service_common::network`) is documentation only, so each
//! states the derivation for its own model; the note is here so the copies can be kept in
//! agreement, and consolidating them into a shared helper is a refactor of its own.

/// `NetworkType` `ipv4`, the type a subnet addressed in IPv4 offers. One of the modelled
/// enum's values (the generated `crate::ops::types::NETWORK_TYPE_VALUES` catalog:
/// `dual_stack`, `ipv4`, `ipv6`).
pub const NETWORK_TYPE_IPV4: &str = "ipv4";

/// `NetworkType` `ipv6`; see [`NETWORK_TYPE_IPV4`].
pub const NETWORK_TYPE_IPV6: &str = "ipv6";

/// `NetworkType` `dual_stack`, the type of a deployment reachable in BOTH families.
pub const NETWORK_TYPE_DUAL_STACK: &str = "dual_stack";

/// The network types a subnet addressed in these families supports, in the order the
/// modelled `NetworkType` enum declares them.
///
/// One entry per DEPLOYMENT the subnet can carry, which is what the member reports:
/// "indicating whether the subnet supports IPv4 only, IPv6 only, or dual-stack deployments".
/// A subnet addressed in ONE family carries only the deployment of that family, and one
/// addressed in BOTH carries an IPv4 deployment and a DUAL-STACK one — the pair the service
/// reports for such a subnet, rather than an `ipv6` entry beside them: a cluster given both
/// kinds of address is a dual-stack cluster, which is the value
/// [`NETWORK_TYPE_DUAL_STACK`] names.
///
/// A subnet Amazon EC2 reports no block of either family for supports none: there is no
/// address a node in it could be reached at, and a type is not invented for it.
pub fn subnet_network_types(ipv4: bool, ipv6: bool) -> Vec<String> {
    match (ipv4, ipv6) {
        (true, true) => vec![
            NETWORK_TYPE_IPV4.to_string(),
            NETWORK_TYPE_DUAL_STACK.to_string(),
        ],
        (true, false) => vec![NETWORK_TYPE_IPV4.to_string()],
        (false, true) => vec![NETWORK_TYPE_IPV6.to_string()],
        (false, false) => Vec::new(),
    }
}

/// Whether subnets reporting the network types `supported` are addressed in the family
/// `family` (one of [`NETWORK_TYPE_IPV4`] / [`NETWORK_TYPE_IPV6`]).
///
/// The inverse of [`subnet_network_types`]: a reported type names a DEPLOYMENT, and the
/// dual-stack one is carried by exactly the subnets addressed in both families, so it answers
/// for either family. Read where a cluster's requested addressing has to be matched against
/// the blocks the subnets really carry.
pub fn carries_family(supported: &[String], family: &str) -> bool {
    supported
        .iter()
        .any(|supported| supported == family || supported == NETWORK_TYPE_DUAL_STACK)
}

/// The subnets `stored` names as they are addressed NOW: each one's network types replaced by
/// the ones `current` holds for it, and left as stored where that answer holds none.
///
/// A subnet's address families are the owning service's record to change — a block can be
/// associated with a subnet, and disassociated again, long after the group naming it was
/// written — so every answer that reports them refreshes the placement it holds against that
/// service ([`super::subnet_placement::current_subnet_network_types`]) instead of reporting a
/// list frozen when the group was stored. What was stored is the fallback for the subnets
/// nothing could be learned about, so an unreachable owner changes no answer.
pub fn addressed_now(
    stored: &[super::StoredSubnet],
    current: &std::collections::BTreeMap<String, Vec<String>>,
) -> Vec<super::StoredSubnet> {
    stored
        .iter()
        .map(|subnet| match current.get(&subnet.identifier) {
            Some(supported) => super::StoredSubnet {
                supported_network_types: supported.clone(),
                ..subnet.clone()
            },
            None => subnet.clone(),
        })
        .collect()
}

/// The network types a subnet group holding `subnets` supports: the ones EVERY one of its
/// subnets supports, in the order the subnets report them.
///
/// The intersection rather than the union, because "MemoryDB uses that subnet group to
/// choose a subnet and IP addresses within that subnet to associate with your nodes"
/// (`CreateSubnetGroup`): a type one subnet of the group cannot carry is not one a cluster
/// deployed in the group can be given. A group holding no subnet supports none.
pub fn group_network_types(subnets: &[super::StoredSubnet]) -> Vec<String> {
    let mut remaining = subnets.iter();
    let Some(first) = remaining.next() else {
        return Vec::new();
    };
    let mut shared = first.supported_network_types.clone();
    for subnet in remaining {
        shared.retain(|supported| subnet.supported_network_types.contains(supported));
    }
    shared
}

/// `supported` as a modelled `NetworkTypeList` member reports it: absent when there is
/// nothing to report, rather than an empty list.
pub fn reported_network_types(supported: Vec<String>) -> Option<Vec<String>> {
    (!supported.is_empty()).then_some(supported)
}
