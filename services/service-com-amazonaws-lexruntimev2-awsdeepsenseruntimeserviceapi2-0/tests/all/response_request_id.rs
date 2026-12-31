// SPDX-License-Identifier: CC0-1.0

//! Every response this service sends names the request it answered.
//!
//! The rule: a response carries the id of the request it answers in the response header
//! this protocol reports that id in (`x-amzn-RequestId` for `restJson1`) — on a SUCCESS
//! exactly as on a failure, whichever layer rendered it — and that id is per RESPONSE, so
//! two calls are told apart by it. It is a property of the response rather than of any
//! modelled shape: no output and no error shape of this model declares it
//! (`smithy_query(query="operation",operation="RecognizeUtterance")`), which is why it is
//! asserted on the header here and not on a body member. An SDK surfaces it as
//! `ResponseMetadata.RequestId`, the join key correlation, retry bookkeeping and audit
//! workflows read — and the key a client correlates a turn with the audio its conversation
//! log stored by (`tests/all/audio_log_delivery.rs`).
//!
//! The rows span the LAYERS that can answer a request, since the rule holds over all of
//! them rather than over one operation: a report's 200, a mutation's 200, a turn's 200 in
//! each of the two encodings a turn arrives in, the event-stream conversation's 200, a
//! handler-returned modelled error, and a constraint refusal raised before any handler ran.
//!
//! A request naming no modelled operation is NOT a row: this service claims a request by
//! the modelled ROUTE it addresses, because its first path segment is one the Lex family
//! shares (`service_common::lex`), so such a request reaches this service not at all and is
//! answered by the router instead.

use std::collections::HashSet;

use bytes::Bytes;
use serde_json::{json, Value};

use crate::harness::{Emulator, Reply};
use crate::start_conversation::{configuration, stream, text_input, EVENT_STREAM};

/// The header AWS reports a response's request id in, lowercased as HTTP compares it.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The `requestContentType` of a turn whose `inputStream` carries text, and the one of a
/// turn whose stream carries audio — the two encodings `RecognizeUtterance` takes an
/// utterance in.
const TEXT_STREAM: &str = "text/plain; charset=utf-8";
const AUDIO_STREAM: &str = "audio/l16; rate=16000; channels=1";

/// How one row reaches this service.
enum Call {
    /// A JSON call: a method, the suffix under the session URI, and the body.
    Json(&'static str, &'static str, Option<Value>),
    /// A payload call: the `inputStream` blob under the media type it declares.
    Raw(&'static str, &'static str),
    /// The event-stream conversation, framed as an SDK client frames it.
    Conversation,
    /// A JSON call against an address whose `botId` is outside the shape of a bot
    /// identifier, which the framework refuses before any handler runs.
    UnaddressableBot,
}

/// Whether `id` has the 8-4-4-4-12 lowercase-hex form an AWS request id carries.
fn is_request_id(id: &str) -> bool {
    let mut groups = id.split('-');
    for width in [8usize, 4, 4, 4, 12] {
        let Some(group) = groups.next() else {
            return false;
        };
        let well_formed = group.len() == width
            && group
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase());
        if !well_formed {
            return false;
        }
    }
    groups.next().is_none()
}

/// The ONE id a response states, which must be there and must be stated once.
fn request_id(case: &str, reply: &Reply) -> String {
    let stated: Vec<&str> = reply
        .headers
        .get_all(REQUEST_ID_HEADER)
        .iter()
        .map(|value| value.to_str().expect("an ASCII request id"))
        .collect();
    assert_eq!(
        stated.len(),
        1,
        "case {case:?}: expected exactly one {REQUEST_ID_HEADER}, got {stated:?} with the \
         headers {:?}",
        reply.headers
    );
    stated[0].to_string()
}

