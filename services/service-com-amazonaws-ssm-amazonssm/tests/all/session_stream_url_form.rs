// SPDX-License-Identifier: CC0-1.0

//! The FORM of the data-channel URL a session is announced at, for every call that mints one.
//!
//! RULE under test: a URL an operation hands a caller to open a resource's data channel with
//! carries the ADDRESS the socket this emulator serves that channel on accepts connections at,
//! the fixed path the model documents the channel by, — as that path's one segment — the
//! identifier of the resource the same response named, and, as its query, the HALF of the
//! stream the client opens. For a session that is
//! `StartSessionResponse$StreamUrl`, "a URL back to SSM Agent on the managed node that the
//! Session Manager client uses to send commands and receive output from the node. Format:
//! `wss://ssmmessages.region.amazonaws.com/v1/data-channel/session-id?stream=(input|output)`",
//! where `session-id` "represents the ID of a Session Manager session";
//! `ResumeSessionResponse$StreamUrl` carries the same URL for the session it reconnects. The
//! query asserted below is therefore the `stream` parameter that documented format writes,
//! carrying one of the two halves it names — and no parameter the format does not name.
//!
//! The HOST is this emulator's rather than the Systems Manager messages endpoint's, because
//! what a client does with the value is DIAL it: a name in a zone Amazon Web Services publishes
//! its own endpoints in resolves nowhere near this process, and this emulator's front door
//! serves no protocol upgrade, so the channel answers on a socket of the core's own and that
//! socket's address is what a client can reach. Each case therefore opens a connection to the
//! announced address, which is what says the URL leads to a socket that answers — at the
//! loopback literal the announced host is held to, so nothing else is ever dialled.
//!
//! The rows differ along what the rule generalises over: the REGION the session is started in,
//! the call that minted the URL (a start and each reconnect of that same session) and how many
//! sessions one endpoint has handed out — a second session is announced the same socket under
//! its own session's path.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::net::TcpStream;

use crate::ec2_managed_node_registration::{create_profile, emulator, launch, node_when_registered};
use crate::parameter_store::{call_in_region, published_image_id_in, REGION};
use crate::session_manager_sessions::{registering_profile, start_session, OTHER_REGION};

/// The fixed path the model documents a session's data channel by, under which the session's
/// own id stands.
const DATA_CHANNEL_PATH_PREFIX: &str = "/v1/data-channel/";

/// The query parameter a Session Manager data-channel URL names the half of the stream with,
/// from the documented format of `StartSessionResponse$StreamUrl`.
const STREAM_QUERY_KEY: &str = "stream";

/// The halves that format admits for [`STREAM_QUERY_KEY`] — `stream=(input|output)` — so the
/// announced query is held to the documented vocabulary rather than to one spelling.
const STREAM_HALVES: &[&str] = &["input", "output"];

/// The address a connection to the announced channel is opened at: the loopback interface the
/// core binds a resource listener on, which is the host every announced authority names.
const LOOPBACK_HOST: &str = "127.0.0.1";

/// One row of the table: the Region a session is started in, how often its client reconnects,
/// and how many sessions that Region's endpoint hands out.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    region: &'static str,
    /// How many times the client reconnects, each of which announces a URL of its own.
    reconnects: usize,
    /// How many sessions are started against the node, each of which is announced its own.
    sessions: usize,
}

/// Launch one instance in `region` with the registering profile and look again until this
/// endpoint reports it as a managed node, as the node id a session can be started against.
async fn registered_node_in(router: &MultiServiceRouter, case: &str, region: &str) -> String {
    let image = published_image_id_in(router, region).await;
    let instance_id = launch(router, case, region, &image, Some(registering_profile().name)).await;
    node_when_registered(router, case, region, &instance_id).await;
    instance_id
}

/// Reconnect one session and answer the status and body, whatever it was.
async fn resume_session(
    router: &MultiServiceRouter,
    region: &str,
    session_id: &str,
) -> (u16, Value) {
    call_in_region(
        router,
        region,
        "ResumeSession",
        &json!({ "SessionId": session_id }),
    )
    .await
}

