// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH message a channel flow processor's `ChannelFlowCallback`
//! answers for.
//!
//! RULE under test: every operation over a channel's messages resolves the single
//! sub-channel its request addresses before it resolves any message, and reads or writes
//! only the messages of that scope — a channel created with an `ElasticChannelConfiguration`
//! keeps its messages in its SUB-CHANNELS, so an operation on one is about a single
//! sub-channel of it and an operation that addresses none of them is refused with the
//! modelled `BadRequestException` carrying the fixed sentence
//! [`ELASTIC_SUB_CHANNEL_REQUIRED`] instead of being answered with channel-level message
//! state. `ChannelFlowCallback` is that rule's one caller with no membership of its own: the
//! processor calls back as itself and carries no `x-amz-chime-bearer`, so the only
//! sub-channel it can address is the one `ChannelMessage.SubChannelId` NAMES, and a callback
//! to an elastic channel naming none neither rewrites nor denies a message of any of its
//! sub-channels. A channel created WITHOUT that configuration has no sub-channels, so its
//! messages belong to the channel itself and the same callback is served there.
//!
//! Every case drives real HTTP through the production router — restJson1 on the wire both
//! ways — and every answer is computed from the one persisted channel store: the
//! `SubChannelId` the send reports is the sub-channel the channel placed its sender in, and
//! what the message still carries after a refused callback is read back through
//! `GetChannelMessage`, `ListChannelMessages` and a replay of the send's own
//! `ClientRequestToken`. The tables span what the rule generalises over: several
//! `ElasticChannelConfiguration` shapes, and every answer a processor may give — a bare
//! answer, each subset of the members it may replace, and denial with and without a rewrite
//! beside it.

use serde_json::{json, Value};

// ONE bearer-aware harness, ONE percent-encoder, ONE statement of the sentence this service
// refuses an access it will not grant with, ONE reader of the error shape and ONE builder of
// each of a channel flow's processors and of a `CallbackId`: the suites in this test target
// share them rather than copying any of them.
use crate::channel_flow_processing::{callback_id, processor};
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR, INSUFFICIENT_ACCESS};
use crate::channel_messaging::encode;
use crate::channel_resource_refusals::error_shape;
use crate::sub_channels::{add_member, channel, configuration, member};

/// The `Message` a message operation on an ELASTIC channel is refused with when it addresses
/// no sub-channel of it.
///
/// Stated here independently of the service's own constant, on purpose: the sentence is what
/// the service owes its callers, so a suite that read it from the implementation could not
/// tell a changed sentence from an unchanged one.
const ELASTIC_SUB_CHANNEL_REQUIRED: &str = "Elastic channel must specify SubChannelId.";
/// The `Message` a `SubChannelId` on a channel that is NOT elastic is refused with.
const NON_ELASTIC_SUB_CHANNEL: &str = "Non elastic channel must not specify SubChannelId.";

/// The `Content` every case sends its message with, which a refused callback must leave on it.
const SENT_CONTENT: &str = "the body as the member sent it";

/// Create a channel flow of [`APP_INSTANCE`] with one processor, and answer its ARN.
///
/// Its processor declares `CONTINUE`, so a message this flow never gets an answer for is
/// settled as delivered rather than failed — nothing any case here asserts, but it keeps the
/// message readable however long the host takes.
async fn channel_flow(emulator: &Emulator, token: &str) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": format!("flow-{token}"),
                "ClientRequestToken": format!("flow-{token}"),
                "Processors": [processor(1, "CONTINUE")],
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

