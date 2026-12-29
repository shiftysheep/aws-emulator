// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS the relay URIs of an issued TURN credential set name.
//!
//! `IceServer$Uris` is not a label: a WebRTC client takes each URI verbatim and DIALS the
//! relay it names. So the address has to be one THIS PROCESS ANSWERS ON: a host AWS publishes
//! its own endpoints at, or a host nothing here answers on, resolves nowhere near this process,
//! and a PORT no listener of this process holds accepts no connection at all even on a host
//! that does. Either way the client's every relay candidate fails while the answer still
//! promises a relay there for the reported `Ttl` — and the failure reads as a relay outage
//! rather than as a wrong address.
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
//! reach this emulator at is the one it is already talking to, port included — a port published
//! through a mapping or a forwarding front end is reached at the port the CLIENT dialled and not
//! at the one this process bound behind it, so that half of the address is the caller's to state.
//! It is narrowed to a host this process ANSWERS on because the issued set is RECORDED on the
//! channel and served again inside its `Ttl`: a carried host this process does not answer on
//! would send a later caller somewhere this emulator is not.
//!
//! What a DIALLED address needs on top of that reading is a PORT IN EVERY CASE, because a client
//! dials a relay at exactly the port its URI names and an address that states none would be
//! dialled on the port the scheme implies. That completion is this module's own, because the
//! reading above answers which authority is announced and not which port a portless one means,
//! and it names the port THIS PROCESS IS SERVED ON ([`published_front_door_port`], the post-bind
//! port off the base above) — a port a listener of this process actually holds — falling back to
//! the port `https` implies ([`::service_common::data_plane_addressing::IMPLICIT_HTTPS_PORT`])
//! only where this process published no port of its own at all. Nothing a request STATED is
//! replaced: completing a portless address with the scheme's default while the core published a
//! port announces a relay at a port nothing here accepts on, which is the failure this module
//! exists to avoid.
//!
//! What that address is SPELLED as is this module's own too, because the client that dials a
//! relay URI is an ICE agent speaking the TURN protocol and not the HTTP caller that read the
//! answer: a loopback ADDRESS LITERAL is announced under the name RFC 6761 reserves for that
//! interface ([`::service_common::data_plane_addressing::announced_dialable_authority`], the
//! tree's one reading of that question). The two are spellings of one interface, every resolver
//! answers that name with it, and two of the three offered transports are `turns:` — dialled
//! over TLS with the URI's host presented as the name the relay's certificate is validated
//! against (RFC 7065 section 3.2), which an address literal cannot be (RFC 6066 section 3). Every
//! other address is announced exactly as resolved: a name an operator serves this emulator under
//! is already a name, and a literal of another interface is the one spelling of that interface a
//! client off this machine can reach.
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
/// credential set is), so this module holds no second copy of them, and nothing a request
/// STATED is replaced. What it adds is what a DIALLED address needs on top of a fetched one:
///
/// * a PORT in every case, because a client dials a relay at exactly the port its URI names.
///   An address that STATES one is announced with it: that is the port the client reached this
///   emulator at, through whatever mapping or front end carries it, and the only port such a
///   caller is known to be able to dial. An address that states NONE is completed with the port
///   THIS PROCESS IS SERVED ON ([`published_front_door_port`]) — a port a listener of this
///   process holds — and only with the port `https` implies
///   ([`::service_common::data_plane_addressing::IMPLICIT_HTTPS_PORT`]) where this process
///   published no port of its own either;
/// * nothing that is no address of this process at all
///   ([`::service_common::data_plane_addressing::authority_names_a_bound_socket`]): an
///   authority naming no host, a port no socket can hold, or the host a process served on no
///   port reports for itself names no socket here, so the configured address stands instead of
///   a relay nothing answers at;
/// * the SPELLING a client that dials with its own wire protocol can both resolve and present
///   ([`announced_relay_authority`]), because the holder of a relay URI is an ICE agent and not
///   an HTTP caller.
#[must_use]
pub fn relay_authority(parts: &::http::request::Parts, served_base: &str) -> String {
    use ::service_common::data_plane_addressing as addressing;
    dialable_authority(
        &addressing::announced_bound_emulator_authority(parts, served_base),
        published_front_door_port(served_base),
    )
    .filter(|authority| addressing::authority_names_a_bound_socket(authority))
    .map(|authority| announced_relay_authority(&authority))
    .unwrap_or_else(configured_authority)
}

