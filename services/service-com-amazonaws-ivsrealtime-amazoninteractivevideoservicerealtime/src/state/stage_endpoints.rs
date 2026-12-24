// SPDX-License-Identifier: CC0-1.0

//! The four ADDRESSES every stage this service reports announces — the event channel a
//! client subscribes to and the three real-time endpoints it publishes on — built here and
//! nowhere else, so every operation that projects a `Stage` announces the same set.
//!
//! All four name THIS emulator, because this emulator is the only thing serving the stage.
//! `StageEndpoints` is "Summary information about various endpoints for a stage. We
//! recommend that you cache these values at stage creation", and each member is an address
//! a client then DIALS — "the endpoint to be used for IVS real-time streaming using the
//! WHIP protocol", the RTMP and RTMPS endpoints beside it, and the events endpoint
//! (`smithy_query(query="shape",shape="StageEndpoints")`). A client does exactly what the
//! member says: it caches the value and connects to it.
//!
//! RULE: a member a service fills with the address of a data plane a client DIALS carries an
//! authority THIS DEPLOYMENT IS REACHED AT — the `host[:port]` the socket answering that
//! member accepts connections on — and never a name composed by prefixing labels to it. A
//! published address is handed to the client's OWN resolver and then to its socket, and a
//! resolver answers the names a zone really reserves rather than labels somebody prefixed to
//! them, so a composed name is resolvable only through the register of the planes this
//! emulator serves in process: an encoder, a WHIP publisher or a console running anywhere
//! else fails to resolve it before a single byte is exchanged, and the control plane would
//! be reporting a healthy 200 for a data plane nothing can dial. The same reading the rest
//! of the tree publishes a dialable address by
//! ([`::service_common::data_plane_addressing::announced_emulator_authority`] for a plane
//! served at this emulator's front door, and the address the core reports for a listener of
//! the plane's own).
//!
//! That splits the four in two, by WHICH socket of this deployment answers them:
//!
//! * the event channel and the WHIP endpoint are answered at this emulator's own front door,
//!   so both carry the `host[:port]` their caller reached it at
//!   ([`announced_authority`]) — an SDK opens the channel back to the endpoint it is already
//!   talking to, and a WHIP publisher POSTs its offer to the same address;
//! * the two CONTRIBUTION endpoints are dialed by an ENCODER speaking RTMP, which the front
//!   door does not serve, so both carry the `host:port` this deployment's own contribution
//!   plane is PUBLISHED at for the caller being answered ([`super::ingest_plane`], whose
//!   socket the core binds and whose published address is the workspace's one reading of
//!   which of this machine's addresses that socket is dialable at — the address it was bound
//!   on, or, where the core took every address of the machine, the address this caller
//!   reached this emulator at). A deployment that could open no such plane announces neither
//!   member, because an address nothing answers on is the one thing a member whose whole
//!   purpose is to be dialed may not carry.
//!
//! The three members a client OTHER THAN the caller dials — the WHIP publisher's and the
//! encoder's — carry that same socket spelled with the NAME RFC 6761 reserves for the
//! loopback interface wherever the address it is reached at is a loopback ADDRESS LITERAL
//! ([`announced_plane_authority`]): the two are spellings of one interface, every resolver
//! answers that name with it, and a publisher validating a host field or presenting it in a
//! TLS `server_name` extension can use a name where it cannot use a literal. The event
//! channel is the one member the READING CALLER opens, so it carries that caller's own
//! address exactly as it dialled it.
//!
//! What stays fixed beside the authority is each member's PROTOCOL: the scheme a client
//! parses out of the value (`wss`, `https`, `rtmp`, `rtmps`) and the path that protocol dials
//! under the host — the event channel and the WHIP endpoint are dialed at the host itself,
//! while an RTMP or RTMPS contribution dials the application path both carry. Nothing of the
//! stage's own identity is in any of them: which stage a connection joins is carried by the
//! participant token the client presents on the WHIP and events endpoints (its audience is
//! the stage's ARN) and by the ingest key an encoder authenticates with on the two
//! contribution endpoints, which is why the model's four endpoints are a summary a client
//! may cache and reuse.
//!
//! All four are therefore composed at PROJECTION time, per request
//! ([`announced_stage_endpoints`]), and none is stored: a stage reached through one
//! addressing is never answered another addressing's, and a read composes the values without
//! writing anything.
//!
//! Nothing here is ever CONNECTED to. This module formats strings into a response and holds
//! no outbound client, socket or resolver; every address it composes names this process's
//! own inbound addresses — the port the request was answered on, and the socket the core
//! bound for the contribution plane — so no value it reports leads off this machine.

use crate::ops::types::StageEndpoints;