/// Associate `token`'s own channel flow with `channel`, so every PERSISTENT message to it
/// enters flow processing and has a callback to answer.
async fn associate_flow(emulator: &Emulator, token: &str, channel_arn: &str) {
    let flow = channel_flow(emulator, token).await;
    let reply = emulator
        .call(
            CREATOR,
            "PUT",
            &format!("/channels/{}/channel-flow", encode(channel_arn)),
            Some(&json!({ "ChannelFlowArn": flow })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {token:?}: AssociateChannelFlow must answer 200, got {} {:?}",
        reply.status, reply.body
    );
}

/// `ChannelFlowCallback`: `POST /channels/{ChannelArn}` with the literal
/// `operation=channel-flow-callback` the model pins on it.
async fn channel_flow_callback(emulator: &Emulator, channel_arn: &str, request: &Value) -> Reply {
    emulator
        .call(
            CREATOR,
            "POST",
            &format!(
                "/channels/{}?operation=channel-flow-callback",
                encode(channel_arn)
            ),
            Some(request),
        )
        .await
}

/// One row of the processor-answer table: an answer a processor may give, which the rule
/// refuses on an elastic channel it addresses no sub-channel of whatever it carries.
#[derive(Debug, Clone, Copy)]
struct AnswerCase {
    case: &'static str,
    /// Whether the answer DENIES the message (`DeleteResource`).
    deny: bool,
    /// The members the answer carries, each `None` when it leaves that one out.
    content: Option<&'static str>,
    metadata: Option<&'static str>,
    content_type: Option<&'static str>,
    /// Whether the answer replaces the message's `MessageAttributes`.
    attributes: bool,
}

impl AnswerCase {
    /// The modelled `ChannelMessageCallback` this answer carries for `message_id`, with
    /// `sub_channel` as its `SubChannelId` when the callback names one
    /// (`smithy_query(query="shape", shape="ChannelMessageCallback")`).
    fn channel_message(self, message_id: &str, sub_channel: Option<&str>) -> Value {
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
                json!({ "Processor": { "StringValues": ["answered by the processor"] } });
        }
        if let Some(sub_channel) = sub_channel {
            callback["SubChannelId"] = json!(sub_channel);
        }
        callback
    }
}

/// The answers the tables drive: the model's three processing responses (update, deny, make
/// no changes) over the subsets of the members an update may replace.
fn answer_cases() -> Vec<AnswerCase> {
    vec![
        AnswerCase {
            case: "make no changes",
            deny: false,
            content: None,
            metadata: None,
            content_type: None,
            attributes: false,
        },
        AnswerCase {
            case: "rewrite the content",
            deny: false,
            content: Some("rewritten by the processor"),
            metadata: None,
            content_type: None,
            attributes: false,
        },
        AnswerCase {
            case: "rewrite everything",
            deny: false,
            content: Some("rewritten by the processor"),
            metadata: Some("metadata as answered"),
            content_type: Some("text/plain"),
            attributes: true,
        },
        AnswerCase {
            case: "deny",
            deny: true,
            content: None,
            metadata: None,
            content_type: None,
            attributes: false,
        },
        AnswerCase {
            case: "deny carrying a rewrite",
            deny: true,
            content: Some("rewritten by the processor"),
            metadata: None,
            content_type: None,
            attributes: false,
        },
    ]
}

/// The `(MaximumSubChannels, TargetMembershipsPerSubChannel)` pairs the elastic table spans,
/// each inside the model's own bounds (`smithy_query(query="shape",
/// shape="ElasticChannelConfiguration")`: `MaximumSubChannels` min 2,
/// `TargetMembershipsPerSubChannel` min 2).
fn elastic_rows() -> Vec<(usize, usize)> {
    vec![(2, 2), (3, 2), (2, 3)]
}

/// Send one PERSISTENT message as `who` and answer its `MessageId` beside the `SubChannelId`
/// the send reports for it — the sub-channel the channel placed that member in.
async fn seed_message(
    emulator: &Emulator,
    case: &str,
    channel_arn: &str,
    who: &str,
    token: &str,
) -> (String, Option<String>) {
    let reply = emulator.send(who, channel_arn, SENT_CONTENT, token).await;
    assert_eq!(
        reply.status, 201,
        "case {case}: SendChannelMessage must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    let message_id = reply.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: SendChannelMessage must return a MessageId"))
        .to_string();
    (
        message_id,
        reply.body["SubChannelId"].as_str().map(str::to_string),
    )
}