/// `authority` in the spelling the client that DIALS the relay can use: the tree's one reading
/// of how an address is announced to a client speaking its own wire protocol
/// ([`::service_common::data_plane_addressing::announced_dialable_authority`]) — the same socket,
/// with a loopback ADDRESS LITERAL spelled as the name RFC 6761 reserves for that interface, the
/// port that socket answers on kept, and no label prefixed to the host.
///
/// The holder of `IceServer$Uris` is an ICE agent, not the HTTP caller that read the answer: two
/// of the three offered transports are `turns:`, which RFC 7065 section 3.2 has the client dial
/// over TLS using the URI's host as the name it presents and validates the relay's certificate
/// against — and an address literal is no such name (RFC 6066 section 3 admits none in a
/// `server_name`). So the literal and the reserved name are two spellings of one interface, of
/// which only the name is usable by every client handed this answer, which is why the sibling
/// planes dialled by a client of their own announce the same spelling
/// (`service-com-amazonaws-ivsrealtime-amazoninteractivevideoservicerealtime`'s
/// `state::stage_endpoints`, the WHIP and RTMP addresses an encoder dials).
///
/// An address that is NOT a loopback literal is announced exactly as it was resolved: a name an
/// operator serves this emulator under is already a name, and a literal of another interface is
/// the one spelling of that interface a client off this machine can reach.
fn announced_relay_authority(authority: &str) -> String {
    ::service_common::data_plane_addressing::announced_dialable_authority(authority)
}

/// The port THIS PROCESS IS SERVED ON: the one the core bound for the data plane and PUBLISHED
/// post-bind, read off the base [`::smithy_server_runtime::OperationContext::endpoint`] reports
/// ([`::service_common::data_plane_addressing::served_endpoint_authority`]).
///
/// `None` where this process published no port of its own — served on no socket at all, a base
/// carrying no port, or one stating a value no port can hold — so there is no port of this
/// process to complete a portless address with.
///
/// This is deliberately not what
/// [`::service_common::data_plane_addressing::reached_emulator_host_and_port`] reports for a
/// portless authority, which is the port the SCHEME implies: that reading answers for a resource
/// whose host and port are separate members and whose port is the protocol's own, while an
/// announced value a client DIALS has to name a port something here accepts on. Harmonise them
/// only by moving this completion up, never by taking the scheme's default here.
fn published_front_door_port(served_base: &str) -> Option<u16> {
    use ::service_common::data_plane_addressing as addressing;
    let served = addressing::served_endpoint_authority(served_base)?;
    let published = addressing::addressed_port(Some(served.as_str()))?;
    u16::try_from(published).ok()
}

/// `authority` as the host and port a client DIALS a relay at: its host, the port it STATES, and
/// `published` — the port this process is served on — for a value that states none.
///
/// A portless value on a process that published no port either is dialled where `https` implies,
/// which is the one port such an address can mean at all.
///
/// `None` for a value naming no host, and for one whose stated port no socket can hold — neither
/// is an address of this process, so the configured address is taken instead.
fn dialable_host_and_port(authority: &str, published: Option<u16>) -> Option<(String, u16)> {
    use ::service_common::data_plane_addressing as addressing;
    let host = addressing::host_only(authority);
    if host.is_empty() {
        return None;
    }
    let port = match addressing::addressed_port(Some(authority)) {
        Some(stated) => u16::try_from(stated).ok()?,
        None => published.unwrap_or(addressing::IMPLICIT_HTTPS_PORT),
    };
    Some((host.to_string(), port))
}

