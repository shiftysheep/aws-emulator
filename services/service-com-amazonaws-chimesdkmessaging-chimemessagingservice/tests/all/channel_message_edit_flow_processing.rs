// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the channel-flow PROCESSING an EDIT of a channel message enters.
//!
//! RULE under test: a channel flow processes "New and updated messages"
//! (`smithy_query(query="doc", shape="CreateChannelFlow")`), so on a channel that carries an
//! associated channel flow every call that stores a message's content — the send that first
//! stored it and the `UpdateChannelMessage` that rewrites it alike — puts the stored content
//! through that flow's processors: the message is `PENDING` from that write until a processor
//! answers for it with a `ChannelFlowCallback` or the flow's own `FallbackAction`s settle it
//! ("Ongoing processing", `smithy_query(query="doc", shape="GetChannelMessageStatus")`), and
//! a channel with no associated channel flow has nothing to process its writes, so its edits
//! are `SENT` at once.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types
//! directly.
//!
//! The table spans what the rule generalises over rather than re-running one request: the
//! channel's flow (none, one `CONTINUE` processor, one `ABORT` processor, a two-processor
//! sequence), and what became of the message BEFORE the edit arrived (still being processed,
//! answered for by a processor, settled by the flow's own declaration) — because the rule is
//! about the WRITE, not about the state the message happened to be in.

use serde_json::{json, Value};

// The restJson1 label encoder, the reply type and the one-service router this test binary
// already states, plus the flow suite's own statements of a channel with an associated
// channel flow, of the send every flow case makes, and of the status reads that follow it:
// one copy for the whole target, so two suites cannot drive a channel flow differently.
use super::channel_flow_processing::{
    callback_id, channel_flow_callback, channel_with_flow, send_message, settled_status,
    status_now,
};
use super::channel_messaging::{encode, Emulator, Reply};

/// The `AppInstanceArn` every case creates its channels under.
///
/// The app instance of the `x-amz-chime-bearer` identity this binary's one router makes every
/// request as, which is therefore the creator — and so a moderator — of each channel a case
/// creates, and the sender of the message it edits.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";

/// The `Content` every case rewrites its message to.
const EDITED_CONTENT: &str = "the body as the member rewrote it";
/// The `Metadata` every case rewrites its message to.
const EDITED_METADATA: &str = "metadata as rewritten";
/// The `ContentType` every case rewrites its message to.
const EDITED_CONTENT_TYPE: &str = "text/markdown";
/// The `Content` a processor's answer settles an edited message on.
const PROCESSED_CONTENT: &str = "the body as the processor settled it";

/// What became of the message before the edit arrived.
#[derive(Clone, Copy, Debug)]
enum Before {
    /// The flow is still processing the message the send appended.
    StillProcessing,
    /// A processor answered for it with a `ChannelFlowCallback`, so the flow is done with it.
    AnsweredByAProcessor,
    /// No processor answered and the flow's own declaration settled it.
    SettledByTheFlow,
}

/// One row of the table: a channel, the state its message is in when the edit arrives, and
/// what the edit must answer and settle as.
#[derive(Clone, Copy, Debug)]
struct EditCase {
    case: &'static str,
    /// The `FallbackAction` of each processor of the channel's associated channel flow, in
    /// `ExecutionOrder`, or `None` for a channel carrying no channel flow at all.
    flow: Option<&'static [&'static str]>,
    before: Before,
    /// The `Status.Value` the edit must report, and report to every later reader until the
    /// processing it entered settles.
    edited_status: &'static str,
    /// The `Status.Value` the edited message settles with, with no processor answering for
    /// the processing the edit entered.
    settles_as: &'static str,
}

/// `UpdateChannelMessage`: `PUT /channels/{ChannelArn}/messages/{MessageId}`, rewriting every
/// member an edit replaces. The one bearer this binary calls as is the message's sender, so it
/// may edit it.
async fn edit_message(emulator: &Emulator, channel: &str, message_id: &str, content: &str) -> Reply {
    emulator
        .call(
            "PUT",
            &format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            Some(&json!({
                "Content": content,
                "Metadata": EDITED_METADATA,
                "ContentType": EDITED_CONTENT_TYPE,
            })),
        )
        .await
}

