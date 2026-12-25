// SPDX-License-Identifier: CC0-1.0

//! WHICH request target of a deployed WEBSOCKET stage an `execute-api` endpoint upgrades, read
//! off the wire on the api's own socket and through this emulator's own front door.
//!
//! The rule these rows assert:
//!
//! > A WEBSOCKET api's stage is served at ONE request target and no other — "the stage name …
//! > appended to this URI to form a complete path to a deployed API stage"
//! > (`Api$ApiEndpoint`) — and such an api selects the route serving a call from the MESSAGE
//! > each frame carries (`Api$RouteSelectionExpression`) rather than from a path, so nothing of
//! > it is published BELOW that target. A handshake whose target carries any further segment
//! > therefore names no deployed stage: it is refused the way an `execute-api` endpoint refuses
//! > a call it serves nothing for — `403` with the gateway's own `{"message":"Forbidden"}`
//! > envelope, naming NO CONNECTION, because a connection belongs to the connection request a
//! > handshake places against a served stage and this target resolved no stage to place one
//! > against — and is never switched to `101`, so a client that mis-formed its URI gets no socket
//! > under the stage. The empty segment a trailing `/` writes is no segment at all, so
//! > `/{stage}/` is that same stage, and the query string a client carries is no part of the
//! > target either.
//!
//! The rows span what the rule generalises over: HOW MANY segments follow the stage (none, one,
//! two), WHAT that segment says (an ordinary name, a reserved route key written as a path), the
//! trailing separator, the query string, and WHICH of the two spellings an `execute-api`
//! endpoint serves the target in (`/{stage}` and the endpoint marker
//! `/_aws/execute-api/{api-id}/{stage}` a client that rewrote the announced URI carries). Each
//! row is driven against TWO deployed stages, a plain name and one at an unusual form, so what
//! the answer turns on is the target rather than the stage.
//!
//! Both front doors that answer such a handshake are driven, because the rule is one rule: the
//! api's OWN socket, which completes the upgrade, and this emulator's own endpoint, which
//! answers an upgraded handshake the address of that socket instead
//! (`websocket_handshake_switches_to_the_apis_socket`). A handshake refused here is sent
//! nowhere.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{emulator, REGION};
use crate::websocket_connect_identity_source_socket_answer::{
    answered_at, Answered, SWITCHING_PROTOCOLS,
};
use crate::websocket_handshake_data_plane::{message, send, CLIENT_KEY};
use crate::websocket_transport_data_plane::{
    create_api, create_integration, create_route, create_stage, dial_loopback, Api,
};

/// The refusal an `execute-api` endpoint answers a call it serves nothing for.
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The members a gateway answer of this plane carries: the reason, the connection the call
/// belongs to, and the id of the call itself.
const GATEWAY_MEMBERS: &[&str] = &["connectionId", "message", "requestId"];

/// The status this emulator's own endpoint answers a handshake it cannot switch itself: the
/// address of the socket that can.
const SWITCH_ADDRESS: u16 = 307;

/// The route the api holds: a NON-SPECIAL route key over a MOCK integration, with no `$connect`
/// route beside it — so nothing of the api's own configuration refuses a handshake this endpoint
/// serves and every row's answer turns on its target alone.
const ROUTE_KEY: &str = "whoami";

/// The two stages the api deploys: a plain name, and one carrying the mixed case, the underscore
/// and the hyphen a stage name may hold.
const STAGES: &[&str] = &["live", "Stage_1-x"];

/// The path marker this emulator serves an api's data plane under when the host names no api:
/// `/_aws/execute-api/{api-id}/{stage}`, the addressing a client that rewrote the announced URI
/// onto the endpoint it was already talking to arrives with.
const LOCAL_MARKER: &str = "/_aws/execute-api";

/// This emulator's own endpoint, which is where a client that cannot resolve the `execute-api`
/// host points its socket.
const EMULATOR_AUTHORITY: &str = "127.0.0.1:9297";

