// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a REPEATED redaction of a channel message leaves behind.
//!
//! RULE under test: a redaction DESTROYS the `Content`, `Metadata` and `MessageAttributes` a
//! message carried and marks it redacted — "Redacts message content and metadata. The message
//! exists in the back end, but the action returns null content, and the state shows as
//! redacted" (`smithy_query(query="doc", shape="RedactChannelMessage")`) — and nothing puts
//! any of the three back, so a message already redacted has nothing left for a later
//! redaction to remove: that call writes no member of either message projection and is
//! therefore not an update of the message at all. `LastUpdatedTimestamp` is the instant of
//! the last accepted write to a reported member
//! (`smithy_query(query="doc", shape="ChannelMessage", member="LastUpdatedTimestamp")`), so a
//! second, third or later redaction is answered 200 and leaves every member a reader sees —
//! that stamp included — exactly where the FIRST redaction left it.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and the
//! rows span what the rule generalises over: what the message CARRIED when it was redacted
//! (content alone; content with `Metadata`, `ContentType` and `MessageAttributes`; a message
//! addressed with a `Target`), its `Type`, who holds the authority to redact it (its sender,
//! the channel's moderator, an administrator of the channel's app instance) and how many
//! redactions follow the first one.
//!
//! No case waits for a clock: the stored message's own stamp is placed at a fixed past instant
//! before each redaction (nothing in the API writes it), which is the store the service would
//! hold had the message last been updated then — so the FIRST redaction, which really does
//! remove what the message carried, moves the stamp off that instant, and every later one
//! leaves it exactly there.

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::ComAmazonawsChimesdkmessagingChimemessagingserviceState;

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s `@httpLabel`
// encoder rather than copying either.
use crate::channel_membership::{Emulator, APP_INSTANCE, CREATOR, MEMBER, OUTSIDER};

/// The fixed instant each row's message is made to report as its last update before the
/// redaction under test, in epoch milliseconds — far enough in the past that an accepted
/// write, which stamps the message with the instant it ran at, cannot land on it.
const SEEDED_LAST_UPDATE_MILLIS: i64 = 1_700_000_000_000;
/// The same instant as the restJson1 wire carries it: epoch SECONDS.
const SEEDED_LAST_UPDATE_SECONDS: f64 = 1_700_000_000.0;
/// How close two wire instants may be and still count as the same one: the wire carries epoch
/// seconds with millisecond resolution, so half a millisecond is below anything the stamp can
/// distinguish.
const SAME_INSTANT_TOLERANCE: f64 = 0.000_5;

/// One row: the message a case sends, the identity that redacts it and how many redactions
/// follow the first.
#[derive(Clone, Copy, Debug)]
struct Case {
    label: &'static str,
    /// The message `Type`, from the modelled `ChannelMessageType` catalog
    /// (`smithy_query(query="shape", shape="ChannelMessageType")`).
    message_type: &'static str,
    content: &'static str,
    /// `Metadata`, which only a `STANDARD` message carries.
    metadata: Option<&'static str>,
    content_type: Option<&'static str>,
    /// Whether the send carries `MessageAttributes`.
    attributes: bool,
    /// The identity the message is addressed at with a `Target`, and `None` for one addressed
    /// at the channel.
    target: Option<&'static str>,
    sender: &'static str,
    /// The `x-amz-chime-bearer` every redaction of the row is made as.
    redactor: &'static str,
    /// Whether the redactor's authority is administering the channel's app instance rather
    /// than a role the channel holds for it.
    redactor_administers: bool,
    /// How many further redactions follow the first one.
    repeats: usize,
}

/// `POST /channels/{ChannelArn}/messages` carrying exactly the members the row names.
async fn send(emulator: &Emulator, case: &Case, channel: &str, token: &str) -> String {
    let mut request = json!({
        "Content": case.content,
        "Type": case.message_type,
        "Persistence": "PERSISTENT",
        "ClientRequestToken": token,
    });
    let body = request.as_object_mut().expect("the request is an object");
    if let Some(metadata) = case.metadata {
        body.insert("Metadata".to_string(), json!(metadata));
    }
    if let Some(content_type) = case.content_type {
        body.insert("ContentType".to_string(), json!(content_type));
    }
    if case.attributes {
        body.insert(
            "MessageAttributes".to_string(),
            json!({ "topic": { "StringValues": ["ops"] } }),
        );
    }
    if let Some(member_arn) = case.target {
        body.insert("Target".to_string(), json!([{ "MemberArn": member_arn }]));
    }
    let reply = emulator
        .call(
            case.sender,
            "POST",
            &format!("/channels/{}/messages", crate::channel_messaging::encode(channel)),
            Some(&request),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {:?}: SendChannelMessage must answer 201, got {} {:?}",
        case.label, reply.status, reply.body
    );
    reply.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: SendChannelMessage must return a MessageId", case.label))
        .to_string()
}

