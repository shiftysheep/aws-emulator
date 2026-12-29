// SPDX-License-Identifier: CC0-1.0

//! The `Priority` member every entry of a recorded downlink-queue read carries, which this
//! model snapshot declares nowhere.
//!
//! # The gap this closes
//!
//! A device's downlink queue schedules the messages waiting for it, and a read of that queue
//! reports the priority each waiting message is scheduled at: every recorded 200 from the
//! queue read carries a `Priority` on each entry, beside the members `DownlinkQueueMessage`
//! declares. The model snapshot this crate is generated from declares no such member —
//! `smithy_query(query="shape", shape="DownlinkQueueMessage")` lists MessageId, TransmitMode,
//! ReceivedAt and LoRaWAN and nothing else, and the service model holds no `Priority` shape at
//! all.
//!
//! A member the model declares on no shape cannot be a field of a generated shape
//! (`smithy_macros::smithy` refuses a field corresponding to no Smithy member), so neither a
//! handler nor the schema serializer in this crate can write it. It is written HERE instead,
//! over the body the framework's own serializer just rendered, at the seam this service
//! already runs every answered request through ([`super::served_fuota_task_protocol`]), value
//! by value through the shared plumbing ([`::service_common::success_body_members`]) so every
//! other value the renderer wrote reaches the client byte for byte.
//!
//! # What it reports
//!
//! The one priority this API queues a downlink at: [`crate::state::DOWNLINK_MESSAGE_PRIORITY`],
//! the queue module's own statement of what a message is taken onto the queue at. No input
//! member of the send names a priority, so every message a caller can queue through this API
//! waits at that priority and the queue reports it for every entry it serves.
//!
//! Only the queue READ is rewritten ([`QUEUE_READS`]): the send answers a `MessageId` rather
//! than a queued message, and the delete answers nothing at all, so no other body of this
//! service carries a queued message.
//!
//! REMOVE this rewrite when the model is refreshed to a snapshot that declares the member: it
//! is then a field of `DownlinkQueueMessage` like any other, and
//! `tests/all/downlink_message_queue.rs` pins the wire form either way.

use ::service_common::success_body_members::{raw_value, RawObject};

/// The operations whose success body carries a device's queued messages.
const QUEUE_READS: [&str; 1] = ["ListQueuedMessages"];

/// The member the queue read's answer carries its entries under.
const QUEUE_MEMBER: &str = "DownlinkQueueMessagesList";

/// The member the recorded wire carries each entry's scheduling priority under.
const PRIORITY: &str = "Priority";

/// `body` as this service sends it for `operation` — every queued entry carrying the priority
/// it waits at — or `None` when this rule owns nothing about it: another operation's answer, a
/// body that is not a JSON object, one carrying no queue member or an empty queue, and one
/// whose entries already carry the member.
#[must_use]
pub fn served_success_body(operation: &str, body: &[u8]) -> Option<Vec<u8>> {
    if !QUEUE_READS.contains(&operation) {
        return None;
    }
    // The priority's own bytes, rendered before the entries that borrow them are built.
    let priority = ::serde_json::to_string(&crate::state::DOWNLINK_MESSAGE_PRIORITY).ok()?;
    // The entries, rewritten and rendered before the object that borrows them is built.
    let entries = {
        let object: RawObject = ::serde_json::from_slice(body).ok()?;
        let queued = object.get(QUEUE_MEMBER)?;
        let mut entries: Vec<RawObject> = ::serde_json::from_str(queued.get()).ok()?;
        if entries.is_empty() || entries.iter().all(|entry| entry.contains_key(PRIORITY)) {
            return None;
        }
        let reported = raw_value(priority.as_bytes())?;
        for entry in &mut entries {
            entry.entry(PRIORITY.to_string()).or_insert(reported);
        }
        ::serde_json::to_string(&entries).ok()?
    };
    let mut object: RawObject = ::serde_json::from_slice(body).ok()?;
    object.insert(QUEUE_MEMBER.to_string(), raw_value(entries.as_bytes())?);
    ::serde_json::to_vec(&object).ok()
}

