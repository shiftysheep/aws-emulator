// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the AUDIENCE of a message sent with a `Target`.
//!
//! RULE under test: a message a channel holds for named targets is addressed at those
//! identities and at its sender alone — "Only the target and the sender can view targeted
//! messages. Only users who can see targeted messages can take actions on them. However,
//! administrators can delete targeted messages that they can't see.", the sentence the model
//! carries on `Target` both where a send supplies it
//! (`smithy_query(query="doc", shape="SendChannelMessageRequest", member="Target")`) and
//! where a reader is answered with it
//! (`smithy_query(query="doc", shape="ChannelMessage", member="Target")`). So for every
//! other caller of the channel such a message is not there at all: it is absent from
//! `ListChannelMessages`, `GetChannelMessage` refuses it with the one answer this service
//! gives for a `MessageId` it shows nothing for, and an action on it
//! (`RedactChannelMessage`) is refused the same way — while the message DELETE the model
//! reserves to an app-instance administrator still takes a message that administrator
//! cannot see.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and
//! the tables span what the rule generalises over: the kind of identity the `Target` names
//! (an `AppInstanceUser`, an `AppInstanceBot`, the sender itself), the role the VIEWER holds
//! on the channel (the sender, the target, the creator-moderator, another member, an outsider
//! reading a PUBLIC channel), the role the SENDER holds on it, the message `Type`, the
//! channel's privacy, and the untargeted control that every one of those viewers does see.

