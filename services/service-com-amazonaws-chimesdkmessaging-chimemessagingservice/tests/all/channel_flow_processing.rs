// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for channel-flow PROCESSING: what a message sent to a channel with an
//! associated channel flow carries, and what a `ChannelFlowCallback` does to it.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types
//! directly. The rules under test are:
//!
//! * a message a channel's associated channel flow is processing is `PENDING`, because
//!   "once associated, all messages to that channel go through channel flow processors"
//!   (`smithy_query(query="doc", shape="AssociateChannelFlow")`) and `PENDING` is "Ongoing
//!   processing" (`smithy_query(query="doc", shape="GetChannelMessageStatus")`), while a
//!   message sent to a channel with no channel flow is `SENT` straight away;
//! * a `ChannelFlowCallback` is the processor's answer to that processing: the `Content`,
//!   `Metadata`, `ContentType` and `MessageAttributes` it carries REPLACE the ones the
//!   message was sent with, every member it leaves out leaves that part of the message as it
//!   was, and the message is `SENT` afterwards;
//! * with `DeleteResource` true the answer DENIES the message, and the service stores a
//!   denied message no longer — "we don't return statuses for denied messages, because we
//!   don't store them once the processor denies them" — so every reader of it refuses;
//! * `CallbackId` is the operation's `@idempotencyToken`, so a replay answers as the first
//!   callback did without applying the answer twice and a different answer on the same token
//!   is a conflict; and
//! * a message no flow is processing — settled, denied, or sent to a channel with no flow —
//!   has nothing for a callback to answer, which is the modelled `ConflictException`; and
//! * a redaction DESTROYS a message's `Content`, `Metadata` and `MessageAttributes`, so an
//!   answer carrying any of the three for a message already redacted is the modelled
//!   `ConflictException` and changes nothing, while one carrying none of them still settles
//!   the processing; and
//! * what a message no processor answered for settles as is the declaration the flow
//!   processing it holds when that processing settles, so an `UpdateChannelFlow` accepted
//!   inside that processing settles the message by the `FallbackAction`s it wrote, while a
//!   message the processing already settled keeps the status it settled with.
//!
//! The tables span what those rules generalise over rather than re-running one request: an
//! answer carrying each subset of the members it may replace and none of them, denial with
//! and without a rewrite, replay and conflicting replay, one through three processors, and
//! both `FallbackAction` wire values in each position of the sequence.

use std::time::Duration;

use serde_json::{json, Value};

// The restJson1 label encoder, the reply type and the one-service router this test binary
// already states: one copy for the whole target, so two suites cannot encode an ARN or read
// a reply differently. The sentence a CONTROL message carrying `Metadata` is refused with
// likewise lives in the suite that spans that rule.
use super::channel_messaging::{encode, Emulator, Reply};
use super::control_message_metadata::CONTROL_METADATA_REFUSAL;

/// The `AppInstanceArn` every case creates its channels and channel flows under.
///
/// The app instance of the `x-amz-chime-bearer` identity this binary's one router makes
/// every request as, which is therefore the creator — and so a moderator — of each channel a
/// case creates, and may send to it.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";
/// A processor Lambda ARN inside the modelled `LambdaFunctionArn` pattern.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact-profanity";

/// The `Message` a callback for a message no channel flow is processing is refused with.
///
/// Stated here independently of the service's own rendering, on purpose: the sentence is what
/// the service owes its callers, so a suite that read it from the implementation could not
/// tell a changed sentence from an unchanged one. The three identifiers are the ones the
/// request carried — the `CallbackId`, the `ChannelMessage.MessageId` and the `ChannelArn`.
fn non_pending_message_refusal(callback_id: &str, message_id: &str, channel_arn: &str) -> String {
    format!(
        "Unable to complete processing of non-pending message for callback id: {callback_id}, \
         message id: {message_id}, and channel arn: {channel_arn}"
    )
}
/// The `Message` a `CallbackId` reused for a DIFFERENT answer is refused with.
const CALLBACK_ID_CONFLICT: &str =
    "The provided CallbackId is already associated with an existing channel flow callback.";
/// The `Message` this service answers an access refusal with.
const INSUFFICIENT_ACCESS: &str = "You do not have sufficient access to perform this action.";
/// The `Message` a member documented as a CHANNEL's ARN is refused with when its value names
/// no channel.
const INVALID_CHANNEL_ARN: &str = "An invalid Channel ARN was supplied for the input parameter.";

/// The `Content` every case sends its message with.
const SENT_CONTENT: &str = "the body as the member sent it";
/// The `Metadata` every case sends its message with.
const SENT_METADATA: &str = "metadata as sent";
/// The `ContentType` every case sends its message with.
const SENT_CONTENT_TYPE: &str = "text/plain";

/// How long a case waits for a transition the emulator owes before it calls the message
/// stuck: far longer than the span itself, so a loaded host only goes round the poll loop
/// more times instead of failing.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// A `CallbackId` of the modelled length (`CallbackIdType`, `len 32..64`), padded out from a
/// short seed so each case carries its own token.
///
/// `pub(crate)` because the sibling suite that pins WHICH message a callback answers for
/// mints its tokens from this ONE statement of the modelled length rather than copying it.
pub(crate) fn callback_id(seed: &str) -> String {
    let mut id = format!("callback-{seed}");
    while id.len() < 32 {
        id.push('0');
    }
    id
}

/// One modelled `Processor` as the wire carries it.
///
/// `pub(crate)` because the sibling suite that pins the AUDIENCE of a message a flow has not
/// sent builds its flows from this ONE description of a processor rather than copying it.
pub(crate) fn processor(execution_order: i64, fallback_action: &str) -> Value {
    json!({
        "Name": format!("processor-{execution_order}"),
        "ExecutionOrder": execution_order,
        "FallbackAction": fallback_action,
        "Configuration": {
            "Lambda": {
                "ResourceArn": PROCESSOR_LAMBDA,
                "InvocationType": "ASYNC",
            }
        }
    })
}

