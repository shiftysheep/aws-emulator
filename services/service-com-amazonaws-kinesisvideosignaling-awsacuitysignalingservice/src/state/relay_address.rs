// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS the relay URIs of an issued TURN credential set name.
//!
//! `IceServer$Uris` is not a label: a WebRTC client takes each URI verbatim and DIALS the
//! relay it names. So the address has to be one THIS emulator answers on AND one THIS CALLER
//! can reach. Two failures to avoid, and the second is as total as the first: a host AWS
//! publishes its own endpoints at, or a host nothing here answers on, resolves nowhere near
//! this process; and the address of a socket that this process holds in a namespace the caller
//! is not in — a port published through a mapping or a forwarding front end, where the caller
//! dials one address and this process is bound on another — answers only where the caller is
//! not. Either way the client's every relay candidate fails while the answer still promises a
//! relay there for the reported `Ttl`.
//!
//! Which address this emulator ANNOUNCES for a plane served at its FRONT DOOR is one question
//! with one reading for the whole tree, and it is CALLED here rather than written again
//! ([`::service_common::data_plane_addressing::announced_bound_emulator_authority`]):
//!
//! * the EMULATOR'S OWN endpoint THIS REQUEST reached, port and all — the address a forwarding
//!   front end states its client dialled, else the `Host` the client wrote
//!   ([`::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`]) — where
//!   this process answers on the host it names (the interface the core binds its listeners on,
//!   [`::service_common::data_plane_addressing::host_names_the_bound_interface`]);
//! * else the front door the core PUBLISHED post-bind — the base
//!   [`::smithy_server_runtime::OperationContext::endpoint`] reports, which the core sets from
//!   the data port's post-bind address when it starts serving
//!   ([`::service_common::data_plane_addressing::served_endpoint_authority`]) — for a caller
//!   that stated no address of this emulator's at all: an in-process call of another service,
//!   or a request addressed to one of AWS's own hosts, whose own front-door PORT is read off
//!   that address where it names one;
//! * else the address this emulator is CONFIGURED to serve on ([`configured_authority`]) — a
//!   process answering on no socket that no request addressed either, where neither reading
//!   above has anything to report, and the one standing in for an announcement that would name
//!   no address of this process ([`::service_common::data_plane_addressing::authority_names_a_bound_socket`]).
//!
//! The endpoint the request REACHED leads because a relay URI is dialled by the caller that was
//! just answered, or by a peer it hands the answer to: the one address such a client is known to
//! reach this emulator at is the one it is already talking to, port included, while the socket
//! this process reports for itself is spelled in its own namespace and may be unreachable from
//! the caller's. It is narrowed to a host this process ANSWERS on because the issued set is
//! RECORDED on the channel and served again inside its `Ttl`: a carried host this process does
//! not answer on would send a later caller somewhere this emulator is not.
//!
//! It is the emulator's OWN FRONT DOOR that is named, not the socket this service opens for
//! a channel's peers ([`super::wss_endpoint`]): that one serves one protocol to a peer
//! holding the channel's own endpoint, while the address a relay is dialled at is simply
//! where this emulator answers — and the front door is the socket this operation's own
//! request arrived on.
//!
//! The announced value carries that address in the URI form `IceServer$Uris` documents —
//! `scheme ":" host [":" port] ["?transport=" transport]`, with no `//` authority marker —
//! and the reading that resolves an authority back OUT of such a URI is the tree's own
//! ([`::service_common::data_plane_addressing::announced_uri_authority`]), so the form this
//! module writes and the reading that judges which address it names cannot drift apart.
//!
//! The emulator serves no TURN relay of its own, so what this address gives a client is the
//! emulator itself: a dial that fails locally, in the environment the call was served from,
//! instead of one that leaves it. Were a TURN listener ever served in-process, its own
//! authority ([`::service_common::data_plane_addressing::listener_authority`]) would be the
//! address to name, and only this module would change.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The transports one relay is offered over, each as the URI scheme that carries it and the
/// `transport` parameter naming it — the `I-D.petithuguenin-behave-turn-uris` form
/// `IceServer$Uris` documents (`smithy_query(query="shape", shape="IceServer")`), in the
/// order recorded behaviour lists them: the relay in the clear over UDP, and over TLS on
/// UDP and on TCP.
const RELAY_TRANSPORTS: [(&str, &str); 3] = [("turn", "udp"), ("turns", "udp"), ("turns", "tcp")];

