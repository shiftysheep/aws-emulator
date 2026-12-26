// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHERE a channel's messages live.
//!
//! RULE under test: a channel created with an `ElasticChannelConfiguration` keeps its
//! messages in its SUB-CHANNELS rather than on the channel itself — the same fact the
//! service states when it refuses such a channel expiration settings keyed on its last
//! message — so a message operation on one is about a single sub-channel of it: the send
//! appends the message to the sub-channel its SENDER's own membership was placed in and
//! answers with that `SubChannelId`, the readers report the messages of the sub-channel the
//! caller belongs to and nothing of any other, the channel ITSELF holds no message and
//! therefore reports no `LastMessageTimestamp`, and a caller the channel placed in no
//! sub-channel at all — a moderator, whose sub-channel the model says the request names —
//! is refused with the modelled `BadRequestException` instead of being given channel-level
//! message state. A channel created WITHOUT that configuration has no sub-channels, so its
//! messages belong to the channel, which is what every row of the non-elastic side pins.
//!
//! Every case drives real HTTP through the production router — restJson1 on the wire both
//! ways — and every answer is computed from the one persisted channel store: the
//! `SubChannelId` a send reports is the placement `DescribeChannelMembership` reports for
//! that member, and the messages a listing pages are the ones the sends of that sub-channel
//! appended. The tables span what the rule generalises over: several
//! `ElasticChannelConfiguration` shapes (differing in `MaximumSubChannels` and
//! `TargetMembershipsPerSubChannel`, so the rosters below fill a different number of
//! sub-channels), every member of each channel as both sender and reader, and every
//! operation this slice serves over a channel's messages.

use serde_json::{json, Value};

// ONE bearer-aware harness and ONE percent-encoder per test binary, one statement of the
// sentence this service refuses an access it will not grant with, and the suites' shared
// `DescribeChannel` reader: the suites in this test target share them rather than copying
// any of them.
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR, INSUFFICIENT_ACCESS};
use crate::channel_messaging::encode;
use crate::channel_summary_visible_last_message::describe_channel;
use crate::sub_channels::{add_member, channel, configuration, member};

/// The `Message` a message operation on an ELASTIC channel is refused with when it addresses
/// no sub-channel of it: the counterpart of the sentence a `SubChannelId` on a channel that
/// is NOT elastic is refused with, and likewise fixed text that quotes neither the channel
/// nor the caller.
const ELASTIC_SUB_CHANNEL_REQUIRED: &str = "Elastic channel must specify SubChannelId.";

/// The `Channel.LastMessageTimestamp` `DescribeChannel` reports, `Value::Null` when the
/// channel reports none.
async fn described_last_message(emulator: &Emulator, bearer: &str, channel: &str) -> Value {
    let reply = describe_channel(emulator, bearer, channel).await;
    assert_eq!(
        reply.status, 200,
        "DescribeChannel must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["Channel"]["LastMessageTimestamp"].clone()
}

/// The `SubChannelId` `DescribeChannelMembership` reports for `who` — the placement the
/// channel made when the member was added, read back as [`CREATOR`].
async fn placement(emulator: &Emulator, channel: &str, who: &str) -> Option<String> {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!(
                "/channels/{}/memberships/{}",
                encode(channel),
                encode(who)
            ),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "DescribeChannelMembership must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMembership"]["SubChannelId"]
        .as_str()
        .map(str::to_string)
}

