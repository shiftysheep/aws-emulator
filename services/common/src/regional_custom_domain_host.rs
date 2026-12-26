// SPDX-License-Identifier: CC0-1.0

//! The endpoint a REGIONAL custom domain name is reached at, and the NAME that endpoint is known
//! by — API Gateway's `DomainName$regionalDomainName` and API Gateway V2's
//! `DomainNameConfiguration$ApiGatewayDomainName` — read once for both API Gateway surfaces.
//!
//! RULE: the member carries the ENDPOINT a caller reaches the record at, and this module composes
//! both halves of it. "You set up this association
//! by adding a DNS record that points the custom domain name to this regional domain name"
//! (`DomainName$regionalDomainName`), and the record a caller then writes is a `CNAME` or a
//! Route 53 ALIAS, whose target may carry neither a port nor an address literal — as may no
//! origin host another service is pointed at — so the NAME this module composes is a PORTLESS,
//! MULTI-LABEL name whose parent zone a
//! resolver can be asked for name servers and which those name servers answer: the endpoint's own
//! minted id behind `d-`, the `execute-api` label and the Region the record was created in, written
//! over the zone this emulator may announce a name of its own in ([`announced_zone`],
//! [`minted_regional_endpoint_host`]). An `<address>:<port>` AUTHORITY is no value of THAT name: it
//! carries a port, its leading labels are numeric, and it lies in no zone at all, so there is no
//! delegating zone to ask and no name server that can answer for it. Neither is a host in the zone
//! AWS publishes its OWN endpoints in: a name under that one resolves nowhere near this process or,
//! worse, at genuine API Gateway infrastructure, so a client handed it leaves the emulated
//! environment carrying the credentials it holds.
//!
//! What the member PUBLISHES, though, is the ADDRESS that name stands for
//! ([`published_endpoint_address`]): the `host:port` of the socket the owning service opened for
//! the record. What a client does with the value is CONNECT to it, and no resolver a client of
//! this machine has answers for a name composed here — not for one in AWS's own zone, which leads
//! away from this process, and not for one in a zone of this emulator's own, which is no name any
//! stock resolver is given an answer for — so a name published there would be an endpoint nothing
//! reaches. The name is composed and announced beside the address all the same: the zone it is
//! written in is the
//! one RFC 6761 reserves for the loopback interface the core binds its listeners on
//! ([`crate::data_plane_addressing::LOOPBACK_ZONE`]) unless this emulator is served at a name of
//! its own, and the owning service records
//! the name as a plane it answers for ([`crate::published_data_planes`], which is where Route 53
//! reads what an alias or a `CNAME` pointed at the value resolves to), so a caller that writes a
//! record of its own in its own zone has a target for it.
//!
//! Both API Gateway surfaces compose that name here, so the two cannot drift on it:
//! `service_com_amazonaws_apigateway_backplanecontrolservice` for
//! `DomainName$regionalDomainName` and `service_com_amazonaws_apigatewayv2_apigatewayv2` for
//! `DomainNameConfiguration$ApiGatewayDomainName`.
//! [`published_endpoint_address`] is what both of those members PUBLISH — the socket's own address
//! where the record has one, and the composed name where this emulator could open none — because
//! what a caller does with either member is CONNECT to it, and no resolver on this machine answers
//! a name composed here.

use crate::data_plane_addressing as addressing;

/// The host this emulator is reached at as a NAME, which is the ZONE the endpoint's own name is
/// written under ([`announced_zone`]) — for the request that MINTS the record, which stores
/// the composed name, so every later read of that record answers the same one.
///
/// The host this emulator is reached at, read through [`endpoint_host_reached_at`] from the
/// address this request STATED and the address this emulator is SERVED at: the one host a client
/// that resolved the caller's own DNS record and dialled it arrives at, and the host every custom
/// domain name of the account is answered on.
#[must_use]
pub fn served_endpoint_host(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    let base = ctx.endpoint();
    endpoint_host_reached_at(
        addressing::reached_emulator_endpoint_of_parts(ctx.parts()).as_deref(),
        addressing::served_endpoint_authority(base.as_str()).as_deref(),
    )
}