/// The `host:port` the relay URIs of an issued credential set name: the address this emulator
/// announces for its front door, by the reading this module's header states — the emulator's
/// own endpoint THIS REQUEST reached where this process answers on its host, else the front
/// door the core published post-bind, else the address this emulator is configured to serve on.
///
/// The first two readings and the order between them are the tree's own
/// ([`::service_common::data_plane_addressing::announced_bound_emulator_authority`], the
/// reading for an address that is RECORDED and handed to later callers, which the issued
/// credential set is), so this module holds no second copy of them. What it adds is what a
/// DIALLED address needs on top of a fetched one:
///
/// * a PORT in every case, because a client dials a relay at exactly the port its URI names —
///   an authority stating none is dialled on the port `https` implies
///   ([`::service_common::data_plane_addressing::IMPLICIT_HTTPS_PORT`]), which is where an
///   `https` endpoint carrying no port of its own is reached;
/// * nothing that is no address of this process at all
///   ([`::service_common::data_plane_addressing::authority_names_a_bound_socket`]): an
///   authority naming no host, a port no socket can hold, or the host a process served on no
///   port reports for itself names no socket here, so the configured address stands instead of
///   a relay nothing answers at.
#[must_use]
pub fn relay_authority(parts: &::http::request::Parts, served_base: &str) -> String {
    use ::service_common::data_plane_addressing as addressing;
    dialable_authority(&addressing::announced_bound_emulator_authority(
        parts,
        served_base,
    ))
    .filter(|authority| addressing::authority_names_a_bound_socket(authority))
    .unwrap_or_else(configured_authority)
}

/// `authority` as the host and port a client DIALS a relay at: its host, and the port it states
/// or the one `https` implies for an authority stating none.
///
/// `None` for a value naming no host, and for one whose stated port no socket can hold —
/// neither is an address of this process, so the next reading of where this emulator answers is
/// taken instead.
fn dialable_host_and_port(authority: &str) -> Option<(String, u16)> {
    use ::service_common::data_plane_addressing as addressing;
    let host = addressing::host_only(authority);
    if host.is_empty() {
        return None;
    }
    let port = match addressing::addressed_port(Some(authority)) {
        None => addressing::IMPLICIT_HTTPS_PORT,
        Some(stated) => u16::try_from(stated).ok()?,
    };
    Some((host.to_string(), port))
}

/// [`dialable_host_and_port`] as the ONE value a URI carries.
fn dialable_authority(authority: &str) -> Option<String> {
    let (host, port) = dialable_host_and_port(authority)?;
    Some(::service_common::data_plane_addressing::host_port_authority(
        &host, port,
    ))
}

/// The relay URIs an issued credential set is good for: one per entry of
/// [`RELAY_TRANSPORTS`], all naming [`relay_authority`].
#[must_use]
pub fn relay_uris(parts: &::http::request::Parts, served_base: &str) -> Vec<String> {
    turn_uris(&relay_authority(parts, served_base))
}

/// How many relays this service OFFERS one signaling channel — the number of `IceServer`
/// objects `GetIceServerConfig` answers with.
///
/// `GetIceServerConfigResponse$IceServerList` is "the list of ICE server information
/// objects" (`smithy_query(query="operation", operation="GetIceServerConfig")`), a LIST
/// because the service answers with the whole set of relays it offers a channel rather than
/// one of them: an ICE agent gathers a relay candidate per entry and falls back to the next
/// when the one before it is unreachable, so an answer carrying a single entry leaves such a
/// client with no fallback at all.
///
/// Not an AWS count — a CHOSEN emulator policy, and not read off any recording: the model
/// fixes no number, AWS's own count is per-region and per-run, and this emulator offers the
/// smallest set that is still a set — a relay and ONE fallback — so a client that walks the
/// list exercises the fallback path it would against AWS. Only the number is this module's
/// to choose; what each entry carries is the modelled shape.
///
/// Each offered relay is reached at the one address this emulator answers on
/// ([`relay_authority`]), because that single socket is where this process answers and an
/// address nothing here answers on is the failure this module exists to avoid; what differs
/// between the entries is the credential set each one is logged in with, which is what a
/// client authenticates to a relay with.
pub const OFFERED_RELAYS: usize = 2;

