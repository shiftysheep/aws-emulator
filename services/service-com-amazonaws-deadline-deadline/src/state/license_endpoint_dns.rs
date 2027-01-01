// SPDX-License-Identifier: CC0-1.0

//! Where a license endpoint is ANNOUNCED: the `dnsName` a read of one reports.
//!
//! `GetLicenseEndpointResponse$dnsName` is "the DNS name" of a license endpoint — the host a
//! licence client resolves and then DIALS to reach the licence plane of that endpoint. It is
//! therefore not a label a caller only reads back: it is the one value of the reply that a
//! renderer's licence client acts on, and a value nothing answers at makes the licence plane
//! of a READY endpoint unreachable through the documented path, with the failure surfacing
//! inside that client as a resolution or connect error rather than as an error of this API.
//!
//! RULE: the announced value is the ADDRESS THIS PROCESS IS REACHED AT — the host of the
//! endpoint it is served at, carrying the port that socket answers on, since the licence plane
//! is served at this emulator's front door and nothing else answers for this deployment. Two
//! things follow from it:
//!
//! * no label is prefixed to that host. A resolver answers the names a zone RESERVES and not
//!   labels somebody prepended to them — RFC 6761 reserves `localhost` itself, not an
//!   arbitrary name below it — so a composed multi-label name under the zone this emulator
//!   stands in resolves nowhere for a client off this process, however closely its labels
//!   follow the form Amazon Web Services publishes an interface VPC endpoint's name in;
//! * the PORT travels. The name Amazon Web Services publishes is dialled on the licence
//!   protocol's own port, while this emulator answers on the port its listener was bound at,
//!   so a value carrying only a host sends a client to the wrong port of the right machine.
//!   `DnsName` constrains nothing (`smithy_query(query="shape", shape="DnsName")` — a plain
//!   string with no length or pattern), so the authority fits the member whole.
//!
//! Both readings are the tree's own, applied to the address this emulator reports for itself
//! ([`addressing::served_endpoint_authority`], [`addressing::announced_dialable_authority`]):
//! a loopback address literal is announced under the name RFC 6761 reserves for that
//! interface, a host Amazon Web Services publishes its own endpoints at is never announced at
//! all — a client handed one leaves the emulated environment carrying the credentials it holds
//! — and every other served address is announced as reached, because a name an operator serves
//! this emulator under is already a name and an address literal of another interface is the
//! one spelling of it a client off this machine can reach.
//!
//! Read off the SERVED base rather than off the host a request stated: where this emulator
//! answers is a property of the PROCESS, the client that dials this value is not the client
//! that read it, and a caller-written host would otherwise decide the address this service
//! publishes. So every read of every endpoint of one deployment reports the one address its
//! licence plane is reachable at, and nothing a request carries moves it.

use ::service_common::data_plane_addressing as addressing;