/// RULE: a `ChannelFlowCallback` addresses only the sub-channel its `ChannelMessage` NAMES —
/// the processor holds no membership of the channel, so it has no placement to fall back on —
/// and an elastic channel keeps its messages in its sub-channels. So a callback to an elastic
/// channel that names no `SubChannelId` addresses none of its messages: it is refused with the
/// modelled `BadRequestException` (HTTP 400, `Code` `BadRequest`) carrying the fixed sentence
/// [`ELASTIC_SUB_CHANNEL_REQUIRED`], and it neither rewrites nor denies the message a
/// sub-channel of that channel holds.
///
/// The rows span the elastic configurations of [`elastic_rows`] and every answer of
/// [`answer_cases`], and each case reads the message back through `GetChannelMessage`,
/// `ListChannelMessages` and a replay of the send's own `ClientRequestToken` — the three
/// reports a destroyed record could not be given.
#[tokio::test]
async fn a_callback_naming_no_sub_channel_of_an_elastic_channel_is_refused() {
    let emulator = Emulator::new();

    for (index, (maximum, target)) in elastic_rows().into_iter().enumerate() {
        let label = format!("{maximum} sub-channels of {target}");
        let elastic = channel(
            &emulator,
            &format!("elastic-callback-{index}"),
            &format!("elastic-callback-{index}"),
            "UNRESTRICTED",
            "PUBLIC",
            Some(configuration(maximum, target)),
        )
        .await;
        associate_flow(&emulator, &format!("elastic-callback-{index}"), &elastic).await;

        // A plain member, which the channel places in a sub-channel of its own — unlike the
        // CREATOR, which moderates the channel and is placed in none.
        let who = member(0);
        let added = add_member(&emulator, CREATOR, &elastic, &who).await;
        assert_eq!(
            added.status, 201,
            "case {label}: adding {who} must answer 201, got {} {:?}",
            added.status, added.body
        );
        let send_token = format!("elastic-callback-send-{index}");
        let (message_id, placed) =
            seed_message(&emulator, &label, &elastic, &who, &send_token).await;
        let placed = placed
            .unwrap_or_else(|| panic!("case {label}: the send must report the sender's SubChannelId"));

        for (row, answer) in answer_cases().into_iter().enumerate() {
            let case = format!("{label} / {}", answer.case);
            let refused = channel_flow_callback(
                &emulator,
                &elastic,
                &json!({
                    "CallbackId": callback_id(&format!("elastic{index}row{row}")),
                    "DeleteResource": answer.deny,
                    "ChannelMessage": answer.channel_message(&message_id, None),
                }),
            )
            .await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_code(),
                    refused.body["Code"].as_str().unwrap_or("<no Code>"),
                    refused.error_message(),
                ),
                (
                    400,
                    "BadRequestException",
                    "BadRequest",
                    ELASTIC_SUB_CHANNEL_REQUIRED,
                ),
                "case {case}: a callback naming no sub-channel of an elastic channel must be \
                 refused HTTP 400 BadRequestException / BadRequest \
                 {ELASTIC_SUB_CHANNEL_REQUIRED:?}, got {} {:?}",
                refused.status,
                refused.body
            );
            assert!(
                !refused.error_message().contains(elastic.as_str())
                    && !refused.error_message().contains(message_id.as_str()),
                "case {case}: the sentence is fixed text, so neither the channel nor the \
                 message may appear in it, got {:?}",
                refused.error_message()
            );
        }

        // The callback that DOES name the sub-channel the message is in addresses one
        // sub-channel of an elastic channel, which nothing here serves — and is certainly not
        // answered the sentence a callback that named none owes.
        let named = channel_flow_callback(
            &emulator,
            &elastic,
            &json!({
                "CallbackId": callback_id(&format!("elastic{index}named")),
                "ChannelMessage": answer_cases()[1].channel_message(&message_id, Some(&placed)),
            }),
        )
        .await;
        assert_eq!(
            (named.status, error_shape(&named)),
            (501, "NotImplemented"),
            "case {label}: a callback addressed to one sub-channel of an elastic channel is \
             not served here, so it must answer 501 NotImplemented, got {} {:?}",
            named.status,
            named.body
        );

        // None of those callbacks touched the message: its own member still reads it back with
        // the content it was sent with, in the sub-channel it was sent to, the listing of that
        // sub-channel still pages it, and the send's idempotency record still names it.
        let read = emulator.get_message(&who, &elastic, &message_id).await;
        assert_eq!(
            (
                read.status,
                read.body["ChannelMessage"]["Content"].as_str(),
                read.body["ChannelMessage"]["Metadata"].as_str(),
                read.body["ChannelMessage"]["SubChannelId"].as_str(),
            ),
            (200, Some(SENT_CONTENT), None, Some(placed.as_str())),
            "case {label}: the refused callbacks must leave the message exactly as it was, \
             got {} {:?}",
            read.status,
            read.body
        );
        let listed = emulator.list_messages(&who, &elastic).await;
        let listed_ids: Vec<&str> = listed.body["ChannelMessages"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label}: a listing must carry ChannelMessages"))
            .iter()
            .filter_map(|row| row["MessageId"].as_str())
            .collect();
        assert_eq!(
            (listed.status, listed_ids.as_slice()),
            (200, [message_id.as_str()].as_slice()),
            "case {label}: the sub-channel's listing must still page the message, got {} {:?}",
            listed.status,
            listed.body
        );
        let replayed = emulator
            .send(&who, &elastic, SENT_CONTENT, &send_token)
            .await;
        assert_eq!(
            (replayed.status, replayed.body["MessageId"].as_str()),
            (201, Some(message_id.as_str())),
            "case {label}: the send's idempotency record must still name the message, got {} \
             {:?}",
            replayed.status,
            replayed.body
        );
    }
}