/// The relay URIs that name `authority`, in the documented URI form.
///
/// That form is `scheme ":" host [":" port] ["?transport=" transport]` and carries NO `//`
/// authority marker: `IceServer$Uris` is "an array of URIs, in the form specified in the
/// I-D.petithuguenin-behave-turn-uris spec" (`smithy_query(query="shape", shape="IceServer")`),
/// which spells a relay address that way, and a WebRTC client parses the member by that
/// grammar — so the address goes on the wire as the spec writes it, not as an `https`-style
/// URL.
///
/// Which address a value in that form NAMES is read back with the tree's own reading of that
/// question ([`::service_common::data_plane_addressing::announced_uri_authority`]), which is
/// how an announced address is judged whichever of the two forms a URI writes its authority
/// in.
#[must_use]
pub fn turn_uris(authority: &str) -> Vec<String> {
    RELAY_TRANSPORTS
        .iter()
        .map(|(scheme, transport)| format!("{scheme}:{authority}?transport={transport}"))
        .collect()
}

/// The address this emulator is CONFIGURED to serve on: the interface its listeners bind
/// (`EMULATOR_BIND_ADDRESS`, loopback unless the operator says otherwise) and the port its
/// API is served at (`EMULATOR_DATA_PORT`, the well-known default when unset), both read
/// through the core's own resolvers so this crate holds no second reading of either.
///
/// A WILDCARD bind names no single address a client could dial, so it is reported as
/// loopback — the address that reaches a process bound on every interface from the machine
/// it runs on. A bind the core cannot read at all is reported as loopback too, which is
/// where it binds.
fn configured_authority() -> String {
    let bound = ::emulator_server::bind_address_from_env().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let dialable = match bound {
        IpAddr::V6(address) if address.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        address if address.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        address => address,
    };
    ::service_common::data_plane_addressing::host_port_authority(
        &dialable.to_string(),
        ::emulator_server::data_port_from_env(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request a case resolves an address for: `addressed` is the `Host` it carries, and
    /// `forwarded` the address a front end states the client dialled it at.
    fn request_parts(addressed: Option<&str>, forwarded: Option<&str>) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder()
            .method("POST")
            .uri("/v1/get-ice-server-config");
        if let Some(addressed) = addressed {
            builder = builder.header(::http::header::HOST, addressed);
        }
        if let Some(forwarded) = forwarded {
            builder = builder.header(
                ::service_common::data_plane_addressing::FORWARDED_HOST_HEADER,
                forwarded,
            );
        }
        builder
            .body(())
            .expect("the request of a case is well formed")
            .into_parts()
            .0
    }

    /// One row: how the request states where it arrived, the base this process is served at,
    /// and the authority every relay URI must then name.
    struct Row {
        case: &'static str,
        /// The `Host` the request carries.
        addressed: Option<&'static str>,
        /// What a front end states about the address its client dialled it at.
        forwarded: Option<&'static str>,
        /// The base this process is served at.
        base: &'static str,
        /// The `host:port` the relay URIs must name.
        expected: String,
    }

    /// The rule: the relay authority is the address this emulator ANNOUNCES for its front door
    /// — the emulator's own endpoint THIS request reached, port and all, where this process
    /// answers on the host it names; else the front door the core published post-bind; else the
    /// address it is configured to serve on — and a port is always named, because a client dials
    /// one.
    ///
    /// The rows differ along the addressing the request carries (none at all, the served
    /// endpoint itself, another port of this emulator, a loopback name, a bracketed IPv6
    /// literal, a name carrying no port, a host naming a service, a host this process does not
    /// answer on, a front end's statement) and along the form of the served base behind it (a
    /// loopback literal with a port, an ephemeral port, a name carrying no port, a trailing `/`,
    /// a value no port can hold, no port at all).
    ///
    /// The bind these rows are read under is the one the environment answers for this test
    /// process, which is the default loopback bind, so a host that is not a spelling of the
    /// loopback interface is one this process does not answer on.
    #[test]
    fn the_relay_authority_names_the_socket_this_process_answers_on() {
        let configured = configured_authority();
        let unserved = ::smithy_server_runtime::UNSERVED_URL_BASE;
        let cases: [Row; 15] = [
            Row {
                case: "a request carrying no addressing at all: the served endpoint",
                addressed: None,
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "the served endpoint itself, which the client is already talking to",
                addressed: Some("127.0.0.1:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "another port of this emulator the caller reached it at is announced \
                       as reached",
                addressed: Some("127.0.0.1:35713"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:35713".to_string(),
            },
            Row {
                case: "a loopback name the client reached this emulator at",
                addressed: Some("localhost:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:18443".to_string(),
            },
            Row {
                case: "a bracketed IPv6 addressing, kept in the form the client dialled",
                addressed: Some("[::1]:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "[::1]:9443".to_string(),
            },
            Row {
                case: "a served IPv6 endpoint reached over the other family's loopback",
                addressed: Some("127.0.0.1:9443"),
                forwarded: None,
                base: "https://[::1]:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "an addressing naming no port is dialled on the https port",
                addressed: Some("localhost"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:443".to_string(),
            },
            Row {
                case: "the address a front end states its client dialled it at",
                addressed: Some("127.0.0.1:9443"),
                forwarded: Some("127.0.0.1:18443"),
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:18443".to_string(),
            },
            Row {
                case: "a front end stating a host this process does not answer on: the served \
                       endpoint",
                addressed: Some("127.0.0.1:9443"),
                forwarded: Some("203.0.113.9:443"),
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "an addressing this process does not answer on: the served endpoint",
                addressed: Some("198.51.100.7:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "a host naming a service is no endpoint of this process: the served \
                       endpoint",
                addressed: Some("kinesisvideo.us-east-1.amazonaws.com"),
                forwarded: None,
                base: "https://127.0.0.1:35713",
                expected: "127.0.0.1:35713".to_string(),
            },
            Row {
                case: "a served base naming no port is dialled on the https port",
                addressed: None,
                forwarded: None,
                base: "https://localhost",
                expected: "localhost:443".to_string(),
            },
            Row {
                case: "a served base with a trailing path separator",
                addressed: None,
                forwarded: None,
                base: "https://127.0.0.1:9443/",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "served on no port at all and addressed at none: the configured address",
                addressed: None,
                forwarded: None,
                base: unserved,
                expected: configured,
            },
            Row {
                case: "a served base stating a value no port can hold: the endpoint the \
                       request reached",
                addressed: Some("127.0.0.1:18443"),
                forwarded: None,
                base: "https://127.0.0.1:70000",
                expected: "127.0.0.1:18443".to_string(),
            },
        ];
        for Row {
            case,
            addressed,
            forwarded,
            base,
            expected,
        } in cases
        {
            let parts = request_parts(addressed, forwarded);
            let resolved = relay_authority(&parts, base);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected the relay authority {expected:?}, got {resolved:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&resolved),
                "case {case:?}: the relay authority must not name an AWS endpoint, got \
                 {resolved:?}"
            );
            assert!(
                ::service_common::data_plane_addressing::authority_names_a_bound_socket(&resolved),
                "case {case:?}: the relay authority must name a socket of the interface this \
                 emulator is bound on, got {resolved:?}"
            );
        }
    }

    /// RULE, on the leg behind the request's own addressing: a request that states no endpoint
    /// of this emulator is announced the front door the core published post-bind.
    ///
    /// The rows differ along what such a request states (a host that names a service, one of
    /// AWS's own hosts with no port, one of AWS's own hosts carrying the front-door port this
    /// caller dialled, no addressing at all) — none of which is an endpoint of this emulator to
    /// announce.
    #[test]
    fn a_request_stating_no_endpoint_of_this_emulator_is_announced_the_front_door() {
        let rows: [Row; 4] = [
            Row {
                case: "a host naming a service is no endpoint of this process",
                addressed: Some("front-door.example.net:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "one of AWS's own hosts, which names where AWS answers",
                addressed: Some("kinesisvideo.us-east-1.amazonaws.com"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "one of AWS's own hosts carrying the front-door port this caller dialled",
                addressed: Some("kinesisvideo.us-east-1.amazonaws.com:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:18443".to_string(),
            },
            Row {
                case: "a request carrying no addressing at all",
                addressed: None,
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
        ];
        for Row {
            case,
            addressed,
            forwarded,
            base,
            expected,
        } in rows
        {
            let parts = request_parts(addressed, forwarded);
            let resolved = relay_authority(&parts, base);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected the relay authority {expected:?}, got {resolved:?}"
            );
            // The HOST is the front door's in every row: a host no listener of this process
            // answers on is never announced, whatever the request stated.
            let announced_host = ::service_common::data_plane_addressing::host_only(&resolved);
            let served_host = ::service_common::data_plane_addressing::host_only(
                ::service_common::data_plane_addressing::url_authority(base),
            );
            assert_eq!(
                announced_host, served_host,
                "case {case:?}: the relay authority must name the host the core published \
                 ({served_host:?}), got {resolved:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&resolved),
                "case {case:?}: the relay authority must not name an AWS endpoint, got \
                 {resolved:?}"
            );
        }
    }

    /// RULE, on the one reading that is not the request's: a process served on no port that a
    /// request DID reach at one of this emulator's own endpoints announces that endpoint, not
    /// the host nothing resolves that such a process reports as its base.
    #[test]
    fn an_unserved_process_announces_the_endpoint_the_request_reached_it_at() {
        // The rows are the addressings a client of such a process can carry: this emulator's
        // own literal, its loopback name, and a bracketed IPv6 literal.
        for addressed in ["127.0.0.1:21443", "localhost:21443", "[::1]:21443"] {
            let parts = request_parts(Some(addressed), None);
            let resolved = relay_authority(&parts, ::smithy_server_runtime::UNSERVED_URL_BASE);
            assert_eq!(
                resolved, addressed,
                "case {addressed:?}: expected the relay authority {addressed:?}, got {resolved:?}"
            );
            assert!(
                !resolved.contains("invalid"),
                "case {addressed:?}: the relay authority must not name the host an unserved \
                 base reports, got {resolved:?}"
            );
        }
    }

    /// The URI form: one `turn:`/`turns:` URI per offered transport, each naming the relay
    /// authority in the documented form — no `//` marker — and the transport it is reached
    /// over.
    ///
    /// Asserted by READING each URI back, with the tree's own reading of which address a URI
    /// names, rather than by rebuilding the format string: the case then states what a holder
    /// of the value resolves out of it and not this function's own spelling.
    #[test]
    fn every_relay_uri_names_the_authority_in_the_documented_form() {
        // The rows differ along the authority's form: a loopback address with a port, a
        // name without one, and a bracketed IPv6 literal.
        for authority in ["127.0.0.1:9297", "localhost:443", "[::1]:9297"] {
            let uris = turn_uris(authority);
            assert_eq!(
                uris.len(),
                RELAY_TRANSPORTS.len(),
                "case {authority:?}: expected one URI per offered transport, got {uris:?}"
            );
            for (uri, (scheme, transport)) in uris.iter().zip(RELAY_TRANSPORTS) {
                let after_scheme = uri.strip_prefix(&format!("{scheme}:")).unwrap_or_else(|| {
                    panic!("case {authority:?}: expected a {scheme}: URI, got {uri:?}")
                });
                assert!(
                    !after_scheme.starts_with("//"),
                    "case {authority:?}: the documented TURN URI form carries no `//` authority \
                     marker, got {uri:?}"
                );
                let read_authority =
                    ::service_common::data_plane_addressing::announced_uri_authority(uri);
                assert_eq!(
                    read_authority, authority,
                    "case {authority:?}: the URI {uri:?} must name the relay authority, got \
                     {read_authority:?}"
                );
                let parameters = after_scheme.split_once('?').map(|(_, query)| query);
                assert_eq!(
                    parameters,
                    Some(format!("transport={transport}").as_str()),
                    "case {authority:?}: expected transport={transport} on {uri:?}, got \
                     {parameters:?}"
                );
            }
        }
    }
}
