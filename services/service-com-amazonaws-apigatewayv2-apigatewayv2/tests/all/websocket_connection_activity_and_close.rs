// SPDX-License-Identifier: CC0-1.0

//! What the CONNECTION REGISTRY behind a WEBSOCKET api's `@connections` endpoint reports about a
//! connection while its client is carried on the socket — driven over a real connection to the
//! socket the api announces.
//!
//! The rule under test, one level above the recorded case (one connection, one frame sent after
//! an idle spell):
//!
//! > **`ConnectedAt` is the instant the opening handshake completed and `LastActiveAt` the
//! > instant of the last traffic on the connection, so the two are distinct clocks: every frame
//! > the CLIENT sends over the socket moves `LastActiveAt` forward — whatever that frame carries
//! > and whatever the api does with it — while `ConnectedAt` never moves again.** A caller reaps
//! > idle connections by comparing `LastActiveAt` with now (`GetConnection`, then
//! > `DeleteConnection` for the stale ones), so a connection whose client is still sending must
//! > never read as idle since its handshake, and a caller that distinguishes the handshake's
//! > instant from the last traffic's must be able to.
//!
//! The rows span what the restamp generalises over: the KIND of frame the client sent — a message
//! the api routes, a message carrying no routing member at all, and a PING frame no route of the
//! api serves.
//!
//! The second rule here is what the END of that connection does to the same registry:
//!
//! > **A connection stops existing the moment it DISCONNECTS, so every `@connections` call naming
//! > its id from then on is refused `410 GoneException`, however the client ended it.** Those rows
//! > span how the client ended it: by stating a close, and by its socket simply going away.
//!
//! What the sibling suites own and this one does not restate: the `@connections` answer for every
//! form of id, the fact that REPORTING a connection advances nothing, and the end a
//! `DeleteConnection` makes (`websocket_endpoint_connections`, whose report reader and
//! advance deadline this suite calls rather than keeping a second copy of); the handshake and the
//! frames (`websocket_transport_data_plane`); and what a `$disconnect` route's own handler reads
//! when it pushes to the connection whose close it is being told about
//! (`core/router/tests/all/apigatewayv2_websocket_lifecycle_watcher_push.rs`, where a real
//! backend makes that call).

use std::time::{Duration, Instant};

use futures_util::SinkExt;
use tokio_tungstenite::tungstenite::Message;

use crate::path_label::addressed;
use crate::websocket_endpoint_connections::{
    connections_call, deploy, emulator_with_connections, next_frame, open_connection, reported,
    Reported, ADVANCE_DEADLINE,
};
use crate::websocket_transport_data_plane::ClientSocket;

/// What a `@connections` call naming a connection that no longer exists is refused with: the
/// status, and the shape it names in the header a `restJson1` client reads an error's shape from
/// (`GoneException` being memberless, that header is where it names itself).
const GONE: u16 = 410;
const GONE_CODE: &str = "GoneException";

/// How often a condition another part of the emulator owes is looked at again.
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// The frame a row sends to make the client ACTIVE on its connection.
#[derive(Debug, Clone, Copy)]
enum Traffic {
    /// A text message naming the route the api's `RouteSelectionExpression` selects.
    Routed,
    /// A text message carrying no routing member at all, served by the catch-all route.
    Unnamed,
    /// A PING frame: a frame of the protocol itself, which no route of the api serves.
    Ping,
}