/// Create a channel flow whose processors declare `fallback_actions`, in that order, and
/// return its ARN.
async fn channel_flow(emulator: &Emulator, token: &str, fallback_actions: &[&str]) -> String {
    let processors: Vec<Value> = fallback_actions
        .iter()
        .enumerate()
        .map(|(index, action)| {
            processor(i64::try_from(index).expect("a processor index fits an i64") + 1, action)
        })
        .collect();
    let reply = emulator
        .call(
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": format!("flow-{token}"),
                "ClientRequestToken": token,
                "Processors": processors,
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {token:?}: CreateChannelFlow must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {token:?}: CreateChannelFlow must return a ChannelFlowArn"))
        .to_string()
}

/// A channel of this app instance with `fallback_actions`' channel flow associated with it,
/// answering the channel's ARN beside the flow's — which a case that goes on to UPDATE the
/// flow addresses it by.
async fn channel_and_flow(
    emulator: &Emulator,
    token: &str,
    fallback_actions: &[&str],
) -> (String, String) {
    let channel = emulator.channel(APP_INSTANCE, token, token).await;
    let flow = channel_flow(emulator, token, fallback_actions).await;
    let associated = emulator
        .call(
            "PUT",
            &format!("/channels/{}/channel-flow", encode(&channel)),
            Some(&json!({ "ChannelFlowArn": flow })),
        )
        .await;
    assert_eq!(
        associated.status, 200,
        "case {token:?}: AssociateChannelFlow must answer 200, got {} {:?}",
        associated.status, associated.body
    );
    (channel, flow)
}

/// A channel of this app instance with `fallback_actions`' channel flow associated with it.
///
/// `pub(crate)` for the reason [`callback_id`] is: the sibling suite that pins what an EDIT of
/// a flow-associated channel's message enters builds its channel from this ONE statement of
/// the association rather than copying it.
pub(crate) async fn channel_with_flow(
    emulator: &Emulator,
    token: &str,
    fallback_actions: &[&str],
) -> String {
    channel_and_flow(emulator, token, fallback_actions).await.0
}

/// `UpdateChannelFlow`: replace the flow's whole processor list with one declaring
/// `fallback_actions`, in that order.
async fn update_flow(emulator: &Emulator, case: &str, flow: &str, fallback_actions: &[&str]) {
    let processors: Vec<Value> = fallback_actions
        .iter()
        .enumerate()
        .map(|(index, action)| {
            processor(i64::try_from(index).expect("a processor index fits an i64") + 1, action)
        })
        .collect();
    let reply = emulator
        .call(
            "PUT",
            &format!("/channel-flows/{}", encode(flow)),
            Some(&json!({ "Name": format!("flow-{case}-updated"), "Processors": processors })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: UpdateChannelFlow must answer 200, got {} {:?}",
        reply.status, reply.body
    );
}

/// The `Status.Value` the message carries right now.
///
/// `pub(crate)` for the reason [`callback_id`] is.
pub(crate) async fn status_now(
    emulator: &Emulator,
    case: &str,
    channel: &str,
    message_id: &str,
) -> String {
    let reply = message_status(emulator, channel, message_id).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: GetChannelMessageStatus must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["Status"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the status must carry a Value"))
        .to_string()
}

/// Send one message with every member these cases read back, answering its `MessageId` and
/// the `Status.Value` the send reported.
///
/// `pub(crate)` for the reason [`callback_id`] is.
pub(crate) async fn send_message(
    emulator: &Emulator,
    channel: &str,
    token: &str,
) -> (String, String) {
    let reply = emulator
        .send_message(
            channel,
            &json!({
                "Content": SENT_CONTENT,
                "ContentType": SENT_CONTENT_TYPE,
                "Metadata": SENT_METADATA,
                "Type": "STANDARD",
                "Persistence": "PERSISTENT",
                "ClientRequestToken": format!("send-{token}"),
                "MessageAttributes": { "Sender": { "StringValues": ["as sent"] } },
            }),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {token:?}: SendChannelMessage must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    let message_id = reply.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {token:?}: SendChannelMessage must return a MessageId"))
        .to_string();
    let status = reply.body["Status"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {token:?}: SendChannelMessage must report a Status"))
        .to_string();
    (message_id, status)
}

/// `GetChannelMessageStatus`: `GET /channels/{ChannelArn}/messages/{MessageId}` with the
/// literal `scope=message-status` the model pins on it.
async fn message_status(emulator: &Emulator, channel: &str, message_id: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!(
                "/channels/{}/messages/{}?scope=message-status",
                encode(channel),
                encode(message_id)
            ),
            None,
        )
        .await
}

/// `ChannelFlowCallback`: `POST /channels/{ChannelArn}` with the literal
/// `operation=channel-flow-callback` the model pins on it.
///
/// `pub(crate)` for the reason [`callback_id`] is.
pub(crate) async fn channel_flow_callback(
    emulator: &Emulator,
    channel: &str,
    request: &Value,
) -> Reply {
    emulator
        .call(
            "POST",
            &format!(
                "/channels/{}?operation=channel-flow-callback",
                encode(channel)
            ),
            Some(request),
        )
        .await
}

/// The `Status.Value` the message reports once it is no longer `PENDING`.
///
/// Waits for the CONDITION rather than for a span: the loop looks again until the status
/// leaves `PENDING` or [`SETTLE_DEADLINE`] passes, so nothing here depends on how fast the
/// host runs.
///
/// `pub(crate)` for the reason [`callback_id`] is.
pub(crate) async fn settled_status(
    emulator: &Emulator,
    case: &str,
    channel: &str,
    message_id: &str,
) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = message_status(emulator, channel, message_id).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: GetChannelMessageStatus must answer 200 while the message settles, \
             got {} {:?}",
            reply.status, reply.body
        );
        let value = reply.body["Status"]["Value"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the status must carry a Value"))
            .to_string();
        if value != "PENDING" {
            return value;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the message never left PENDING"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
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

// ---------------------------------------------------------------------------
// SendChannelMessage -> ChannelFlowCallback -> GetChannelMessage
// ---------------------------------------------------------------------------

/// One row of the callback-answer table.
#[derive(Debug)]
struct AnswerCase {
    case: &'static str,
    /// Whether the answer DENIES the message (`DeleteResource`).
    deny: bool,
    /// The members the processor's answer carries, each `None` when it leaves that one out.
    content: Option<&'static str>,
    metadata: Option<&'static str>,
    content_type: Option<&'static str>,
    /// Whether the answer replaces the message's `MessageAttributes`.
    attributes: bool,
}

impl AnswerCase {
    /// The `ChannelMessage` member of the callback, carrying only the members this row has.
    fn channel_message(&self, message_id: &str) -> Value {
        let mut callback = json!({ "MessageId": message_id });
        if let Some(content) = self.content {
            callback["Content"] = json!(content);
        }
        if let Some(metadata) = self.metadata {
            callback["Metadata"] = json!(metadata);
        }
        if let Some(content_type) = self.content_type {
            callback["ContentType"] = json!(content_type);
        }
        if self.attributes {
            callback["MessageAttributes"] =
                json!({ "Processor": { "StringValues": ["as processed"] } });
        }
        callback
    }
}

/// RULE: a message a channel's associated channel flow is processing is `PENDING`, and the
/// processor's `ChannelFlowCallback` settles it — replacing every member the answer carries,
/// leaving every member it omits as it was and delivering the message as `SENT`, or, with
/// `DeleteResource` true, denying it so the service holds it no longer.
///
/// The rows span the subsets of the members an answer may replace — content alone, content
/// with metadata, the content type and attributes without content, and none of them at all,
/// which is the model's "make no changes to the message" response — and denial both with and
/// without a rewrite beside it, because denial is what decides the outcome either way.
#[tokio::test]
async fn a_callback_settles_the_message_its_channel_flow_is_processing() {
    let emulator = Emulator::new();
    let rows = [
        AnswerCase {
            case: "content replaced",
            deny: false,
            content: Some("the body as the processor rewrote it"),
            metadata: None,
            content_type: None,
            attributes: false,
        },
        AnswerCase {
            case: "content and metadata replaced",
            deny: false,
            content: Some("rewritten body"),
            metadata: Some("metadata as processed"),
            content_type: None,
            attributes: false,
        },
        AnswerCase {
            case: "content type and attributes replaced, content left alone",
            deny: false,
            content: None,
            metadata: None,
            content_type: Some("application/json"),
            attributes: true,
        },
        AnswerCase {
            case: "no changes to the message",
            deny: false,
            content: None,
            metadata: None,
            content_type: None,
            attributes: false,
        },
        AnswerCase {
            case: "denied",
            deny: true,
            content: None,
            metadata: None,
            content_type: None,
            attributes: false,
        },
        AnswerCase {
            case: "denied even though the answer carries a rewrite",
            deny: true,
            content: Some("a body nobody will read"),
            metadata: Some("metadata nobody will read"),
            content_type: None,
            attributes: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let token = format!("answer{index}");
        let channel = channel_with_flow(&emulator, &token, &["CONTINUE"]).await;
        let (message_id, sent_status) = send_message(&emulator, &channel, &token).await;
        assert_eq!(
            sent_status, "PENDING",
            "case {case:?}: a send to a channel with an associated channel flow must report \
             PENDING, got {sent_status:?}"
        );
        let before = message_status(&emulator, &channel, &message_id).await;
        assert_eq!(
            before.body["Status"]["Value"], json!("PENDING"),
            "case {case:?}: GetChannelMessageStatus must report PENDING before the callback, \
             got {:?}",
            before.body
        );

        let id = callback_id(&token);
        let reply = channel_flow_callback(
            &emulator,
            &channel,
            &json!({
                "CallbackId": id,
                "DeleteResource": row.deny,
                "ChannelMessage": row.channel_message(&message_id),
            }),
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: ChannelFlowCallback must answer 200, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.body["ChannelArn"], json!(channel),
            "case {case:?}: the answer must echo the ChannelArn, got {:?}",
            reply.body
        );
        assert_eq!(
            reply.body["CallbackId"], json!(id),
            "case {case:?}: the answer must echo the CallbackId, got {:?}",
            reply.body
        );

        let read = emulator.get_message(&channel, &message_id).await;
        if row.deny {
            assert_eq!(
                read.status, 403,
                "case {case:?}: a DENIED message must not be stored, got {} {:?}",
                read.status, read.body
            );
            assert_eq!(
                message_of(&read),
                INSUFFICIENT_ACCESS,
                "case {case:?}: expected the access refusal for a denied message, got {:?}",
                read.body
            );
            let status = message_status(&emulator, &channel, &message_id).await;
            assert_eq!(
                status.status, 403,
                "case {case:?}: no status is returned for a denied message, got {} {:?}",
                status.status, status.body
            );
            continue;
        }

        assert_eq!(
            read.status, 200,
            "case {case:?}: GetChannelMessage must answer 200 after the callback, got {} {:?}",
            read.status, read.body
        );
        let stored = &read.body["ChannelMessage"];
        assert_eq!(
            stored["Content"],
            json!(row.content.unwrap_or(SENT_CONTENT)),
            "case {case:?}: expected the Content the answer settled on, got {:?}",
            stored["Content"]
        );
        assert_eq!(
            stored["Metadata"],
            json!(row.metadata.unwrap_or(SENT_METADATA)),
            "case {case:?}: expected the Metadata the answer settled on, got {:?}",
            stored["Metadata"]
        );
        assert_eq!(
            stored["ContentType"],
            json!(row.content_type.unwrap_or(SENT_CONTENT_TYPE)),
            "case {case:?}: expected the ContentType the answer settled on, got {:?}",
            stored["ContentType"]
        );
        let expected_attribute = if row.attributes { "Processor" } else { "Sender" };
        assert!(
            stored["MessageAttributes"]
                .get(expected_attribute)
                .is_some(),
            "case {case:?}: expected MessageAttributes keyed {expected_attribute:?}, got {:?}",
            stored["MessageAttributes"]
        );
        assert_eq!(
            stored["Status"]["Value"], json!("SENT"),
            "case {case:?}: a message its processor answered for must be SENT, got {:?}",
            stored["Status"]
        );
        let status = message_status(&emulator, &channel, &message_id).await;
        assert_eq!(
            status.body["Status"]["Value"], json!("SENT"),
            "case {case:?}: GetChannelMessageStatus must agree the message is SENT, got {:?}",
            status.body
        );
    }
}

/// RULE: `CallbackId` is this operation's `@idempotencyToken`, so replaying a callback
/// answers the way the first one did without applying the processor's answer a second time,
/// and the same token carrying a DIFFERENT answer is refused as a conflict with the answer
/// the token already stands for.
///
/// The rows span the two answers a replay can be of — a delivery, where the message is still
/// there to compare, and a denial, where it is not.
#[tokio::test]
async fn a_replayed_callback_id_answers_the_first_callback() {
    let emulator = Emulator::new();
    for (case, deny) in [("a delivery", false), ("a denial", true)] {
        let token = if deny { "replaydeny" } else { "replaysend" };
        let channel = channel_with_flow(&emulator, token, &["CONTINUE"]).await;
        let (message_id, _) = send_message(&emulator, &channel, token).await;
        let id = callback_id(token);
        let request = json!({
            "CallbackId": id,
            "DeleteResource": deny,
            "ChannelMessage": {
                "MessageId": message_id,
                "Content": "the processor's one answer",
            },
        });

        let first = channel_flow_callback(&emulator, &channel, &request).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first callback must answer 200, got {} {:?}",
            first.status, first.body
        );
        let replay = channel_flow_callback(&emulator, &channel, &request).await;
        assert_eq!(
            replay.status, 200,
            "case {case:?}: a replayed CallbackId must answer 200, got {} {:?}",
            replay.status, replay.body
        );
        assert_eq!(
            replay.body, first.body,
            "case {case:?}: a replay must answer exactly as the first callback did, got {:?}",
            replay.body
        );

        let read = emulator.get_message(&channel, &message_id).await;
        if deny {
            assert_eq!(
                read.status, 403,
                "case {case:?}: the denied message must still be gone after the replay, got {} {:?}",
                read.status, read.body
            );
        } else {
            assert_eq!(
                read.body["ChannelMessage"]["Content"],
                json!("the processor's one answer"),
                "case {case:?}: the replay must not change what the first callback settled, got {:?}",
                read.body
            );
            assert_eq!(
                read.body["ChannelMessage"]["Status"]["Value"],
                json!("SENT"),
                "case {case:?}: the message must still be SENT after the replay, got {:?}",
                read.body
            );
        }

        // The SAME token carrying a different answer is a conflict, and nothing of it is
        // applied: a second message of the same channel is still the one its flow is
        // processing afterwards.
        let (other_message, _) = send_message(&emulator, &channel, &format!("{token}-other")).await;
        let conflicting = channel_flow_callback(
            &emulator,
            &channel,
            &json!({
                "CallbackId": id,
                "DeleteResource": deny,
                "ChannelMessage": {
                    "MessageId": other_message,
                    "Content": "another answer on the same token",
                },
            }),
        )
        .await;
        assert_eq!(
            conflicting.status, 409,
            "case {case:?}: a CallbackId reused for another answer must be refused 409, got {} {:?}",
            conflicting.status, conflicting.body
        );
        assert_eq!(
            message_of(&conflicting),
            CALLBACK_ID_CONFLICT,
            "case {case:?}: expected the reused-token sentence, got {:?}",
            conflicting.body
        );
        let untouched = emulator.get_message(&channel, &other_message).await;
        assert_eq!(
            untouched.body["ChannelMessage"]["Content"],
            json!(SENT_CONTENT),
            "case {case:?}: the refused callback must change nothing, got {:?}",
            untouched.body
        );
        assert_eq!(
            untouched.body["ChannelMessage"]["Status"]["Value"],
            json!("PENDING"),
            "case {case:?}: the refused callback must leave its message PENDING, got {:?}",
            untouched.body
        );
    }
}

/// RULE: a callback completes a channel flow's PROCESSING of a message, so a message no flow
/// is processing has no processing for it to complete and is refused with the modelled
/// `BadRequestException`, stating the callback id, the message id and the channel arn the
/// request carried — and nothing of the answer is applied.
///
/// The rows span the ways a message can be in no processing: never put through a flow at all,
/// and already answered for by a processor.
#[tokio::test]
async fn a_callback_for_a_message_no_flow_is_processing_is_a_bad_request() {
    let emulator = Emulator::new();

    // A channel with NO channel flow: its messages are SENT from the start.
    let plain = emulator.channel(APP_INSTANCE, "noflow", "noflow").await;
    let (plain_message, plain_status) = send_message(&emulator, &plain, "noflow").await;
    assert_eq!(
        plain_status, "SENT",
        "case \"no channel flow\": a send to a channel with no flow must report SENT, got \
         {plain_status:?}"
    );

    // A channel WITH a flow whose message a processor has already answered for.
    let processed = channel_with_flow(&emulator, "settled", &["CONTINUE"]).await;
    let (processed_message, _) = send_message(&emulator, &processed, "settled").await;
    let answered = channel_flow_callback(
        &emulator,
        &processed,
        &json!({
            "CallbackId": callback_id("settled"),
            "ChannelMessage": { "MessageId": processed_message, "Content": "settled by the flow" },
        }),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case \"already answered\": the first callback must answer 200, got {} {:?}",
        answered.status, answered.body
    );

    let rows = [
        (
            "no channel flow",
            plain.clone(),
            plain_message.clone(),
            SENT_CONTENT,
        ),
        (
            "already answered",
            processed.clone(),
            processed_message.clone(),
            "settled by the flow",
        ),
    ];
    for (case, channel, message_id, expected_content) in rows {
        let late_callback = callback_id(&format!("late{case}").replace(' ', ""));
        let refused = channel_flow_callback(
            &emulator,
            &channel,
            &json!({
                "CallbackId": late_callback,
                "ChannelMessage": { "MessageId": message_id, "Content": "too late to matter" },
            }),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a callback for a message no flow is processing must be refused 400, \
             got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            message_of(&refused),
            non_pending_message_refusal(&late_callback, &message_id, &channel),
            "case {case:?}: expected the non-pending sentence naming the request's own callback \
             id, message id and channel arn, got {:?}",
            refused.body
        );
        let read = emulator.get_message(&channel, &message_id).await;
        assert_eq!(
            read.body["ChannelMessage"]["Content"],
            json!(expected_content),
            "case {case:?}: the refused callback must change nothing, got {:?}",
            read.body
        );
        assert_eq!(
            read.body["ChannelMessage"]["Status"]["Value"],
            json!("SENT"),
            "case {case:?}: the message must still be SENT, got {:?}",
            read.body
        );
    }
}

/// RULE: a message no processor answered for leaves `PENDING` the way the flow's own
/// processors declare a processor that could not be reached is settled — `FAILED` as soon as
/// one of them declares `ABORT`, which "does not send the message to any recipients", and
/// `SENT` when every one declares `CONTINUE`, which carries processing past it until the
/// message is "considered processed and sent to recipients of the channel"
/// (`smithy_query(query="doc", shape="Processor", member="FallbackAction")`).
///
/// The rows span one through three processors — the modelled `ProcessorList len 1..3` — and
/// put `ABORT` first, last and nowhere, so the rule is read off the whole sequence rather
/// than off one position in it.
#[tokio::test]
async fn an_unanswered_message_settles_the_way_its_flow_declares() {
    let emulator = Emulator::new();
    let rows: [(&str, &[&str], &str); 5] = [
        ("one CONTINUE processor", &["CONTINUE"], "SENT"),
        ("one ABORT processor", &["ABORT"], "FAILED"),
        ("two CONTINUE processors", &["CONTINUE", "CONTINUE"], "SENT"),
        ("ABORT first of three", &["ABORT", "CONTINUE", "CONTINUE"], "FAILED"),
        ("ABORT last of three", &["CONTINUE", "CONTINUE", "ABORT"], "FAILED"),
    ];
    for (index, (case, fallback_actions, expected)) in rows.iter().enumerate() {
        let token = format!("fallback{index}");
        let channel = channel_with_flow(&emulator, &token, fallback_actions).await;
        let (message_id, sent_status) = send_message(&emulator, &channel, &token).await;
        assert_eq!(
            sent_status, "PENDING",
            "case {case:?}: the send must report PENDING, got {sent_status:?}"
        );

        let settled = settled_status(&emulator, case, &channel, &message_id).await;
        assert_eq!(
            &settled, expected,
            "case {case:?}: expected the status the flow declares for an unanswered processor, \
             got {settled:?}"
        );
        // The message itself is untouched by the settling: no processor said anything about
        // it, so nothing rewrote it.
        let read = emulator.get_message(&channel, &message_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetChannelMessage must answer 200 for a settled message, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["ChannelMessage"]["Content"],
            json!(SENT_CONTENT),
            "case {case:?}: an unanswered message keeps the Content it was sent with, got {:?}",
            read.body
        );
        assert_eq!(
            read.body["ChannelMessage"]["Status"]["Value"],
            json!(expected),
            "case {case:?}: every reader must report the settled status, got {:?}",
            read.body
        );

        // The processing is over, so a callback that arrives afterwards has nothing to answer.
        let late = channel_flow_callback(
            &emulator,
            &channel,
            &json!({
                "CallbackId": callback_id(&token),
                "ChannelMessage": { "MessageId": message_id, "Content": "after the fact" },
            }),
        )
        .await;
        assert_eq!(
            late.status, 400,
            "case {case:?}: a callback after the processing settled must be refused 400, got {} {:?}",
            late.status, late.body
        );
    }
}

/// RULE: what a message no processor answered for settles as is the declaration the channel
/// flow processing it holds when that processing settles, so an `UpdateChannelFlow` accepted
/// while the flow is still processing a message settles that message by the `FallbackAction`s
/// the update wrote rather than by the ones that stood when the send was accepted — `FAILED`
/// when one of them declares `ABORT`, `SENT` when every one declares `CONTINUE`
/// (`smithy_query(query="doc", shape="Processor", member="FallbackAction")`).
///
/// The rows span the moves an update can make across that declaration: each direction between
/// the two `FallbackAction` wire values, an update that re-states the declaration it already
/// held, and updates that change the LENGTH of the processor list — appending an `ABORT` to
/// three `CONTINUE`s and dropping the only `ABORT` of three — so the settled status is read
/// off the whole list the update wrote rather than off one position or one list length.
#[tokio::test]
async fn an_updated_flow_settles_the_messages_it_is_processing_by_what_it_declares_now() {
    let emulator = Emulator::new();
    let rows: [(&str, &[&str], &[&str], &str); 6] = [
        ("CONTINUE updated to ABORT", &["CONTINUE"], &["ABORT"], "FAILED"),
        ("ABORT updated to CONTINUE", &["ABORT"], &["CONTINUE"], "SENT"),
        ("CONTINUE re-stated as CONTINUE", &["CONTINUE"], &["CONTINUE"], "SENT"),
        ("ABORT re-stated as ABORT", &["ABORT"], &["ABORT"], "FAILED"),
        (
            "an ABORT appended to three CONTINUEs",
            &["CONTINUE", "CONTINUE", "CONTINUE"],
            &["CONTINUE", "CONTINUE", "ABORT"],
            "FAILED",
        ),
        (
            "the only ABORT of three dropped",
            &["ABORT", "CONTINUE", "CONTINUE"],
            &["CONTINUE"],
            "SENT",
        ),
    ];
    for (index, (case, declared, updated, expected)) in rows.iter().enumerate() {
        let token = format!("reflow{index}");
        let (channel, flow) = channel_and_flow(&emulator, &token, declared).await;
        let (message_id, sent_status) = send_message(&emulator, &channel, &token).await;
        assert_eq!(
            sent_status, "PENDING",
            "case {case:?}: the send must report PENDING, got {sent_status:?}"
        );

        update_flow(&emulator, case, &flow, updated).await;
        // The flow is still PROCESSING the message when the update lands, which is what the
        // rule is about: a message the processing had already settled would be settled by
        // what the flow declared before the update.
        let pending = status_now(&emulator, case, &channel, &message_id).await;
        assert_eq!(
            pending, "PENDING",
            "case {case:?}: the flow must still be processing the message when the update \
             lands, got {pending:?}"
        );

        let settled = settled_status(&emulator, case, &channel, &message_id).await;
        assert_eq!(
            &settled, expected,
            "case {case:?}: expected the status the UPDATED flow declares for an unanswered \
             processor, got {settled:?}"
        );
        // Every reader of the message reports that one settled status.
        let read = emulator.get_message(&channel, &message_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetChannelMessage must answer 200 for a settled message, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["ChannelMessage"]["Status"]["Value"],
            json!(expected),
            "case {case:?}: every reader must report the settled status, got {:?}",
            read.body
        );
        assert_eq!(
            read.body["ChannelMessage"]["Content"],
            json!(SENT_CONTENT),
            "case {case:?}: an unanswered message keeps the Content it was sent with, got {:?}",
            read.body
        );
    }
}

/// RULE: a channel flow's declaration settles only the messages that flow is STILL processing
/// — a message its processing has already settled keeps the status it settled with, and a
/// message another flow is processing settles by THAT flow's declaration, whatever this update
/// wrote.
#[tokio::test]
async fn an_update_leaves_settled_messages_and_other_flows_messages_alone() {
    let emulator = Emulator::new();

    // A message the flow was already done with when the update arrived: its processing
    // settled it before anything was written, so the update has nothing to re-declare.
    let case = "settled before the update";
    let (channel, flow) = channel_and_flow(&emulator, "settled", &["CONTINUE"]).await;
    let (message_id, _) = send_message(&emulator, &channel, "settled").await;
    let settled = settled_status(&emulator, case, &channel, &message_id).await;
    assert_eq!(
        settled, "SENT",
        "case {case:?}: a message every processor declares CONTINUE for settles SENT, got \
         {settled:?}"
    );
    update_flow(&emulator, case, &flow, &["ABORT"]).await;
    let after = status_now(&emulator, case, &channel, &message_id).await;
    assert_eq!(
        after, "SENT",
        "case {case:?}: a settled message keeps the status it settled with, got {after:?}"
    );

    // A message pending under one flow, while a DIFFERENT flow of the same app instance is
    // updated: the other flow is processing nothing of this channel's.
    let case = "another flow updated";
    let (other_channel, _) = channel_and_flow(&emulator, "processed", &["CONTINUE"]).await;
    let unrelated = channel_flow(&emulator, "unrelated", &["CONTINUE"]).await;
    let (other_message, sent_status) = send_message(&emulator, &other_channel, "processed").await;
    assert_eq!(
        sent_status, "PENDING",
        "case {case:?}: the send must report PENDING, got {sent_status:?}"
    );
    update_flow(&emulator, case, &unrelated, &["ABORT", "ABORT"]).await;
    let settled_other = settled_status(&emulator, case, &other_channel, &other_message).await;
    assert_eq!(
        settled_other, "SENT",
        "case {case:?}: a message the updated flow is not processing settles by its own \
         flow's declaration, got {settled_other:?}"
    );
}

/// RULE: a callback is refused before anything is written when its `ChannelArn` names no
/// channel this service holds, when the channel holds no message under the `MessageId` the
/// answer names, and when the value in `ChannelArn` is not a channel ARN at all — the input
/// refusal, which is a defect in the request rather than an access decision.
#[tokio::test]
async fn a_callback_that_addresses_no_stored_message_is_refused() {
    let emulator = Emulator::new();
    let channel = channel_with_flow(&emulator, "refusals", &["CONTINUE"]).await;
    let (message_id, _) = send_message(&emulator, &channel, "refusals").await;

    let rows: [(&str, String, String, u16, &str); 4] = [
        (
            "a MessageId the channel holds no message for",
            channel.clone(),
            "no-such-message".to_string(),
            403,
            INSUFFICIENT_ACCESS,
        ),
        (
            "a channel ARN this service holds no channel for",
            format!("{APP_INSTANCE}/channel/never-created"),
            message_id.clone(),
            403,
            INSUFFICIENT_ACCESS,
        ),
        (
            "an ARN of another resource kind of this app instance",
            format!("{APP_INSTANCE}/channel-flow/f1"),
            message_id.clone(),
            400,
            INVALID_CHANNEL_ARN,
        ),
        (
            "an app instance ARN, which names no channel",
            APP_INSTANCE.to_string(),
            message_id.clone(),
            400,
            INVALID_CHANNEL_ARN,
        ),
    ];
    for (index, (case, channel_arn, named_message, status, sentence)) in rows.iter().enumerate() {
        let refused = channel_flow_callback(
            &emulator,
            channel_arn,
            &json!({
                "CallbackId": callback_id(&format!("refuse{index}")),
                "ChannelMessage": { "MessageId": named_message, "Content": "nothing to apply" },
            }),
        )
        .await;
        assert_eq!(
            refused.status, *status,
            "case {case:?}: expected HTTP {status}, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            message_of(&refused),
            *sentence,
            "case {case:?}: expected the sentence that refusal owes, got {:?}",
            refused.body
        );
    }

    // The message the refused callbacks named is still the one its flow is processing.
    let read = emulator.get_message(&channel, &message_id).await;
    assert_eq!(
        read.body["ChannelMessage"]["Status"]["Value"],
        json!("PENDING"),
        "a refused callback must leave the message in its processing, got {:?}",
        read.body
    );
    assert_eq!(
        read.body["ChannelMessage"]["Content"],
        json!(SENT_CONTENT),
        "a refused callback must change nothing, got {:?}",
        read.body
    );
}

/// RULE: a channel message's `Type` decides whether it carries `Metadata` at all — a CONTROL
/// message carries none — and a callback STORES the message it answers for, so an answer that
/// would put `Metadata` on a CONTROL message is refused with the modelled
/// `BadRequestException` and nothing of it is applied, while the same answer without that
/// member is applied; a STANDARD message's answered metadata is stored.
///
/// The rows span both `ChannelMessageType` wire values, so the member is weighed against the
/// type the message was sent as rather than against the answer alone.
#[tokio::test]
async fn a_callback_cannot_put_metadata_on_a_control_message() {
    let emulator = Emulator::new();
    // (case, the `Type` the message was sent as, a `Content` inside that type's ceiling)
    let rows: [(&str, &str, &str); 2] = [
        ("a CONTROL message", "CONTROL", "ping"),
        ("a STANDARD message", "STANDARD", SENT_CONTENT),
    ];
    for (index, (case, kind, content)) in rows.iter().enumerate() {
        let token = format!("cbmeta{index}");
        let channel = channel_with_flow(&emulator, &token, &["CONTINUE"]).await;
        let sent = emulator
            .send_message(
                &channel,
                &json!({
                    "Content": content,
                    "Type": kind,
                    "Persistence": "PERSISTENT",
                    "ClientRequestToken": format!("send-{token}"),
                }),
            )
            .await;
        assert_eq!(
            sent.status, 201,
            "case {case:?}: SendChannelMessage must answer 201, got {} {:?}",
            sent.status, sent.body
        );
        let message_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: SendChannelMessage must return a MessageId"))
            .to_string();

        let answered = channel_flow_callback(
            &emulator,
            &channel,
            &json!({
                "CallbackId": callback_id(&format!("meta{index}")),
                "ChannelMessage": {
                    "MessageId": message_id,
                    "Content": content,
                    "Metadata": "answered by the processor",
                },
            }),
        )
        .await;

        if *kind == "CONTROL" {
            assert_eq!(
                (answered.status, message_of(&answered)),
                (400, CONTROL_METADATA_REFUSAL),
                "case {case:?}: expected HTTP 400 {CONTROL_METADATA_REFUSAL:?}, got {} {:?}",
                answered.status,
                answered.body
            );
            let read = emulator.get_message(&channel, &message_id).await;
            assert_eq!(
                read.body["ChannelMessage"].get("Metadata"),
                None,
                "case {case:?}: the refused answer must write no Metadata, got {:?}",
                read.body
            );
            // The same answer WITHOUT the member the type does not carry is applied, so the
            // refusal is about the metadata and not about answering for a CONTROL message.
            let accepted = channel_flow_callback(
                &emulator,
                &channel,
                &json!({
                    "CallbackId": callback_id(&format!("nometa{index}")),
                    "ChannelMessage": { "MessageId": message_id, "Content": "pong" },
                }),
            )
            .await;
            assert_eq!(
                accepted.status, 200,
                "case {case:?}: an answer carrying no Metadata must be applied, got {} {:?}",
                accepted.status, accepted.body
            );
            let read = emulator.get_message(&channel, &message_id).await;
            assert_eq!(
                (
                    read.body["ChannelMessage"]["Content"].as_str(),
                    read.body["ChannelMessage"].get("Metadata")
                ),
                (Some("pong"), None),
                "case {case:?}: the applied answer must be readable back with no Metadata, \
                 got {:?}",
                read.body
            );
        } else {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: the answer must be applied, got {} {:?}",
                answered.status, answered.body
            );
            let read = emulator.get_message(&channel, &message_id).await;
            assert_eq!(
                read.body["ChannelMessage"]["Metadata"].as_str(),
                Some("answered by the processor"),
                "case {case:?}: the answered Metadata must be readable back, got {:?}",
                read.body
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RedactChannelMessage -> ChannelFlowCallback
// ---------------------------------------------------------------------------

/// The `Message` a write that would put back on a REDACTED message a member the redaction
/// dropped is refused with.
///
/// Stated here independently of the service's own constant, for the reason
/// [`non_pending_message_refusal`] is: the sentence is what the service owes its callers.
const REDACTED_MESSAGE_PAYLOAD: &str =
    "The specified channel message was redacted and its content cannot be restored.";

/// `RedactChannelMessage`: `POST /channels/{ChannelArn}/messages/{MessageId}` with the
/// literal `operation=redact` the model pins on it. The one bearer this binary calls as is
/// the channel's creator and the message's sender, so it may redact it.
async fn redact(emulator: &Emulator, channel: &str, message_id: &str) -> Reply {
    emulator
        .call(
            "POST",
            &format!(
                "/channels/{}/messages/{}?operation=redact",
                encode(channel),
                encode(message_id)
            ),
            Some(&json!({})),
        )
        .await
}

/// RULE: a redaction DESTROYS a message's `Content`, `Metadata` and `MessageAttributes`, so
/// no later write puts any of the three back — a `ChannelFlowCallback` that carries one of
/// them for a message already redacted is refused with the modelled `ConflictException` and
/// changes nothing, the way the sender's own edit of a redacted message is, while an answer
/// carrying none of them (the "make no changes to the message" response, or one that replaces
/// only the `ContentType` a redaction does not drop) and a denial that removes the message
/// both still settle the processing.
///
/// The rows span what the rule generalises over: each of the three destroyed members on its
/// own, all three together, a member a redaction does NOT drop, an answer carrying no member
/// at all, and a denial carrying every member — so the verdict follows from whether the
/// answer would restore a destroyed member rather than from the answer being a rewrite.
#[tokio::test]
async fn a_callback_cannot_restore_what_a_redaction_destroyed() {
    let emulator = Emulator::new();
    let rows = [
        (
            AnswerCase {
                case: "Content restored",
                deny: false,
                content: Some("secret"),
                metadata: None,
                content_type: None,
                attributes: false,
            },
            true,
        ),
        (
            AnswerCase {
                case: "Metadata restored",
                deny: false,
                content: None,
                metadata: Some("metadata as sent"),
                content_type: None,
                attributes: false,
            },
            true,
        ),
        (
            AnswerCase {
                case: "MessageAttributes restored",
                deny: false,
                content: None,
                metadata: None,
                content_type: None,
                attributes: true,
            },
            true,
        ),
        (
            AnswerCase {
                case: "every destroyed member restored at once",
                deny: false,
                content: Some("secret"),
                metadata: Some("metadata as sent"),
                content_type: Some("application/json"),
                attributes: true,
            },
            true,
        ),
        (
            AnswerCase {
                case: "only the ContentType a redaction does not drop",
                deny: false,
                content: None,
                metadata: None,
                content_type: Some("application/json"),
                attributes: false,
            },
            false,
        ),
        (
            AnswerCase {
                case: "no changes to the message",
                deny: false,
                content: None,
                metadata: None,
                content_type: None,
                attributes: false,
            },
            false,
        ),
        (
            AnswerCase {
                case: "denied, carrying every member",
                deny: true,
                content: Some("secret"),
                metadata: Some("metadata as sent"),
                content_type: Some("application/json"),
                attributes: true,
            },
            false,
        ),
    ];

    for (index, (row, refused)) in rows.iter().enumerate() {
        let case = row.case;
        let token = format!("redacted{index}");
        let channel = channel_with_flow(&emulator, &token, &["CONTINUE"]).await;
        let (message_id, sent_status) = send_message(&emulator, &channel, &token).await;
        assert_eq!(
            sent_status, "PENDING",
            "case {case:?}: a send to a channel with an associated channel flow must report \
             PENDING, got {sent_status:?}"
        );
        // The message is redacted while its channel flow is still processing it, so the
        // callback below answers for a message whose payload is already gone.
        let redacted = redact(&emulator, &channel, &message_id).await;
        assert_eq!(
            redacted.status, 200,
            "case {case:?}: RedactChannelMessage must answer 200, got {} {:?}",
            redacted.status, redacted.body
        );
        let read = emulator.get_message(&channel, &message_id).await;
        assert_eq!(
            (
                read.body["ChannelMessage"]["Redacted"].as_bool(),
                read.body["ChannelMessage"].get("Content"),
                read.body["ChannelMessage"].get("MessageAttributes"),
            ),
            (Some(true), None, None),
            "case {case:?}: the redaction must leave the message with none of what it \
             carried, got {:?}",
            read.body
        );

        let reply = channel_flow_callback(
            &emulator,
            &channel,
            &json!({
                "CallbackId": callback_id(&token),
                "DeleteResource": row.deny,
                "ChannelMessage": row.channel_message(&message_id),
            }),
        )
        .await;

        if *refused {
            assert_eq!(
                reply.status, 409,
                "case {case:?}: a callback restoring what the redaction destroyed must answer \
                 409, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                message_of(&reply),
                REDACTED_MESSAGE_PAYLOAD,
                "case {case:?}: expected the redacted-message conflict sentence, got {:?}",
                reply.body
            );
            // Nothing of the refused answer reached the store: the message is still the
            // redacted record every reader reports with none of what it carried.
            let after = emulator.get_message(&channel, &message_id).await;
            assert_eq!(
                after.status, 200,
                "case {case:?}: GetChannelMessage must still answer 200, got {} {:?}",
                after.status, after.body
            );
            let stored = &after.body["ChannelMessage"];
            assert_eq!(
                (
                    stored["Redacted"].as_bool(),
                    stored.get("Content"),
                    stored.get("Metadata"),
                    stored.get("MessageAttributes"),
                ),
                (Some(true), None, None, None),
                "case {case:?}: the refused answer must leave the redacted message as it was, \
                 got {:?}",
                after.body
            );
            // The sender's own edit of the same message answers the same way, so no write
            // path of this service undoes a redaction the others refuse to undo.
            let edited = emulator
                .call(
                    "PUT",
                    &format!(
                        "/channels/{}/messages/{}",
                        encode(&channel),
                        encode(&message_id)
                    ),
                    Some(&json!({ "Content": "secret", "Metadata": "metadata as sent" })),
                )
                .await;
            assert_eq!(
                edited.status, 409,
                "case {case:?}: UpdateChannelMessage on a redacted message must answer 409, \
                 got {} {:?}",
                edited.status, edited.body
            );
            continue;
        }

        assert_eq!(
            reply.status, 200,
            "case {case:?}: an answer that restores nothing the redaction destroyed must be \
             applied, got {} {:?}",
            reply.status, reply.body
        );
        let after = emulator.get_message(&channel, &message_id).await;
        if row.deny {
            assert_eq!(
                after.status, 403,
                "case {case:?}: a DENIED message must not be stored, got {} {:?}",
                after.status, after.body
            );
            continue;
        }
        assert_eq!(
            after.status, 200,
            "case {case:?}: GetChannelMessage must answer 200 after the callback, got {} {:?}",
            after.status, after.body
        );
        let stored = &after.body["ChannelMessage"];
        assert_eq!(
            (
                stored["Redacted"].as_bool(),
                stored.get("Content"),
                stored.get("Metadata"),
                stored.get("MessageAttributes"),
                stored["ContentType"].as_str(),
                stored["Status"]["Value"].as_str(),
            ),
            (
                Some(true),
                None,
                None,
                None,
                Some(row.content_type.unwrap_or(SENT_CONTENT_TYPE)),
                Some("SENT"),
            ),
            "case {case:?}: the settled message must stay redacted and carry the ContentType \
             the answer settled on, got {:?}",
            after.body
        );
    }
}