/// Place the stored message's own last-update instant at [`SEEDED_LAST_UPDATE_MILLIS`] — the
/// store the service would hold had the message last been updated then.
///
/// No operation of the API writes that stamp directly, and a test must not wait for a clock,
/// so this is what lets a case tell a redaction that stamped the message from one that did
/// not.
fn seed_last_update(emulator: &Emulator, case: &str, channel: &str, message_id: &str) {
    let store = emulator
        .engine()
        .state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>();
    let mut store = store.lock();
    let record = store
        .channels
        .get_mut(channel)
        .unwrap_or_else(|| panic!("case {case:?}: the channel under test must be stored"));
    let message = record
        .messages
        .iter_mut()
        .find(|message| message.message_id == message_id)
        .unwrap_or_else(|| panic!("case {case:?}: the message under test must be stored"));
    message.last_updated_millis = SEEDED_LAST_UPDATE_MILLIS;
}

/// The `ChannelMessage` `GetChannelMessage` reports, read as the channel's creator.
async fn read_message(emulator: &Emulator, case: &str, channel: &str, message_id: &str) -> Value {
    let reply = emulator.get_message(CREATOR, channel, message_id).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: GetChannelMessage must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMessage"].clone()
}

/// The `ChannelMessageSummary` `ListChannelMessages` reports for `message_id`.
async fn listed_summary(
    emulator: &Emulator,
    case: &str,
    channel: &str,
    message_id: &str,
) -> Value {
    let reply = emulator.list_messages(CREATOR, channel).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannelMessages must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMessages"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: ListChannelMessages must return ChannelMessages, got {:?}",
                reply.body
            )
        })
        .iter()
        .find(|summary| summary["MessageId"].as_str() == Some(message_id))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the redacted message must still be listed, got {:?}",
                reply.body["ChannelMessages"]
            )
        })
        .clone()
}

/// The `LastUpdatedTimestamp` of a reported message, as the wire carries it.
fn last_updated(case: &str, message: &Value) -> f64 {
    message["LastUpdatedTimestamp"].as_f64().unwrap_or_else(|| {
        panic!(
            "case {case:?}: LastUpdatedTimestamp must be a number, got {:?}",
            message["LastUpdatedTimestamp"]
        )
    })
}

/// Whether a reported message carries `member` at all — a redaction's three destroyed members
/// are reported by neither projection.
fn carries(message: &Value, member: &str) -> bool {
    message.get(member).is_some_and(|value| !value.is_null())
}