/// The application an RTMP or RTMPS contribution dials under the host, which is the path
/// both of those endpoints carry — the application name an encoder appends its stream key
/// to.
const CONTRIBUTE_APPLICATION_PATH: &str = "/app/";

/// The four endpoints every stage of this deployment announces, as this service reports
/// them to the request in `ctx`, contributed to on the plane open at `contribute`.
///
/// Every operation that answers a `Stage` runs it through this, so the create, the read and
/// the update all announce one set — which is what the model's "cache these values at stage
/// creation" depends on.
///
/// Each value is `<scheme>://<authority><path>`, with the authority the one the socket
/// answering that member accepts connections at (the module's RULE).
///
/// `contribute` is the `host:port` this deployment's contribution plane is PUBLISHED at for
/// this caller, which is what it answers RTMP and RTMPS on
/// ([`super::contribute_authority`]), or `None` for a deployment that could open none — and
/// then the stage announces no contribution address at all, for either member.
#[must_use]
pub fn announced_stage_endpoints(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    contribute: Option<&str>,
) -> StageEndpoints {
    announced_endpoints_at(&announced_authority(ctx), contribute)
}

/// [`announced_stage_endpoints`] over the two addresses it reads, so the composition behind
/// the four members is stated once and can be read on its own: `reached` is the `host[:port]`
/// the caller reached this emulator's front door at, and `contribute` the `host:port` the
/// contribution plane answers on.
fn announced_endpoints_at(reached: &str, contribute: Option<&str>) -> StageEndpoints {
    let whip = announced_plane_authority(reached);
    let contribute = contribute.map(announced_plane_authority);
    StageEndpoints {
        events: Some(format!("wss://{reached}")),
        whip: Some(format!("https://{whip}")),
        rtmp: contribute
            .as_ref()
            .map(|plane| format!("rtmp://{plane}{CONTRIBUTE_APPLICATION_PATH}")),
        rtmps: contribute
            .as_ref()
            .map(|plane| format!("rtmps://{plane}{CONTRIBUTE_APPLICATION_PATH}")),
    }
}

/// The `host[:port]` a plane reached at `authority` is announced at to the client that DIALS
/// it with its own wire protocol — the WHIP publisher and the encoder, neither of which is
/// the caller that read the stage.
///
/// The tree's one reading of that question
/// ([`::service_common::data_plane_addressing::announced_dialable_authority`]): the same
/// socket, with a loopback address literal spelled as the name RFC 6761 reserves for that
/// interface — every resolver answers it, and a publisher validating a host field or presenting
/// one in a TLS `server_name` extension can use a name where it cannot use a literal — with the
/// port that socket answers on kept and no label prefixed to the host (the module's RULE).
fn announced_plane_authority(authority: &str) -> String {
    ::service_common::data_plane_addressing::announced_dialable_authority(authority)
}

