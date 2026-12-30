// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a channel owes a `MessageId` it holds NO MESSAGE FOR because
//! the message LEFT the channel — an administrator deleted it — or was never stored at all
//! — the send asked for a `Persistence` the model does not keep.
//!
//! RULE under test: once a channel the caller may read holds no message under a
//! `MessageId`, every later request that addresses the message by that id is the service's
//! one access refusal — the modelled `ForbiddenException`, HTTP 403, `Code` `Forbidden`,
//! `x-amzn-errortype` `ForbiddenException`, carrying the sentence every refusal of this
//! service carries — whatever took the message out of the channel, whoever asks, and
//! whichever operation addresses it; the channel's surviving messages are untouched by that
//! refusal and are still read, still listed and still edited by their sender.
//!
//! `smithy_query(query="operation", operation="GetChannelMessage")` is where the error list
//! comes from: `GetChannelMessage` is the only operation addressing a message that declares
//! `NotFoundException` (HTTP 404) at all, and this service keeps that error for the
//! sub-resources whose absence it DOES report (`DescribeChannelBan`,
//! `DescribeChannelModerator`) rather than for a message — so an id a readable channel will
//! not serve is answered as access on every one of them alike. The sibling suite
//! `absent_channel_message.rs` pins the same rule for an id nothing ever sent; this one pins
//! it for the two ways a message that WAS acknowledged ends up unservable.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and
//! the tables span what the rule generalises over: the reason the channel holds no such
//! message (an `AppInstanceAdmin`'s `DeleteChannelMessage`, a `NON_PERSISTENT` send, a
//! second delete of the same id), the message's `Type` (both `ChannelMessageType` values),
//! the channel's `Privacy` and `Mode`, the caller asking (the message's own author, the
//! creator-moderator, the administrator that deleted it, an outsider reading a PUBLIC
//! channel) and the operation that addresses the message.

use serde_json::{json, Value};

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s `@httpLabel`
// encoder rather than copying either.
use crate::channel_membership::{
    Emulator, Reply, APP_INSTANCE, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// An identity of [`APP_INSTANCE`] the cases record as an ADMINISTRATOR of it: the model's
/// documentation for `DeleteChannelMessage` reserves deleting a message to that role, so it
/// is the only bearer that can take a message out of a channel.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/ivan";

/// `GET /channels/{ChannelArn}/messages/{MessageId}` as `bearer`.
async fn get_message(emulator: &Emulator, bearer: &str, channel: &str, message_id: &str) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            None,
        )
        .await
}

