// SPDX-License-Identifier: CC0-1.0

//! The ADDRESSES a hosting name of this service is answered with, and the class every one of
//! them belongs to.
//!
//! `App$defaultDomain` is "the default domain for the Amplify app"
//! (`smithy_query(query="doc",shape="App",member="defaultDomain")`) and `SubDomain$dnsRecord`
//! is "the DNS record for the subdomain" (`(shape="SubDomain",member="dnsRecord")`), reported
//! as `<prefix> CNAME <target>` whose target is the host the subdomain's branch is served on
//! ([`super::hosting_address::hosted_branch_host`]). A client handed either of them does more
//! than dial it: it RESOLVES the name and then copies the answer into infrastructure of its own
//! — an address record in its own zone, a health check, an allow list, a certificate workflow,
//! or a plain check that the hosting edge is published at all.
//!
//! So the ADDRESSES a hosting name resolves to are part of what the API reports, and their
//! CLASS is the requirement: a hosting edge is reached from anywhere on the internet, so every
//! address such a name is answered with is a GLOBALLY ROUTABLE UNICAST address — public address
//! space, as this tree's one reading of that question decides it
//! (`service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public`, over the blocks the IANA
//! Special-Purpose Address Registries mark as not globally reachable). An address reserved for a
//! special purpose — loopback, private use, the shared address space, link-local,
//! documentation, multicast, broadcast or a reserved block — is one no client out on the
//! internet can route to, so a hosting name answered with one is indistinguishable from a name
//! nothing publishes: a record in a customer's zone that chains to it sends that customer's
//! visitors to their own machine, and every client that validates the answer concludes the site
//! is not published.
//!
//! WHICH addresses they are is read in one place ([`hosting_edge_addresses`], whose answer the
//! create persists on the app's record for the resolvers to answer out of): the addresses of
//! that APP's own hosting edge, drawn from a block that carries no special purpose, so what an
//! app's hosting resolves to follows the app and the class holds however this emulator is
//! served — on the loopback interface the core binds by default, on a private or wildcard bind,
//! or under a name an operator serves it at, none of which leaves a routable address to publish.
//!
//! The concrete octets are a per-environment value and are no part of the requirement; what is
//! published is the class, and WHICH app the edge belongs to.
//!
//! Nothing here is DIALLED: a request addressed to one of these hosts is served by the hosting
//! edge at this emulator's own endpoint, under the host a client composed and under the path
//! that names the app and the branch ([`super::hosting_address`]), exactly as before — so the
//! published class costs this emulator no reachability, which is the same position the public
//! addresses of this emulator's EC2 store are published in.

use ::std::net::{IpAddr, Ipv4Addr};

/// The leading octet of the block an app's hosting edge is addressed out of: `3.0.0.0/8`.
///
/// CHOSEN rather than documented: AWS publishes no address for an app's hosting, and the octets
/// of one are a per-environment value. The block is registered to Amazon and carries no special
/// purpose in the IANA IPv4 Special-Purpose Address Registry, so an address out of it is public
/// address space by the tree's own reading of that question
/// (`service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public`) — which is the property a
/// client reads off a resolved hosting name. It is the block the Elastic IP addresses of this
/// emulator's EC2 store are drawn from, for that same reason.
pub const HOSTING_EDGE_BLOCK_FIRST_OCTET: u8 = 3;

/// The addresses the hosting names of the app `app_id` are answered with: the addresses of that
/// app's own hosting EDGE, in the order a resolver that prefers IPv4 answers them.
///
/// ONE address per app today, derived from the app's own id through the workspace's one stable
/// derivation (`::service_common::stable_hex_id`, SHA-256 from the maintained `sha2` crate), so
/// the edge of an app is at the same address on every read without a counter to keep, and two
/// apps of one emulator are published at two addresses. It is an OPAQUE value, not an
/// unguessable one: nothing authenticates on it.
///
/// A SET rather than one address, because that is what a resolver answers a name with and what
/// the register this is published into carries
/// (`::service_common::published_resource_names::PublishedNameAnswer::Addresses`): a hosting
/// edge published over a second family, or at a second address, is answered out of the same
/// member without changing what reads it.
///
/// The host part skips `.0` and `.255`, which no interface is given, exactly as the Elastic IP
/// addresses of this emulator's EC2 store are minted.
#[must_use]
pub fn hosting_edge_addresses(app_id: &str) -> Vec<IpAddr> {
    vec![IpAddr::V4(hosting_edge_address(app_id))]
}

/// The one IPv4 address [`hosting_edge_addresses`] publishes for `app_id`.
fn hosting_edge_address(app_id: &str) -> Ipv4Addr {
    let derived = ::service_common::stable_hex_id(&[HOSTING_EDGE_SEED, app_id]);
    // The leading 24 bits of the derivation, which is what the three octets under the block
    // carry; a derivation this could not read leaves the first address of the block.
    let mixed = derived
        .get(..HOSTING_EDGE_DERIVATION_DIGITS)
        .and_then(|leading| u32::from_str_radix(leading, 16).ok())
        .unwrap_or_default();
    let [_block, second, third, host] = mixed.to_be_bytes();
    Ipv4Addr::new(
        HOSTING_EDGE_BLOCK_FIRST_OCTET,
        second,
        third,
        1 + host % HOST_PART_ADDRESSES,
    )
}