/// RULE: every response of this service names the request it answers in `x-amzn-RequestId`,
/// whatever the layer that answered it and whatever the status, and no two responses name
/// the same request.
#[tokio::test]
async fn every_response_names_the_request_it_answers() {
    let (emulator, bot) = Emulator::with_bot().await;
    let session = bot.session_path("named-responses");

    // (case, how the row reaches this service, the status it is answered with)
    //
    // The rows differ along the LAYER that answers and the status it answers with, which is
    // what the rule generalises over. They run in order against one conversation, because
    // the two refusals below are about a session that was deleted and an address that
    // names no bot.
    let rows: Vec<(&str, Call, u16)> = vec![
        (
            "a mutating operation's success: the session is written",
            Call::Json(
                "POST",
                "",
                Some(json!({"sessionState": {"dialogAction": {"type": "Delegate"}}})),
            ),
            200,
        ),
        (
            "a reporting operation's success: the session is read back",
            Call::Json("GET", "", None),
            200,
        ),
        (
            "a turn carried as a JSON body",
            Call::Json("POST", "/text", Some(json!({"text": "I want to order a pizza"}))),
            200,
        ),
        (
            "a turn carried as a text payload",
            Call::Raw("/utterance", TEXT_STREAM),
            200,
        ),
        (
            "a turn carried as an audio payload",
            Call::Raw("/utterance", AUDIO_STREAM),
            200,
        ),
        ("an event-stream conversation", Call::Conversation, 200),
        (
            "a constraint refusal raised before any handler ran",
            Call::UnaddressableBot,
            400,
        ),
        (
            "a mutating operation's success: the session is deleted",
            Call::Json("DELETE", "", None),
            200,
        ),
        (
            "a handler-returned modelled error: the session is gone",
            Call::Json("GET", "", None),
            404,
        ),
    ];

    let mut seen: HashSet<String> = HashSet::new();
    for (case, call, expected) in rows {
        let reply = match call {
            Call::Json(method, suffix, body) => {
                emulator
                    .send(method, &format!("{session}{suffix}"), body)
                    .await
            }
            Call::Raw(suffix, content_type) => {
                let payload = if content_type == TEXT_STREAM {
                    Bytes::from_static(b"I want to order a pizza")
                } else {
                    // A tenth of a second of signed 16-bit little-endian samples, the
                    // layout this spelling declares; what is HEARD in them is another
                    // suite's subject.
                    Bytes::from(
                        (0..1_600)
                            .flat_map(|index| {
                                (((index as f32 * 0.2).sin() * 8_000.0) as i16).to_le_bytes()
                            })
                            .collect::<Vec<u8>>(),
                    )
                };
                emulator
                    .send_raw(
                        "POST",
                        &format!("{session}{suffix}"),
                        payload,
                        content_type,
                        &[],
                    )
                    .await
            }
            Call::Conversation => {
                emulator
                    .send_raw(
                        "POST",
                        &format!("{session}/conversation"),
                        stream(&[configuration(json!({})), text_input("I want to order a pizza")]),
                        EVENT_STREAM,
                        &[],
                    )
                    .await
            }
            Call::UnaddressableBot => {
                // `botId` is `@length(min: 10, max: 10)` with `@pattern(^[0-9a-zA-Z]+$)`,
                // so a shorter one is refused by the framework's validating walk.
                emulator
                    .send(
                        "GET",
                        "/bots/short/botAliases/TSTALIASID/botLocales/en_US/sessions/named-responses",
                        None,
                    )
                    .await
            }
        };
        assert_eq!(
            reply.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let id = request_id(case, &reply);
        assert!(
            is_request_id(&id),
            "case {case:?}: expected an 8-4-4-4-12 lowercase-hex request id, got {id:?}"
        );
        assert!(
            seen.insert(id.clone()),
            "case {case:?}: expected a request id of this response alone, got the already \
             reported {id:?}"
        );
    }
}

/// RULE: the id belongs to the RESPONSE, not to the resource it reports or to the operation
/// that answered — so the same call, repeated, names each of its responses separately.
#[tokio::test]
async fn repeating_one_call_names_each_response_separately() {
    let (emulator, bot) = Emulator::with_bot().await;
    let session = bot.session_path("repeated-reads");
    let put = emulator
        .send(
            "POST",
            &session,
            Some(json!({"sessionState": {"dialogAction": {"type": "Delegate"}}})),
        )
        .await;
    assert_eq!(
        put.status, 200,
        "the session {session:?} must be written, got {} {:?}",
        put.status,
        String::from_utf8_lossy(&put.body)
    );

    let mut seen: HashSet<String> = HashSet::new();
    for attempt in 1..=4 {
        let case = format!("GetSession attempt {attempt}");
        let reply = emulator.send("GET", &session, None).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the session must be readable, got {}",
            reply.status
        );
        let id = request_id(&case, &reply);
        assert!(
            is_request_id(&id),
            "case {case:?}: expected an 8-4-4-4-12 lowercase-hex request id, got {id:?}"
        );
        assert!(
            seen.insert(id.clone()),
            "case {case:?}: expected an id of this response alone, got the already reported \
             {id:?}"
        );
    }
}