/// `GET /channels/{ChannelArn}/messages/{MessageId}?scope=message-status`
/// (`GetChannelMessageStatus`) as `bearer`.
async fn get_status(emulator: &Emulator, bearer: &str, channel: &str, message_id: &str) -> Reply {
    emulator
        .call(
            bearer,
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

/// `DELETE /channels/{ChannelArn}/messages/{MessageId}` as `bearer`.
async fn delete_message(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    message_id: &str,
) -> Reply {
    emulator
        .call(
            bearer,
            "DELETE",
            &format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            None,
        )
        .await
}

/// `PUT /channels/{ChannelArn}/messages/{MessageId}` (`UpdateChannelMessage`) as `bearer`.
async fn update_message(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    message_id: &str,
    content: &str,
) -> Reply {
    emulator
        .call(
            bearer,
            "PUT",
            &format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            Some(&json!({ "Content": content })),
        )
        .await
}

/// Send one message as `bearer` and return the `MessageId` the send acknowledged — the id a
/// client holds afterwards, whether or not the service stored a message under it.
async fn send_message(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    token: &str,
    kind: &str,
    persistence: &str,
) -> String {
    // A `CONTROL` message carries a far smaller content ceiling than a `STANDARD` one, so
    // the body is short enough for both and the send under test is never refused for its
    // size (`smithy_query(query="operation", operation="SendChannelMessage")`: `Content`,
    // whose ceiling depends on `Type`).
    let content = match kind {
        "CONTROL" => "ctl".to_string(),
        _ => format!("content of {token}"),
    };
    let sent = emulator
        .call(
            bearer,
            "POST",
            &format!("/channels/{}/messages", encode(channel)),
            Some(&json!({
                "Content": content,
                "Type": kind,
                "Persistence": persistence,
                "ClientRequestToken": token,
            })),
        )
        .await;
    assert_eq!(
        sent.status, 201,
        "case {token:?}: SendChannelMessage must answer 201, got {} {:?}",
        sent.status, sent.body
    );
    assert_eq!(
        sent.body["Status"]["Value"].as_str(),
        Some("SENT"),
        "case {token:?}: the send must be acknowledged SENT, got {:?}",
        sent.body["Status"]
    );
    sent.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {token:?}: SendChannelMessage must return a MessageId"))
        .to_string()
}

/// Assert `reply` is the modelled 403 this service answers an id a readable channel will not
/// serve with: the error class, the `Code`, the `x-amzn-errortype` and the sentence all
/// together, so a right status with a wrong class cannot pass.
fn assert_access_refusal(case: &str, what: &str, reply: &Reply) {
    assert_eq!(
        (
            reply.status,
            reply.error_code(),
            reply.error_type.as_str(),
            reply.body["Code"].as_str().unwrap_or("<no Code>"),
            reply.error_message(),
        ),
        (
            403,
            "ForbiddenException",
            "ForbiddenException",
            "Forbidden",
            INSUFFICIENT_ACCESS,
        ),
        "case {case:?}: {what} must answer HTTP 403 ForbiddenException / Forbidden / \
         {INSUFFICIENT_ACCESS:?}, got {} {:?}",
        reply.status,
        reply.body
    );
}

/// The `MessageId`s a listing of `channel` reports, in the order it reports them.
async fn listed_ids(emulator: &Emulator, bearer: &str, channel: &str) -> Vec<String> {
    let listed = emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}/messages", encode(channel)),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "ListChannelMessages must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["ChannelMessages"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["MessageId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One channel a case reads a withdrawn message back from, with the ids it holds and the
/// ids it does not.
struct Seeded {
    /// The channel's ARN.
    arn: String,
    /// The id of the `STANDARD` message an administrator deleted.
    deleted_standard: String,
    /// The id of the `CONTROL` message an administrator deleted.
    deleted_control: String,
    /// The id a `NON_PERSISTENT` send acknowledged, which was never stored.
    unpersisted: String,
    /// The id of the message that is still in the channel.
    kept: String,
}

/// Build a channel with the messages above: [`MEMBER`] sends them all (so the author of a
/// withdrawn message is not the channel's creator and not the administrator), and `ADMIN`
/// deletes the two that are to be withdrawn.
async fn seed(emulator: &Emulator, label: &str, mode: &str, privacy: &str) -> Seeded {
    let arn = emulator.channel(label, label, mode, privacy).await;
    let joined = emulator.add_member(CREATOR, &arn, MEMBER, "DEFAULT").await;
    assert_eq!(
        joined.status, 201,
        "case {label:?}: seeding the author's membership must answer 201, got {} {:?}",
        joined.status, joined.body
    );

    let kept = send_message(
        emulator,
        MEMBER,
        &arn,
        &format!("{label}-kept"),
        "STANDARD",
        "PERSISTENT",
    )
    .await;
    let deleted_standard = send_message(
        emulator,
        MEMBER,
        &arn,
        &format!("{label}-standard"),
        "STANDARD",
        "PERSISTENT",
    )
    .await;
    let deleted_control = send_message(
        emulator,
        MEMBER,
        &arn,
        &format!("{label}-control"),
        "CONTROL",
        "PERSISTENT",
    )
    .await;
    let unpersisted = send_message(
        emulator,
        MEMBER,
        &arn,
        &format!("{label}-ephemeral"),
        "STANDARD",
        "NON_PERSISTENT",
    )
    .await;

    for doomed in [&deleted_standard, &deleted_control] {
        let deleted = delete_message(emulator, ADMIN, &arn, doomed).await;
        assert_eq!(
            deleted.status, 204,
            "case {label:?}: the administrator's DeleteChannelMessage must answer 204, got {} \
             {:?}",
            deleted.status, deleted.body
        );
    }

    Seeded {
        arn,
        deleted_standard,
        deleted_control,
        unpersisted,
        kept,
    }
}

/// An emulator whose [`ADMIN`] is a registered identity recorded as an administrator of
/// [`APP_INSTANCE`].
fn emulator_with_administrator() -> Emulator {
    let emulator = Emulator::new();
    emulator.publish_identity(ADMIN);
    emulator.record_administrator(APP_INSTANCE, ADMIN);
    emulator
}

/// RULE: a `MessageId` a readable channel holds no message for because the message was
/// deleted, or because the send that acknowledged the id asked for `NON_PERSISTENT`
/// storage, is refused with the service's one access refusal on `GetChannelMessage` —
/// whoever asks, whatever the message's `Type` was and whichever channel held it — while
/// the message the channel still holds is served to the same readers.
#[tokio::test]
async fn a_message_that_left_the_channel_is_refused_as_access_to_every_later_reader() {
    let emulator = emulator_with_administrator();

    // Two channels whose reader sets differ: a PUBLIC one every identity of the app instance
    // may read, and a PRIVATE one only its members may — so the refusal below is reached
    // after the channel was resolved FOR THIS CALLER, not instead of it.
    let public = seed(&emulator, "withdrawn-public", "UNRESTRICTED", "PUBLIC").await;
    let private = seed(&emulator, "withdrawn-private", "RESTRICTED", "PRIVATE").await;

    // Rows: every (reason the channel holds no such message) x (caller that may read the
    // channel) pair the two channels admit. The PRIVATE channel's readers are its members
    // only, so the outsider and the administrator ask about the PUBLIC one.
    let mut cases: Vec<(String, &str, &str, &str)> = Vec::new();
    for (where_label, seeded, readers) in [
        (
            "PUBLIC channel",
            &public,
            vec![
                ("its author", MEMBER),
                ("the creator-moderator", CREATOR),
                ("the administrator that deleted it", ADMIN),
                ("an outsider reading a PUBLIC channel", OUTSIDER),
            ],
        ),
        (
            "PRIVATE channel",
            &private,
            vec![("its author", MEMBER), ("the creator-moderator", CREATOR)],
        ),
    ] {
        for (why, message_id) in [
            ("a deleted STANDARD message", &seeded.deleted_standard),
            ("a deleted CONTROL message", &seeded.deleted_control),
            ("an id a NON_PERSISTENT send acknowledged", &seeded.unpersisted),
        ] {
            for (who, bearer) in &readers {
                cases.push((
                    format!("{where_label}: {why}, asked by {who}"),
                    seeded.arn.as_str(),
                    bearer,
                    message_id.as_str(),
                ));
            }
        }
    }
    assert_eq!(
        cases.len(),
        18,
        "the table must cover every reason x reader pair, got {} rows",
        cases.len()
    );

    for (case, channel, bearer, message_id) in &cases {
        let reply = get_message(&emulator, bearer, channel, message_id).await;
        assert_access_refusal(case, "GetChannelMessage", &reply);
    }

    // The counterpart that keeps the refusals honest: each channel still serves the message
    // it does hold, to the readers refused above, and lists exactly that one id.
    for (where_label, seeded, readers) in [
        ("PUBLIC channel", &public, vec![MEMBER, CREATOR, OUTSIDER]),
        ("PRIVATE channel", &private, vec![MEMBER, CREATOR]),
    ] {
        for bearer in readers {
            let served = get_message(&emulator, bearer, &seeded.arn, &seeded.kept).await;
            assert_eq!(
                served.status, 200,
                "case {where_label:?}: the message the channel holds must answer 200 for \
                 {bearer}, got {} {:?}",
                served.status, served.body
            );
            assert_eq!(
                served.body["ChannelMessage"]["MessageId"].as_str(),
                Some(seeded.kept.as_str()),
                "case {where_label:?}: the answer must carry the id asked for, body {:?}",
                served.body
            );
        }
        assert_eq!(
            listed_ids(&emulator, MEMBER, &seeded.arn).await,
            vec![seeded.kept.clone()],
            "case {where_label:?}: only the surviving message may be listed"
        );
        // The author still edits the message that survived: the withdrawals above took the
        // deleted ids out of the channel, nothing else.
        let edited = update_message(&emulator, MEMBER, &seeded.arn, &seeded.kept, "edited").await;
        assert_eq!(
            edited.status, 200,
            "case {where_label:?}: the surviving message must still be editable by its \
             sender, got {} {:?}",
            edited.status, edited.body
        );
    }
}

/// RULE: the refusal an unservable `MessageId` owes is the same on every operation that
/// REPORTS a message by id or rewrites one, including the ones whose model declares no
/// `NotFoundException` at all, and reading one changes nothing a later caller sees — while the
/// DELETION of such an id is served rather than refused, because the state it asks for already
/// holds.
#[tokio::test]
async fn every_operation_addressing_a_withdrawn_message_answers_the_same_refusal() {
    let emulator = emulator_with_administrator();
    let seeded = seed(&emulator, "withdrawn-ops", "UNRESTRICTED", "PUBLIC").await;

    // Each row addresses the message by `MessageId`; `GetChannelMessageStatus`,
    // `UpdateChannelMessage` and `RedactChannelMessage` declare no 404, and
    // `GetChannelMessage`'s own 404 is not the answer this condition owes.
    let withdrawn: Vec<(&str, String)> = vec![
        (
            "a deleted STANDARD message",
            seeded.deleted_standard.clone(),
        ),
        (
            "a deleted CONTROL message",
            seeded.deleted_control.clone(),
        ),
        (
            "an id a NON_PERSISTENT send acknowledged",
            seeded.unpersisted.clone(),
        ),
    ];
    for (case, message_id) in &withdrawn {
        for (what, reply) in [
            (
                "GetChannelMessage",
                get_message(&emulator, MEMBER, &seeded.arn, message_id).await,
            ),
            (
                "GetChannelMessageStatus",
                get_status(&emulator, MEMBER, &seeded.arn, message_id).await,
            ),
            (
                "UpdateChannelMessage",
                update_message(&emulator, MEMBER, &seeded.arn, message_id, "rewritten").await,
            ),
            (
                "RedactChannelMessage",
                emulator
                    .call(
                        MEMBER,
                        "POST",
                        &format!(
                            "/channels/{}/messages/{}?operation=redact",
                            encode(&seeded.arn),
                            encode(message_id)
                        ),
                        Some(&json!({})),
                    )
                    .await,
            ),
        ] {
            assert_access_refusal(case, what, &reply);
        }
        // The DELETION is the one address that is not a report: it asks for the channel to
        // hold no message under the id, which already holds, so the administrator's repeat is
        // answered with the modelled 204 and an empty body.
        let deleted_again = delete_message(&emulator, ADMIN, &seeded.arn, message_id).await;
        assert_eq!(
            (deleted_again.status, &deleted_again.body),
            (204, &Value::Null),
            "case {case:?}: DeleteChannelMessage, by the administrator, a second time must \
             answer 204 with an empty body, got {} {:?}",
            deleted_again.status,
            deleted_again.body
        );
    }

    // Those refusals are reports, not writes: the message the channel still holds is read,
    // its status is still served to its sender, and it is still the only id listed.
    let served = get_message(&emulator, MEMBER, &seeded.arn, &seeded.kept).await;
    assert_eq!(
        served.status, 200,
        "case {:?}: the surviving message must still answer 200, got {} {:?}",
        "after every refused address", served.status, served.body
    );
    let status = get_status(&emulator, MEMBER, &seeded.arn, &seeded.kept).await;
    assert_eq!(
        (status.status, status.body["Status"]["Value"].as_str()),
        (200, Some("SENT")),
        "case {:?}: the surviving message's status must still be served to its sender, got \
         {} {:?}",
        "after every refused address",
        status.status,
        status.body
    );
    assert_eq!(
        listed_ids(&emulator, MEMBER, &seeded.arn).await,
        vec![seeded.kept.clone()],
        "case {:?}: only the surviving message may be listed",
        "after every refused address"
    );

    // And the rule holds for a message withdrawn LAST: once the administrator deletes the
    // survivor too, its id is refused the same way and the channel lists nothing.
    let deleted = delete_message(&emulator, ADMIN, &seeded.arn, &seeded.kept).await;
    assert_eq!(
        deleted.status, 204,
        "case {:?}: DeleteChannelMessage must answer 204, got {} {:?}",
        "the last surviving message", deleted.status, deleted.body
    );
    let gone = get_message(&emulator, MEMBER, &seeded.arn, &seeded.kept).await;
    assert_access_refusal("the last surviving message", "GetChannelMessage", &gone);
    assert!(
        listed_ids(&emulator, MEMBER, &seeded.arn).await.is_empty(),
        "case {:?}: a channel whose every message was withdrawn must list none",
        "the last surviving message"
    );
}