/// Hold one announced `StreamUrl` to the rule, for the session `session_id` it was answered
/// alongside, and answer the authority it carries.
async fn announced(case: &str, session_id: &str, stream_url: &str) -> String {
    use service_common::data_plane_addressing as addressing;

    assert!(
        stream_url.starts_with("wss://"),
        "case {case:?}: expected a wss:// URL, got {stream_url:?}"
    );
    // The authority and what follows it, split through the workspace's own reading of which
    // address an announced URL sends a client to.
    let (authority, rest) = addressing::url_authority(stream_url)
        .split_once('/')
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a data-channel path, got {stream_url:?}")
        });
    let (path, query) = rest
        .split_once('?')
        .unwrap_or_else(|| panic!("case {case:?}: expected a stream query, got {stream_url:?}"));

    // The AUTHORITY: the address this emulator's own channel socket accepts connections at,
    // and never one of Amazon Web Services' hosts, which resolves nowhere near this process.
    let host = addressing::host_only(authority);
    assert!(
        !addressing::addresses_an_aws_endpoint(host),
        "case {case:?}: an announced host must name no endpoint of Amazon Web Services' own, \
         got {stream_url:?}"
    );
    assert_eq!(
        host, LOOPBACK_HOST,
        "case {case:?}: an announced host must name the interface this emulator serves the \
         channel on, got {stream_url:?}"
    );
    let port = addressing::addressed_port(Some(authority))
        .unwrap_or_else(|| panic!("case {case:?}: expected the served port, got {authority:?}"));
    let port = u16::try_from(port)
        .unwrap_or_else(|_| panic!("case {case:?}: expected a port, got {authority:?}"));
    // What a client does with the value: the announced socket has to answer a connection at
    // all, or the URL leads nowhere. The announced host is held to this emulator's own
    // loopback listener just above, so this dial names that literal and reaches nothing else.
    let dialled = TcpStream::connect(("127.0.0.1", port)).await;
    assert!(
        dialled.is_ok(),
        "case {case:?}: the announced channel at {authority:?} must accept a connection, got \
         {:?}",
        dialled.err()
    );

    // The PATH: the documented prefix and this response's own session, so a client that
    // correlates the channel back to the session it started matches this URL.
    assert_eq!(
        format!("/{path}"),
        format!("{DATA_CHANNEL_PATH_PREFIX}{session_id}"),
        "case {case:?}: expected the data-channel path of {session_id}, got {stream_url:?}"
    );
    // The QUERY: the `stream` parameter the documented format writes, carrying one of the two
    // halves it names — and nothing else, so a parameter that format does not name is refused.
    let (parameter, half) = query.split_once('=').unwrap_or_else(|| {
        panic!("case {case:?}: expected a {STREAM_QUERY_KEY} parameter, got {query:?}")
    });
    assert_eq!(
        parameter, STREAM_QUERY_KEY,
        "case {case:?}: expected the documented {STREAM_QUERY_KEY} parameter, got {query:?}"
    );
    assert!(
        STREAM_HALVES.contains(&half),
        "case {case:?}: expected one of the documented halves {STREAM_HALVES:?}, got {query:?}"
    );
    // And it is the one half this service announces, spelled out rather than built from a
    // constant: a client that opens the channel sends on it.
    assert_eq!(
        query, "stream=input",
        "case {case:?}: expected the announced half of the stream, got {query:?}"
    );
    authority.to_string()
}

/// Every call that announces a data channel answers a URL of the documented form, naming the
/// session it answered on a socket this emulator serves.
#[tokio::test]
async fn every_announced_stream_url_names_its_session_on_a_served_socket() {
    let router = emulator();
    create_profile(&router, &registering_profile()).await;

    let rows = [
        Row {
            case: "a session of the endpoint's own Region, reconnected once",
            region: REGION,
            reconnects: 1,
            sessions: 1,
        },
        Row {
            case: "a session of another Region, reconnected three times",
            region: OTHER_REGION,
            reconnects: 3,
            sessions: 1,
        },
        Row {
            case: "two sessions against one node, neither reconnected",
            region: REGION,
            reconnects: 0,
            sessions: 2,
        },
    ];

    // Every path a URL of this emulator announced, so two sessions cannot be announced one
    // channel.
    let mut channels = BTreeSet::new();

    for row in rows {
        let node = registered_node_in(&router, row.case, row.region).await;
        for session in 1..=row.sessions {
            let case = format!("{} (session {session})", row.case);
            let (status, body) =
                start_session(&router, row.region, &json!({ "Target": node })).await;
            assert_eq!(
                status, 200,
                "case {case:?}: StartSession must be served, got {status} with {body}"
            );
            let session_id = body["SessionId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a start reports a SessionId: {body}"))
                .to_string();
            let started = body["StreamUrl"].as_str().unwrap_or_default().to_string();
            let authority = announced(&case, &session_id, &started).await;
            assert!(
                channels.insert(started.clone()),
                "case {case:?}: expected a channel of its own, got one an earlier start \
                 announced: {started:?}"
            );

            for attempt in 1..=row.reconnects {
                let (status, body) = resume_session(&router, row.region, &session_id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: reconnect {attempt} must be served, got {status} with {body}"
                );
                let reconnected = body["StreamUrl"].as_str().unwrap_or_default().to_string();
                let again = announced(&case, &session_id, &reconnected).await;
                // One socket serves every session of the store, as one regional endpoint
                // serves every session of a Region, so a reconnect is announced the address
                // the start was — and the channel it names is that session's own.
                assert_eq!(
                    again, authority,
                    "case {case:?}: reconnect {attempt} expected the channel's own socket \
                     {authority:?}, got {reconnected:?}"
                );
            }
        }
    }
}