/// The DNS name a read reports for a license endpoint of an emulator served at `served_base`:
/// the `host[:port]` this process is reached at (the module's RULE).
///
/// There is always an address to announce: an emulator served on no endpoint of its own binds
/// every listener it opens on the loopback interface, so the zone RFC 6761 reserves for that
/// interface is what is left to announce ([`addressing::LOOPBACK_ZONE`]) — and that is what is
/// announced for a base naming an address no client can dial a name at as well: the wildcard
/// bind, which is the address of no one interface, and a bracketed IPv6 literal, which is no
/// hostname at all.
#[must_use]
pub fn license_endpoint_dns_name(served_base: &str) -> String {
    let served = addressing::served_endpoint_authority(served_base).unwrap_or_default();
    let announced = addressing::announced_dialable_authority(&served);
    if addressing::is_announceable_host(addressing::host_only(&announced)) {
        return announced;
    }
    // An address that names no single interface to dial: the interface the core binds its
    // listeners on, at the port this process answers on where it names one.
    match served_port(&served) {
        Some(port) => addressing::host_port_authority(addressing::LOOPBACK_ZONE, port),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// The port of the authority this emulator is served at, where it names one a socket can carry
/// — a port outside that range names no socket of this deployment, so it is announced as no
/// port at all rather than as an address nothing answers on.
fn served_port(served: &str) -> Option<u16> {
    u16::try_from(addressing::addressed_port(Some(served))?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the announced name is the address this emulator is reached at — the served host
    /// with the port that socket answers on — in a spelling a resolver answers, and never a
    /// name composed below it or a host Amazon Web Services publishes its own endpoints at.
    ///
    /// The rows span the forms a served base takes: a loopback literal with a port, the
    /// loopback name with another port, a name with no port, a name an operator serves it
    /// under, a routable address, a wildcard address (which names no one interface), a
    /// bracketed IPv6 literal (which is no hostname), the base of an emulator served on no port
    /// at all, and a base in a zone Amazon Web Services serves.
    #[test]
    fn the_dns_name_is_the_address_this_emulator_is_reached_at() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the name it announces)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "localhost:9297"),
            ("the loopback name", "https://localhost:39355", "localhost:39355"),
            ("a name with no port", "https://emulator-host", "emulator-host"),
            (
                "a name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test:39355",
            ),
            (
                "a routable address",
                "https://198.51.100.7:8443",
                "198.51.100.7:8443",
            ),
            ("a wildcard address", "https://0.0.0.0:9297", "localhost:9297"),
            ("a bracketed IPv6 literal", "https://[::1]:8443", "localhost:8443"),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone Amazon Web Services serves",
                "https://deadline.us-west-2.amazonaws.com",
                loopback,
            ),
        ];

        for (case, base, want) in rows {
            let name = license_endpoint_dns_name(base);
            assert_eq!(
                name, *want,
                "case {case:?}: expected the address this emulator is reached at ({want:?}), got \
                 {name:?}"
            );
            let host = addressing::host_only(&name);
            assert!(
                addressing::is_announceable_host(host),
                "case {case:?}: {name:?} must name a host a client can resolve and dial, got \
                 {host:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(host),
                "case {case:?}: {name:?} must name no endpoint of Amazon Web Services' own"
            );
            // No label is prefixed to the host this emulator answers on: a resolver answers the
            // names a zone reserves and not labels prepended to them, so the announced host is
            // the served host itself or the one name left to announce for an address that names
            // no single interface.
            let served = addressing::served_endpoint_authority(base).unwrap_or_default();
            let served_host = addressing::host_only(&served);
            assert!(
                host == served_host || host == loopback,
                "case {case:?}: expected the served host {served_host:?} or {loopback:?} itself, \
                 got {host:?}"
            );
        }
    }

    /// RULE: the announced value carries the PORT this emulator answers on wherever its served
    /// base names one, so a licence client dialling the value reaches the socket that serves the
    /// licence plane rather than the default port of its protocol.
    ///
    /// The rows span the ports a deployment is served on — the core's default, an operator's own
    /// and an ephemeral one a test harness binds — over both spellings of the interface the core
    /// binds its listeners on.
    #[test]
    fn the_announced_name_carries_the_port_this_emulator_answers_on() {
        for host in ["127.0.0.1", "localhost", "[::1]"] {
            for port in [9297u16, 8443, 44291] {
                let case = format!("{host}:{port}");
                let name = license_endpoint_dns_name(&format!("https://{case}"));
                assert_eq!(
                    addressing::addressed_port(Some(&name)),
                    Some(i32::from(port)),
                    "case {case:?}: expected the served port {port} in the announced name, got \
                     {name:?}"
                );
            }
        }
    }

    /// RULE: where this emulator answers is a property of the PROCESS, so one deployment
    /// announces one address — every endpoint of it, read in any Region, is reported at the
    /// address this process is reached at, and two bases report two addresses.
    #[test]
    fn one_deployment_announces_one_address() {
        let base = "https://127.0.0.1:9297";
        let first = license_endpoint_dns_name(base);
        let again = license_endpoint_dns_name(base);
        assert_eq!(
            first, again,
            "expected one address for one deployment, got {first:?} then {again:?}"
        );

        let elsewhere = license_endpoint_dns_name("https://emulator.test:39355");
        assert_ne!(
            first, elsewhere,
            "expected the served base to decide the announced address, got {first:?} twice"
        );
    }
}