#[cfg(test)]
mod tests {
    //! The rewriting rule, driven on bodies built by hand. The wire behaviour it adds up to
    //! is `tests/all/downlink_message_queue.rs`.

    use super::*;
    use ::serde_json::Value;

    /// RULE: every entry of a served queue carries the priority it waits at, and every other
    /// value the body carried is written back unchanged. The rows differ along how many
    /// entries the page served and what each of them reported.
    #[test]
    fn every_served_entry_carries_the_priority_it_waits_at() {
        // (case, the body the renderer wrote, how many entries it carries)
        let rows: &[(&str, &str, usize)] = &[
            (
                "one entry with a technology block",
                r#"{"DownlinkQueueMessagesList":[{"MessageId":"m-1","TransmitMode":1,"ReceivedAt":"2026-01-01T00:00:00Z","LoRaWAN":{"FPort":1}}],"NextToken":""}"#,
                1,
            ),
            (
                "an entry carrying nothing but its id",
                r#"{"DownlinkQueueMessagesList":[{"MessageId":"m-2"}]}"#,
                1,
            ),
            (
                "a page of three",
                r#"{"DownlinkQueueMessagesList":[{"MessageId":"m-3"},{"MessageId":"m-4"},{"MessageId":"m-5"}],"NextToken":"7a"}"#,
                3,
            ),
        ];

        for (case, body, served) in rows {
            let rewritten = served_success_body("ListQueuedMessages", body.as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a rewritten body"));
            let document: Value =
                ::serde_json::from_slice(&rewritten).expect("the rewritten body is JSON");
            let entries = document[QUEUE_MEMBER]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected a list, got {document}"));
            assert_eq!(
                entries.len(),
                *served,
                "case {case:?}: expected {served} entries, got {document}"
            );
            for entry in entries {
                assert_eq!(
                    entry[PRIORITY].as_i64(),
                    Some(i64::from(crate::state::DOWNLINK_MESSAGE_PRIORITY)),
                    "case {case:?}: expected the queued priority on every entry, got {entry}"
                );
            }
            let carried: Value = ::serde_json::from_str(body).expect("the row's body is JSON");
            assert_eq!(
                document["NextToken"], carried["NextToken"],
                "case {case:?}: expected the token written back unchanged, got {document}"
            );
            for (entry, served) in entries.iter().zip(
                carried[QUEUE_MEMBER]
                    .as_array()
                    .expect("the row's body carries entries"),
            ) {
                for (member, value) in served.as_object().expect("an object") {
                    assert_eq!(
                        &entry[member], value,
                        "case {case:?}: expected {member} written back unchanged, got {entry}"
                    );
                }
            }
        }
    }

    /// Nothing to rewrite: an operation this rule does not cover, a body with no queue
    /// member, a served page with no entries, entries already carrying the member, a body
    /// that is not an object and one that is not JSON.
    #[test]
    fn a_body_this_rule_does_not_own_is_left_alone() {
        // (case, the operation, the body)
        let rows: &[(&str, &str, &str)] = &[
            (
                "the send, which answers a message id",
                "SendDataToWirelessDevice",
                r#"{"MessageId":"m-1"}"#,
            ),
            (
                "a queue read reporting no queue at all",
                "ListQueuedMessages",
                r#"{"NextToken":null,"DownlinkQueueMessagesList":null}"#,
            ),
            (
                "a served page with no entries",
                "ListQueuedMessages",
                r#"{"DownlinkQueueMessagesList":[]}"#,
            ),
            (
                "entries already carrying the member",
                "ListQueuedMessages",
                r#"{"DownlinkQueueMessagesList":[{"MessageId":"m-1","Priority":5}]}"#,
            ),
            ("not an object", "ListQueuedMessages", "[]"),
            ("not JSON", "ListQueuedMessages", "<Error/>"),
        ];

        for (case, operation, body) in rows {
            assert!(
                served_success_body(operation, body.as_bytes()).is_none(),
                "case {case:?}: the body must be left alone"
            );
        }
    }
}
