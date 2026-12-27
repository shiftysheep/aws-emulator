// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a web function endpoint is published under: the value every endpoint reader
//! reports as `domainName`.
//!
//! RULE: `domainName` is "the domain name assigned to the endpoint" (source:
//! `smithy_query(query="shape", shape="DomainName,FunctionEndpointSummary")`, targeted by
//! `FunctionEndpointSummary$domainName`, `RegionalEndpoint$domainName` and the three endpoint
//! responses' own member), and that address is the WHOLE DATA PLANE of the endpoint: a client
//! reads it off the endpoint and issues its HTTP request to it. A published address is
//! therefore an address A CLIENT DIALS AS GIVEN, so it has to lead back to this emulator — the
//! `host:port` of the listener the core opened for this very endpoint
//! ([`super::endpoint_plane`]), read through the tree's one reading of what a service publishes
//! for a resource served on a listener of its own
//! (`service_common::data_plane_addressing::published_listener_authority_reached_at`).
//!
//! A name in the zone AWS publishes its own endpoints in, and a name this service composed in
//! any other zone, is NOT published: nothing on the machine this emulator runs on resolves
//! either, so a client that followed one reaches no endpoint at all and cannot discover that
//! from the control plane, which reports the endpoint `Active`. The modelled `@pattern` on
//! `DomainName` describes the public DNS name AWS assigns in a zone it serves; this emulator
//! serves no such zone, and a value matching that pattern that resolves nowhere is not a
//! domain name assigned to anything. The member carries the address the endpoint ANSWERS at,
//! which is what the member is read for.
//!
//! The port is part of that address: one listener per endpoint, so the address identifies the
//! endpoint on its own and a client appends nothing but its own path to it.

use ::service_common::data_plane_addressing::{addressed_port, host_only, names_the_loopback_interface};

/// Whether `value` is an address this emulator SERVES an endpoint at: a `host:port` whose host
/// names an interface the core binds its listeners on and whose port is a port a client dials.
///
/// The predicate a published `domainName` is held to — the half of the rule that can be decided
/// from the value alone. The host is read through the tree's one reading of which hosts name
/// the interface the core binds on
/// (`service_common::data_plane_addressing::names_the_loopback_interface`), which is where every
/// listener of this emulator is opened unless the operator named another address.
#[must_use]
pub fn is_a_served_endpoint_address(value: &str) -> bool {
    let Some(port) = addressed_port(Some(value)) else {
        return false;
    };
    if !(1..=i32::from(u16::MAX)).contains(&port) {
        return false;
    }
    let host = host_only(value);
    !host.is_empty() && names_the_loopback_interface(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the value a web function endpoint publishes as its `domainName` is an address this
    /// emulator answers at — a host naming the interface the core binds on, and the port of the
    /// endpoint's own listener — so a value naming any other host, or no port at all, is not one
    /// this service publishes.
    ///
    /// The rows span what the reading generalises over: the address forms a core listener is
    /// published at (an IPv4 literal, a bracketed IPv6 one, the loopback name, a name under the
    /// loopback zone), the case a host is written in, a host of AWS's own, a public name of the
    /// shape AWS assigns, a host naming no interface of this machine, an address carrying no
    /// port, and the port bounds with one value past each of them.
    #[test]
    fn a_published_endpoint_address_is_one_this_emulator_answers_at() {
        // (case, the value, whether this emulator serves an endpoint at it)
        let rows: &[(&str, &str, bool)] = &[
            ("a loopback listener", "127.0.0.1:38001", true),
            ("another loopback address", "127.0.0.2:38001", true),
            ("a bracketed IPv6 listener", "[::1]:40127", true),
            ("the loopback name with a port", "localhost:8443", true),
            ("a name under the loopback zone", "ep.orders.us-west-2.lambda.localhost:8443", true),
            ("the loopback name in another case", "LOCALHOST:8443", true),
            ("the highest port", "127.0.0.1:65535", true),
            ("the lowest port", "127.0.0.1:1", true),
            ("a port past the highest", "127.0.0.1:65536", false),
            ("no port at all", "127.0.0.1", false),
            ("a dotted name carrying no port", "ep.orders.us-west-2.lambda.localhost", false),
            ("the public name AWS assigns", "30a3d3b458495b83c7b222404a451600.lambda-web.us-west-2.on.aws", false),
            ("a host of AWS's own with a port", "lambda.us-west-2.amazonaws.com:443", false),
            ("a routable host", "10.0.0.1:38001", false),
            ("a port with no host", ":38001", false),
            ("nothing at all", "", false),
        ];
        for (case, value, served) in rows {
            let decided = is_a_served_endpoint_address(value);
            assert_eq!(
                decided, *served,
                "case {case:?}: expected {value:?} to be an address this emulator serves \
                 {served}, got {decided}"
            );
        }
    }
}
