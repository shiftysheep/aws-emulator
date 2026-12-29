// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a `SendChannelMessage` `ClientRequestToken` stands for when the
//! channel does NOT keep the message the send accepted.
//!
//! The RULE pinned here: EVERY accepted send records what it answered under its
//! `@idempotencyToken`, whichever `Persistence` the request asked for — so a replay of that
//! token is answered with the `MessageId`, `Status` and `SubChannelId` the first send
//! answered with and accepts no second message, and the same token carrying a DIFFERENT
//! message is the modelled `ConflictException` (HTTP 409). `Persistence` decides only
//! whether the channel KEEPS the message, which is what the readers report; it decides
//! nothing about the token.
//!
//! Every case drives real HTTP through the production router and reads the channel's own
//! message listing back afterwards, so an answer that quietly accepted a second message, or
//! a refusal that kept one, cannot pass.
//!
//! The table spans both `ChannelMessagePersistenceType` values on the FIRST send and, on the
//! second, a replay beside a member that CHANGES value (the content, the message type, the
//! persistence itself) and one that APPEARS (metadata, a target) — because any of those
//! makes the second send a different request. The elastic case covers the other member a
//! send answers with, the `SubChannelId`.

use serde_json::{json, Value};

use crate::channel_membership::{Emulator, Reply, CREATOR, MEMBER, OUTSIDER};
use crate::channel_messaging::encode;
use crate::idempotency_token_requests::{assert_token_conflict, with_member};
use crate::sub_channels::{
    add_member as add_elastic_member, channel as elastic_channel, configuration,
    member as numbered_member,
};

