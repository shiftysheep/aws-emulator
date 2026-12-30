// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a `DeleteChannelMessage` the service SERVES answers, and for the
//! `MessageId`s it serves it for.
//!
//! RULE under test: what a message deletion asks for is that the channel hold no message under
//! the `MessageId` the request names. For an id the channel holds nothing under that already
//! stands, and the operation declares no error at all for a message that is not there
//! (`smithy_query(query="operation",operation="DeleteChannelMessage")` lists
//! `BadRequestException`, `ForbiddenException`, `UnauthorizedClientException`,
//! `ThrottledClientException` and the two server errors — no `NotFoundException`), so the
//! deletion is IDEMPOTENT: a delete of an id the channel never held, and a repeat of one it
//! served, answer the modelled 204 with an EMPTY body exactly as the first delete of a stored
//! message does. Nothing about the message is disclosed either way, because that answer has no
//! body to disclose it in.
//!
//! The caller's authority is unchanged and is weighed FIRST: the model documents the operation
//! as "only admins can perform this action", so a caller that does not administer the channel's
//! app instance is refused the modelled `ForbiddenException` whatever id it names — which is
//! what keeps the idempotent answer from telling an unauthorized caller anything.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — against
//! the one persisted channel store.

use serde_json::Value;

use crate::channel_membership::{
    Emulator, APP_INSTANCE, BOT, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};

