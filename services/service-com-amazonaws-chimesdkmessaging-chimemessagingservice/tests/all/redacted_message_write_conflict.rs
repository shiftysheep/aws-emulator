// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `Message` EVERY write path of this service refuses a redacted
//! message's payload with.
//!
//! RULE under test: a redaction destroys a message's `Content`, `Metadata` and
//! `MessageAttributes` — "the action returns null content, and the state shows as redacted"
//! (`smithy_query(query="doc", shape="RedactChannelMessage")`) — so a request that would put
//! any of the three back is "conflict in the current state of the resource"
//! (`smithy_query(query="doc", shape="ConflictException")`), answered HTTP 409 with `Code`
//! `Conflict` and ONE fixed sentence about that conflict: the sentence states the conflict
//! itself and interpolates nothing the request carried, so it is byte-for-byte the same
//! whichever operation asked, whichever message it addressed and whichever of the destroyed
//! members it carried.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here passes by reading a handler's Rust types.
//! The rows span what the rule generalises over: both write paths that store a message's
//! payload (the sender's own `UpdateChannelMessage` and a channel flow's
//! `ChannelFlowCallback`), each destroyed member on its own and all of them together, a
//! member a redaction does NOT drop beside them, the message `Type`s that carry a payload,
//! and messages whose ids and contents differ from row to row — because an id in the
//! sentence would show up as a sentence that differs between rows.

use std::collections::BTreeSet;

use serde_json::{json, Value};

// The restJson1 label encoder, the reply type and the one-service router this test binary
// already states, and the channel-flow fixtures the suite that spans flow PROCESSING
// states: one copy of each for the whole target, so two suites cannot encode an ARN, read a
// reply or associate a flow differently.
use super::channel_flow_processing::{callback_id, channel_flow_callback, channel_with_flow};
use super::channel_messaging::{encode, Emulator, Reply};

/// The `AppInstanceArn` the rows that need no channel flow create their channels under: the
/// app instance of the `x-amz-chime-bearer` identity this binary's router makes every request
/// as, so that identity is the creator — and so a moderator and the sender — of each channel.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";

/// The `Message` a write that would put back `Content`, `Metadata` or `MessageAttributes` on
/// an already redacted message is refused with.
///
/// Stated here independently of the service's own constant, on purpose: the sentence is what
/// the service owes its callers, so a suite that read it from the implementation could not
/// tell a changed sentence from an unchanged one.
const REDACTED_MESSAGE_PAYLOAD: &str =
    "The specified channel message was redacted and its content cannot be restored.";
/// The `Code` the modelled `ConflictException` carries.
const CONFLICT_CODE: &str = "Conflict";

/// Which of the two write paths that STORE a message's payload a row drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WritePath {
    /// `UpdateChannelMessage` — the sender's own edit.
    Edit,
    /// `ChannelFlowCallback` — a processor's answer for the message.
    Callback,
}

/// One row: the message it sends, and the write it then attempts on the redacted message.
#[derive(Clone, Copy, Debug)]
struct Case {
    label: &'static str,
    path: WritePath,
    /// The `Type` the message is sent as, from the modelled `ChannelMessageType` catalog
    /// (`smithy_query(query="shape", shape="ChannelMessageType")`).
    message_type: &'static str,
    /// The `Content` the message is sent with, so no two rows address the same words.
    sent_content: &'static str,
    /// The `Content` the refused write carries — `UpdateChannelMessage` models it
    /// **required**, so an edit row always names one.
    content: Option<&'static str>,
    /// The `Metadata` the refused write carries.
    metadata: Option<&'static str>,
    /// The `ContentType` the refused write carries — a member a redaction does NOT drop, so
    /// it never decides the verdict on its own.
    content_type: Option<&'static str>,
    /// Whether the refused write carries `MessageAttributes`, which only a callback may.
    attributes: bool,
}

/// `RedactChannelMessage`: `POST /channels/{ChannelArn}/messages/{MessageId}` with the
/// literal `operation=redact` the model pins on it. The one bearer this binary calls as sent
/// the message, so it may redact it.
async fn redact(emulator: &Emulator, case: &str, channel: &str, message_id: &str) {
    let reply = emulator
        .call(
            "POST",
            &format!(
                "/channels/{}/messages/{}?operation=redact",
                encode(channel),
                encode(message_id)
            ),
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: RedactChannelMessage must answer 200, got {} {:?}",
        reply.status, reply.body
    );
}