/// The `Status.Value` an answer reports, under the one structure every message status is
/// carried in.
fn reported_status<'a>(case: &str, reply: &'a Reply) -> &'a str {
    reply.body["Status"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry a Status.Value"))
}

/// The `ChannelMessage` `GetChannelMessage` reports for the message.
async fn stored_message(emulator: &Emulator, case: &str, channel: &str, message_id: &str) -> Value {
    let reply = emulator.get_message(channel, message_id).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: GetChannelMessage must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMessage"].clone()
}

/// RULE: an edit of a message on a channel with an associated channel flow re-enters that
/// flow's processing — the edit answers `PENDING`, every later reader reports `PENDING` until
/// the processing settles, and the message then settles the way the flow declares — while an
/// edit on a channel with no flow is `SENT` at once.
#[tokio::test]
async fn an_edit_re_enters_the_processing_of_its_channels_channel_flow() {
    let emulator = Emulator::new();
    let rows: [EditCase; 6] = [
        EditCase {
            case: "a message the flow is still processing",
            flow: Some(&["CONTINUE"]),
            before: Before::StillProcessing,
            edited_status: "PENDING",
            settles_as: "SENT",
        },
        EditCase {
            case: "a message a processor already answered for",
            flow: Some(&["CONTINUE"]),
            before: Before::AnsweredByAProcessor,
            edited_status: "PENDING",
            settles_as: "SENT",
        },
        EditCase {
            case: "a message the flow itself already settled",
            flow: Some(&["CONTINUE"]),
            before: Before::SettledByTheFlow,
            edited_status: "PENDING",
            settles_as: "SENT",
        },
        EditCase {
            case: "a flow that aborts what no processor answers for",
            flow: Some(&["ABORT"]),
            before: Before::StillProcessing,
            edited_status: "PENDING",
            settles_as: "FAILED",
        },
        EditCase {
            case: "a two-processor flow whose second processor aborts",
            flow: Some(&["CONTINUE", "ABORT"]),
            before: Before::SettledByTheFlow,
            edited_status: "PENDING",
            settles_as: "FAILED",
        },
        EditCase {
            case: "a channel carrying no channel flow",
            flow: None,
            before: Before::StillProcessing,
            edited_status: "SENT",
            settles_as: "SENT",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let token = format!("editflow{index}");
        let channel = match row.flow {
            Some(fallback_actions) => channel_with_flow(&emulator, &token, fallback_actions).await,
            None => emulator.channel(APP_INSTANCE, &token, &token).await,
        };
        let (message_id, sent_status) = send_message(&emulator, &channel, &token).await;
        let expected_sent = if row.flow.is_some() { "PENDING" } else { "SENT" };
        assert_eq!(
            sent_status, expected_sent,
            "case {case:?}: the send must report {expected_sent}, got {sent_status:?}"
        );

        // Put the message into the state this row edits it in.
        match row.before {
            Before::StillProcessing => {}
            Before::AnsweredByAProcessor => {
                let answered = channel_flow_callback(
                    &emulator,
                    &channel,
                    &json!({
                        "CallbackId": callback_id(&format!("before{index}")),
                        "ChannelArn": channel,
                        "ChannelMessage": { "MessageId": message_id },
                    }),
                )
                .await;
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: the processor's answer must be accepted, got {} {:?}",
                    answered.status, answered.body
                );
            }
            Before::SettledByTheFlow => {
                // Waits for the CONDITION — the status leaving `PENDING` — rather than for a
                // span, so nothing here depends on how fast the host runs.
                let settled = settled_status(&emulator, case, &channel, &message_id).await;
                assert!(
                    settled == "SENT" || settled == "FAILED",
                    "case {case:?}: the send's processing must settle before the edit, got \
                     {settled:?}"
                );
            }
        }

        let edited = edit_message(&emulator, &channel, &message_id, EDITED_CONTENT).await;
        assert_eq!(
            edited.status, 200,
            "case {case:?}: UpdateChannelMessage must answer 200, got {} {:?}",
            edited.status, edited.body
        );
        assert_eq!(
            reported_status(case, &edited),
            row.edited_status,
            "case {case:?}: the edit must report {}, got {:?}",
            row.edited_status,
            edited.body
        );
        // The status the edit reported is the one the store holds, not a value the answer
        // made up: the next reader of the message reports it too.
        let read_back = status_now(&emulator, case, &channel, &message_id).await;
        assert_eq!(
            read_back, row.edited_status,
            "case {case:?}: GetChannelMessageStatus must report {} after the edit, got \
             {read_back:?}",
            row.edited_status
        );

        // The edit stored what it carried, whatever the processing it entered: its sender
        // reads the rewritten message back with the instant it was edited at.
        let stored = stored_message(&emulator, case, &channel, &message_id).await;
        assert_eq!(
            (
                stored["Content"].as_str(),
                stored["Metadata"].as_str(),
                stored["ContentType"].as_str(),
                stored["Status"]["Value"].as_str(),
            ),
            (
                Some(EDITED_CONTENT),
                Some(EDITED_METADATA),
                Some(EDITED_CONTENT_TYPE),
                Some(row.edited_status),
            ),
            "case {case:?}: the stored message must carry what the edit wrote, got {stored:?}"
        );
        assert!(
            stored["LastEditedTimestamp"].is_number(),
            "case {case:?}: the edited message must carry a LastEditedTimestamp, got {stored:?}"
        );

        let settled = settled_status(&emulator, case, &channel, &message_id).await;
        assert_eq!(
            settled, row.settles_as,
            "case {case:?}: the edited message must settle as {}, got {settled:?}",
            row.settles_as
        );
        // Settling the processing says nothing about the content the edit stored.
        let after = stored_message(&emulator, case, &channel, &message_id).await;
        assert_eq!(
            (after["Content"].as_str(), after["Status"]["Value"].as_str()),
            (Some(EDITED_CONTENT), Some(row.settles_as)),
            "case {case:?}: the settled message must still carry the edited content, got \
             {after:?}"
        );
    }
}