/// One row: the target a client addresses the deployed stage at, and whether that target is the
/// stage itself.
struct Row {
    case: &'static str,
    /// Whether the target is written in the endpoint-marker spelling.
    marked: bool,
    /// What the target carries after the segment naming the stage, with its separator, and
    /// nothing for the stage itself.
    under: &'static str,
    /// The query string the client carried, without its `?`, and empty for one carrying none.
    query: &'static str,
    /// Whether this target addresses the stage itself, and so may be upgraded.
    the_stage_itself: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the stage itself",
        marked: false,
        under: "",
        query: "",
        the_stage_itself: true,
    },
    Row {
        case: "the stage itself with a trailing separator, which writes no further segment",
        marked: false,
        under: "/",
        query: "",
        the_stage_itself: true,
    },
    Row {
        case: "the stage itself carrying a query string",
        marked: false,
        under: "",
        query: "agent=alice&token=a%20b",
        the_stage_itself: true,
    },
    Row {
        case: "one segment below the stage",
        marked: false,
        under: "/extra",
        query: "",
        the_stage_itself: false,
    },
    Row {
        case: "two segments below the stage",
        marked: false,
        under: "/items/42",
        query: "",
        the_stage_itself: false,
    },
    Row {
        case: "a reserved route key written as a path segment below the stage",
        marked: false,
        under: "/$connect",
        query: "",
        the_stage_itself: false,
    },
    Row {
        case: "a segment below the stage carrying a query string",
        marked: false,
        under: "/extra",
        query: "agent=alice",
        the_stage_itself: false,
    },
    Row {
        case: "the endpoint marker naming the stage itself",
        marked: true,
        under: "",
        query: "",
        the_stage_itself: true,
    },
    Row {
        case: "the endpoint marker with one segment below the stage",
        marked: true,
        under: "/extra",
        query: "",
        the_stage_itself: false,
    },
];

impl Row {
    /// The request target this row addresses `stage` of `api_id` at.
    fn target(&self, api_id: &str, stage: &str) -> String {
        let named = if self.marked {
            format!("{LOCAL_MARKER}/{api_id}/{stage}")
        } else {
            format!("/{stage}")
        };
        let path = format!("{named}{}", self.under);
        if self.query.is_empty() {
            path
        } else {
            format!("{path}?{}", self.query)
        }
    }

    /// The `Host` a handshake made at this emulator's own front door states: the api's own
    /// `execute-api` host for a target naming the stage alone, and the emulator's own endpoint
    /// for the marker spelling, which names the api in the path on any host.
    fn front_door_host(&self, api_id: &str) -> String {
        if self.marked {
            EMULATOR_AUTHORITY.to_string()
        } else {
            format!("{api_id}.execute-api.{REGION}.amazonaws.com")
        }
    }
}

/// The api every row drives: one route over a MOCK integration and two deployed stages.
async fn given_api(emulator: &MultiServiceRouter, case: &str, name: &str) -> Api {
    let api = create_api(emulator, case, name).await;
    let integration = create_integration(
        emulator,
        case,
        &api.api_id,
        json!({ "integrationType": "MOCK" }),
    )
    .await;
    create_route(emulator, case, &api.api_id, ROUTE_KEY, &integration, false).await;
    for stage in STAGES {
        create_stage(emulator, case, &api.api_id, stage, true).await;
    }
    api
}

/// Offer one handshake at `target` of the api's announced socket and read the answer off the
/// wire.
async fn answered_on_the_socket(case: &str, authority: &str, target: &str) -> Answered {
    let stream = dial_loopback(case, authority).await.unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the announced socket {authority:?} must accept a connection, got \
             {error}"
        )
    });
    answered_at(case, stream, authority, target, &[]).await
}