/// `SendChannelMessage`: the PERSISTENT message of the row's `Type`, carrying everything a
/// redaction will destroy, answered with its `MessageId`.
async fn send(emulator: &Emulator, case: &Case, channel: &str, token: &str) -> String {
    let mut request = json!({
        "Content": case.sent_content,
        "Type": case.message_type,
        "Persistence": "PERSISTENT",
        "ClientRequestToken": token,
        "MessageAttributes": { "Sender": { "StringValues": ["as sent"] } },
    });
    // Only a STANDARD message carries Metadata, so a CONTROL row sends none.
    if case.message_type == "STANDARD" {
        request
            .as_object_mut()
            .expect("the send body is an object")
            .insert("Metadata".to_string(), json!("metadata as sent"));
    }
    let reply = emulator.send_message(channel, &request).await;
    assert_eq!(
        reply.status, 201,
        "case {:?}: SendChannelMessage must answer 201, got {} {:?}",
        case.label, reply.status, reply.body
    );
    reply.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {:?}: SendChannelMessage must return a MessageId", case.label)
        })
        .to_string()
}

/// The members the row's refused write carries, as the wire carries them.
fn written_members(case: &Case) -> Value {
    let mut members = json!({});
    let object = members.as_object_mut().expect("the member map is an object");
    if let Some(content) = case.content {
        object.insert("Content".to_string(), json!(content));
    }
    if let Some(metadata) = case.metadata {
        object.insert("Metadata".to_string(), json!(metadata));
    }
    if let Some(content_type) = case.content_type {
        object.insert("ContentType".to_string(), json!(content_type));
    }
    if case.attributes {
        object.insert(
            "MessageAttributes".to_string(),
            json!({ "Sender": { "StringValues": ["restored by the processor"] } }),
        );
    }
    members
}

/// Attempt the row's write on the redacted message and answer what the service replied.
async fn attempt_write(
    emulator: &Emulator,
    case: &Case,
    channel: &str,
    message_id: &str,
    token: &str,
) -> Reply {
    let members = written_members(case);
    match case.path {
        WritePath::Edit => {
            emulator
                .call(
                    "PUT",
                    &format!(
                        "/channels/{}/messages/{}",
                        encode(channel),
                        encode(message_id)
                    ),
                    Some(&members),
                )
                .await
        }
        WritePath::Callback => {
            let mut message = members;
            message
                .as_object_mut()
                .expect("the callback's ChannelMessage is an object")
                .insert("MessageId".to_string(), json!(message_id));
            channel_flow_callback(
                emulator,
                channel,
                &json!({ "CallbackId": callback_id(token), "ChannelMessage": message }),
            )
            .await
        }
    }
}