/// One row of the table: the `Persistence` the FIRST send asks for, and what the SECOND send
/// does — replay the very same request (`None`), or change the member named.
#[derive(Debug)]
struct SendTokenCase {
    label: &'static str,
    persistence: &'static str,
    /// The member the second send differs in and the value it takes there, or `None` for an
    /// identical replay.
    change: Option<(&'static str, Value)>,
}

/// How many messages a channel keeps for one accepted send of `persistence` — the whole of
/// what `Persistence` decides.
fn kept_messages(persistence: &str) -> usize {
    usize::from(persistence == "PERSISTENT")
}

/// The messages `channel` holds for `CREATOR`, as `ListChannelMessages` reports them.
async fn listed_messages(emulator: &Emulator, channel: &str) -> Vec<Value> {
    let listed = emulator
        .call(
            CREATOR,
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
        .cloned()
        .unwrap_or_default()
}

/// Assert `reply` answers 201 with exactly what the first send answered.
fn assert_replayed(case: &str, first: &Reply, reply: &Reply) {
    assert_eq!(
        (
            reply.status,
            reply.body["MessageId"].as_str(),
            reply.body["Status"]["Value"].as_str(),
            reply.body["SubChannelId"].as_str(),
            reply.body["ChannelArn"].as_str(),
        ),
        (
            201,
            first.body["MessageId"].as_str(),
            first.body["Status"]["Value"].as_str(),
            first.body["SubChannelId"].as_str(),
            first.body["ChannelArn"].as_str(),
        ),
        "case {case:?}: a replay must answer with the first send's answer, got {} {:?}",
        reply.status,
        reply.body
    );
}

/// RULE: a send's `ClientRequestToken` is recorded by EVERY accepted send, so a replay of a
/// NON_PERSISTENT send answers with that send's own `MessageId` and `Status` rather than
/// minting a second one, and the same token carrying a different message is the modelled
/// conflict — exactly as it is for a PERSISTENT send, which the last rows contrast.
#[tokio::test]
async fn a_send_token_is_remembered_whatever_persistence_asks_for() {
    let cases = [
        SendTokenCase {
            label: "a non-persistent send replayed identically",
            persistence: "NON_PERSISTENT",
            change: None,
        },
        SendTokenCase {
            label: "a non-persistent send whose content changes",
            persistence: "NON_PERSISTENT",
            change: Some(("Content", json!("twice"))),
        },
        SendTokenCase {
            label: "a non-persistent send that asks to persist instead",
            persistence: "NON_PERSISTENT",
            change: Some(("Persistence", json!("PERSISTENT"))),
        },
        SendTokenCase {
            label: "a non-persistent send whose message type changes",
            persistence: "NON_PERSISTENT",
            change: Some(("Type", json!("CONTROL"))),
        },
        SendTokenCase {
            label: "a non-persistent send that gains metadata",
            persistence: "NON_PERSISTENT",
            change: Some(("Metadata", json!("{\"kind\":\"note\"}"))),
        },
        SendTokenCase {
            label: "a non-persistent send that gains a target",
            persistence: "NON_PERSISTENT",
            change: Some(("Target", json!([{ "MemberArn": OUTSIDER }]))),
        },
        SendTokenCase {
            label: "a persistent send replayed identically",
            persistence: "PERSISTENT",
            change: None,
        },
        SendTokenCase {
            label: "a persistent send whose content changes",
            persistence: "PERSISTENT",
            change: Some(("Content", json!("twice"))),
        },
        SendTokenCase {
            label: "a persistent send that asks not to persist",
            persistence: "PERSISTENT",
            change: Some(("Persistence", json!("NON_PERSISTENT"))),
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let channel = emulator
            .channel(
                case.label,
                &format!("send-token-chan-{index}"),
                "UNRESTRICTED",
                "PUBLIC",
            )
            .await;
        // A `Target` "must be a member of the channel", so the row that addresses one sends
        // it at a seeded member.
        for who in [MEMBER, OUTSIDER] {
            let added = emulator.add_member(CREATOR, &channel, who, "DEFAULT").await;
            assert_eq!(
                added.status, 201,
                "case {:?}: seeding member {who} must answer 201, got {} {:?}",
                case.label, added.status, added.body
            );
        }
        let messages_uri = format!("/channels/{}/messages", encode(&channel));
        let first_request = json!({
            "Content": "once",
            "Type": "STANDARD",
            "Persistence": case.persistence,
            "ClientRequestToken": format!("send-token-{index}"),
        });

        let sent = emulator
            .call(CREATOR, "POST", &messages_uri, Some(&first_request))
            .await;
        assert_eq!(
            sent.status, 201,
            "case {:?}: the first SendChannelMessage must answer 201, got {} {:?}",
            case.label, sent.status, sent.body
        );
        let first_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no MessageId, body {:?}", case.label, sent.body))
            .to_string();
        assert_eq!(
            sent.body["Status"]["Value"].as_str(),
            Some("SENT"),
            "case {:?}: a channel with no channel flow sends a message at once, got {:?}",
            case.label,
            sent.body["Status"]
        );
        let kept = listed_messages(&emulator, &channel).await;
        assert_eq!(
            kept.len(),
            kept_messages(case.persistence),
            "case {:?}: Persistence decides what the channel keeps, got {kept:?}",
            case.label
        );

        let second_request = match &case.change {
            Some((member, value)) => with_member(&first_request, member, Some(value)),
            None => first_request.clone(),
        };
        let second = emulator
            .call(CREATOR, "POST", &messages_uri, Some(&second_request))
            .await;
        if case.change.is_none() {
            assert_replayed(case.label, &sent, &second);
        } else {
            assert_token_conflict(case.label, &second);
            assert_ne!(
                second.body["MessageId"].as_str(),
                Some(first_id.as_str()),
                "case {:?}: a conflict reports no message at all, got {:?}",
                case.label,
                second.body
            );
        }

        // Neither answer accepted a second message: what the channel keeps after the second
        // send is what the FIRST send's `Persistence` asked for, unchanged.
        let after = listed_messages(&emulator, &channel).await;
        assert_eq!(
            after, kept,
            "case {:?}: the second send must leave the channel's messages exactly as the \
             first send left them",
            case.label
        );
        if let Some(stored) = after.first() {
            assert_eq!(
                (stored["Content"].as_str(), stored["MessageId"].as_str()),
                (Some("once"), Some(first_id.as_str())),
                "case {:?}: the kept message is the one the first send appended, got \
                 {stored:?}",
                case.label
            );
        }
    }
}

/// RULE: the same record carries the `SubChannelId` the first send answered with, so a
/// replay of a NON_PERSISTENT send to an ELASTIC channel answers with that sub-channel —
/// the member such a send answers beside its `MessageId` — rather than resolving the
/// placement afresh or minting a second message.
#[tokio::test]
async fn a_non_persistent_send_to_an_elastic_channel_replays_its_sub_channel() {
    let emulator = Emulator::new();
    // `MaximumSubChannels` 2 and `TargetMembershipsPerSubChannel` 2, inside the model's own
    // bounds (`smithy_query(query="shape", shape="ElasticChannelConfiguration")`), filled one
    // member past the first sub-channel's target so the channel really holds more than one.
    let channel = elastic_channel(
        &emulator,
        "elastic-non-persistent",
        "elastic-non-persistent-chan",
        "UNRESTRICTED",
        "PUBLIC",
        Some(configuration(2, 2)),
    )
    .await;
    let senders: Vec<String> = (0..3).map(numbered_member).collect();
    for who in &senders {
        let added = add_elastic_member(&emulator, CREATOR, &channel, who).await;
        assert_eq!(
            added.status, 201,
            "seeding member {who} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }

    let messages_uri = format!("/channels/{}/messages", encode(&channel));
    for (index, sender) in senders.iter().enumerate() {
        let case = format!("a non-persistent send by {sender}");
        let request = json!({
            "Content": "sent once",
            "Type": "STANDARD",
            "Persistence": "NON_PERSISTENT",
            "ClientRequestToken": format!("elastic-non-persistent-tok-{index}"),
        });
        let sent = emulator
            .call(sender, "POST", &messages_uri, Some(&request))
            .await;
        assert_eq!(
            sent.status, 201,
            "case {case:?}: the first SendChannelMessage must answer 201, got {} {:?}",
            sent.status, sent.body
        );
        let sub_channel = sent.body["SubChannelId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: an elastic send must answer with a SubChannelId, body {:?}",
                    sent.body
                )
            })
            .to_string();

        let replay = emulator
            .call(sender, "POST", &messages_uri, Some(&request))
            .await;
        assert_eq!(
            (
                replay.status,
                replay.body["MessageId"].as_str(),
                replay.body["SubChannelId"].as_str(),
                replay.body["Status"]["Value"].as_str(),
            ),
            (
                201,
                sent.body["MessageId"].as_str(),
                Some(sub_channel.as_str()),
                Some("SENT"),
            ),
            "case {case:?}: the replay must answer with the remembered message and its \
             sub-channel, got {} {:?}",
            replay.status,
            replay.body
        );

        // The same token carrying a different message is still the conflict on an elastic
        // channel, and still keeps nothing.
        let changed = with_member(&request, "Content", Some(&json!("sent twice")));
        let conflict = emulator
            .call(sender, "POST", &messages_uri, Some(&changed))
            .await;
        assert_token_conflict(&case, &conflict);

        let sub_channel_uri = format!(
            "/channels/{}/messages?sub-channel-id={sub_channel}",
            encode(&channel)
        );
        let listed = emulator.call(sender, "GET", &sub_channel_uri, None).await;
        assert_eq!(
            listed.body["ChannelMessages"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            0,
            "case {case:?}: a NON_PERSISTENT send keeps no message in its sub-channel, got \
             {:?}",
            listed.body
        );
    }
}