/// The `Content` of every message a listing paged, in the order it reported them.
fn listed_contents(reply: &Reply, case: &str) -> Vec<String> {
    assert_eq!(
        reply.status, 200,
        "case {case}: ListChannelMessages must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMessages"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: a listing must carry ChannelMessages, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|row| {
            row["Content"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a row must carry Content, got {row:?}"))
                .to_string()
        })
        .collect()
}

/// The `(MaximumSubChannels, TargetMembershipsPerSubChannel)` pairs the elastic tables span,
/// each inside the model's own bounds (`smithy_query(query="shape",
/// shape="ElasticChannelConfiguration")`: `MaximumSubChannels` min 2,
/// `TargetMembershipsPerSubChannel` min 2), beside the roster each is driven with — one
/// member past the first sub-channel's target, so every row really does fill more than one
/// sub-channel and no case can pass by reporting one sub-channel for every member.
fn elastic_rows() -> Vec<(usize, usize, usize)> {
    vec![(2, 2, 3), (3, 2, 5), (2, 3, 4)]
}

/// RULE: a send to an ELASTIC channel appends the message to the SUB-CHANNEL its sender's own
/// membership was placed in and answers with that `SubChannelId`, so the channel itself holds
/// no message and reports no `LastMessageTimestamp`, and each member reads back exactly the
/// messages of its OWN sub-channel. On a channel created without an
/// `ElasticChannelConfiguration` the message belongs to the channel: the send reports no
/// `SubChannelId` and the channel reports the instant it was sent at.
#[tokio::test]
async fn a_send_to_an_elastic_channel_is_kept_in_the_senders_sub_channel() {
    let emulator = Emulator::new();

    for (index, (maximum, target, members)) in elastic_rows().into_iter().enumerate() {
        let label = format!("{maximum} sub-channels of {target}, {members} members");
        let elastic = channel(
            &emulator,
            &format!("elastic-messages-{index}"),
            &format!("elastic-messages-{index}"),
            "UNRESTRICTED",
            "PUBLIC",
            Some(configuration(maximum, target)),
        )
        .await;

        // The roster, each member placed by the channel's own configuration. The placements
        // are read once the WHOLE roster is in: adding a member can balance earlier members
        // into a sub-channel the channel creates for it, so the placement that holds is the
        // one each membership reports with the roster complete.
        let mut roster: Vec<String> = Vec::new();
        for position in 0..members {
            let who = member(position);
            let added = add_member(&emulator, CREATOR, &elastic, &who).await;
            assert_eq!(
                added.status, 201,
                "case {label}: adding {who} must answer 201, got {} {:?}",
                added.status, added.body
            );
            roster.push(who);
        }
        let mut placements: Vec<(String, String)> = Vec::new();
        for who in roster {
            let placed = placement(&emulator, &elastic, &who)
                .await
                .unwrap_or_else(|| panic!("case {label}: {who} must be placed in a sub-channel"));
            placements.push((who, placed));
        }
        let distinct: std::collections::BTreeSet<&String> =
            placements.iter().map(|(_, placed)| placed).collect();
        assert!(
            distinct.len() > 1,
            "case {label}: the roster must fill more than one sub-channel, got {placements:?}"
        );

        // Each member sends one message, which the send must report against that member's own
        // sub-channel.
        let mut sent: Vec<(String, String, String, String)> = Vec::new();
        for (position, (who, placed)) in placements.iter().enumerate() {
            let content = format!("message from {position}");
            let reply = emulator
                .send(
                    who,
                    &elastic,
                    &content,
                    &format!("elastic-{index}-{position}"),
                )
                .await;
            assert_eq!(
                (reply.status, reply.body["SubChannelId"].as_str()),
                (201, Some(placed.as_str())),
                "case {label} / sender {position}: the send must answer 201 reporting the \
                 sender's own SubChannelId {placed:?}, got {} {:?}",
                reply.status,
                reply.body
            );
            let message_id = reply.body["MessageId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {label} / sender {position}: the send must return a MessageId")
                })
                .to_string();
            sent.push((who.clone(), placed.clone(), message_id, content));
        }

        // The CHANNEL itself gained no message, so it has no last-message instant at all —
        // the fact its expiry rule rests on.
        let channel_wide = described_last_message(&emulator, CREATOR, &elastic).await;
        assert_eq!(
            channel_wide,
            Value::Null,
            "case {label}: an elastic channel's messages belong to its sub-channels, so the \
             channel must report no LastMessageTimestamp, got {channel_wide:?}"
        );

        // Each member reads back exactly its own sub-channel's messages, and the listing says
        // which sub-channel it was over.
        for (position, (who, placed, _, _)) in sent.iter().enumerate() {
            let listed = emulator.list_messages(who, &elastic).await;
            assert_eq!(
                listed.body["SubChannelId"].as_str(),
                Some(placed.as_str()),
                "case {label} / reader {position}: the listing must report the sub-channel it \
                 was over, got {:?}",
                listed.body
            );
            let mut reported = listed_contents(&listed, &format!("{label} / reader {position}"));
            reported.sort_unstable();
            let mut expected: Vec<String> = sent
                .iter()
                .filter(|(_, sub_channel, _, _)| sub_channel == placed)
                .map(|(_, _, _, content)| content.clone())
                .collect();
            expected.sort_unstable();
            assert_eq!(
                reported, expected,
                "case {label} / reader {position}: a member reads back its own sub-channel's \
                 messages and no other, got {reported:?}"
            );

            // One message at a time: the ones of this member's sub-channel are readable and
            // carry it, and a message of another sub-channel is withheld exactly as one the
            // channel does not hold is.
            for (other, sub_channel, message_id, content) in &sent {
                let read = emulator.get_message(who, &elastic, message_id).await;
                if sub_channel == placed {
                    assert_eq!(
                        (
                            read.status,
                            read.body["ChannelMessage"]["Content"].as_str(),
                            read.body["ChannelMessage"]["SubChannelId"].as_str(),
                        ),
                        (200, Some(content.as_str()), Some(placed.as_str())),
                        "case {label} / reader {position}: a message of the caller's own \
                         sub-channel must read back with that SubChannelId, got {} {:?}",
                        read.status,
                        read.body
                    );
                } else {
                    assert_eq!(
                        (read.status, read.error_message()),
                        (403, INSUFFICIENT_ACCESS),
                        "case {label} / reader {position}: {other}'s message in sub-channel \
                         {sub_channel:?} must be withheld from a member of {placed:?}, got {} \
                         {:?}",
                        read.status,
                        read.body
                    );
                }
            }
        }
    }

    // RULE's other side: a channel created with NO `ElasticChannelConfiguration` has no
    // sub-channels, so its messages belong to the channel itself.
    let standard = channel(
        &emulator,
        "standard-messages",
        "standard-messages",
        "UNRESTRICTED",
        "PUBLIC",
        None,
    )
    .await;
    let who = member(0);
    let added = add_member(&emulator, CREATOR, &standard, &who).await;
    assert_eq!(
        added.status, 201,
        "case a non-elastic channel: adding {who} must answer 201, got {} {:?}",
        added.status, added.body
    );
    assert_eq!(
        placement(&emulator, &standard, &who).await,
        None,
        "case a non-elastic channel: a membership of it is placed in no sub-channel"
    );
    let reply = emulator
        .send(&who, &standard, "channel level", "standard-message")
        .await;
    assert_eq!(
        (reply.status, reply.body["SubChannelId"].as_str()),
        (201, None),
        "case a non-elastic channel: the send must answer 201 and report no SubChannelId, got \
         {} {:?}",
        reply.status,
        reply.body
    );
    let message_id = reply.body["MessageId"]
        .as_str()
        .expect("the send must return a MessageId")
        .to_string();
    let read = emulator.get_message(&who, &standard, &message_id).await;
    assert_eq!(
        (
            read.status,
            read.body["ChannelMessage"]["Content"].as_str(),
            read.body["ChannelMessage"]["SubChannelId"].as_str(),
        ),
        (200, Some("channel level"), None),
        "case a non-elastic channel: the message reads back from the channel itself with no \
         SubChannelId, got {} {:?}",
        read.status,
        read.body
    );
    let sent_at = read.body["ChannelMessage"]["CreatedTimestamp"].clone();
    assert_eq!(
        described_last_message(&emulator, CREATOR, &standard).await,
        sent_at,
        "case a non-elastic channel: the channel reports the instant its own last message was \
         sent at"
    );
    let listed = emulator.list_messages(&who, &standard).await;
    assert_eq!(
        (
            listed.body["SubChannelId"].as_str(),
            listed_contents(&listed, "a non-elastic channel"),
        ),
        (None, vec!["channel level".to_string()]),
        "case a non-elastic channel: the listing is over the channel itself, got {:?}",
        listed.body
    );
}

