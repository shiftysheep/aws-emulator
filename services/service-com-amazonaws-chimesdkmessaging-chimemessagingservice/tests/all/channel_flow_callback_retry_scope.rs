// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SCOPE a `ChannelFlowCallback`'s `CallbackId` is remembered in.
//!
//! The rule pinned here: a `CallbackId` stands for one callback ADDRESSED TO ONE CHANNEL, so
//! what a callback settled is remembered on that channel. A retry carrying the same id and the
//! same answer is answered the way the first one was for as long as that channel is one this
//! service holds — whatever callbacks other channels take in the meantime, and whatever the
//! first answer did to the message, including DENYING it, after which there is no message left
//! for a retry to be answered from. The same id presented to ANOTHER channel is a first
//! callback there rather than a retry or a conflict, and once the channel is deleted every
//! call addressed to its ARN — a first callback as much as a retry — is refused the one
//! refusal an unresolvable channel owes.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — and reads the message back through `GetChannelMessage`, so an
//! answer that applied nothing, or applied a retry twice, cannot pass.
//!
//! The rows span what the rule generalises over: the two things a processor's answer can do to
//! the message it answers for (deliver it, or deny it out of the channel altogether), since
//! those are the two states a retry can be answered in.
//!
//! How many records ONE channel keeps, and that filling one channel's ledger evicts none of
//! another's, is the ledger type's own rule and is pinned beside it in
//! `src/state/idempotency_ledger.rs`.

use serde_json::{json, Value};

// The restJson1 label encoder, the reply type and the one-service router this test binary
// already states, and the callback helpers the sibling suite that spans channel-flow
// processing states: one copy for the whole target.
use super::channel_flow_processing::{
    callback_id, channel_flow_callback, channel_with_flow, send_message,
};
use super::channel_messaging::{encode, Emulator, Reply};

/// The `Message` this service answers an access refusal with — a channel ARN it resolves no
/// channel for among them.
///
/// Stated here independently of the service's own rendering, on purpose: the sentence is what
/// the service owes its callers, so a suite that read it from the implementation could not
/// tell a changed sentence from an unchanged one.
const INSUFFICIENT_ACCESS: &str = "You do not have sufficient access to perform this action.";

/// The `Content` the first callback of a case stores, so a message a retry did not rewrite is
/// told from one it did.
const FIRST_ANSWER: &str = "the content the first callback stored";
/// The `Content` a callback addressed to the SECOND channel stores, so an answer applied there
/// is told from one answered out of the first channel's record.
const OTHER_ANSWER: &str = "the content the other channel's callback stored";

/// The `__type` discriminator and the `Message` of a reply, for the refusal assertions below.
fn refusal(reply: &Reply) -> (&str, &str) {
    (
        reply.body.get("__type").and_then(Value::as_str).unwrap_or("<no __type>"),
        reply.body.get("Message").and_then(Value::as_str).unwrap_or("<no Message>"),
    )
}

/// The callback request a case replays: the processor's whole answer for `message_id`.
fn callback(id: &str, message_id: &str, deny: bool, content: &str) -> Value {
    json!({
        "CallbackId": id,
        "DeleteResource": deny,
        "ChannelMessage": { "MessageId": message_id, "Content": content },
    })
}

/// Assert the message `message_id` is in the state the callback that answered for it left it
/// in: gone from the channel when that answer DENIED it, and carrying `content` otherwise.
async fn assert_settled_as(
    emulator: &Emulator,
    case: &str,
    channel: &str,
    message_id: &str,
    deny: bool,
    content: &str,
) {
    let read = emulator.get_message(channel, message_id).await;
    if deny {
        assert_eq!(
            read.status, 403,
            "case {case:?}: a denied message must be gone from the channel, got {} {:?}",
            read.status, read.body
        );
    } else {
        assert_eq!(
            (read.status, &read.body["ChannelMessage"]["Content"]),
            (200, &json!(content)),
            "case {case:?}: the message must carry what the callback stored, got {} {:?}",
            read.status,
            read.body
        );
    }
}