/// RULE: the processing an edit entered is the one a `ChannelFlowCallback` answers, so a
/// processor settles an EDITED message the way it settles a sent one: its answer is accepted
/// and the `Content` it carries replaces what the edit stored.
///
/// The rows span what became of the message before the edit, so the answer is accepted
/// because of the processing the EDIT entered rather than because of one left over from the
/// send.
#[tokio::test]
async fn a_processor_answers_for_the_processing_an_edit_entered() {
    let emulator = Emulator::new();
    let rows: [(&str, Before); 2] = [
        ("edited while the flow was still processing it", Before::StillProcessing),
        (
            "edited after a processor answered for it",
            Before::AnsweredByAProcessor,
        ),
    ];

    for (index, (case, before)) in rows.iter().enumerate() {
        let token = format!("editanswer{index}");
        let channel = channel_with_flow(&emulator, &token, &["CONTINUE"]).await;
        let (message_id, _) = send_message(&emulator, &channel, &token).await;
        if matches!(before, Before::AnsweredByAProcessor) {
            let answered = channel_flow_callback(
                &emulator,
                &channel,
                &json!({
                    "CallbackId": callback_id(&format!("first{index}")),
                    "ChannelArn": channel,
                    "ChannelMessage": { "MessageId": message_id },
                }),
            )
            .await;
            assert_eq!(
                answered.status, 200,
                "case {case:?}: the first answer must be accepted, got {} {:?}",
                answered.status, answered.body
            );
        }

        let edited = edit_message(&emulator, &channel, &message_id, EDITED_CONTENT).await;
        assert_eq!(
            edited.status, 200,
            "case {case:?}: UpdateChannelMessage must answer 200, got {} {:?}",
            edited.status, edited.body
        );
        // The processor's answer to the processing the edit just entered, carrying the content
        // it settled the edited message on.
        let answered = channel_flow_callback(
            &emulator,
            &channel,
            &json!({
                "CallbackId": callback_id(&format!("edited{index}")),
                "ChannelArn": channel,
                "ChannelMessage": { "MessageId": message_id, "Content": PROCESSED_CONTENT },
            }),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a processor must be able to answer for the edited message, got {} \
             {:?}",
            answered.status, answered.body
        );
        let stored = stored_message(&emulator, case, &channel, &message_id).await;
        assert_eq!(
            (
                stored["Content"].as_str(),
                stored["Status"]["Value"].as_str()
            ),
            (Some(PROCESSED_CONTENT), Some("SENT")),
            "case {case:?}: the answered message must carry the processor's content and be \
             SENT, got {stored:?}"
        );
    }
}