/// Every request this slice serves over a channel's messages that a channel MEMBER makes and
/// that names no `SubChannelId`, addressed to `channel` and to the message `message_id`
/// names: the operation's name, HTTP method, URI and body, with every member bound exactly as
/// the model binds it.
///
/// The one message operation made by NO member of the channel — the channel flow processor's
/// `ChannelFlowCallback`, which carries no `x-amz-chime-bearer` — obeys the same rule from the
/// same place and is pinned in `elastic_channel_flow_callback.rs`, the suite whose whole
/// subject it is.
fn message_requests(
    channel: &str,
    message_id: &str,
    token: &str,
) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        (
            "SendChannelMessage",
            "POST",
            format!("/channels/{}/messages", encode(channel)),
            Some(json!({
                "Content": "from a caller in no sub-channel",
                "Type": "STANDARD",
                "Persistence": "PERSISTENT",
                "ClientRequestToken": format!("unplaced-{token}"),
            })),
        ),
        (
            "ListChannelMessages",
            "GET",
            format!("/channels/{}/messages", encode(channel)),
            None,
        ),
        (
            "GetChannelMessage",
            "GET",
            format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            None,
        ),
        (
            "GetChannelMessageStatus",
            "GET",
            format!(
                "/channels/{}/messages/{}?scope=message-status",
                encode(channel),
                encode(message_id)
            ),
            None,
        ),
        (
            "UpdateChannelMessage",
            "PUT",
            format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            Some(json!({ "Content": "edited" })),
        ),
        (
            "RedactChannelMessage",
            "POST",
            format!(
                "/channels/{}/messages/{}?operation=redact",
                encode(channel),
                encode(message_id)
            ),
            None,
        ),
        (
            "DeleteChannelMessage",
            "DELETE",
            format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            None,
        ),
    ]
}