/// The host this emulator is reached at as a NAME: `reached` is the `host[:port]` the request
/// STATED it reached this emulator at (`None` for a request that stated none of its own), and
/// `served` the address this emulator is served at (`None` for one served on no port at all,
/// which is an in-process router).
///
/// The stated address is taken only where this emulator really ANSWERS there
/// ([`answers_at_the_stated_address`]) — a `Host` is the CLIENT's statement, and the name composed
/// over it is announced to every later resolver of the record, so a host a caller merely stated
/// must not become the host those resolvers are sent to. Otherwise the address this emulator is
/// served at is, and an emulator served at none binds every listener it opens on the loopback
/// interface, so the name RFC 6761 reserves for that interface is the zone such a record's name is
/// written under.
///
/// Which NAME an address gives is the tree's one reading of it
/// ([`addressing::announced_zone_of_authority`]): the host's own name where it is a name, and the
/// loopback name — which a resolver answers with the interface the core binds its listeners on —
/// where it is an address, where it is a host AWS publishes its own endpoints at, or where there
/// is no address at all ([`addressing::LOOPBACK_ZONE`]).
#[must_use]
pub fn endpoint_host_reached_at(reached: Option<&str>, served: Option<&str>) -> String {
    let answering = reached
        .filter(|reached| answers_at_the_stated_address(reached, served))
        .or(served);
    match answering {
        Some(authority) => addressing::announced_zone_of_authority(authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// Whether this emulator answers at `reached`, the address a request STATED: the loopback
/// interface its listeners are bound on
/// ([`addressing::names_the_loopback_interface`], which is what a client configured with one
/// local endpoint URL dials), or the very host it is SERVED at — the two addresses that are this
/// emulator's own however a client spelled them.
///
/// Anything else a request may state is a host of the CALLER's choosing, which this emulator
/// answers nothing at: announcing one would hand the next resolver of the record a host the caller
/// picked, and bound the set of hosts this service records as its own to what callers send.
fn answers_at_the_stated_address(reached: &str, served: Option<&str>) -> bool {
    if addressing::names_the_loopback_interface(reached) {
        return true;
    }
    served.is_some_and(|served| {
        addressing::host_only(served).eq_ignore_ascii_case(addressing::host_only(reached))
    })
}

/// The DNS ZONE this emulator announces a name of its own in, for the request in `ctx` — which
/// is [`endpoint_host_reached_at`] read as a zone to write labels UNDER.
///
/// The zone BOTH API Gateway surfaces write a regional endpoint's host name under
/// ([`minted_regional_endpoint_host`]): a resolver answers a name in it with the interface the
/// core binds its listeners on, which is the address that name stands for.
#[must_use]
pub fn announced_zone(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    served_endpoint_host(ctx)
}

/// The NAME API Gateway gives the endpoint that serves a regional custom domain name: the
/// `d-<id>.execute-api.<region>` labels AWS gives that endpoint, written over `zone`
/// ([`announced_zone`]), with `endpoint_id` the id the owning service minted and stored for the
/// record.
///
/// THE composer for both surfaces, so the name beside one record's `DomainName$regionalDomainName`
/// and the name beside another's `DomainNameConfiguration$ApiGatewayDomainName` are values of one
/// shape. The endpoint's own
/// label and the Region are folded to single DNS labels ([`addressing::dns_label`]) because they
/// become ones — the id WITH its prefix, so the label a resolver is asked for stays one it
/// admits — and the name carries no port: the socket the record is served on is the ADDRESS this
/// name stands for, which the owning service holds beside it and a resolver of this emulator
/// answers the name with.
///
/// The zone is read the same way, by [`written_under`], so the value is a DNS name whatever the
/// caller derived the zone from: an authority, an address or nothing at all is a zone this
/// emulator may announce in before any label is written over it, and never a part of the name
/// composed. A part that folds to NO label at all is written as none rather than as an empty
/// one, because a name carrying an empty label is one no resolver admits — so what is composed
/// is a portless name of at least the `execute-api` label and the zone holding it, whatever the
/// owning service derived its parts from.
#[must_use]
pub fn minted_regional_endpoint_host(endpoint_id: &str, region: &str, zone: &str) -> String {
    let endpoint = addressing::dns_label(&format!("{ENDPOINT_LABEL_PREFIX}{endpoint_id}"));
    let region = addressing::dns_label(region);
    let zone = written_under(zone);
    [endpoint.as_str(), ENDPOINT_LABEL, region.as_str(), zone.as_str()]
        .into_iter()
        .filter(|label| !label.is_empty())
        .collect::<Vec<&str>>()
        .join(".")
}

/// The ZONE labels are written over, read from the value a caller derived for it
/// ([`announced_zone`]) — the tree's one reading of which zone this emulator may announce a name
/// of its own in ([`addressing::announced_zone_of_authority`]), applied to the ROOTLESS spelling
/// of that value, because a zone written under is named by its labels and the root is not one of
/// them.
///
/// The composition is TOTAL in its zone: whatever a caller hands it — an authority carrying a
/// port, an address literal, a host AWS publishes its own endpoints at, or no value at all — is
/// read as a zone of this emulator's own before a label is written over it, so the name composed
/// is a PORTLESS, MULTI-LABEL one in every case. That is what the name is for: a caller asks
/// the zone HOLDING the name for its name servers and then asks those servers for the host, and a
/// value with no zone part has neither to offer, so it is no such name whatever
/// derivation produced it.
fn written_under(zone: &str) -> String {
    addressing::announced_zone_of_authority(zone.trim().trim_end_matches('.'))
}

/// What API Gateway writes a regional endpoint's own id behind, in the first label of the name it
/// gives that endpoint (`d-<id>.execute-api.<region>.amazonaws.com`).
const ENDPOINT_LABEL_PREFIX: &str = "d-";

/// What either API Gateway surface publishes for the endpoint that serves a record — the REST
/// surface's `DomainName$regionalDomainName` and API Gateway V2's
/// `DomainNameConfiguration$ApiGatewayDomainName`: the address this emulator SERVES it at where
/// the record has a socket, and the name minted for its endpoint where this emulator could open no
/// socket at all.
///
/// Read by both surfaces, so the two cannot drift: what a caller does with either member is
/// CONNECT to it, and a name composed here is one no resolver a client of this machine has answers
/// for, so publishing the name where an address exists publishes an endpoint nothing reaches. The
/// name is composed and announced beside the address all the same
/// ([`minted_regional_endpoint_host`]), for a caller that writes a record of its own pointing at
/// it.
///
/// `served` is the `host:port` of the record's own socket
/// ([`crate::data_plane_addressing::listener_authority`]) and `minted_host` the name composed for
/// its endpoint, which is kept beside the published value either way.
#[must_use]
pub fn published_endpoint_address(served: Option<&str>, minted_host: &str) -> String {
    served.unwrap_or(minted_host).to_string()
}

/// The label API Gateway writes an endpoint host under, in front of the Region
/// (`Api$ApiEndpoint`, `{api-id}.execute-api.{region}.amazonaws.com`).
pub const ENDPOINT_LABEL: &str = "execute-api";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: whatever value a caller derived for the zone, the name composed is a PORTLESS,
    /// MULTI-LABEL DNS name whose parent zone can be asked for name servers — so the zone is
    /// read as one this emulator may announce in before any label is written over it, and a
    /// derivation that yields an authority, an address or nothing at all never reaches the
    /// member.
    ///
    /// The rows span what that reading generalises over: a derivation that yielded nothing, one
    /// that yielded an `<address>:<port>` authority, the loopback name with and without a port, a
    /// bracketed IPv6 literal, an IPv6 literal carrying a zone id, a host AWS publishes its own
    /// endpoints at, and the name an operator serves this emulator under — written plainly, with
    /// the root dot, in capitals and carrying the port it is served on.
    #[test]
    fn a_published_endpoint_host_has_a_parent_zone_whatever_the_zone_was_derived_from() {
        // (case, the value derived for the zone, the zone the name is written under)
        let rows: &[(&str, &str, &str)] = &[
            ("a derivation that yielded nothing", "", addressing::LOOPBACK_ZONE),
            (
                "a derivation that yielded an address and a port",
                "127.0.0.1:39675",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "the loopback name carrying the port it is served on",
                "localhost:9297",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "a bracketed IPv6 literal",
                "[::1]:9297",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "an IPv6 literal carrying a zone id",
                "[fe80::1%eth0]:9297",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "a host AWS publishes its own endpoints at",
                "apigateway.us-west-2.amazonaws.com",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "the name an operator serves this emulator under",
                "emulator.example.test",
                "emulator.example.test",
            ),
            (
                "that name spelled with the root",
                "emulator.example.test.",
                "emulator.example.test",
            ),
            (
                "that name in capitals, carrying the port it is served on",
                "EMULATOR.Example.Test:8443",
                "emulator.example.test",
            ),
        ];
        for (case, derived, zone) in rows {
            let published = minted_regional_endpoint_host("a1b2c3d4e5", "us-west-2", derived);
            assert_eq!(
                published,
                format!("d-a1b2c3d4e5.{ENDPOINT_LABEL}.us-west-2.{zone}"),
                "case {case:?}: expected the labels written over {zone:?}, got {published:?}"
            );
            assert!(
                !published.contains(':'),
                "case {case:?}: a published domain name carries no port, got {published:?}"
            );
            assert!(
                published.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: a published domain name is no address literal, got {published:?}"
            );
            // The leg a dotless or port-carrying value dies on: the zone HOLDING the name, which
            // is what a caller asks for name servers before pointing a record of its own at it.
            let parent = published
                .split_once('.')
                .map(|(_label, parent)| parent.to_string())
                .unwrap_or_default();
            let labels: Vec<&str> = parent.split('.').collect();
            assert!(
                labels.len() >= 2
                    && labels.iter().all(|label| !label.is_empty()
                        && label.len() <= addressing::MAX_DNS_LABEL_LENGTH),
                "case {case:?}: expected a parent zone whose name servers can be asked for the \
                 host, got {parent:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a published domain name is never a host AWS publishes its own \
                 endpoints at, got {published:?}"
            );
        }
    }

    /// RULE (the same composition, where a PART of it folds to no label): a part carrying no
    /// character a DNS label holds is written as no label rather than as an empty one, so the
    /// host composed stays a name a resolver admits — every label non-empty — instead of
    /// carrying a hole between two dots.
    ///
    /// The rows span which part can fold away: the Region, which can; the endpoint's own id,
    /// which cannot, because the prefix it is written behind is a label of its own; and both at
    /// once.
    #[test]
    fn a_part_that_folds_to_no_label_is_written_as_no_label() {
        // (case, the minted endpoint id, the Region, the name published)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a Region that folds to no label",
                "a1b2c3d4e5",
                "___",
                "d-a1b2c3d4e5.execute-api.localhost",
            ),
            (
                "an endpoint id that folds to no label of its own",
                "___",
                "us-west-2",
                "d.execute-api.us-west-2.localhost",
            ),
            ("both of them", "", "___", "d.execute-api.localhost"),
        ];
        for (case, endpoint_id, region, expected) in rows {
            let published =
                minted_regional_endpoint_host(endpoint_id, region, addressing::LOOPBACK_ZONE);
            assert_eq!(
                published, *expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
            assert!(
                published.split('.').all(|label| !label.is_empty()
                    && label.len() <= addressing::MAX_DNS_LABEL_LENGTH),
                "case {case:?}: expected every label to be one a resolver admits, got \
                 {published:?}"
            );
        }
    }

    /// RULE: the name a regional custom domain name's endpoint is known by is a PORTLESS,
    /// MULTI-LABEL DNS
    /// name in the zone this emulator announces its own names in — never an authority with a
    /// port, never an address literal, and never a host AWS publishes its own endpoints at — so
    /// the zone holding it can be asked for its name servers and those name servers answer it.
    ///
    /// The rows span what the composition generalises over: the minted endpoint id (a plain one,
    /// one carrying characters no DNS label holds, one longer than a label may be), the Region
    /// (one carrying a digit, one spelled in capitals), and the zone the name is written under
    /// (the loopback zone an emulator reached at an address announces in, and the name an
    /// emulator served at one of its own announces in).
    #[test]
    fn a_published_endpoint_host_is_a_portless_name_in_the_announced_zone() {
        // (case, the minted endpoint id, the Region, the announced zone, the name published)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a record of an emulator reached at an address",
                "a1b2c3d4e5",
                "us-west-2",
                addressing::LOOPBACK_ZONE,
                "d-a1b2c3d4e5.execute-api.us-west-2.localhost",
            ),
            (
                "a Region whose name carries a digit, in capitals",
                "0123456789",
                "AP-SOUTHEAST-4",
                addressing::LOOPBACK_ZONE,
                "d-0123456789.execute-api.ap-southeast-4.localhost",
            ),
            (
                "an id carrying characters no DNS label holds",
                "id_with.separators:9999",
                "eu-west-3",
                addressing::LOOPBACK_ZONE,
                "d-id-with-separators-9999.execute-api.eu-west-3.localhost",
            ),
            (
                "an id longer than one label may be",
                // 64 characters, one past the longest label RFC 1035 admits.
                "0123456789012345678901234567890123456789012345678901234567890123",
                "us-east-1",
                addressing::LOOPBACK_ZONE,
                "d-0123456789012345678901234567890123456789012345678901234567890\
                 .execute-api.us-east-1.localhost",
            ),
            (
                "a record of an emulator served at a name of its own",
                "a1b2c3d4e5",
                "us-east-1",
                "emulator.example.test",
                "d-a1b2c3d4e5.execute-api.us-east-1.emulator.example.test",
            ),
        ];
        for (case, endpoint_id, region, zone, expected) in rows {
            let published = minted_regional_endpoint_host(endpoint_id, region, zone);
            assert_eq!(
                published, *expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
            assert!(
                !published.contains(':'),
                "case {case:?}: a published domain name carries no port, got {published:?}"
            );
            assert!(
                published.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: a published domain name is no address literal, got {published:?}"
            );
            let labels: Vec<&str> = published.split('.').collect();
            assert!(
                labels.len() >= 4 && labels.iter().all(|label| !label.is_empty()),
                "case {case:?}: expected a multi-label name whose parent zone can be asked for \
                 its name servers, got {published:?}"
            );
            assert!(
                labels
                    .iter()
                    .all(|label| label.len() <= addressing::MAX_DNS_LABEL_LENGTH),
                "case {case:?}: expected every label to be one a resolver admits, got \
                 {published:?}"
            );
            let parent = published
                .split_once('.')
                .map(|(_label, parent)| parent.to_string())
                .unwrap_or_default();
            assert_eq!(
                parent,
                format!("execute-api.{}.{zone}", addressing::dns_label(region)),
                "case {case:?}: expected the zone the name is written under, got {parent:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a published domain name is never a host AWS publishes its own \
                 endpoints at, got {published:?}"
            );
        }
    }

    /// RULE: the host a record with no socket of its own falls back to publishing is a host this
    /// emulator is reached at, as a name, with no port — a host this emulator itself answers on,
    /// and never one of AWS's own nor one a caller merely stated.
    ///
    /// The rows span what the reading generalises over: the address a request stated it reached
    /// this emulator at (a loopback address, an IPv6 literal, a loopback name, the very host this
    /// emulator is served at, a host AWS publishes its own endpoints at, a host of the CALLER's
    /// choosing), whether that address carried a port, whether this emulator is served at an
    /// address of its own at all, and a request that stated no address.
    #[test]
    fn the_published_host_is_a_host_this_emulator_is_reached_at() {
        // (case, the address the request stated, the address this emulator is served at, the
        // host published)
        let rows: &[(&str, Option<&str>, Option<&str>, &str)] = &[
            (
                "an emulator reached at a loopback address",
                Some("127.0.0.1:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at an IPv6 loopback literal",
                Some("[::1]:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at the loopback name itself",
                Some("localhost:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at the name it is served at",
                Some("emulator.example.test:8443"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "an emulator reached at the name it is served at, carrying no port",
                Some("emulator.example.test"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "a request that addressed a host AWS publishes its own endpoints at",
                Some("apigateway.us-west-2.amazonaws.com"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request stating a host of the caller's own choosing",
                Some("localhost.chosen-by-the-caller.test"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request stating a host of the caller's own choosing, on an emulator served at \
                 a name",
                Some("localhost.chosen-by-the-caller.test"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "a request that stated no address, on an emulator served at one",
                None,
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request that stated no address, on an emulator served at none",
                None,
                None,
                "localhost",
            ),
        ];
        for (case, reached, served, expected) in rows {
            let published = endpoint_host_reached_at(*reached, *served);
            assert_eq!(
                published, *expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
            assert!(
                !published.contains(':'),
                "case {case:?}: a published domain name carries no port, got {published:?}"
            );
            assert!(
                published.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: a published domain name is no address literal, got {published:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a published domain name is never a host AWS publishes its own \
                 endpoints at, got {published:?}"
            );
            assert!(
                addressing::names_the_loopback_interface(&published)
                    || served.is_some_and(|served| {
                        addressing::host_only(served).eq_ignore_ascii_case(&published)
                    }),
                "case {case:?}: a published domain name is a host this emulator answers on — the \
                 loopback interface or the address it is served at ({served:?}) — got \
                 {published:?}"
            );
        }
    }

    /// RULE (the REST surface's reading, [`published_endpoint_address`]): what such a record
    /// PUBLISHES is the ADDRESS this emulator serves it at — the `host:port` a
    /// client dials — and the name composed for its endpoint ONLY where this emulator could open no
    /// socket at all, there being no address to hand out then.
    ///
    /// The rows span what the choice generalises over: whether the record has a socket, the form of
    /// the address it landed on (a loopback address, an IPv6 literal, the name an operator serves
    /// this emulator under, a port the core assigned and a low one), and the name composed beside
    /// it. The published value is asserted BY ITS SHAPE as well as by equality: with a socket it
    /// parses as a transport address, and without one it is the portless name, so no row passes on
    /// the string alone.
    #[test]
    fn a_record_publishes_the_address_it_is_served_at_and_the_name_only_without_one() {
        let minted = minted_regional_endpoint_host("a1b2c3d4e5", "us-west-2", "localhost");

        // (case, the address the record's own socket landed on)
        let served: &[(&str, &str)] = &[
            ("a loopback address on a port the core assigned", "127.0.0.1:39675"),
            ("an IPv6 loopback literal", "[::1]:52001"),
            ("the name an operator serves this emulator under", "emulator.example.test:8443"),
            ("a low port", "127.0.0.1:1"),
        ];
        for (case, authority) in served {
            let published = published_endpoint_address(Some(authority), &minted);
            assert_eq!(
                published, *authority,
                "case {case:?}: expected the address the record is served at, got {published:?}"
            );
            assert!(
                published.contains(':') && published != minted,
                "case {case:?}: expected a transport address rather than the endpoint's name, got \
                 {published:?}"
            );
        }

        // And the one case with no socket: the name, which is all there is to hand out.
        let published = published_endpoint_address(None, &minted);
        assert_eq!(
            published, minted,
            "case \"a record this emulator could open no socket for\": expected the name composed \
             for its endpoint, got {published:?}"
        );
        assert!(
            !published.contains(':'),
            "case \"a record this emulator could open no socket for\": expected a portless name, \
             got {published:?}"
        );
    }
}