impl Traffic {
    /// Send one such frame, and read whatever the api answers a MESSAGE with, so the next read of
    /// the socket is the next answer rather than this one's. A ping is answered by the protocol
    /// implementation itself and leaves nothing of the api to read.
    async fn sent(self, case: &str, socket: &mut ClientSocket) {
        let message = match self {
            Self::Routed => Message::Text(r#"{"action":"whoami"}"#.to_string().into()),
            Self::Unnamed => Message::Text("plain text, naming no action".to_string().into()),
            Self::Ping => Message::Ping(Vec::new().into()),
        };
        socket
            .send(message)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the frame must be sent, got {error}"));
        if !matches!(self, Self::Ping) {
            next_frame(case, socket).await;
        }
    }
}

/// A frame the CLIENT sends moves the connection's `LastActiveAt` forward, whatever the frame
/// carries, and leaves its `ConnectedAt` where the handshake set it.
#[tokio::test]
async fn a_client_frame_advances_last_active_at_and_never_connected_at() {
    let rows: &[(&str, &str, Traffic)] = &[
        (
            "a message the api routes",
            "activity-routed",
            Traffic::Routed,
        ),
        (
            "a message naming no route of its own",
            "activity-unnamed",
            Traffic::Unnamed,
        ),
        (
            "a ping frame no route of the api serves",
            "activity-ping",
            Traffic::Ping,
        ),
    ];
    let emulator = emulator_with_connections();
    for (case, name, traffic) in rows {
        let api = deploy(&emulator, case, name).await;
        let (mut socket, connection_id) = open_connection(case, &api.authority).await;
        let baseline = reported(case, &api.authority, &connection_id).await;

        // The frame is sent again until the reported instant HAS moved: how many frames that
        // takes is the host clock's resolution to decide, so the case waits for the CONDITION and
        // gives up only at [`ADVANCE_DEADLINE`].
        let deadline = Instant::now() + ADVANCE_DEADLINE;
        let mut advanced: Option<Reported> = None;
        while advanced.is_none() && Instant::now() < deadline {
            traffic.sent(case, &mut socket).await;
            let after = reported(case, &api.authority, &connection_id).await;
            assert_eq!(
                after.connected_at, baseline.connected_at,
                "case {case:?}: client traffic must not move connectedAt, got {:?} after {:?}",
                after.connected_at, baseline.connected_at
            );
            if after.last_active_at != baseline.last_active_at {
                advanced = Some(after);
            }
        }
        let advanced = advanced.unwrap_or_else(|| {
            panic!(
                "case {case:?}: a frame the client sent must advance lastActiveAt past {:?}",
                baseline.last_active_at
            )
        });
        assert!(
            advanced.last_active_at > baseline.last_active_at,
            "case {case:?}: expected lastActiveAt later than {:?}, got {:?}",
            baseline.last_active_at,
            advanced.last_active_at
        );
        assert!(
            advanced.last_active_at > advanced.connected_at,
            "case {case:?}: expected lastActiveAt {:?} past the handshake's connectedAt {:?}",
            advanced.last_active_at,
            advanced.connected_at
        );
    }
}

/// How one row's client ENDS its connection.
#[derive(Debug, Clone, Copy)]
enum Ending {
    /// It states a close, which is the closing handshake RFC 6455 §5.5.1 prescribes.
    ClosedByTheClient,
    /// Its socket simply goes away, with nothing said.
    SocketGoesAway,
}

/// A connection its CLIENT ended stops existing at once: every `@connections` call naming its id
/// from then on is refused `410 GoneException`, however the client ended it.
#[tokio::test]
async fn a_connection_its_client_ended_is_gone_to_every_later_caller() {
    let rows: &[(&str, &str, Ending)] = &[
        (
            "a connection the client closed",
            "ended-by-a-close",
            Ending::ClosedByTheClient,
        ),
        (
            "a connection whose socket went away",
            "ended-by-a-silence",
            Ending::SocketGoesAway,
        ),
    ];
    let emulator = emulator_with_connections();
    for (case, name, ending) in rows {
        let api = deploy(&emulator, case, name).await;
        let (mut socket, connection_id) = open_connection(case, &api.authority).await;
        // It is open until it ends, which is what makes the refusal below the END of the
        // connection rather than an id that never named one.
        let live = reported(case, &api.authority, &connection_id).await;
        assert!(
            live.last_active_at >= live.connected_at,
            "case {case:?}: an open connection reports its own instants, got {live:?}"
        );

        match ending {
            Ending::ClosedByTheClient => socket.close(None).await.unwrap_or_else(|error| {
                panic!("case {case:?}: the close must be sent, got {error}")
            }),
            Ending::SocketGoesAway => drop(socket),
        }

        // The serving task reads the end and forgets the connection, so the case looks again
        // until the id names a connection that no longer exists.
        let deadline = Instant::now() + ADVANCE_DEADLINE;
        loop {
            let answer =
                connections_call(case, &api.authority, "GET", &addressed(&connection_id), b"")
                    .await;
            if answer.status == GONE {
                assert_eq!(
                    answer.error_type, GONE_CODE,
                    "case {case:?}: the refusal must name {GONE_CODE}, got {:?}",
                    answer.error_type
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: GetConnection must be refused {GONE} once the connection has \
                 ended, got {} {:?}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            tokio::time::sleep(LOOK_INTERVAL).await;
        }

        // And the other reads of the same id answer alike, which is what has a backend drop its
        // own row for the connection.
        for (operation, method, body) in [
            ("PostToConnection", "POST", b"a final push".as_slice()),
            ("DeleteConnection", "DELETE", b"".as_slice()),
        ] {
            let answer =
                connections_call(case, &api.authority, method, &addressed(&connection_id), body)
                    .await;
            assert_eq!(
                (answer.status, answer.error_type.as_str()),
                (GONE, GONE_CODE),
                "case {case:?}: {operation} on an ended connection must be refused {GONE} \
                 {GONE_CODE}, got {} {} {:?}",
                answer.status,
                answer.error_type,
                String::from_utf8_lossy(&answer.body)
            );
        }
    }
}