/// What the derivation of an edge address is SEEDED with beside the app's id, so the address of
/// an app's hosting edge is this reading's and collides with no other value derived from the
/// same id.
const HOSTING_EDGE_SEED: &str = "amplify-hosting-edge";

/// How many hexadecimal digits of the derivation the three octets under the block are read off:
/// 24 bits, four bits to the digit.
const HOSTING_EDGE_DERIVATION_DIGITS: usize = 6;

/// How many addresses the host part of an edge address is drawn from: the 256 values of an
/// octet less `.0` and `.255`, which no interface is given.
const HOST_PART_ADDRESSES: u8 = 254;

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every address an app's hosting edge is published at is public address space, and
    /// the edge of one app is published at an address of its own.
    ///
    /// The class itself is asked of the tree's one reading of that question
    /// (`service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public`, which carries the
    /// IANA Special-Purpose Address Registry blocks), the way the sibling suites that assert the
    /// public class of an address ask it — so this pins the CLASS and not this module's own
    /// opinion of it.
    ///
    /// The rows span what the derivation generalises over: the id forms an app id takes (the
    /// minted `d` plus base-36 digits, the shortest and the longest the member's
    /// `length 1..20, pattern ^d[a-z0-9]+$` admits — `smithy_query(query="shape",shape="App")`
    /// — and a value no mint produces), each asserted against the class and against its
    /// neighbours.
    #[test]
    fn an_apps_hosting_edge_is_published_at_a_public_address_of_its_own() {
        // (case, the app id)
        let rows: &[(&str, &str)] = &[
            ("a minted id", "d3adsjnhox5ufr"),
            ("another minted id", "d1kq7m2zb9c4xe"),
            ("the shortest id the model admits", "d1"),
            ("the longest id the model admits", "d123456789abcdefghi"),
            ("an id carrying only letters", "dabcdefghijklm"),
            ("an id no mint produces", "d"),
        ];
        let mut published: Vec<(&str, IpAddr)> = Vec::new();
        for (case, app_id) in rows {
            let addresses = hosting_edge_addresses(app_id);
            assert_eq!(
                addresses.len(),
                1,
                "case {case:?}: expected one edge address, got {addresses:?}"
            );
            for address in &addresses {
                assert!(
                    is_public_address_space(*address),
                    "case {case:?}: expected public address space, got {address:?}"
                );
                let IpAddr::V4(written) = address else {
                    panic!("case {case:?}: expected an IPv4 edge address, got {address:?}");
                };
                assert_eq!(
                    written.octets()[0],
                    HOSTING_EDGE_BLOCK_FIRST_OCTET,
                    "case {case:?}: expected the edge block, got {address:?}"
                );
                let host_part = written.octets()[3];
                assert!(
                    host_part > 0 && host_part < 255,
                    "case {case:?}: no interface is given .0 or .255, got {address:?}"
                );
                published.push((case, *address));
            }
            // The same id derives the same address on every read: the value a client resolved
            // once is the value it resolves again.
            assert_eq!(
                hosting_edge_addresses(app_id),
                addresses,
                "case {case:?}: the edge address is derived from the id alone"
            );
        }
        for (index, (case, address)) in published.iter().enumerate() {
            for (other_case, other) in published.iter().skip(index + 1) {
                assert_ne!(
                    address, other,
                    "case {case:?}: expected an address of its own, got {other_case:?}'s \
                     {other:?}"
                );
            }
        }
    }

    /// RULE, read the other way: the reading above tells an address of the edge block from the
    /// addresses no client out on the internet can route to, so the class the rows are asserted
    /// against is the one that fails for a reserved address.
    ///
    /// The rows span the registry's classes beside the edge block: loopback, private use, the
    /// shared address space, link-local, a documentation block and the reserved space — none of
    /// them written by this crate, all judged by the one reader above.
    #[test]
    fn the_class_the_edge_is_asserted_against_fails_for_a_reserved_address() {
        // (case, the address, whether it is public address space)
        let rows: &[(&str, &str, bool)] = &[
            ("an address of the edge block", "3.160.4.7", true),
            ("the loopback address", "127.0.0.1", false),
            ("private use", "10.4.1.9", false),
            ("the shared address space", "100.64.0.1", false),
            ("link-local", "169.254.3.7", false),
            ("a documentation block", "192.0.2.1", false),
            ("the reserved space", "240.0.0.1", false),
        ];
        for (case, written, expected) in rows {
            let address: IpAddr = written
                .parse()
                .unwrap_or_else(|_| panic!("case {case:?}: {written:?} is an address"));
            let public = is_public_address_space(address);
            assert_eq!(
                public, *expected,
                "case {case:?}: expected {expected} for {written:?}, got {public}"
            );
        }
    }

    /// Whether `address` is PUBLIC ADDRESS SPACE — space a registry allocates, which is the
    /// class a hosting name is answered with — asked of the tree's one reading of that question
    /// over the one address as its own block, the way the sibling suites that assert the public
    /// class of a published address ask it.
    fn is_public_address_space(address: IpAddr) -> bool {
        let prefix_length = match address {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        ::service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public(&format!(
            "{address}/{prefix_length}"
        ))
    }
}