/// The `Message` a reply carries, under either spelling the error shapes use.
fn message_of(reply: &Reply) -> &str {
    reply
        .body
        .get("Message")
        .or_else(|| reply.body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
}

/// RULE: every write path that would restore what a redaction destroyed is refused with the
/// modelled `ConflictException` — HTTP 409, `Code` `Conflict` — carrying ONE fixed sentence
/// that names neither the message nor the members the request carried, so the sentence is
/// identical across the operations that ask and the messages they address, and the refused
/// write leaves the redacted message exactly as the redaction left it.
#[tokio::test]
async fn every_write_path_refuses_a_redacted_payload_with_the_same_sentence() {
    let cases = [
        Case {
            label: "an edit carrying only Content",
            path: WritePath::Edit,
            message_type: "STANDARD",
            sent_content: "the first body",
            content: Some("the first body"),
            metadata: None,
            content_type: None,
            attributes: false,
        },
        Case {
            label: "an edit carrying Content and Metadata",
            path: WritePath::Edit,
            message_type: "STANDARD",
            sent_content: "quarterly numbers",
            content: Some("quarterly numbers, corrected"),
            metadata: Some("{\"topic\":\"ops\"}"),
            content_type: None,
            attributes: false,
        },
        Case {
            label: "an edit carrying Content, Metadata and the ContentType a redaction keeps",
            path: WritePath::Edit,
            message_type: "STANDARD",
            sent_content: "a much longer body, written out in full so this row's words are \
                           nothing like the other rows'",
            content: Some("rewritten in full"),
            metadata: Some("{\"topic\":\"chat\"}"),
            content_type: Some("text/plain"),
            attributes: false,
        },
        Case {
            label: "an edit of a CONTROL message",
            path: WritePath::Edit,
            message_type: "CONTROL",
            sent_content: "ping",
            content: Some("pong"),
            metadata: None,
            content_type: None,
            attributes: false,
        },
        Case {
            label: "a callback carrying only Content",
            path: WritePath::Callback,
            message_type: "STANDARD",
            sent_content: "processed by the flow",
            content: Some("processed by the flow"),
            metadata: None,
            content_type: None,
            attributes: false,
        },
        Case {
            label: "a callback carrying only Metadata",
            path: WritePath::Callback,
            message_type: "STANDARD",
            sent_content: "metadata only",
            content: None,
            metadata: Some("answered by the processor"),
            content_type: None,
            attributes: false,
        },
        Case {
            label: "a callback carrying only MessageAttributes",
            path: WritePath::Callback,
            message_type: "STANDARD",
            sent_content: "attributes only",
            content: None,
            metadata: None,
            content_type: None,
            attributes: true,
        },
        Case {
            label: "a callback carrying every destroyed member at once",
            path: WritePath::Callback,
            message_type: "STANDARD",
            sent_content: "everything at once",
            content: Some("everything at once, restored"),
            metadata: Some("answered by the processor"),
            content_type: Some("application/json"),
            attributes: true,
        },
    ];

    let emulator = Emulator::new();
    // The sentences the rows were answered with: ONE distinct sentence over both write paths
    // is what "the same sentence whichever operation asked" means.
    let mut sentences: BTreeSet<String> = BTreeSet::new();

    for (index, case) in cases.iter().enumerate() {
        let token = format!("redacted-write-{index}");
        // A callback can only answer for a message a channel flow is PROCESSING, so those rows
        // need a channel the flow is associated with; an edit needs no flow at all.
        let channel = match case.path {
            WritePath::Edit => emulator.channel(APP_INSTANCE, &token, &token).await,
            WritePath::Callback => channel_with_flow(&emulator, &token, &["CONTINUE"]).await,
        };
        let message_id = send(&emulator, case, &channel, &format!("send-{token}")).await;
        redact(&emulator, case.label, &channel, &message_id).await;
        let redacted = emulator.get_message(&channel, &message_id).await;
        assert_eq!(
            (
                redacted.body["ChannelMessage"]["Redacted"].as_bool(),
                redacted.body["ChannelMessage"].get("Content"),
                redacted.body["ChannelMessage"].get("Metadata"),
                redacted.body["ChannelMessage"].get("MessageAttributes"),
            ),
            (Some(true), None, None, None),
            "case {:?}: the redaction must leave the message with none of what it carried, \
             got {:?}",
            case.label,
            redacted.body
        );
        let before = redacted.body["ChannelMessage"].clone();

        let reply = attempt_write(&emulator, case, &channel, &message_id, &token).await;

        assert_eq!(
            reply.status, 409,
            "case {:?}: a write restoring what the redaction destroyed must answer 409, got \
             {} {:?}",
            case.label, reply.status, reply.body
        );
        assert_eq!(
            reply.body["Code"].as_str(),
            Some(CONFLICT_CODE),
            "case {:?}: expected Code {CONFLICT_CODE:?}, got {:?}",
            case.label,
            reply.body["Code"]
        );
        let sentence = message_of(&reply);
        assert_eq!(
            sentence, REDACTED_MESSAGE_PAYLOAD,
            "case {:?}: expected the redacted-message conflict sentence \
             {REDACTED_MESSAGE_PAYLOAD:?}, got {sentence:?}",
            case.label
        );
        // Nothing the request carried is quoted in it: not the message it addressed, and not
        // the members the write asked for.
        assert!(
            !sentence.contains(&message_id),
            "case {:?}: the sentence must name no message, got {sentence:?} for message \
             {message_id:?}",
            case.label
        );
        for member in ["Content", "Metadata", "MessageAttributes", "ContentType"] {
            assert!(
                !sentence.contains(member),
                "case {:?}: the sentence must name no member of the request, got \
                 {sentence:?} naming {member:?}",
                case.label
            );
        }
        sentences.insert(sentence.to_string());

        // The refused write reached no part of the store: the message is still the redacted
        // record the redaction left behind.
        let after = emulator.get_message(&channel, &message_id).await;
        assert_eq!(
            after.status, 200,
            "case {:?}: GetChannelMessage must still answer 200, got {} {:?}",
            case.label, after.status, after.body
        );
        assert_eq!(
            after.body["ChannelMessage"], before,
            "case {:?}: the refused write must leave the redacted message untouched, expected \
             {before:?}, got {:?}",
            case.label, after.body["ChannelMessage"]
        );
    }

    assert_eq!(
        sentences.len(),
        1,
        "every write path must answer the one redacted-message conflict sentence, got \
         {sentences:?}"
    );
}