/// The `MessageId`s a `ListChannelMessages` page reports.
fn listed_message_ids(body: &Value) -> Vec<String> {
    body["ChannelMessages"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry["MessageId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a delete the administrator makes answers 204 with an empty body and makes the message
/// inaccessible immediately — and asking for the same state again answers the same way, because
/// the state it asks for already holds.
#[tokio::test]
async fn a_served_message_deletion_answers_204_and_repeats_the_same_way() {
    let emulator = Emulator::new();
    // The one identity entitled to delete: the model reserves the action to an administrator
    // of the app instance, which Chime SDK Identity promotes.
    emulator.record_administrator(APP_INSTANCE, CREATOR);

    let channel = emulator
        .channel("deletions", "delete-twice", "UNRESTRICTED", "PUBLIC")
        .await;
    let message_id = emulator.seeded_message(&channel, "delete-twice-send").await;

    let first = emulator.delete_message(CREATOR, &channel, &message_id).await;
    assert_eq!(
        first.status, 204,
        "case \"the first delete\": DeleteChannelMessage must answer 204, got {} {:?}",
        first.status, first.body
    );
    assert_eq!(
        first.body,
        Value::Null,
        "case \"the first delete\": the answer must carry an empty body, got {:?}",
        first.body
    );

    // Deletion makes the message inaccessible immediately: the reader that served it before
    // no longer does, and the listing no longer carries it.
    let read = emulator.get_message(CREATOR, &channel, &message_id).await;
    assert_eq!(
        read.status, 403,
        "case \"after the delete\": a deleted message must no longer be served, got {} {:?}",
        read.status, read.body
    );
    let listed = emulator.list_messages(CREATOR, &channel).await;
    assert!(
        listed_message_ids(&listed.body)
            .iter()
            .all(|listed_id| listed_id != &message_id),
        "case \"after the delete\": a deleted message must not be listed, got {:?}",
        listed.body
    );

    // The same request again asks for a state that already holds, so it is answered rather
    // than refused — twice over, so the answer is the rule and not the second call.
    for repeat in ["the second delete", "the third delete"] {
        let again = emulator.delete_message(CREATOR, &channel, &message_id).await;
        assert_eq!(
            again.status, 204,
            "case {repeat:?}: a repeat of a served delete must answer 204, got {} {:?}",
            again.status, again.body
        );
        assert_eq!(
            again.body,
            Value::Null,
            "case {repeat:?}: the answer must carry an empty body, got {:?}",
            again.body
        );
    }
}

/// RULE: the same answer is owed a `MessageId` the channel NEVER held, whatever form that id
/// takes.
///
/// The rows span the `MessageId` forms the model admits
/// (`smithy_query(query="shape",shape="MessageId")`: length 1..128, pattern
/// `^[-_a-zA-Z0-9]*$`) — both published length bounds, each character class the pattern allows,
/// and the id of a message that lives in ANOTHER channel, which this channel holds nothing
/// under either.
#[tokio::test]
async fn deleting_a_message_id_the_channel_never_held_answers_204() {
    let emulator = Emulator::new();
    emulator.record_administrator(APP_INSTANCE, CREATOR);

    let channel = emulator
        .channel("absent deletions", "delete-absent", "UNRESTRICTED", "PUBLIC")
        .await;
    let elsewhere = emulator
        .channel("another channel", "delete-absent-other", "UNRESTRICTED", "PUBLIC")
        .await;
    // A message of ANOTHER channel: an id this service itself minted, which the channel the
    // delete addresses holds nothing under.
    let other_channels_message = emulator
        .seeded_message(&elsewhere, "delete-absent-other-send")
        .await;
    // The message THIS channel does hold, so the answers below are about the id and not about
    // an empty channel.
    let kept = emulator.seeded_message(&channel, "delete-absent-kept").await;

    let rows: [(&str, String); 6] = [
        ("one character, the published minimum", "a".to_string()),
        ("the published maximum length", "m".repeat(128)),
        (
            "every character class the pattern admits",
            "Ab0-_zZ9".to_string(),
        ),
        ("digits only", "0123456789".to_string()),
        ("hyphens and underscores only", "-_-_".to_string()),
        (
            "a message id of another channel",
            other_channels_message.clone(),
        ),
    ];
    for (case, message_id) in rows {
        let deleted = emulator.delete_message(CREATOR, &channel, &message_id).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: deleting an id the channel never held must answer 204, got {} {:?}",
            deleted.status, deleted.body
        );
        assert_eq!(
            deleted.body,
            Value::Null,
            "case {case:?}: the answer must carry an empty body, got {:?}",
            deleted.body
        );
    }

    // None of those deletes touched the channel's own message, nor the other channel's.
    let read = emulator.get_message(CREATOR, &channel, &kept).await;
    assert_eq!(
        read.status, 200,
        "case \"the channel's own message\": it must still be served, got {} {:?}",
        read.status, read.body
    );
    let elsewhere_read = emulator
        .get_message(CREATOR, &elsewhere, &other_channels_message)
        .await;
    assert_eq!(
        elsewhere_read.status, 200,
        "case \"another channel's message\": it must still be served there, got {} {:?}",
        elsewhere_read.status, elsewhere_read.body
    );
}

/// RULE: the idempotent answer is the ADMINISTRATOR's; a caller the model does not admit is
/// refused the modelled 403 whether or not the channel holds the message it names, so the
/// answer discloses nothing to it.
///
/// The rows span the roles a channel confers — its creator-moderator, a plain member, a
/// promoted moderator and an identity with no role at all — against an id the channel holds and
/// one it never held.
#[tokio::test]
async fn a_caller_that_administers_nothing_is_refused_whatever_id_it_names() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("unauthorized deletions", "delete-roles", "UNRESTRICTED", "PUBLIC")
        .await;
    let added = emulator.add_member(CREATOR, &channel, MEMBER, "DEFAULT").await;
    assert_eq!(
        added.status, 201,
        "seeding the member must answer 201, got {} {:?}",
        added.status, added.body
    );
    let promoted = emulator.add_moderator(CREATOR, &channel, BOT).await;
    assert_eq!(
        promoted.status, 201,
        "promoting the moderator must answer 201, got {} {:?}",
        promoted.status, promoted.body
    );
    let kept = emulator.seeded_message(&channel, "delete-roles-send").await;

    for (role, caller) in [
        ("the channel's creator, its first moderator", CREATOR),
        ("a plain member", MEMBER),
        ("a promoted moderator", BOT),
        ("an identity with no role at all", OUTSIDER),
    ] {
        for (which, message_id) in [
            ("a message the channel holds", kept.as_str()),
            ("an id the channel never held", "no-such-message"),
        ] {
            let refused = emulator.delete_message(caller, &channel, message_id).await;
            assert_eq!(
                refused.status, 403,
                "case {role:?}/{which:?}: DeleteChannelMessage must answer 403, got {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "ForbiddenException",
                "case {role:?}/{which:?}: wrong error shape, body {:?}",
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                INSUFFICIENT_ACCESS,
                "case {role:?}/{which:?}: wrong refusal sentence, body {:?}",
                refused.body
            );
        }
    }

    // Every one of those refusals wrote nothing: the message is still there to read.
    let read = emulator.get_message(CREATOR, &channel, &kept).await;
    assert_eq!(
        read.status, 200,
        "case \"after the refusals\": the message must still be served, got {} {:?}",
        read.status, read.body
    );
}