/// Assert the refusal body is the gateway's own envelope for a call NO CONNECTION was opened
/// for: exactly [`GATEWAY_MEMBERS`], the endpoint's own sentence, an id for the request, and
/// NOTHING named as the connection.
fn assert_refusal_envelope(case: &str, body: &Value, written: &str) {
    let object = body
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {written:?}"));
    let mut members: Vec<&str> = object.keys().map(String::as_str).collect();
    members.sort_unstable();
    assert_eq!(
        members, GATEWAY_MEMBERS,
        "case {case:?}: expected exactly the members {GATEWAY_MEMBERS:?}, got {written:?}"
    );
    assert_eq!(
        object.get("message").and_then(Value::as_str),
        Some(FORBIDDEN_MESSAGE),
        "case {case:?}: expected the gateway's own sentence, got {written:?}"
    );
    assert_eq!(
        object.get("connectionId").and_then(Value::as_str),
        Some(""),
        "case {case:?}: this target placed no connection request, so the envelope names no \
         connection, got {written:?}"
    );
    assert!(
        object
            .get("requestId")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.trim().is_empty()),
        "case {case:?}: the refusal must name the request it answered, got {written:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_apis_own_socket_upgrades_the_stage_target_alone() {
    // RULE: on the api's own socket, the target that names the stage itself is upgraded and a
    // target carrying any further segment is refused `403` `{"message":"Forbidden"}`. See the
    // module docs.
    let setup = "a deployed WEBSOCKET stage dialled at the socket its ApiEndpoint announces";
    let emulator = emulator();
    let api = given_api(&emulator, setup, "stage-target-socket").await;

    for stage in STAGES {
        for row in ROWS {
            let case = format!("{} of the stage {stage:?}", row.case);
            let target = row.target(&api.api_id, stage);
            let answer = answered_on_the_socket(&case, &api.authority, &target).await;
            if row.the_stage_itself {
                assert_eq!(
                    answer.status, SWITCHING_PROTOCOLS,
                    "case {case:?}: the target {target:?} names the deployed stage, so it must \
                     be upgraded to {SWITCHING_PROTOCOLS}, got {} with head {:?} and body {:?}",
                    answer.status, answer.head, answer.body
                );
                continue;
            }
            assert_eq!(
                answer.status, FORBIDDEN,
                "case {case:?}: the target {target:?} addresses a path below the stage, which \
                 this endpoint publishes nothing at, so it must be refused {FORBIDDEN} rather \
                 than upgraded, got {} with head {:?} and body {:?}",
                answer.status, answer.head, answer.body
            );
            let read: Value = serde_json::from_str(&answer.body).unwrap_or(Value::Null);
            assert_refusal_envelope(&case, &read, &answer.body);
            assert!(
                !answer
                    .head
                    .to_ascii_lowercase()
                    .contains("sec-websocket-accept"),
                "case {case:?}: nothing was upgraded, so no Sec-WebSocket-Accept may be sent, \
                 got head {:?}",
                answer.head
            );
        }
    }
}

#[tokio::test]
async fn this_emulators_endpoint_sends_on_the_stage_target_alone() {
    // RULE: the same reading at this emulator's own front door — the target naming the stage
    // itself is sent on to the socket that completes it, and a target below the stage is refused
    // `403` and sent nowhere. See the module docs.
    let setup = "a deployed WEBSOCKET stage addressed at this emulator's own endpoint";
    let emulator = emulator();
    let api = given_api(&emulator, setup, "stage-target-front-door").await;

    for stage in STAGES {
        for row in ROWS {
            let case = format!("{} of the stage {stage:?}", row.case);
            let target = row.target(&api.api_id, stage);
            let host = row.front_door_host(&api.api_id);
            let answer = send(
                &emulator,
                &host,
                "GET",
                &target,
                &[
                    ("connection", "Upgrade"),
                    ("upgrade", "websocket"),
                    ("sec-websocket-key", CLIENT_KEY),
                    ("sec-websocket-version", "13"),
                ],
            )
            .await;
            if row.the_stage_itself {
                assert_eq!(
                    answer.status, SWITCH_ADDRESS,
                    "case {case:?}: the target {target:?} names the deployed stage, so it must \
                     be sent to the socket that completes it, got {}",
                    answer.summary()
                );
                let owed = format!("wss://{}/{stage}", api.authority);
                let owed = if row.query.is_empty() {
                    owed
                } else {
                    format!("{owed}?{}", row.query)
                };
                assert_eq!(
                    answer.location.as_deref(),
                    Some(owed.as_str()),
                    "case {case:?}: that address is the api's announced socket with this stage \
                     appended and the query the client carried kept, got {:?}",
                    answer.location
                );
                continue;
            }
            assert_eq!(
                answer.status, FORBIDDEN,
                "case {case:?}: the target {target:?} addresses a path below the stage, so it \
                 must be refused {FORBIDDEN}, got {}",
                answer.summary()
            );
            assert_eq!(
                message(&answer),
                FORBIDDEN_MESSAGE,
                "case {case:?}: expected the endpoint's own sentence, got {}",
                answer.summary()
            );
            assert_refusal_envelope(&case, &answer.body, &answer.text);
            assert_eq!(
                answer.location, None,
                "case {case:?}: a refused handshake is sent nowhere, got {:?}",
                answer.location
            );
        }
    }
}
