// SPDX-License-Identifier: CC0-1.0

//! What ONE conversation log record SAYS about the turn it is of, across the three
//! services that own the halves of it: the Lex Models V2 control plane holds the
//! bot and the alias pointed at a destination, the Lex Runtime V2 data plane takes
//! the turn, and CloudWatch Logs holds what was written.
//!
//! RULE: a record describes the turn AS THE CALL ANSWERED IT, so what the turn's
//! own response reports about it is in the logged copy too: the record names the
//! API operation the turn was taken through (`operationName`) and carries the
//! request attributes that turn reports — "the attributes sent in the request"
//! (`RecognizeTextResponse$requestAttributes`), the empty map for a turn that
//! carried none. That is what lets a client that tags each of its turns with an
//! attribute find the logged copy of one turn among the others.
//!
//! The delivery itself — which alias logs and where — is pinned beside this in
//! `lexv2_runtime_conversation_text_logs.rs`, whose fixture (the bot, its two
//! aliases and the log group they point at) this suite drives rather than
//! authoring a second copy of.
//!
//! The rows span what the rule generalises over: the DOOR the turn came through
//! (typed and spoken, which are the two calls that take a turn), and how many
//! attributes it carried (none at all, the empty map, one, several) along with the
//! shape of their names and values.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lex_signing_name_routing::{authorization, dispatch};
use crate::lexv2_runtime_conversation_text_logs::{
    build_router, created_log_group, records, stream_names, Fixture, BUDGET, LOG_GROUP, LOOK_AGAIN,
    UTTERANCE,
};

/// The two doors a turn of a conversation is taken through, each with the
/// `operationName` its record names it by — the operation's own name, which is
/// what a reader of one group tells a typed turn from a spoken one by.
const TEXT_DOOR: &str = "RecognizeText";
/// See [`TEXT_DOOR`].
const UTTERANCE_DOOR: &str = "RecognizeUtterance";

/// The `requestContentType` a TEXT utterance travels under, which is what lets the
/// sibling door be driven here without synthesising audio ("Text format —
/// `text/plain; charset=utf-8`", `RecognizeUtteranceRequest$requestContentType`).
const TEXT_REQUEST_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// One turn through `RecognizeText` carrying `attributes` (`None` sends the member
/// not at all).
async fn turn_carrying(
    router: &MultiServiceRouter,
    fixture: &Fixture,
    session_id: &str,
    case: &str,
    attributes: Option<&Value>,
) {
    let mut body = json!({"text": UTTERANCE});
    if let Some(attributes) = attributes {
        body["requestAttributes"] = attributes.clone();
    }
    let answer = dispatch(
        router,
        "POST",
        &format!(
            "{}/text",
            fixture.session_path(&fixture.logging_alias, session_id)
        ),
        &body.to_string(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the turn must be served, got {} {:?}: {}",
        answer.status, answer.error_code, answer.raw_body
    );
}

/// One turn through `RecognizeUtterance`, whose utterance travels as the request
/// PAYLOAD under the text content type rather than in a JSON body.
async fn spoken_turn(router: &MultiServiceRouter, fixture: &Fixture, session_id: &str, case: &str) {
    let path = format!(
        "{}/utterance",
        fixture.session_path(&fixture.logging_alias, session_id)
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://emulator.local{path}"))
        .header("host", "emulator.local")
        .header("content-type", TEXT_REQUEST_CONTENT_TYPE)
        .header("authorization", authorization())
        .body(bytes::Bytes::from(UTTERANCE))
        .expect("build the request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "case {case:?}: the turn must be served, got {} {}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );
}

/// Every record the group holds for `session_id`.
async fn records_of_session(router: &MultiServiceRouter, session_id: &str) -> Vec<Value> {
    let mut held = Vec::new();
    for stream in stream_names(router).await {
        held.extend(records(router, &stream).await);
    }
    held.retain(|record| record["sessionId"].as_str() == Some(session_id));
    held
}

/// Wait until the group holds a record of `session_id` and answer the first one.
async fn delivered_for_session(router: &MultiServiceRouter, case: &str, session_id: &str) -> Value {
    let deadline = Instant::now() + BUDGET;
    loop {
        if let Some(record) = records_of_session(router, session_id).await.first() {
            return record.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a conversation log record for the session {session_id:?} \
             in {LOG_GROUP}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// THE RULE: whichever call carried the turn, its record names that operation and
/// carries the request attributes the turn reports.
#[tokio::test]
async fn a_record_names_its_call_and_carries_the_turns_request_attributes() {
    let router = build_router();
    let log_group_arn = created_log_group(&router).await;
    let fixture = Fixture::create(&router, &log_group_arn).await;

    // (case, the door, the attributes sent, the attributes the record must carry)
    let rows: [(&str, &str, Option<Value>, Value); 5] = [
        (
            "a typed turn carrying no attributes",
            TEXT_DOOR,
            None,
            json!({}),
        ),
        (
            "a typed turn carrying the empty map",
            TEXT_DOOR,
            Some(json!({})),
            json!({}),
        ),
        (
            "a typed turn carrying one attribute",
            TEXT_DOOR,
            Some(json!({"probe": "turn-7f3a1b"})),
            json!({"probe": "turn-7f3a1b"}),
        ),
        (
            "a typed turn carrying several attributes",
            TEXT_DOOR,
            Some(json!({
                "probe": "turn-9b1c",
                "channel": "web",
                "x-trace.id": "a/b+c=",
            })),
            json!({
                "probe": "turn-9b1c",
                "channel": "web",
                "x-trace.id": "a/b+c=",
            }),
        ),
        (
            "a spoken turn carrying no attributes",
            UTTERANCE_DOOR,
            None,
            json!({}),
        ),
    ];

    for (index, (case, door, sent, owed)) in rows.into_iter().enumerate() {
        let session = format!("attributed-session-{index}");
        if door == TEXT_DOOR {
            turn_carrying(&router, &fixture, &session, case, sent.as_ref()).await;
        } else {
            spoken_turn(&router, &fixture, &session, case).await;
        }
        let record = delivered_for_session(&router, case, &session).await;
        assert_eq!(
            record["operationName"].as_str(),
            Some(door),
            "case {case:?}: the record must name the call the turn was taken through, \
             got {record}"
        );
        assert_eq!(
            record["requestAttributes"], owed,
            "case {case:?}: expected the record to carry {owed}, got {}",
            record["requestAttributes"]
        );
    }
}
