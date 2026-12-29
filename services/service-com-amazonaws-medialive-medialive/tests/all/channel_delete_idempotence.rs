// SPDX-License-Identifier: CC0-1.0

//! What a channel's delete leaves behind, end to end over the restJson1 wire.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted
//! is the emulator's wire behaviour, not an internal function's return value.
//!
//! One rule, in two halves, and both are what makes a teardown converge:
//!
//! 1. A delete of a resource this account HOLDS is answered with that resource's
//!    own record, however often it is sent: a channel whose delete this service
//!    has already accepted is in — or on its way into — exactly the state the
//!    call asks for, so the repeat answers the record as the first acceptance
//!    left it (`DELETING` while the clock still owes the terminal state,
//!    `DELETED` once it has run) and neither restarts the clock nor revives the
//!    channel. The modelled not-found refusal is reserved for an id the account
//!    never held, and the state conflict for a channel that still exists and is
//!    busy (`crate::post_delete_mutation_classification` is the suite about THAT
//!    refusal, for the channel mutations that do refuse a tombstone).
//!
//! 2. A collection listing reports what the account CURRENTLY holds, so a
//!    channel that has settled into the terminal `DELETED` state is no longer
//!    one of `ListChannels`' channels, while `DescribeChannel` goes on reporting
//!    its record in that state — the two views deliberately disagree, exactly as
//!    they do for a deleted input (`crate::input_listing`) and a deleted input
//!    security group (`crate::input_security_group`).
//!
//! Together they are what terminates the ordinary replace sequence over one
//! input — a channel takes an input, a second channel naming that input is
//! refused, the holder is deleted, the input is released, the refused request is
//! accepted — and the list-then-delete teardown that follows it: a listing that
//! kept its tombstones, or a re-delete that refused one, would leave such a loop
//! running for ever.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: each wait is a
//! poll on the CONDITION with a deadline generous enough that a loaded host
//! cannot fail it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{
    input_already_attached_message, CHANNEL_NOT_STOPPED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::{describe, described_once_in};
use crate::support::{attachable_input, channel_encoder_settings};
use crate::wire::{call, error_code, error_message, medialive};

/// How long a poll waits for a state the clock owes before giving up. Generous
/// on purpose: the span is the service's own, and nothing here asserts on how
/// fast the host runs.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The channel states this suite names (`smithy_query(query="shape",
/// shape="ChannelState")`).
const IDLE: &str = "IDLE";
const DELETING: &str = "DELETING";
const DELETED: &str = "DELETED";

/// An id in this service's channel-id grammar that nothing ever minted.
const NEVER_MINTED: &str = "9999999";

/// Which call deletes the channel: the single-resource operation, or the batch
/// form that batches exactly its rule.
///
/// `pub(crate)` because a channel's delete is sent the same two ways by every
/// suite whose rule is about what that delete LEAVES BEHIND — the attachment
/// lifecycle's release of the input included — and one definition is what keeps
/// them from disagreeing about how it is sent.
#[derive(Debug, Clone, Copy)]
pub(crate) enum DeleteForm {
    /// `DeleteChannel` — DELETE /prod/channels/{ChannelId}, code 200.
    Single,
    /// `BatchDelete` — POST /prod/batch/delete with `ChannelIds`, code 200, the
    /// per-channel outcome in `Successful` / `Failed`.
    Batch,
}

/// What a delete answered about one channel: the `State` the record is in, or
/// the error code and message it was refused with.
#[derive(Debug)]
pub(crate) enum Answer {
    /// The delete was accepted (or was a repeat of an accepted one): the record
    /// it reports, in this `State`.
    Deleted(String),
    /// The delete was refused, with this error code and message.
    Refused(String, String),
}