/// RULE: a `CallbackId` is remembered on the CHANNEL the callback was addressed to, so a retry
/// of that callback is answered the way the first one was however many callbacks other
/// channels take meanwhile, and the SAME id addressed to another channel is a first callback
/// there — applied to that channel's message — rather than a retry or a conflict.
#[tokio::test]
async fn a_callback_id_is_remembered_inside_the_channel_it_was_addressed_to() {
    let emulator = Emulator::new();
    for (case, deny) in [("a delivered message", false), ("a denied message", true)] {
        let token = if deny { "scopedeny" } else { "scopesend" };
        let channel = channel_with_flow(&emulator, token, &["CONTINUE"]).await;
        let (message_id, _) = send_message(&emulator, &channel, token).await;
        let id = callback_id(token);
        let request = callback(&id, &message_id, deny, FIRST_ANSWER);

        let first = channel_flow_callback(&emulator, &channel, &request).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first callback must answer 200, got {} {:?}",
            first.status, first.body
        );
        assert_settled_as(&emulator, case, &channel, &message_id, deny, FIRST_ANSWER).await;

        // The SAME CallbackId, addressed to another channel: the id's scope is the channel it
        // was carried to, so this is that channel's FIRST callback — applied to its own
        // message rather than answered out of the first channel's record, and no conflict with
        // it either.
        let other_token = format!("{token}other");
        let other_channel = channel_with_flow(&emulator, &other_token, &["CONTINUE"]).await;
        let (other_message, _) = send_message(&emulator, &other_channel, &other_token).await;
        let on_other = channel_flow_callback(
            &emulator,
            &other_channel,
            &callback(&id, &other_message, deny, OTHER_ANSWER),
        )
        .await;
        assert_eq!(
            on_other.status, 200,
            "case {case:?}: the same CallbackId on another channel must answer 200, got {} {:?}",
            on_other.status, on_other.body
        );
        assert_eq!(
            on_other.body["ChannelArn"],
            json!(other_channel),
            "case {case:?}: that answer must name the channel it was addressed to, got {:?}",
            on_other.body
        );
        assert_settled_as(
            &emulator,
            case,
            &other_channel,
            &other_message,
            deny,
            OTHER_ANSWER,
        )
        .await;

        // And the first channel still answers its own retry, with the first callback's answer,
        // leaving its message exactly as that callback left it.
        let retry = channel_flow_callback(&emulator, &channel, &request).await;
        assert_eq!(
            (retry.status, &retry.body),
            (200, &first.body),
            "case {case:?}: a retry must answer exactly as the first callback did, got {} {:?}",
            retry.status,
            retry.body
        );
        assert_settled_as(&emulator, case, &channel, &message_id, deny, FIRST_ANSWER).await;
    }
}

/// RULE: a channel's callback records are reclaimed with the channel, which is the instant no
/// call addressed to that ARN is answerable at all: a retry of a callback to a deleted channel
/// is refused the same way a first callback to it would be, while another channel's retry is
/// untouched by that deletion.
#[tokio::test]
async fn a_retry_to_a_deleted_channel_is_refused_as_the_first_callback_would_be() {
    let emulator = Emulator::new();
    for (case, deny) in [("a delivered message", false), ("a denied message", true)] {
        let token = if deny { "gonedeny" } else { "gonesend" };
        // Two channels, each with a callback of its own, so the deletion is shown to take the
        // records of the channel it deletes and of no other.
        let deleted = channel_with_flow(&emulator, token, &["CONTINUE"]).await;
        let kept = channel_with_flow(&emulator, &format!("{token}kept"), &["CONTINUE"]).await;
        let mut requests = Vec::new();
        for channel in [&deleted, &kept] {
            let (message_id, _) = send_message(&emulator, channel, token).await;
            let request = callback(&callback_id(token), &message_id, deny, FIRST_ANSWER);
            let first = channel_flow_callback(&emulator, channel, &request).await;
            assert_eq!(
                first.status, 200,
                "case {case:?}: the first callback must answer 200, got {} {:?}",
                first.status, first.body
            );
            requests.push((channel.clone(), request, first.body));
        }

        let removed = emulator
            .call("DELETE", &format!("/channels/{}", encode(&deleted)), None)
            .await;
        assert_eq!(
            removed.status, 204,
            "case {case:?}: DeleteChannel must answer 204, got {} {:?}",
            removed.status, removed.body
        );

        let (_, request, _) = &requests[0];
        let refused = channel_flow_callback(&emulator, &deleted, request).await;
        assert_eq!(
            refused.status, 403,
            "case {case:?}: a retry to a deleted channel must be refused 403, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refusal(&refused),
            ("ForbiddenException", INSUFFICIENT_ACCESS),
            "case {case:?}: wrong refusal for a deleted channel, body {:?}",
            refused.body
        );

        let (channel, request, answered) = &requests[1];
        let retry = channel_flow_callback(&emulator, channel, request).await;
        assert_eq!(
            (retry.status, &retry.body),
            (200, answered),
            "case {case:?}: the channel that was NOT deleted must still answer its own retry, \
             got {} {:?}",
            retry.status,
            retry.body
        );
    }
}