/// RULE: a redaction removes what a message carried; a message already redacted has nothing
/// left to remove, so every later redaction is accepted and changes nothing a reader sees —
/// `LastUpdatedTimestamp` included.
#[tokio::test]
async fn a_repeated_redaction_leaves_the_message_exactly_as_the_first_one_left_it() {
    let cases = [
        Case {
            label: "content alone, redacted again by its sender",
            message_type: "STANDARD",
            content: "hello",
            metadata: None,
            content_type: None,
            attributes: false,
            target: None,
            sender: CREATOR,
            redactor: CREATOR,
            redactor_administers: false,
            repeats: 1,
        },
        Case {
            label: "content, Metadata, ContentType and MessageAttributes, redacted twice more",
            message_type: "STANDARD",
            content: "quarterly numbers",
            metadata: Some("{\"topic\":\"ops\"}"),
            content_type: Some("text/plain"),
            attributes: true,
            target: None,
            sender: CREATOR,
            redactor: CREATOR,
            redactor_administers: false,
            repeats: 2,
        },
        Case {
            label: "a member's message redacted again by the channel's moderator",
            message_type: "STANDARD",
            content: "said too much",
            metadata: Some("{\"topic\":\"chat\"}"),
            content_type: None,
            attributes: true,
            target: None,
            sender: MEMBER,
            redactor: CREATOR,
            redactor_administers: false,
            repeats: 1,
        },
        Case {
            label: "a targeted message redacted again by its sender",
            message_type: "STANDARD",
            content: "for you alone",
            metadata: None,
            content_type: None,
            attributes: false,
            target: Some(MEMBER),
            sender: CREATOR,
            redactor: CREATOR,
            redactor_administers: false,
            repeats: 1,
        },
        Case {
            label: "redacted again by an administrator of the channel's app instance",
            message_type: "STANDARD",
            content: "under review",
            metadata: None,
            content_type: None,
            attributes: true,
            target: None,
            sender: MEMBER,
            redactor: OUTSIDER,
            redactor_administers: true,
            repeats: 1,
        },
        Case {
            label: "a CONTROL message redacted again by its sender",
            // A CONTROL message is a tiny signalling payload and carries no Metadata, so this
            // row sends none.
            message_type: "CONTROL",
            content: "ping",
            metadata: None,
            content_type: None,
            attributes: false,
            target: None,
            sender: CREATOR,
            redactor: CREATOR,
            redactor_administers: false,
            repeats: 3,
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let channel = emulator
            .channel(
                &format!("redacted-{index}"),
                &format!("channel-token-{index}"),
                "RESTRICTED",
                "PRIVATE",
            )
            .await;
        // Every row's sender and target belong to the channel; the administrator row's
        // redactor deliberately does not, because administering the app instance is the
        // authority it redacts with.
        let added = emulator
            .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "case {:?}: the membership the row starts from must be accepted, got {} {:?}",
            case.label, added.status, added.body
        );
        if case.redactor_administers {
            emulator.record_administrator(APP_INSTANCE, case.redactor);
        }
        let message_id = send(&emulator, case, &channel, &format!("message-token-{index}")).await;

        // The FIRST redaction really does remove what the message carried, so it is an update
        // of the message: from the seeded past instant the stamp must move.
        seed_last_update(&emulator, case.label, &channel, &message_id);
        let first = emulator
            .redact(case.redactor, &channel, &message_id)
            .await;
        assert_eq!(
            first.status, 200,
            "case {:?}: the first RedactChannelMessage must answer 200, got {} {:?}",
            case.label, first.status, first.body
        );
        let after_first = read_message(&emulator, case.label, &channel, &message_id).await;
        assert_eq!(
            after_first["Redacted"].as_bool(),
            Some(true),
            "case {:?}: the redacted message must report Redacted true, got {:?}",
            case.label,
            after_first["Redacted"]
        );
        for member in ["Content", "Metadata", "MessageAttributes"] {
            assert!(
                !carries(&after_first, member),
                "case {:?}: a redaction must leave no {member}, got {:?}",
                case.label,
                after_first.get(member)
            );
        }
        let stamped = last_updated(case.label, &after_first);
        assert!(
            stamped > SEEDED_LAST_UPDATE_SECONDS,
            "case {:?}: the first redaction must stamp the message past the seeded \
             {SEEDED_LAST_UPDATE_SECONDS}, got {stamped}",
            case.label
        );

        // From here the message reports the seeded instant as its last update again, so what
        // the REPEATED redactions do to it is the only thing that can move it.
        seed_last_update(&emulator, case.label, &channel, &message_id);
        let before_repeat = read_message(&emulator, case.label, &channel, &message_id).await;
        let seeded = last_updated(case.label, &before_repeat);
        assert!(
            (seeded - SEEDED_LAST_UPDATE_SECONDS).abs() < SAME_INSTANT_TOLERANCE,
            "case {:?}: the seeded message must report {SEEDED_LAST_UPDATE_SECONDS} as its \
             last update, got {seeded}",
            case.label
        );
        for repeat in 1..=case.repeats {
            let again = emulator
                .redact(case.redactor, &channel, &message_id)
                .await;
            assert_eq!(
                again.status, 200,
                "case {:?}: redaction {repeat} of an already redacted message must answer 200, \
                 got {} {:?}",
                case.label, again.status, again.body
            );
            assert_eq!(
                again.body["MessageId"].as_str(),
                Some(message_id.as_str()),
                "case {:?}: redaction {repeat} must echo the MessageId, got {:?}",
                case.label,
                again.body["MessageId"]
            );
            assert_eq!(
                again.body["ChannelArn"].as_str(),
                Some(channel.as_str()),
                "case {:?}: redaction {repeat} must echo the ChannelArn, got {:?}",
                case.label,
                again.body["ChannelArn"]
            );
        }

        // Nothing the repeated redactions removed, so nothing either reader reports changed.
        let after_repeat = read_message(&emulator, case.label, &channel, &message_id).await;
        assert_eq!(
            after_repeat, before_repeat,
            "case {:?}: repeated redactions must leave the reported message untouched, \
             expected {before_repeat:?}, got {after_repeat:?}",
            case.label
        );
        let repeated_stamp = last_updated(case.label, &after_repeat);
        assert!(
            (repeated_stamp - seeded).abs() < SAME_INSTANT_TOLERANCE,
            "case {:?}: a redaction that removes nothing must leave the last update at \
             {seeded}, got {repeated_stamp}",
            case.label
        );
        let summary = listed_summary(&emulator, case.label, &channel, &message_id).await;
        let listed_stamp = last_updated(case.label, &summary);
        assert!(
            (listed_stamp - seeded).abs() < SAME_INSTANT_TOLERANCE,
            "case {:?}: ListChannelMessages must report the same last update {seeded}, got \
             {listed_stamp}",
            case.label
        );
    }
}
