// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the AUDIENCE of a channel message a channel flow has not SENT to the
//! channel.
//!
//! RULE under test: a channel's recipients are answered with a message only once it was SENT
//! to them. A message a channel flow is still processing is `PENDING`, "Ongoing processing"
//! (`smithy_query(query="doc", shape="GetChannelMessageStatus")`), and one a flow settles as
//! `FAILED` is the message a processor's `ABORT` fallback "does not send … to any recipients"
//! (`smithy_query(query="doc", shape="Processor", member="FallbackAction")`), while
//! `CONTINUE` carries processing past an unanswered processor until the message is
//! "considered processed and sent to recipients of the channel". So until the flow has sent
//! it, and forever when the flow settled it as `FAILED`, the message is in the view of its
//! SENDER alone — the one identity the service answers about a message of its own whatever
//! became of it ("Only the message sender can invoke this API",
//! `GetChannelMessageStatus`) — and for every other identity of the channel the message is
//! not there at all: absent from `ListChannelMessages`, refused by `GetChannelMessage` with
//! the one answer this service gives for a `MessageId` it shows nothing for, and refused the
//! same way for an action on it (`RedactChannelMessage`), moderator or not.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and the
//! table spans what the rule generalises over: a channel with no channel flow at all (whose
//! messages are sent from the send that accepted them), flows of one, two and three
//! processors, `ABORT` first, last and nowhere in that sequence, a send addressed at the
//! whole channel and one addressed at a `Target`, and four readers of each row (the sender,
//! the creator-moderator, another member, an outsider reading a PUBLIC channel).

use std::time::Duration;

use serde_json::{json, Value};

// ONE bearer-aware harness, ONE percent-encoder, ONE processor description and ONE withheld-
// message assertion per test binary: this suite drives `channel_membership.rs`'s
// `Emulator`/`Reply`, `channel_messaging.rs`'s `@httpLabel` encoder,
// `channel_flow_processing.rs`'s `Processor` and `targeted_channel_messages.rs`'s send,
// listing reader and refusal assertion rather than copying any of them.
use crate::channel_flow_processing::processor;
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, BOT, CREATOR, MEMBER, OUTSIDER};
use crate::channel_messaging::encode;
use crate::targeted_channel_messages::{assert_withheld, listed_ids, send};

/// The `Content` every case sends its message with.
const SENT_CONTENT: &str = "the body as the member sent it";

/// How long a case waits for the settling the clock owes before it calls the message stuck:
/// far longer than the span itself, so a loaded host only goes round the poll loop more times
/// instead of failing.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often the poll loop looks again while the flow settles.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Create a channel flow whose processors declare `fallback_actions`, in that order, and
/// associate it with `channel` — which is what puts the channel's messages through it.
async fn associate_flow(
    emulator: &Emulator,
    case: &str,
    channel: &str,
    token: &str,
    fallback_actions: &[&str],
) {
    let processors: Vec<Value> = fallback_actions
        .iter()
        .enumerate()
        .map(|(index, action)| {
            processor(
                i64::try_from(index).expect("a processor index fits an i64") + 1,
                action,
            )
        })
        .collect();
    let created = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": format!("flow-{token}"),
                "ClientRequestToken": format!("flow-{token}"),
                "Processors": processors,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateChannelFlow must answer 201, got {} {:?}",
        created.status, created.body
    );
    let flow = created.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: CreateChannelFlow must return a ChannelFlowArn, got {:?}",
                created.body
            )
        })
        .to_string();
    let associated = emulator
        .call(
            CREATOR,
            "PUT",
            &format!("/channels/{}/channel-flow", encode(channel)),
            Some(&json!({ "ChannelFlowArn": flow })),
        )
        .await;
    assert_eq!(
        associated.status, 200,
        "case {case:?}: AssociateChannelFlow must answer 200, got {} {:?}",
        associated.status, associated.body
    );
}