impl DeleteForm {
    /// The form's name, as the model spells it — the case label of every
    /// assertion below.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Single => "DeleteChannel",
            Self::Batch => "BatchDelete",
        }
    }

    /// Delete `channel_id` through this form and read back what it answered.
    pub(crate) async fn delete(
        self,
        router: &MultiServiceRouter,
        case: &str,
        channel_id: &str,
    ) -> Answer {
        match self {
            Self::Single => {
                let (status, body) =
                    call(router, "DELETE", &format!("/prod/channels/{channel_id}"), None).await;
                if status == 200 {
                    Answer::Deleted(state_of(&body))
                } else {
                    Answer::Refused(error_code(status, &body), error_message(&body))
                }
            }
            Self::Batch => {
                let (status, body) = call(
                    router,
                    "POST",
                    "/prod/batch/delete",
                    Some(json!({ "channelIds": [channel_id] })),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the batch itself to succeed, got {status}: {body}"
                );
                let successful = entries(&body, "successful");
                let failed = entries(&body, "failed");
                assert_eq!(
                    successful.len() + failed.len(),
                    1,
                    "case {case:?}: expected exactly one per-channel outcome, got {body}"
                );
                match successful.first() {
                    Some(entry) => Answer::Deleted(state_of(entry)),
                    None => Answer::Refused(
                        failed[0]["code"].as_str().unwrap_or_default().to_string(),
                        failed[0]["message"].as_str().unwrap_or_default().to_string(),
                    ),
                }
            }
        }
    }
}