/// RULE: an elastic channel's messages belong to its sub-channels, so a message operation on
/// one that addresses no sub-channel of it — a request that names none, made by a caller the
/// channel placed in none — is refused with the modelled `BadRequestException` (HTTP 400,
/// `Code` `BadRequest`) carrying the fixed sentence [`ELASTIC_SUB_CHANNEL_REQUIRED`], and
/// changes nothing: it is never answered with channel-level message state. The same requests
/// on a channel created without an `ElasticChannelConfiguration` are served, because its
/// messages belong to the channel itself.
///
/// The rows span every operation this slice serves over a channel's messages and the elastic
/// configurations of [`elastic_rows`], and the unplaced caller is the channel's CREATOR,
/// which moderates it — the one role the service places in no sub-channel.
#[tokio::test]
async fn a_message_operation_addressing_no_sub_channel_of_an_elastic_channel_is_refused() {
    let emulator = Emulator::new();

    for (index, (maximum, target, _)) in elastic_rows().into_iter().enumerate() {
        let label = format!("{maximum} sub-channels of {target}");
        let elastic = channel(
            &emulator,
            &format!("elastic-unplaced-{index}"),
            &format!("elastic-unplaced-{index}"),
            "UNRESTRICTED",
            "PUBLIC",
            Some(configuration(maximum, target)),
        )
        .await;
        let who = member(0);
        let added = add_member(&emulator, CREATOR, &elastic, &who).await;
        assert_eq!(
            added.status, 201,
            "case {label}: adding {who} must answer 201, got {} {:?}",
            added.status, added.body
        );
        let placed = placement(&emulator, &elastic, &who)
            .await
            .unwrap_or_else(|| panic!("case {label}: {who} must be placed in a sub-channel"));
        // The creator MODERATES the channel, so the service placed it in no sub-channel: it is
        // the caller every row below drives.
        assert_eq!(
            placement(&emulator, &elastic, CREATOR).await,
            None,
            "case {label}: a moderator of an elastic channel is placed in no sub-channel"
        );
        let seeded = emulator
            .send(
                &who,
                &elastic,
                "the member's own message",
                &format!("unplaced-seed-{index}"),
            )
            .await;
        assert_eq!(
            seeded.status, 201,
            "case {label}: the member's send must answer 201, got {} {:?}",
            seeded.status, seeded.body
        );
        let message_id = seeded.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label}: the send must return a MessageId"))
            .to_string();

        for (operation, method, uri, body) in
            message_requests(&elastic, &message_id, &format!("{index}"))
        {
            let reply = emulator.call(CREATOR, method, &uri, body.as_ref()).await;
            assert_eq!(
                (
                    reply.status,
                    reply.error_code(),
                    reply.body["Code"].as_str().unwrap_or("<no Code>"),
                    reply.error_message(),
                ),
                (
                    400,
                    "BadRequestException",
                    "BadRequest",
                    ELASTIC_SUB_CHANNEL_REQUIRED,
                ),
                "case {label} / {operation}: a caller the elastic channel placed in no \
                 sub-channel must be refused HTTP 400 BadRequestException / BadRequest \
                 {ELASTIC_SUB_CHANNEL_REQUIRED:?}, got {} {:?}",
                reply.status,
                reply.body
            );
            assert!(
                !reply.error_message().contains(elastic.as_str())
                    && !reply.error_message().contains(CREATOR),
                "case {label} / {operation}: the sentence is fixed text, so neither the \
                 channel nor the caller may appear in it, got {:?}",
                reply.error_message()
            );
        }

        // None of the refused requests changed anything: the member's message is still there,
        // unredacted and with the content it was sent with, in the sub-channel it was sent to,
        // and the channel itself still reports no last-message instant.
        let read = emulator.get_message(&who, &elastic, &message_id).await;
        assert_eq!(
            (
                read.status,
                read.body["ChannelMessage"]["Content"].as_str(),
                read.body["ChannelMessage"]["Redacted"].as_bool(),
                read.body["ChannelMessage"]["SubChannelId"].as_str(),
            ),
            (
                200,
                Some("the member's own message"),
                Some(false),
                Some(placed.as_str()),
            ),
            "case {label}: the refused requests must leave the message as it was, got {} {:?}",
            read.status,
            read.body
        );
        let channel_wide = described_last_message(&emulator, CREATOR, &elastic).await;
        assert_eq!(
            channel_wide,
            Value::Null,
            "case {label}: the refused requests must not give the channel a last-message \
             instant, got {channel_wide:?}"
        );
    }

    // RULE's other side: the same requests on a channel with no `ElasticChannelConfiguration`
    // are about the channel's own messages, so the creator — a member and a moderator of it —
    // is served rather than refused. The one row the model reserves to an app-instance
    // ADMINISTRATOR (`DeleteChannelMessage`) needs that promotion, which Chime SDK Identity
    // writes into the family's shared directory.
    emulator.record_administrator(APP_INSTANCE, CREATOR);
    let standard = channel(
        &emulator,
        "standard-unplaced",
        "standard-unplaced",
        "UNRESTRICTED",
        "PUBLIC",
        None,
    )
    .await;
    let seeded = emulator
        .send(
            CREATOR,
            &standard,
            "the creator's own message",
            "standard-unplaced-seed",
        )
        .await;
    assert_eq!(
        seeded.status, 201,
        "case a non-elastic channel: the creator's send must answer 201, got {} {:?}",
        seeded.status, seeded.body
    );
    let message_id = seeded.body["MessageId"]
        .as_str()
        .expect("the send must return a MessageId")
        .to_string();
    for (operation, method, uri, body) in message_requests(&standard, &message_id, "standard") {
        let reply = emulator.call(CREATOR, method, &uri, body.as_ref()).await;
        assert_ne!(
            reply.error_message(),
            ELASTIC_SUB_CHANNEL_REQUIRED,
            "case a non-elastic channel / {operation}: a channel that has no sub-channels must \
             never be answered the elastic refusal, got {} {:?}",
            reply.status,
            reply.body
        );
        assert!(
            (200..300).contains(&reply.status),
            "case a non-elastic channel / {operation}: the request is about the channel's own \
             messages, so it must be served, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}

/// RULE: a channel SUMMARY reports the instant of the last persistent message VISIBLE TO ITS
/// CALLER, and on an elastic channel the messages a caller can see are its own sub-channel's
/// — so `ListChannels` reports a member of a sub-channel the instant that sub-channel's last
/// message was sent, and reports nothing for a caller the channel placed in no sub-channel at
/// all, while `DescribeChannel`'s channel-wide member stays empty for both.
#[tokio::test]
async fn a_channel_summary_reports_the_callers_own_sub_channels_last_message() {
    let emulator = Emulator::new();
    let elastic = channel(
        &emulator,
        "elastic-summary",
        "elastic-summary",
        "UNRESTRICTED",
        "PUBLIC",
        Some(configuration(2, 2)),
    )
    .await;

    // Three members over sub-channels of two: the first two share one sub-channel, the third
    // opens the next, so each sub-channel's own last message differs.
    let mut sent: Vec<(String, String, Value)> = Vec::new();
    for position in 0..3usize {
        let who = member(position);
        let added = add_member(&emulator, CREATOR, &elastic, &who).await;
        assert_eq!(
            added.status, 201,
            "adding {who} must answer 201, got {} {:?}",
            added.status, added.body
        );
        let placed = placement(&emulator, &elastic, &who)
            .await
            .unwrap_or_else(|| panic!("{who} must be placed in a sub-channel"));
        let reply = emulator
            .send(
                &who,
                &elastic,
                &format!("summary message {position}"),
                &format!("summary-{position}"),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "the send by {who} must answer 201, got {} {:?}",
            reply.status, reply.body
        );
        let message_id = reply.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("the send by {who} must return a MessageId"))
            .to_string();
        let read = emulator.get_message(&who, &elastic, &message_id).await;
        assert_eq!(
            read.status, 200,
            "reading back {who}'s message must answer 200, got {} {:?}",
            read.status, read.body
        );
        sent.push((
            who,
            placed,
            read.body["ChannelMessage"]["CreatedTimestamp"].clone(),
        ));
    }

    for (who, placed, _) in &sent {
        // The newest instant of this member's own sub-channel, which is what its summary owes.
        let expected = sent
            .iter()
            .filter(|(_, sub_channel, _)| sub_channel == placed)
            .map(|(_, _, instant)| instant.clone())
            .next_back()
            .expect("the sub-channel holds at least this member's own message");
        assert_eq!(
            summarised_last_message(&emulator, who, &elastic).await,
            expected,
            "case {who}: the summary must report the last message of the caller's own \
             sub-channel {placed:?}"
        );
    }

    // A caller the channel placed in no sub-channel sees none of its messages, so its summary
    // reports no instant at all — and neither does the channel-wide member, for anybody.
    assert_eq!(
        summarised_last_message(&emulator, CREATOR, &elastic).await,
        Value::Null,
        "the creator moderates the channel and is placed in no sub-channel, so its summary \
         reports no LastMessageTimestamp"
    );
    let channel_wide = described_last_message(&emulator, CREATOR, &elastic).await;
    assert_eq!(
        channel_wide,
        Value::Null,
        "an elastic channel keeps its messages in its sub-channels, so the channel itself \
         reports no LastMessageTimestamp, got {channel_wide:?}"
    );
}

/// The `LastMessageTimestamp` `ListChannels` reports `channel`'s summary with, read as
/// `bearer`, and `Value::Null` when the summary carries none.
async fn summarised_last_message(emulator: &Emulator, bearer: &str, channel: &str) -> Value {
    let reply = emulator
        .call(
            bearer,
            "GET",
            &format!(
                "/channels?app-instance-arn={}&max-results=50",
                encode(APP_INSTANCE)
            ),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "ListChannels must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["Channels"]
        .as_array()
        .unwrap_or_else(|| panic!("ListChannels must carry Channels, got {:?}", reply.body))
        .iter()
        .find(|summary| summary["ChannelArn"].as_str() == Some(channel))
        .unwrap_or_else(|| panic!("ListChannels must report {channel}, got {:?}", reply.body))
        ["LastMessageTimestamp"]
        .clone()
}