/// `GetChannelMessageStatus` as the message's SENDER — the one identity the model lets ask —
/// with the literal `scope=message-status` the model pins on it.
async fn status_of(emulator: &Emulator, case: &str, channel: &str, message_id: &str) -> String {
    let reply = emulator
        .call(
            MEMBER,
            "GET",
            &format!(
                "/channels/{}/messages/{}?scope=message-status",
                encode(channel),
                encode(message_id)
            ),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: GetChannelMessageStatus must answer 200 for the message's sender, got \
         {} {:?}",
        reply.status, reply.body
    );
    reply.body["Status"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the status must carry a Value, got {:?}", reply.body))
        .to_string()
}

/// The status the message reports once it is no longer `PENDING`.
///
/// Waits for the CONDITION rather than for a span: the loop looks again until the status
/// leaves `PENDING` or [`SETTLE_DEADLINE`] passes, so nothing here depends on how fast the
/// host runs.
async fn settled_status(emulator: &Emulator, case: &str, channel: &str, message_id: &str) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let value = status_of(emulator, case, channel, message_id).await;
        if value != "PENDING" {
            return value;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the message never left PENDING"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `Content` a reply to `GetChannelMessage` carries.
fn read_content(reply: &Reply) -> Option<&str> {
    reply.body["ChannelMessage"]["Content"].as_str()
}

/// One row: the channel flow the channel carries, who the send addresses, and the status the
/// message settles with once no processor has answered for it.
struct Case {
    label: &'static str,
    /// The `FallbackAction` each processor of the channel's flow declares, in `ExecutionOrder`
    /// order; EMPTY for a channel with no channel flow at all, whose messages are sent to the
    /// channel by the send that accepted them.
    fallback_actions: &'static [&'static str],
    /// The identity the send addresses the message at, or `None` for the whole channel.
    target: Option<&'static str>,
    /// The `ChannelMessageStatus` the message carries once its processing settles with no
    /// processor answer: `FAILED` as soon as one processor declares `ABORT`, `SENT` when every
    /// one declares `CONTINUE`, and `SENT` from the start when the channel has no flow.
    settled: &'static str,
}

/// RULE: a message a channel flow has not SENT to the channel — one still being processed,
/// one its fallback settled as `FAILED` — is in its SENDER's view alone, and a message the
/// flow did send is in the view the `Target` narrowing leaves it in.
#[tokio::test]
async fn only_the_sender_sees_a_message_a_channel_flow_has_not_sent() {
    let cases = [
        Case {
            label: "no channel flow at all",
            fallback_actions: &[],
            target: None,
            settled: "SENT",
        },
        Case {
            label: "one CONTINUE processor",
            fallback_actions: &["CONTINUE"],
            target: None,
            settled: "SENT",
        },
        Case {
            label: "three CONTINUE processors",
            fallback_actions: &["CONTINUE", "CONTINUE", "CONTINUE"],
            target: None,
            settled: "SENT",
        },
        Case {
            label: "one ABORT processor",
            fallback_actions: &["ABORT"],
            target: None,
            settled: "FAILED",
        },
        Case {
            label: "ABORT last of two processors",
            fallback_actions: &["CONTINUE", "ABORT"],
            target: None,
            settled: "FAILED",
        },
        Case {
            label: "ABORT first of three processors",
            fallback_actions: &["ABORT", "CONTINUE", "CONTINUE"],
            target: None,
            settled: "FAILED",
        },
        Case {
            label: "targeted at a member, one CONTINUE processor",
            fallback_actions: &["CONTINUE"],
            target: Some(BOT),
            settled: "SENT",
        },
        Case {
            label: "targeted at a member, one ABORT processor",
            fallback_actions: &["ABORT"],
            target: Some(BOT),
            settled: "FAILED",
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let token = format!("undelivered-{index}");
        // PUBLIC, so an OUTSIDER reaches the message level at all: privacy decides who may
        // read the CHANNEL, which is the membership suite's own rule.
        let channel = emulator
            .channel(case.label, &token, "UNRESTRICTED", "PUBLIC")
            .await;
        // The sender and the targeted bot belong to the channel, because a `Target` "must be
        // a member of the channel" and sending takes a membership.
        for member in [MEMBER, BOT] {
            let added = emulator
                .add_member(CREATOR, &channel, member, "DEFAULT")
                .await;
            assert_eq!(
                added.status, 201,
                "case {:?}: seeding member {member} must answer 201, got {} {:?}",
                case.label, added.status, added.body
            );
        }
        if !case.fallback_actions.is_empty() {
            associate_flow(
                &emulator,
                case.label,
                &channel,
                &token,
                case.fallback_actions,
            )
            .await;
        }

        let sent = send(
            &emulator,
            MEMBER,
            &channel,
            SENT_CONTENT,
            &token,
            case.target,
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

        // ---- while the flow may still be processing it ----
        // Its sender is answered with the message whatever the flow is doing with it.
        let early = emulator.get_message(MEMBER, &channel, &message_id).await;
        assert_eq!(
            early.status, 200,
            "case {:?}: the sender must be answered with its own message, got {} {:?}",
            case.label, early.status, early.body
        );
        assert_eq!(
            read_content(&early),
            Some(SENT_CONTENT),
            "case {:?}: the sender must read the Content it sent, got {:?}",
            case.label, early.body
        );

        // Nobody else is — and that is asserted without racing the clock: each reader is
        // answered FIRST and the status read AFTER, so a status still `PENDING` proves the
        // message was `PENDING` when the reader asked, and a reader that saw it can only have
        // seen a message the flow had already sent.
        for (role, reader) in non_sender_readers() {
            let listed = emulator.list_messages(&reader, &channel).await;
            assert_eq!(
                listed.status, 200,
                "case {:?}: ListChannelMessages must answer 200 for {role}, got {} {:?}",
                case.label, listed.status, listed.body
            );
            let read = emulator.get_message(&reader, &channel, &message_id).await;
            let seen = listed_ids(&listed).contains(&message_id) || read.status == 200;
            let status = status_of(&emulator, case.label, &channel, &message_id).await;
            assert!(
                !seen || status == "SENT",
                "case {:?}: {role} was answered with a message whose status is {status:?}; only \
                 a message the flow has SENT reaches a reader that is not its sender",
                case.label
            );
        }

        // ---- once the processing has settled ----
        let settled = settled_status(&emulator, case.label, &channel, &message_id).await;
        assert_eq!(
            settled, case.settled,
            "case {:?}: expected the status the flow declares for an unanswered processor, got \
             {settled:?}",
            case.label
        );

        for (role, reader) in non_sender_readers() {
            // Sent to the channel, and then narrowed by the `Target` the send carried: a
            // delivered message addressed at named identities is still theirs alone.
            let visible = settled == "SENT" && case.target.is_none_or(|target| reader == target);
            let label = format!("{} read by {role}", case.label);

            let listed = emulator.list_messages(&reader, &channel).await;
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

            let read = emulator.get_message(&reader, &channel, &message_id).await;
            if visible {
                assert_eq!(
                    read.status, 200,
                    "case {label:?}: GetChannelMessage must answer 200, got {} {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read_content(&read),
                    Some(SENT_CONTENT),
                    "case {label:?}: a sent message carries the Content it was sent with, got {:?}",
                    read.body
                );
            } else {
                assert_withheld(&label, "GetChannelMessage", &read);
            }
        }

        // The sender keeps its own message, with the settled status on it.
        let own = emulator.get_message(MEMBER, &channel, &message_id).await;
        assert_eq!(
            own.status, 200,
            "case {:?}: the sender must still be answered with its message, got {} {:?}",
            case.label, own.status, own.body
        );
        assert_eq!(
            own.body["ChannelMessage"]["Status"]["Value"].as_str(),
            Some(settled.as_str()),
            "case {:?}: the sender's read must report the settled status, got {:?}",
            case.label, own.body
        );

        // An ACTION on the message follows the same view: the creator-MODERATOR redacts a
        // message the channel was sent and is refused a message it cannot see at all, exactly
        // as it is refused one the channel does not hold.
        let moderator_sees = settled == "SENT" && case.target.is_none();
        let redacted = emulator.redact(CREATOR, &channel, &message_id).await;
        if moderator_sees {
            assert_eq!(
                redacted.status, 200,
                "case {:?}: a moderator must redact a message the channel was sent, got {} {:?}",
                case.label, redacted.status, redacted.body
            );
        } else {
            assert_withheld(case.label, "RedactChannelMessage", &redacted);
        }
    }
}

/// Every reader of a row that is not the message's sender, with the role it holds.
fn non_sender_readers() -> [(&'static str, String); 3] {
    [
        ("the creator-moderator", CREATOR.to_string()),
        ("another member", BOT.to_string()),
        ("an outsider", OUTSIDER.to_string()),
    ]
}