/// The `State` a channel-shaped projection reports.
fn state_of(projection: &Value) -> String {
    projection["state"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One member of a batch response, as a list of entries.
fn entries(body: &Value, member: &str) -> Vec<Value> {
    body[member].as_array().cloned().unwrap_or_default()
}

/// The `CreateChannel` body this suite's channels are created from: one named
/// channel attaching `input_id` through one entry.
fn channel_body(name: &str, input_id: &str) -> Value {
    json!({
        "name": name,
        "encoderSettings": channel_encoder_settings(),
        "inputAttachments": [{ "inputAttachmentName": "feed", "inputId": input_id }],
    })
}

/// `CreateChannel` with `body`, answering the status and the response.
async fn create_channel(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", "/prod/channels", Some(body)).await
}

/// One channel attaching `input_id`, created and polled until it reports `IDLE`
/// — the state from which this service accepts a delete.
async fn idle_channel(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    input_id: &str,
) -> String {
    let (status, created) = create_channel(router, channel_body(name, input_id)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateChannel({name}): expected 201, got {status}: {created}"
    );
    let id = created["channel"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    described_once_in(router, case, &id, IDLE).await;
    id
}

/// The channel `channel_id` as `DescribeChannel` reports it, which is the reader
/// a deleted channel's record stays visible in.
async fn described(router: &MultiServiceRouter, case: &str, channel_id: &str) -> Value {
    let (status, body) = describe(router, channel_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeChannel({channel_id}): expected 200, got {status}: {body}"
    );
    body
}

/// The ids `ListChannels` reports, walked to the end of the listing.
async fn listed_channel_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let query = next
            .as_deref()
            .map(|token| format!("?nextToken={token}"))
            .unwrap_or_default();
        let (status, page) = call(router, "GET", &format!("/prod/channels{query}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListChannels: expected 200, got {status}: {page}"
        );
        for channel in entries(&page, "channels") {
            ids.push(channel["id"].as_str().unwrap_or_default().to_string());
        }
        next = page["nextToken"].as_str().map(ToString::to_string);
        if next.is_none() {
            return ids;
        }
    }
}

/// RULE (half 1): a delete of a channel the account holds is answered with that
/// channel's record however often it is sent — the repeat reports the state the
/// first acceptance left the record in, and neither revives the channel nor
/// restarts its clock — while an id the account never held is refused with the
/// modelled not-found error.
///
/// The rows span what the rule generalises over: the DELETE FORM (the
/// single-resource operation and the batch form that batches its rule), the
/// PHASE the repeat arrives in (the transient `DELETING` the clock still owes
/// the terminal state, and the terminal `DELETED` the record then keeps — the
/// recorded case), and how many repeats are sent, since idempotence is a claim
/// about every one of them.
#[tokio::test]
async fn a_repeated_channel_delete_answers_the_record_rather_than_a_refusal() {
    // (case, the phase the repeats arrive in, how many repeats are sent)
    let phases: [(&str, &str, usize); 4] = [
        ("while DELETING", DELETING, 1),
        ("once DELETED", DELETED, 1),
        ("once DELETED, twice over", DELETED, 2),
        ("while DELETING, twice over", DELETING, 2),
    ];

    for form in [DeleteForm::Single, DeleteForm::Batch] {
        for (phase_case, phase, repeats) in phases {
            let case = &format!("{}/{phase_case}", form.name());
            let emulator = medialive();
            let input_id = attachable_input(&emulator, &format!("feed-{phase_case}")).await;
            let id = idle_channel(&emulator, case, "holder", &input_id).await;

            // The first delete is the acceptance: the channel enters the
            // transient state its enum models for a delete.
            let accepted = form.delete(&emulator, case, &id).await;
            assert!(
                matches!(&accepted, Answer::Deleted(state) if state == DELETING),
                "case {case:?}: expected the accepted delete to answer {DELETING}, got {accepted:?}"
            );

            if phase == DELETED {
                described_once_in(&emulator, case, &id, DELETED).await;
            }

            // Every repeat answers the record as the acceptance left it, and
            // leaves it in that same state: a repeat is not a second delete.
            for repeat in 1..=repeats {
                let answered = form.delete(&emulator, case, &id).await;
                assert!(
                    matches!(&answered, Answer::Deleted(state) if state == phase),
                    "case {case:?}: expected repeat {repeat} to answer the record in {phase}, got \
                     {answered:?}"
                );
                let reported = state_of(&described(&emulator, case, &id).await);
                assert_eq!(
                    reported, phase,
                    "case {case:?}: expected repeat {repeat} to leave the channel in {phase}, \
                     DescribeChannel reports {reported:?}"
                );
            }

            // Whatever the repeats did, the channel still reaches — and keeps —
            // the terminal state the first acceptance owed it.
            described_once_in(&emulator, case, &id, DELETED).await;

            // An id the account never held is the refusal this operation keeps:
            // the modelled not-found error, naming the resource and the id the
            // request carried.
            let refusal = form.delete(&emulator, case, NEVER_MINTED).await;
            match refusal {
                Answer::Refused(code, message) => {
                    assert_eq!(
                        code, "NotFoundException",
                        "case {case:?}: expected NotFoundException for an id nothing minted, got \
                         {code:?}"
                    );
                    assert_eq!(
                        message,
                        format!("Channel {NEVER_MINTED} not found"),
                        "case {case:?}: expected the not-found message, got {message:?}"
                    );
                }
                other => panic!(
                    "case {case:?}: expected an id nothing minted to be refused, got {other:?}"
                ),
            }
        }
    }
}

/// RULE (half 2, with half 1): the replace sequence over ONE input terminates,
/// and so does the list-then-delete teardown after it — the listing reports the
/// channels the account currently holds, so a settled tombstone leaves it, while
/// `DescribeChannel` goes on reporting that tombstone's record.
///
/// Each generation runs the sequence the issue describes: the channel holding
/// the input is created and settled, a second create naming that input is
/// refused with the modelled conflict, the holder is deleted, the input is
/// released and the refused request is accepted unchanged. The rows span how
/// many generations run before the teardown, because the claim is that the cycle
/// converges every time and not only the first.
#[tokio::test]
async fn the_replace_sequence_and_the_teardown_that_lists_then_deletes_terminate() {
    // (case, how many times the channel on the one input is replaced)
    for (case, generations) in [("one replacement", 1usize), ("two replacements", 2usize)] {
        let emulator = medialive();
        let input_id = attachable_input(&emulator, &format!("feed-{case}")).await;
        let mut holder = idle_channel(&emulator, case, "holder", &input_id).await;
        let mut tombstones = Vec::new();

        for generation in 1..=generations {
            // While the input is held, the request for a second channel on it is
            // refused, and creates nothing.
            let replacement = channel_body(&format!("replacement-{generation}"), &input_id);
            let (status, refusal) = create_channel(&emulator, replacement.clone()).await;
            assert_eq!(
                status, 409,
                "case {case:?}/{generation}: expected the create on the held input to be refused \
                 with 409, got {status}: {refusal}"
            );
            assert_eq!(
                error_code(status, &refusal),
                "ConflictException",
                "case {case:?}/{generation}: expected the modelled ConflictException, got {refusal}"
            );
            assert_eq!(
                error_message(&refusal),
                input_already_attached_message(&input_id),
                "case {case:?}/{generation}: expected the message {:?}, got {:?}",
                input_already_attached_message(&input_id),
                error_message(&refusal)
            );

            // The holder is deleted, which releases the input.
            let accepted = DeleteForm::Single.delete(&emulator, case, &holder).await;
            assert!(
                matches!(&accepted, Answer::Deleted(state) if state == DELETING),
                "case {case:?}/{generation}: expected the delete of the settled holder to be \
                 accepted, got {accepted:?}"
            );
            tombstones.push(holder.clone());
            let released = polled_until_detached(&emulator, case, &input_id).await;
            assert_eq!(
                released, json!([]),
                "case {case:?}/{generation}: expected the input to be released, it reports \
                 {released}"
            );

            // And the request that was refused a moment ago is accepted
            // unchanged, on the same input.
            let (status, recreated) = create_channel(&emulator, replacement).await;
            assert_eq!(
                status, 201,
                "case {case:?}/{generation}: expected the refused body to be accepted once the \
                 input was freed, got {status}: {recreated}"
            );
            holder = recreated["channel"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            described_once_in(&emulator, case, &holder, IDLE).await;
        }

        // The teardown a client writes: list what the account holds, delete it,
        // and look again until the listing is empty. A refusal for a channel
        // that has not stopped yet is retried; a listing that kept its
        // tombstones, or a re-delete that refused one, would never let this end.
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let listed = listed_channel_ids(&emulator, case).await;
            if listed.is_empty() {
                break;
            }
            for id in &listed {
                match DeleteForm::Single.delete(&emulator, case, id).await {
                    Answer::Deleted(_) => {}
                    Answer::Refused(code, message) => {
                        assert_eq!(
                            (code.as_str(), message.as_str()),
                            ("ConflictException", CHANNEL_NOT_STOPPED_MESSAGE),
                            "case {case:?}: expected a listed channel to be deletable or refused \
                             only for its state, got {code:?}: {message:?}"
                        );
                    }
                }
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the list-then-delete teardown never emptied the listing, it still \
                 reports {listed:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // Every channel the teardown deleted is still this account's record of
        // it: the listing lost them, the describe did not.
        for id in tombstones {
            let reported = state_of(&described(&emulator, case, &id).await);
            assert_eq!(
                reported, DELETED,
                "case {case:?}: expected the tombstone {id} to stay readable as {DELETED}, \
                 DescribeChannel reports {reported:?}"
            );
        }
    }
}

/// The input `input_id`'s `AttachedChannels` once `DescribeInput` reports it
/// attached to nothing — a poll on the condition.
async fn polled_until_detached(
    router: &MultiServiceRouter,
    case: &str,
    input_id: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = call(router, "GET", &format!("/prod/inputs/{input_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeInput({input_id}): expected 200, got {status}: {body}"
        );
        if body["attachedChannels"] == json!([]) {
            return body["attachedChannels"].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: DescribeInput never reported input {input_id} released, it still \
             reports {}",
            body["attachedChannels"]
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