/// [`dialable_host_and_port`] as the ONE value a URI carries.
fn dialable_authority(authority: &str, published: Option<u16>) -> Option<String> {
    let (host, port) = dialable_host_and_port(authority, published)?;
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
    announced_relay_authority(
        &::service_common::data_plane_addressing::host_port_authority(
            &dialable.to_string(),
            ::emulator_server::data_port_from_env(),
        ),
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
    /// address it is configured to serve on — in the spelling the ICE agent that DIALS it can
    /// use, so a loopback address literal is announced under the name reserved for that
    /// interface, and a port is always named, because a client dials one: the port the address
    /// STATES, else the port this process is served on, else the one `https` implies.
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
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "the served endpoint itself, which the client is already talking to",
                addressed: Some("127.0.0.1:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "another port of this emulator the caller reached it at is announced \
                       as reached",
                addressed: Some("127.0.0.1:35713"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:35713".to_string(),
            },
            Row {
                case: "a loopback name the client reached this emulator at",
                addressed: Some("localhost:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:18443".to_string(),
            },
            Row {
                case: "a bracketed IPv6 addressing, announced as the name that interface is \
                       reserved under",
                addressed: Some("[::1]:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "a served IPv6 endpoint reached over the other family's loopback",
                addressed: Some("127.0.0.1:9443"),
                forwarded: None,
                base: "https://[::1]:9443",
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "an addressing naming no port takes the port this process is served on",
                addressed: Some("localhost"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "the address a front end states its client dialled it at",
                addressed: Some("127.0.0.1:9443"),
                forwarded: Some("127.0.0.1:18443"),
                base: "https://127.0.0.1:9443",
                expected: "localhost:18443".to_string(),
            },
            Row {
                case: "a front end stating a host this process does not answer on: the served \
                       endpoint",
                addressed: Some("127.0.0.1:9443"),
                forwarded: Some("203.0.113.9:443"),
                base: "https://127.0.0.1:9443",
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "an addressing this process does not answer on: the served endpoint",
                addressed: Some("198.51.100.7:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "a host naming a service is no endpoint of this process: the served \
                       endpoint",
                addressed: Some("kinesisvideo.us-east-1.amazonaws.com"),
                forwarded: None,
                base: "https://127.0.0.1:35713",
                expected: "localhost:35713".to_string(),
            },
            Row {
                case: "a served base naming no port, addressed at none either: the https port",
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
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "served on no port at all and addressed at none: the configured address",
                addressed: None,
                forwarded: None,
                base: unserved,
                expected: configured,
            },
            Row {
                case: "a served base stating a value no port can hold: the port the request \
                       stated, the only one known",
                addressed: Some("127.0.0.1:18443"),
                forwarded: None,
                base: "https://127.0.0.1:70000",
                expected: "localhost:18443".to_string(),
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
            // The SPELLING an ICE agent can both resolve and present: a loopback interface is
            // named, never written as an address literal, because two of the three offered
            // transports are dialled over TLS with this host as the name presented.
            let announced_host = ::service_common::data_plane_addressing::host_only(&resolved);
            assert!(
                !announced_host
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .parse::<IpAddr>()
                    .is_ok_and(|address| address.is_loopback()),
                "case {case:?}: a loopback interface must be announced by the name reserved for \
                 it, not as an address literal, got {resolved:?}"
            );
            // A PORT is always named, and it is never the one `https` merely implies while
            // this process is served on a port of its own.
            let announced =
                ::service_common::data_plane_addressing::addressed_port(Some(resolved.as_str()));
            assert!(
                announced.is_some(),
                "case {case:?}: the relay authority must name the port a client dials, got \
                 {resolved:?}"
            );
            let implied =
                i32::from(::service_common::data_plane_addressing::IMPLICIT_HTTPS_PORT);
            if announced == Some(implied) {
                let published = published_front_door_port(base);
                assert!(
                    published.is_none_or(|published| i32::from(published) == implied),
                    "case {case:?}: an address stating no port must be completed with the port \
                     this process is served on ({published:?}), not the one https implies, got \
                     {resolved:?}"
                );
            }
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
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "one of AWS's own hosts, which names where AWS answers",
                addressed: Some("kinesisvideo.us-east-1.amazonaws.com"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:9443".to_string(),
            },
            Row {
                case: "one of AWS's own hosts carrying the front-door port this caller dialled",
                addressed: Some("kinesisvideo.us-east-1.amazonaws.com:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:18443".to_string(),
            },
            Row {
                case: "a request carrying no addressing at all",
                addressed: None,
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "localhost:9443".to_string(),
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
            // answers on is never announced, whatever the request stated — in the spelling an
            // ICE agent can present, so the front door's own loopback literal is announced as
            // the name reserved for that interface.
            let announced_host = ::service_common::data_plane_addressing::host_only(&resolved);
            let served_host = ::service_common::data_plane_addressing::host_only(
                ::service_common::data_plane_addressing::url_authority(base),
            );
            let published_host = ::service_common::data_plane_addressing::host_only(
                &announced_relay_authority(served_host),
            )
            .to_string();
            assert_eq!(
                announced_host, published_host,
                "case {case:?}: the relay authority must name the host the core published \
                 ({published_host:?}), got {resolved:?}"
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
    /// the host nothing resolves that such a process reports as its base — spelled as the name
    /// its interface is reserved under.
    #[test]
    fn an_unserved_process_announces_the_endpoint_the_request_reached_it_at() {
        // The rows are the addressings a client of such a process can carry: this emulator's
        // own literal, its loopback name, and a bracketed IPv6 literal. All three name the one
        // loopback interface, so all three are announced under its reserved name.
        for addressed in ["127.0.0.1:21443", "localhost:21443", "[::1]:21443"] {
            let parts = request_parts(Some(addressed), None);
            let resolved = relay_authority(&parts, ::smithy_server_runtime::UNSERVED_URL_BASE);
            assert_eq!(
                resolved, "localhost:21443",
                "case {addressed:?}: expected the relay authority to name the port this request \
                 reached, got {resolved:?}"
            );
            assert!(
                !resolved.contains("invalid"),
                "case {addressed:?}: the relay authority must not name the host an unserved \
                 base reports, got {resolved:?}"
            );
        }
    }

    /// RULE, on the completion this module adds to the announced authority: an address that
    /// states NO port of its own is dialled on the port THIS PROCESS IS SERVED ON, not on the
    /// one `https` merely implies — so such an answer never promises a relay, for the whole
    /// reported `Ttl`, at a port no listener of this process holds. An address that STATES a
    /// port keeps it: that is the port its client reached this emulator at.
    ///
    /// The rows span what a call states (no port at all, one below the ephemeral range, two
    /// ephemeral ones, the served port itself) against the ports this process can be served on
    /// (the well-known default, an ephemeral one, a low one), and along where the call states
    /// it: the `Host` the client wrote and a front end's statement about its own client.
    #[test]
    fn an_address_stating_no_port_is_dialled_on_the_port_this_process_is_served_on() {
        for served in [9297u16, 35713, 1024] {
            let base = format!("https://127.0.0.1:{served}");
            for stated in ["", ":9463", ":31001", ":45037", &format!(":{served}")] {
                let addressed = format!("127.0.0.1{stated}");
                // A stated port is the client's own address and is kept; a call that states
                // none is completed with the port this process is served on. The host is the
                // loopback interface either way, announced under its reserved name.
                let expected = match stated.is_empty() {
                    true => format!("localhost:{served}"),
                    false => format!("localhost{stated}"),
                };
                for by_a_front_end in [false, true] {
                    let parts = match by_a_front_end {
                        true => request_parts(Some("127.0.0.1:18443"), Some(&addressed)),
                        false => request_parts(Some(&addressed), None),
                    };
                    let case = format!(
                        "a call stating {addressed:?} (front end: {by_a_front_end}) on a process \
                         served at {served}"
                    );
                    let resolved = relay_authority(&parts, &base);
                    assert_eq!(
                        resolved, expected,
                        "case {case:?}: expected the relay authority {expected:?}, got \
                         {resolved:?}"
                    );
                }
            }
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