/// The `host[:port]` this service is reached at, which is the authority every address it
/// announces for a plane served at the front door carries.
///
/// The workspace's one reading of which address this emulator announces an address of its
/// own at ([`::service_common::data_plane_addressing::announced_emulator_authority`]), in
/// the same order the sibling IVS plane announces a channel's addresses by:
///
/// * the EMULATOR'S OWN endpoint this request addressed, port included — a client configured
///   with one local endpoint resolves nothing else, so it is handed back the very address it
///   is already talking to;
/// * else the address this process is SERVED at, for a request that addressed one of AWS's
///   own hosts instead, an in-process call of another service included, so that caller is
///   announced the one address this process answers on;
/// * else the base an emulator served on no port at all reports, so the value still names
///   this emulator rather than a host belonging to someone else.
#[must_use]
pub fn announced_authority(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::service_common::data_plane_addressing::announced_emulator_authority(
        ctx.parts(),
        ctx.endpoint().as_str(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value one member of a projection carries, `None` where the member is announced at
    /// all — and `None` for a name no member of the shape carries, so a mis-spelled member in a
    /// row fails loudly rather than asserting about another member.
    fn member(endpoints: &StageEndpoints, member: &str) -> Option<String> {
        match member {
            "events" => endpoints.events.clone(),
            "whip" => endpoints.whip.clone(),
            "rtmp" => endpoints.rtmp.clone(),
            "rtmps" => endpoints.rtmps.clone(),
            _ => None,
        }
    }

    /// RULE: every announced member carries the authority of the socket this deployment
    /// ANSWERS it on — the front door's for the two members its own listener answers, the
    /// contribution socket's for the two an encoder dials — with no label prefixed to it, and
    /// with a loopback literal spelled as the name RFC 6761 reserves for that interface where
    /// the member is dialed by a client other than the reading caller.
    #[test]
    fn every_announced_member_carries_an_authority_this_deployment_is_reached_at() {
        let loopback = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
        // The rows span the authorities a caller reaches this emulator at and the socket the
        // contribution plane was bound on: both loopback literals, a routable literal, a
        // bracketed IPv6 literal, a name an operator serves this emulator under, one of AWS's
        // own hosts, and an authority naming no port — with, for each, the spelling the three
        // dialed members carry.
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a loopback literal",
                "127.0.0.1:36119",
                "127.0.0.1:41731",
                "localhost:36119",
                "localhost:41731",
            ),
            (
                "another loopback literal",
                "127.0.0.53:9297",
                "127.0.0.53:40797",
                "localhost:9297",
                "localhost:40797",
            ),
            (
                "a routable literal",
                "198.51.100.7:8443",
                "10.0.0.7:1935",
                "198.51.100.7:8443",
                "10.0.0.7:1935",
            ),
            (
                "a bracketed IPv6 literal",
                "[::1]:9297",
                "[::1]:34947",
                "localhost:9297",
                "localhost:34947",
            ),
            (
                "a name of the operator's own",
                "emulator.test:8443",
                "emulator.test:44523",
                "emulator.test:8443",
                "emulator.test:44523",
            ),
            (
                "an authority naming no port",
                "127.0.0.1",
                "127.0.0.1:1935",
                loopback,
                "localhost:1935",
            ),
            (
                "one of AWS's own hosts",
                "ivs.us-east-1.amazonaws.com",
                "ivs.us-east-1.amazonaws.com:1935",
                loopback,
                "localhost:1935",
            ),
        ];
        for (case, reached, contribute, dialed_front_door, dialed_contribute) in rows {
            let endpoints = announced_endpoints_at(reached, Some(contribute));
            // The event channel is the one member the READING caller opens, so it carries that
            // caller's own address exactly as it dialled it.
            assert_eq!(
                member(&endpoints, "events"),
                Some(format!("wss://{reached}")),
                "case {case:?}: the event channel is announced at the address its caller \
                 reached, got {endpoints:?}"
            );
            // The three members a client OTHER than that caller dials: the socket answering
            // each, in the spelling such a client resolves.
            for (name, scheme, path, expected, socket) in [
                ("whip", "https", "", dialed_front_door, reached),
                (
                    "rtmp",
                    "rtmp",
                    CONTRIBUTE_APPLICATION_PATH,
                    dialed_contribute,
                    contribute,
                ),
                (
                    "rtmps",
                    "rtmps",
                    CONTRIBUTE_APPLICATION_PATH,
                    dialed_contribute,
                    contribute,
                ),
            ] {
                let value = member(&endpoints, name).unwrap_or_else(|| {
                    panic!("case {case:?}: expected a {name} endpoint, got {endpoints:?}")
                });
                assert_eq!(
                    value,
                    format!("{scheme}://{expected}{path}"),
                    "case {case:?}: expected {name} at {expected:?} over {scheme:?}, got \
                     {value:?}"
                );
                let authority =
                    ::service_common::data_plane_addressing::announced_uri_authority(&value);
                assert_eq!(
                    authority, *expected,
                    "case {case:?}: {name} must carry the authority of the socket answering it, \
                     got {authority:?}"
                );
                assert!(
                    !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
                        ::service_common::data_plane_addressing::host_only(authority)
                    ),
                    "case {case:?}: {name} must name no endpoint of AWS's own, got {authority:?}"
                );
                // A socket reached at the loopback interface is announced as that interface,
                // whichever of its two spellings the member carries.
                let names_the_loopback =
                    ::service_common::data_plane_addressing::names_the_loopback_interface;
                assert!(
                    !names_the_loopback(socket) || names_the_loopback(authority),
                    "case {case:?}: {name} must name the interface the socket answering it is \
                     reached on, got {authority:?}"
                );
            }
        }
    }

    /// RULE: a deployment that could open no contribution plane announces NEITHER
    /// contribution member, because an address nothing answers on may not be announced —
    /// while the two members its front door answers are announced as always.
    #[test]
    fn a_deployment_without_a_contribution_plane_announces_neither_encoder_member() {
        let reached = "127.0.0.1:36119";
        let endpoints = announced_endpoints_at(reached, None);
        for name in ["rtmp", "rtmps"] {
            let value = member(&endpoints, name);
            assert!(
                value.is_none(),
                "case {name:?}: a deployment with no contribution plane announces no \
                 contribution address, got {value:?}"
            );
        }
        assert_eq!(
            endpoints.events.as_deref(),
            Some(format!("wss://{reached}").as_str()),
            "the event channel is announced at the address its caller reached, got \
             {endpoints:?}"
        );
        assert_eq!(
            endpoints.whip.as_deref(),
            Some("https://localhost:36119"),
            "the WHIP endpoint is announced at the socket its caller reached, spelled as the \
             name reserved for that interface, got {endpoints:?}"
        );
    }
}