/// RULE's other side: a channel created with no `ElasticChannelConfiguration` has no
/// sub-channels, so its messages belong to the channel itself and a callback that names no
/// `SubChannelId` is the one that addresses them — the answer is applied (a rewrite replaces
/// what the message was sent with, a denial leaves the service holding it no longer) — while a
/// callback that DOES name one is the modelled `BadRequestException` carrying
/// [`NON_ELASTIC_SUB_CHANNEL`], because such a channel has no sub-channel to address.
#[tokio::test]
async fn a_callback_to_a_channel_with_no_sub_channels_answers_its_own_message() {
    let emulator = Emulator::new();

    for (index, answer) in answer_cases().into_iter().enumerate() {
        let token = format!("standard-callback-{index}");
        let standard = channel(
            &emulator,
            &token,
            &token,
            "UNRESTRICTED",
            "PUBLIC",
            None,
        )
        .await;
        associate_flow(&emulator, &token, &standard).await;
        let who = member(0);
        let added = add_member(&emulator, CREATOR, &standard, &who).await;
        assert_eq!(
            added.status, 201,
            "case {:?}: adding {who} must answer 201, got {} {:?}",
            answer.case, added.status, added.body
        );
        let (message_id, placed) =
            seed_message(&emulator, answer.case, &standard, &who, &token).await;
        assert_eq!(
            placed, None,
            "case {:?}: a channel with no ElasticChannelConfiguration has no sub-channels, so \
             its send reports no SubChannelId",
            answer.case
        );

        // A `SubChannelId` on such a channel names a sub-channel it does not have, whatever
        // the answer carries beside it.
        let named = channel_flow_callback(
            &emulator,
            &standard,
            &json!({
                "CallbackId": callback_id(&format!("standard{index}named")),
                "DeleteResource": answer.deny,
                "ChannelMessage": answer.channel_message(&message_id, Some("subone")),
            }),
        )
        .await;
        assert_eq!(
            (
                named.status,
                named.error_code(),
                named.error_message(),
            ),
            (400, "BadRequestException", NON_ELASTIC_SUB_CHANNEL),
            "case {:?}: a SubChannelId on a channel that is not elastic must be refused HTTP \
             400 BadRequestException {NON_ELASTIC_SUB_CHANNEL:?}, got {} {:?}",
            answer.case,
            named.status,
            named.body
        );

        // The same answer naming NO sub-channel addresses the channel's own message, so it is
        // applied.
        let applied = channel_flow_callback(
            &emulator,
            &standard,
            &json!({
                "CallbackId": callback_id(&format!("standard{index}applied")),
                "DeleteResource": answer.deny,
                "ChannelMessage": answer.channel_message(&message_id, None),
            }),
        )
        .await;
        assert_eq!(
            applied.status, 200,
            "case {:?}: a callback to a channel with no sub-channels must be served, got {} {:?}",
            answer.case, applied.status, applied.body
        );

        let read = emulator.get_message(&who, &standard, &message_id).await;
        if answer.deny {
            assert_eq!(
                (read.status, read.error_message()),
                (403, INSUFFICIENT_ACCESS),
                "case {:?}: a denied message is stored no longer, so reading it must be \
                 refused, got {} {:?}",
                answer.case,
                read.status,
                read.body
            );
        } else {
            assert_eq!(
                (
                    read.status,
                    read.body["ChannelMessage"]["Content"].as_str(),
                    read.body["ChannelMessage"]["Metadata"].as_str(),
                ),
                (
                    200,
                    Some(answer.content.unwrap_or(SENT_CONTENT)),
                    answer.metadata,
                ),
                "case {:?}: every member the answer carries must replace what the message was \
                 sent with and every member it omits must leave that part as it was, got {} {:?}",
                answer.case,
                read.status,
                read.body
            );
        }
    }
}