use serde_json::{json, Value};

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s `@httpLabel`
// encoder rather than copying either.
use crate::channel_membership::{
    Emulator, Reply, APP_INSTANCE, BOT, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// `POST /channels/{ChannelArn}/messages` as `sender`, carrying the `Target` the case names
/// — and none at all when it names none, which is the untargeted control.
///
/// `pub(crate)` because the sibling suite that pins the audience of a message a channel flow
/// has not SENT addresses its sends through this ONE send rather than copying it.
pub(crate) async fn send(
    emulator: &Emulator,
    sender: &str,
    channel: &str,
    content: &str,
    token: &str,
    target: Option<&str>,
) -> Reply {
    send_typed(
        emulator, sender, channel, "STANDARD", content, token, target,
    )
    .await
}

/// [`send`] for a case that spans the message `Type` too: the audience the model states on
/// `Target` names no type, so a `CONTROL` message is addressed exactly as a `STANDARD` one is
/// (`smithy_query(query="shape", shape="ChannelMessageType")` is where the two values come
/// from).
async fn send_typed(
    emulator: &Emulator,
    sender: &str,
    channel: &str,
    message_type: &str,
    content: &str,
    token: &str,
    target: Option<&str>,
) -> Reply {
    let mut request = json!({
        "Content": content,
        "Type": message_type,
        "Persistence": "PERSISTENT",
        "ClientRequestToken": token,
    });
    if let Some(member_arn) = target {
        request
            .as_object_mut()
            .expect("the request is an object")
            .insert("Target".to_string(), json!([{ "MemberArn": member_arn }]));
    }
    emulator
        .call(
            sender,
            "POST",
            &format!("/channels/{}/messages", encode(channel)),
            Some(&request),
        )
        .await
}

/// `GET /channels/{ChannelArn}/messages` as `bearer`, with the page size the caller asks
/// for and the token it resumes from.
async fn list(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    max_results: Option<u32>,
    next_token: Option<&str>,
) -> Reply {
    let mut uri = format!("/channels/{}/messages", encode(channel));
    let mut separator = '?';
    if let Some(max_results) = max_results {
        uri.push_str(&format!("{separator}max-results={max_results}"));
        separator = '&';
    }
    if let Some(next_token) = next_token {
        uri.push_str(&format!("{separator}next-token={}", encode(next_token)));
    }
    emulator.call(bearer, "GET", &uri, None).await
}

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

/// `POST /channels/{ChannelArn}/messages/{MessageId}?operation=redact` as `bearer`.
async fn redact(emulator: &Emulator, bearer: &str, channel: &str, message_id: &str) -> Reply {
    emulator
        .call(
            bearer,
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

/// The `MessageId`s one `ListChannelMessages` reply reports, in the order it reported them.
///
/// `pub(crate)` for the reason [`send`] is.
pub(crate) fn listed_ids(reply: &Reply) -> Vec<String> {
    reply.body["ChannelMessages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .filter_map(|message| message["MessageId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Assert `reply` is this service's one refusal for a message the caller was not shown.
///
/// `pub(crate)` for the reason [`send`] is: a message withheld for any reason earns the same
/// answer, so the suites that pin the reasons assert it from one place.
pub(crate) fn assert_withheld(case: &str, what: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 403,
        "case {case:?}: {what} must answer 403, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        "ForbiddenException",
        "case {case:?}: {what} must be refused as ForbiddenException, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.error_message(),
        INSUFFICIENT_ACCESS,
        "case {case:?}: {what} must carry {INSUFFICIENT_ACCESS:?}, got {:?}",
        reply.body
    );
}

/// A second member of every channel below, so "another member of the channel" is a viewer
/// each case can address; registered by the shared harness among its numbered identities.
fn other_member() -> String {
    format!("{APP_INSTANCE}/user/member0")
}

/// RULE: only the target of a targeted message and its sender view it — every other caller
/// of the channel is answered as it is answered for a message the channel does not hold —
/// while a message sent with no `Target` is viewed by every caller that may read the
/// channel.
///
/// The rows span the two identity kinds a `Target` can name (an `AppInstanceUser`, an
/// `AppInstanceBot`) and the untargeted control, each on both `ChannelPrivacy` values since
/// privacy decides who may read the CHANNEL and not who may see one of its messages; and
/// every row is read by five viewers: the sender, the target, the creator-moderator,
/// another member and an outsider.
#[tokio::test]
async fn only_the_target_and_the_sender_view_a_targeted_message() {
    /// One row: what the send addressed the message at, and the viewer it is visible to
    /// besides its sender.
    struct Case {
        label: &'static str,
        privacy: &'static str,
        /// `None` is the untargeted control, which every viewer sees.
        target: Option<String>,
    }

    let cases = [
        Case {
            label: "targeted at an AppInstanceUser, public channel",
            privacy: "PUBLIC",
            target: Some(CREATOR.to_string()),
        },
        Case {
            label: "targeted at an AppInstanceBot, public channel",
            privacy: "PUBLIC",
            target: Some(BOT.to_string()),
        },
        Case {
            label: "targeted at another member, public channel",
            privacy: "PUBLIC",
            target: Some(other_member()),
        },
        Case {
            label: "targeted at another member, private channel",
            privacy: "PRIVATE",
            target: Some(other_member()),
        },
        Case {
            label: "untargeted, public channel",
            privacy: "PUBLIC",
            target: None,
        },
        Case {
            label: "untargeted, private channel",
            privacy: "PRIVATE",
            target: None,
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let channel = emulator
            .channel(
                case.label,
                &format!("targeted-chan-{index}"),
                "UNRESTRICTED",
                case.privacy,
            )
            .await;
        // Everyone the case reads as — bar the outsider — belongs to the channel, because a
        // `Target` "must be a member of the channel".
        for member in [MEMBER.to_string(), BOT.to_string(), other_member()] {
            let added = emulator
                .add_member(CREATOR, &channel, &member, "DEFAULT")
                .await;
            assert_eq!(
                added.status, 201,
                "case {:?}: seeding member {member} must answer 201, got {} {:?}",
                case.label, added.status, added.body
            );
        }

        let sent = send(
            &emulator,
            MEMBER,
            &channel,
            "for the target only",
            &format!("targeted-msg-{index}"),
            case.target.as_deref(),
        )
        .await;
        assert_eq!(
            sent.status, 201,
            "case {:?}: the send must answer 201, got {} {:?}",
            case.label, sent.status, sent.body
        );
        let message_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the send must return a MessageId, got {:?}",
                    case.label, sent.body
                )
            })
            .to_string();

        for (role, viewer) in [
            ("the sender", MEMBER.to_string()),
            ("the creator-moderator", CREATOR.to_string()),
            ("an AppInstanceBot member", BOT.to_string()),
            ("another member", other_member()),
            ("an outsider", OUTSIDER.to_string()),
        ] {
            // A PRIVATE channel is readable by its members only, so the outsider never
            // reaches the message level there: that refusal is the channel's, pinned by the
            // membership suite, and says nothing about this rule.
            if case.privacy == "PRIVATE" && viewer == OUTSIDER {
                continue;
            }
            let visible = case
                .target
                .as_ref()
                .is_none_or(|target| *target == viewer || viewer == MEMBER);
            let label = format!("{} read by {role}", case.label);

            let listed = list(&emulator, &viewer, &channel, None, None).await;
            assert_eq!(
                listed.status, 200,
                "case {label:?}: ListChannelMessages must answer 200, got {} {:?}",
                listed.status, listed.body
            );
            let ids = listed_ids(&listed);
            assert_eq!(
                ids.contains(&message_id),
                visible,
                "case {label:?}: ListChannelMessages must {} the message, reported {ids:?}",
                if visible { "report" } else { "withhold" }
            );

            let read = get_message(&emulator, &viewer, &channel, &message_id).await;
            if visible {
                assert_eq!(
                    read.status, 200,
                    "case {label:?}: GetChannelMessage must answer 200, got {} {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.body["ChannelMessage"]["Target"][0]["MemberArn"].as_str(),
                    case.target.as_deref(),
                    "case {label:?}: the message must report the Target it was sent with, got {:?}",
                    read.body["ChannelMessage"]["Target"]
                );
            } else {
                assert_withheld(&label, "GetChannelMessage", &read);
            }
        }
    }
}

/// RULE: a listing reports the messages the CALLER may see, so paging walks that narrowed
/// view — a page is never padded with a message addressed at somebody else and a
/// `NextToken` never skips one of the caller's own.
///
/// The channel below holds an interleaved run of messages addressed at three different
/// audiences, walked one page at a time (the smallest `MaxResults` the model admits) by
/// each of them, so neither the count nor the order can come from anywhere but the caller's
/// own view.
#[tokio::test]
async fn paging_a_listing_walks_only_the_messages_the_caller_may_see() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel(
            "narrowed paging",
            "targeted-paging-chan",
            "UNRESTRICTED",
            "PUBLIC",
        )
        .await;
    let other = other_member();
    for member in [MEMBER.to_string(), other.clone()] {
        let added = emulator
            .add_member(CREATOR, &channel, &member, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "seeding member {member} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }

    // Sent by the creator, addressed in turn at nobody, at one member and at the other, so
    // every caller's view is a different subset in the same stored order.
    let addressing: [Option<&str>; 6] = [
        None,
        Some(MEMBER),
        Some(&other),
        None,
        Some(&other),
        Some(MEMBER),
    ];
    let mut sent_ids = Vec::new();
    for (index, target) in addressing.iter().enumerate() {
        let sent = send(
            &emulator,
            CREATOR,
            &channel,
            &format!("message {index}"),
            &format!("targeted-paging-{index}"),
            *target,
        )
        .await;
        assert_eq!(
            sent.status, 201,
            "message {index} must be accepted, got {} {:?}",
            sent.status, sent.body
        );
        sent_ids.push(
            sent.body["MessageId"]
                .as_str()
                .unwrap_or_else(|| panic!("message {index} must return a MessageId"))
                .to_string(),
        );
    }

    for (role, viewer) in [
        ("the sender of every message", CREATOR.to_string()),
        ("one targeted member", MEMBER.to_string()),
        ("the other targeted member", other.clone()),
        ("an outsider", OUTSIDER.to_string()),
    ] {
        // Newest first is this operation's default order, so the expected view is the
        // caller's own messages reversed.
        let mut expected: Vec<String> = addressing
            .iter()
            .enumerate()
            .filter(|(_, target)| {
                target.is_none_or(|target| target == viewer || viewer == CREATOR)
            })
            .map(|(index, _)| sent_ids[index].clone())
            .collect();
        expected.reverse();

        let mut walked = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page = list(&emulator, &viewer, &channel, Some(1), token.as_deref()).await;
            assert_eq!(
                page.status, 200,
                "case {role:?}: ListChannelMessages must answer 200, got {} {:?}",
                page.status, page.body
            );
            let ids = listed_ids(&page);
            assert!(
                ids.len() <= 1,
                "case {role:?}: a page of one must hold at most one message, got {ids:?}"
            );
            walked.extend(ids);
            match page.body["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
            assert!(
                walked.len() <= expected.len(),
                "case {role:?}: paging must stop after {} messages, walked {walked:?}",
                expected.len()
            );
        }
        assert_eq!(
            walked, expected,
            "case {role:?}: paging the listing must walk exactly the caller's own view"
        );
    }
}

/// RULE: only a caller that can see a targeted message takes actions on it, so
/// `RedactChannelMessage` is refused the way a message the channel does not hold is — even
/// for a MODERATOR, whose redaction of a message it can see is accepted — while the message
/// DELETE the model reserves to an app-instance administrator still takes a targeted message
/// that administrator cannot see.
#[tokio::test]
async fn an_action_on_a_targeted_message_takes_a_caller_that_can_see_it() {
    let emulator = Emulator::new();
    emulator.record_administrator(APP_INSTANCE, OUTSIDER);
    let channel = emulator
        .channel(
            "targeted actions",
            "targeted-action-chan",
            "UNRESTRICTED",
            "PUBLIC",
        )
        .await;
    let other = other_member();
    for member in [MEMBER.to_string(), other.clone()] {
        let added = emulator
            .add_member(CREATOR, &channel, &member, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "seeding member {member} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }

    // Two messages of the same send, one addressed at a member the moderator is not, the
    // other at nobody: the moderator's capability is the same in both, only its sight of the
    // message differs.
    let targeted = send(
        &emulator,
        MEMBER,
        &channel,
        "for one member",
        "targeted-action-msg",
        Some(&other),
    )
    .await;
    assert_eq!(
        targeted.status, 201,
        "the targeted send must answer 201, got {} {:?}",
        targeted.status, targeted.body
    );
    let targeted_id = targeted.body["MessageId"]
        .as_str()
        .expect("the send returns a MessageId")
        .to_string();
    let open = send(
        &emulator,
        MEMBER,
        &channel,
        "for the channel",
        "untargeted-action-msg",
        None,
    )
    .await;
    assert_eq!(
        open.status, 201,
        "the untargeted send must answer 201, got {} {:?}",
        open.status, open.body
    );
    let open_id = open.body["MessageId"]
        .as_str()
        .expect("the send returns a MessageId")
        .to_string();

    // The moderator cannot see the targeted message, so its redaction is refused and
    // nothing is written: the target still reads the content as sent.
    let refused = redact(&emulator, CREATOR, &channel, &targeted_id).await;
    assert_withheld(
        "a moderator redacting a message it cannot see",
        "RedactChannelMessage",
        &refused,
    );
    let read_back = get_message(&emulator, &other, &channel, &targeted_id).await;
    assert_eq!(
        read_back.body["ChannelMessage"]["Redacted"].as_bool(),
        Some(false),
        "case \"a moderator redacting a message it cannot see\": the refused redaction must \
         write nothing, got {:?}",
        read_back.body["ChannelMessage"]
    );

    // The same moderator redacts the message it CAN see, so what the refusal above turned
    // on is sight of the message and not the role.
    let accepted = redact(&emulator, CREATOR, &channel, &open_id).await;
    assert_eq!(
        accepted.status, 200,
        "case \"a moderator redacting a message it can see\": expected HTTP 200, got {} {:?}",
        accepted.status, accepted.body
    );

    // The SENDER of the targeted message sees it, so its own redaction is accepted and
    // every later reader of the message follows it.
    let by_sender = redact(&emulator, MEMBER, &channel, &targeted_id).await;
    assert_eq!(
        by_sender.status, 200,
        "case \"the sender redacting its own targeted message\": expected HTTP 200, got {} {:?}",
        by_sender.status, by_sender.body
    );
    let after = get_message(&emulator, &other, &channel, &targeted_id).await;
    assert_eq!(
        after.body["ChannelMessage"]["Redacted"].as_bool(),
        Some(true),
        "case \"the sender redacting its own targeted message\": the target must read \
         Redacted=true, got {:?}",
        after.body["ChannelMessage"]
    );

    // An app-instance administrator of the channel's app instance sees no targeted message
    // of it — the listing withholds it — and still deletes it, which is the one action the
    // model gives a caller that cannot see one.
    let administrator_view = list(&emulator, OUTSIDER, &channel, None, None).await;
    let listed = listed_ids(&administrator_view);
    assert!(
        !listed.contains(&targeted_id),
        "case \"an administrator that cannot see the message\": the listing must withhold it, \
         reported {listed:?}"
    );
    let deleted = delete_message(&emulator, OUTSIDER, &channel, &targeted_id).await;
    assert_eq!(
        deleted.status, 204,
        "case \"an administrator deleting a message it cannot see\": expected HTTP 204, got {} \
         {:?}",
        deleted.status, deleted.body
    );
    let gone: Value = get_message(&emulator, &other, &channel, &targeted_id)
        .await
        .body;
    assert_eq!(
        gone["ChannelMessage"],
        Value::Null,
        "case \"an administrator deleting a message it cannot see\": the target must no longer \
         read it, got {gone:?}"
    );
}

/// RULE: the audience of a targeted message is its target and its sender — and nothing else
/// about the message widens it. The sentence the model carries on `Target` names neither the
/// role its sender holds on the channel nor the `Type` the message was sent as, so a
/// moderator's or an `AppInstanceBot`'s targeted message is seen by no more readers than a
/// plain member's, and a `CONTROL` message is narrowed exactly as a `STANDARD` one is.
///
/// The rows span the ROLE of the SENDER (the channel's creator-moderator, a plain member, an
/// `AppInstanceBot` member), the two values of the message type
/// (`smithy_query(query="shape", shape="ChannelMessageType")` → `STANDARD`, `CONTROL`), and a
/// `Target` that names the SENDER ITSELF, which the member's own documentation admits ("Must
/// be a member of the channel, such as another user, a bot, or the sender",
/// `smithy_query(query="doc", shape="SendChannelMessageRequest", member="Target")`) — beside
/// an untargeted row of each type, the control every reader of the channel sees. Each row is
/// read by the five viewers the suite above names, and what is asserted is the whole payload
/// a reader is answered with: the `Content` a message addressed at somebody else never
/// reaches a third party at all.
#[tokio::test]
async fn the_audience_of_a_targeted_message_follows_neither_the_sender_nor_the_type() {
    /// One row: who sent the message, what it was sent as, and who it was addressed at.
    struct Case {
        label: &'static str,
        sender: String,
        message_type: &'static str,
        /// Short enough for a `CONTROL` message, whose `Content` the service bounds well
        /// below a `STANDARD` one's.
        content: &'static str,
        /// `None` is the untargeted control, which every viewer of the channel sees.
        target: Option<String>,
    }

    let other = other_member();
    let cases = [
        Case {
            label: "sent by the creator-moderator, addressed at a plain member, STANDARD",
            sender: CREATOR.to_string(),
            message_type: "STANDARD",
            content: "from the moderator",
            target: Some(MEMBER.to_string()),
        },
        Case {
            label: "sent by an AppInstanceBot member, addressed at a plain member, STANDARD",
            sender: BOT.to_string(),
            message_type: "STANDARD",
            content: "from the bot",
            target: Some(MEMBER.to_string()),
        },
        Case {
            label: "sent by a plain member, addressed at the SENDER itself, STANDARD",
            sender: MEMBER.to_string(),
            message_type: "STANDARD",
            content: "a note to self",
            target: Some(MEMBER.to_string()),
        },
        Case {
            label: "sent by a plain member, addressed at an AppInstanceBot, CONTROL",
            sender: MEMBER.to_string(),
            message_type: "CONTROL",
            content: "ping",
            target: Some(BOT.to_string()),
        },
        Case {
            label: "sent by the creator-moderator, addressed at another member, CONTROL",
            sender: CREATOR.to_string(),
            message_type: "CONTROL",
            content: "typing",
            target: Some(other.clone()),
        },
        Case {
            label: "sent by an AppInstanceBot member, untargeted, STANDARD",
            sender: BOT.to_string(),
            message_type: "STANDARD",
            content: "for the whole channel",
            target: None,
        },
        Case {
            label: "sent by a plain member, untargeted, CONTROL",
            sender: MEMBER.to_string(),
            message_type: "CONTROL",
            content: "heartbeat",
            target: None,
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let channel = emulator
            .channel(
                case.label,
                &format!("sender-role-chan-{index}"),
                "UNRESTRICTED",
                "PUBLIC",
            )
            .await;
        // Everyone a row sends or reads as — bar the outsider — belongs to the channel,
        // because a `Target` "must be a member of the channel" and a send is a write to the
        // channel's messages.
        for member in [MEMBER.to_string(), BOT.to_string(), other.clone()] {
            let added = emulator
                .add_member(CREATOR, &channel, &member, "DEFAULT")
                .await;
            assert_eq!(
                added.status, 201,
                "case {:?}: seeding member {member} must answer 201, got {} {:?}",
                case.label, added.status, added.body
            );
        }

        let sent = send_typed(
            &emulator,
            &case.sender,
            &channel,
            case.message_type,
            case.content,
            &format!("sender-role-msg-{index}"),
            case.target.as_deref(),
        )
        .await;
        assert_eq!(
            sent.status, 201,
            "case {:?}: the send must answer 201, got {} {:?}",
            case.label, sent.status, sent.body
        );
        let message_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the send must return a MessageId, got {:?}",
                    case.label, sent.body
                )
            })
            .to_string();

        for (role, viewer) in [
            ("the creator-moderator", CREATOR.to_string()),
            ("a plain member", MEMBER.to_string()),
            ("an AppInstanceBot member", BOT.to_string()),
            ("another member", other.clone()),
            ("an outsider", OUTSIDER.to_string()),
        ] {
            // The audience is the target and the sender, whoever that sender is; an
            // untargeted message is the channel's, so every viewer of it sees it.
            let visible = case
                .target
                .as_ref()
                .is_none_or(|target| *target == viewer || case.sender == viewer);
            let label = format!("{} read by {role}", case.label);

            let listed = list(&emulator, &viewer, &channel, None, None).await;
            assert_eq!(
                listed.status, 200,
                "case {label:?}: ListChannelMessages must answer 200, got {} {:?}",
                listed.status, listed.body
            );
            let ids = listed_ids(&listed);
            assert_eq!(
                ids.contains(&message_id),
                visible,
                "case {label:?}: ListChannelMessages must {} the message, reported {ids:?}",
                if visible { "report" } else { "withhold" }
            );

            let read = get_message(&emulator, &viewer, &channel, &message_id).await;
            if visible {
                assert_eq!(
                    read.status, 200,
                    "case {label:?}: GetChannelMessage must answer 200, got {} {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.body["ChannelMessage"]["Content"].as_str(),
                    Some(case.content),
                    "case {label:?}: the message must carry the Content it was sent with, got {:?}",
                    read.body["ChannelMessage"]["Content"]
                );
                assert_eq!(
                    read.body["ChannelMessage"]["Target"][0]["MemberArn"].as_str(),
                    case.target.as_deref(),
                    "case {label:?}: the message must report the Target it was sent with, got {:?}",
                    read.body["ChannelMessage"]["Target"]
                );
            } else {
                assert_withheld(&label, "GetChannelMessage", &read);
                assert_eq!(
                    read.body["ChannelMessage"],
                    Value::Null,
                    "case {label:?}: a refused read must carry no message at all, got {:?}",
                    read.body
                );
            }
        }
    }
}
