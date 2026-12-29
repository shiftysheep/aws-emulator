// SPDX-License-Identifier: CC0-1.0

//! The DNS NAME a proxy publishes, and WHY it is a host this process answers on.
//!
//! `CreateProxyResponse$dnsName` is "The DNS name of the proxy", and `GetProxy`, `ListProxies`
//! and `UpdateProxyNetworkConfiguration` report the same value. It is no label a client only
//! reads: a client takes it, hands it to ITS OWN resolver and then dials whatever comes back.
//!
//! RULE: the value carries the HOST of the one endpoint this emulator is served at
//! ([`announced_dns_name`], over the workspace's one reading of that question —
//! [`addressing::announced_dns_host`]), because that is the only host a client that resolves it
//! reaches this process at.
//!
//! Two kinds of value are therefore never published here:
//!
//! * a name in a zone AWS publishes its own endpoints in — a client that resolved one would
//!   leave the emulated environment carrying the credentials it holds;
//! * a name COMPOSED by prepending labels of this service's own to a zone, the loopback zone
//!   included: a resolver answers the single label that zone reserves and not labels somebody
//!   prepended to it, so such a name is resolvable inside this process alone and resolves, for
//!   the client the member exists for, to nothing at all.
//!
//! WHICH proxy a reply is about is read off the members that carry a proxy's identity — `arn`
//! and `name`, which every one of those replies also carries, and which an identifier a caller
//! names a proxy by is built from — so nothing is lost by publishing an address rather than an
//! identity in the member a client DIALS. The member carries no port, exactly as the name AWS
//! publishes carries none, so a client completes it with the port of the protocol it speaks.
//!
//! Nothing serves Envoy traffic at that host: this slice of the service is its control plane,
//! and a socket that accepted a connection and spoke no protocol would be worse than none, so
//! none is opened. What the member states is where this emulator answers, which is the one
//! address of it a client holds.
//!
//! Nothing of a REQUEST moves the answer: where this emulator is served is a property of the
//! PROCESS, so a create, a read, a listing and a network update all publish the same host, and
//! a caller-written `Host` header cannot put the value in a zone that caller chose.

use ::service_common::data_plane_addressing as addressing;
use ::smithy_server_runtime::OperationContext;

/// The name a proxy publishes as its `dnsName`, for the emulator serving `ctx`: the host of the
/// endpoint this process answers its whole surface at ([`published_dns_host`]).
#[must_use]
pub fn announced_dns_name(ctx: &OperationContext<'_>) -> String {
    published_dns_host(ctx.endpoint().as_str())
}

/// The host a proxy is published at for an emulator whose own endpoint is `served_base`: that
/// base's host, with no scheme, no path and no port, because the member carries a name a client
/// completes with the port of the protocol it speaks.
///
/// The workspace's one reading of that question ([`addressing::announced_dns_host`]), applied to
/// the address this emulator is SERVED at ([`OperationContext::endpoint`], "the base URL a later
/// request addresses… Callers send normally signed requests to it"): an emulator served on no
/// endpoint at all (one embedded in another process, whose base names a host RFC 6761 reserves
/// against resolution), and one reached at an address no client can dial a name at (a bracketed
/// IPv6 literal, which no hostname carries, or a wildcard address naming no one interface),
/// publish the zone that RFC reserves for the loopback interface instead
/// ([`addressing::LOOPBACK_ZONE`]) — the interface the core binds its listeners on, and the only
/// name left that leads back here.
///
/// Read off the SERVED base and not off the host a request STATED, because where this emulator
/// answers is a property of the PROCESS: a caller-written host would otherwise decide the address
/// this service publishes, and a client that resolved it would leave this emulator for whatever
/// answers there.
#[must_use]
pub fn published_dns_host(served_base: &str) -> String {
    addressing::announced_dns_host(served_base)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the published name is the host this emulator is served at, whatever form its
    /// endpoint base takes — never a port, a scheme, a bracketed literal no hostname carries, an
    /// address naming every interface at once, or a host AWS publishes its own endpoints at.
    ///
    /// The rows span the forms that base takes: a loopback literal with a port (the form a bind
    /// address is written in), the loopback NAME with another port, a dotted name an operator
    /// serves this emulator under, a single-label name with no port, a routable address, a
    /// wildcard bind, a bracketed IPv6 literal, the base of an emulator served on no port at
    /// all, and a base in a zone AWS serves.
    #[test]
    fn a_proxy_is_published_at_the_host_this_emulator_is_served_at() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the host it publishes)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("the loopback name", "https://localhost:39355", "localhost"),
            (
                "a dotted name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            ("a single-label name", "https://emulator-host", "emulator-host"),
            ("a routable address", "https://198.51.100.7:8443", "198.51.100.7"),
            ("the IPv4 wildcard bind", "https://0.0.0.0:9297", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone AWS serves",
                "https://elb-proxy.us-west-2.on.aws",
                loopback,
            ),
        ];
        for (case, base, want) in rows {
            let published = published_dns_host(base);
            assert_eq!(
                published, *want,
                "case {case:?}: expected {want:?}, got {published:?}"
            );
            // A value a client resolves and dials: a host and nothing else, naming no endpoint
            // of AWS's own and naming one interface rather than every interface at once.
            assert!(
                addressing::is_announceable_host(&published),
                "case {case:?}: {published:?} must be a host a client can resolve and dial"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: {published:?} must name no endpoint of AWS's own"
            );
        }
    }
}
