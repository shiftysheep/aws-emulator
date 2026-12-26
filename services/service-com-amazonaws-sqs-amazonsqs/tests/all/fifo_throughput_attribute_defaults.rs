// SPDX-License-Identifier: CC0-1.0

//! Which FIFO throughput attributes a queue reports when its create named none, driven over
//! the wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness
//! in [`super::support`].
//!
//! THE RULE: an attribute a queue of this kind HAS is reported with the value the queue is on,
//! whether or not a call ever supplied one — a queue carries its attribute's documented
//! default from the moment it is created, so a reader cannot tell "the default" from "not
//! supported". The pair this suite is about is the FIFO-only
//! `DeduplicationScope`/`FifoThroughputLimit` ("Specifies whether message deduplication
//! occurs at the message group or queue level. Valid values are messageGroup and queue",
//! "Valid values are perQueue and perMessageGroupId", both from the `Attributes` member of
//! `CreateQueue`/`SetQueueAttributes`,
//! `smithy_query(query="doc", shape="CreateQueueRequest", member="Attributes")`): they are
//! what says whether high-throughput mode is on, and a queue nothing has configured is on the
//! queue-level, per-queue pair.
//!
//! The rows span what the rule generalises over: which half of the pair the create named (
//! neither, each one alone, both), the value it named, and the queue TYPE — the pair applies
//! only to FIFO queues, so a standard queue reports neither half and is the counter-case. The
//! values a row expects back are the ones the attributes' own documentation publishes, and
//! the table includes the high-throughput pair the issue's own fixtures never set.

use std::collections::BTreeMap;

use serde_json::json;

use super::support::{all_attributes, create_ok, emulator, fifo_attributes, ok};

/// The two attributes under test, and the value each is on when a create names none — the
/// defaults published in the `Attributes` documentation of `CreateQueue`.
const DEDUPLICATION_SCOPE: (&str, &str) = ("DeduplicationScope", "queue");
const FIFO_THROUGHPUT_LIMIT: (&str, &str) = ("FifoThroughputLimit", "perQueue");

/// The other value each of them takes, which together make up high-throughput mode.
const PER_MESSAGE_GROUP: (&str, &str) = ("DeduplicationScope", "messageGroup");
const PER_MESSAGE_GROUP_LIMIT: (&str, &str) = ("FifoThroughputLimit", "perMessageGroupId");

/// One row of the table: what a create supplies, and what the pair must read back as.
struct Row {
    case: &'static str,
    /// The attributes the row's `CreateQueue` supplies beside `FifoQueue`.
    supplied: &'static [(&'static str, &'static str)],
    /// What `GetQueueAttributes` must then report for the pair.
    expected: &'static [(&'static str, &'static str)],
}

/// RULE: every FIFO queue reports both halves of the throughput pair, with the value it is on.
#[tokio::test]
async fn a_fifo_queue_reports_the_throughput_pair_it_is_on() {
    let rows = [
        Row {
            case: "a FIFO queue whose create named neither half",
            supplied: &[],
            expected: &[DEDUPLICATION_SCOPE, FIFO_THROUGHPUT_LIMIT],
        },
        Row {
            case: "a FIFO queue whose create named the default scope",
            supplied: &[DEDUPLICATION_SCOPE],
            expected: &[DEDUPLICATION_SCOPE, FIFO_THROUGHPUT_LIMIT],
        },
        Row {
            case: "a FIFO queue whose create named the default limit",
            supplied: &[FIFO_THROUGHPUT_LIMIT],
            expected: &[DEDUPLICATION_SCOPE, FIFO_THROUGHPUT_LIMIT],
        },
        Row {
            case: "a FIFO queue on message-group deduplication alone",
            supplied: &[PER_MESSAGE_GROUP],
            expected: &[PER_MESSAGE_GROUP, FIFO_THROUGHPUT_LIMIT],
        },
        Row {
            case: "a FIFO queue in high-throughput mode",
            supplied: &[PER_MESSAGE_GROUP, PER_MESSAGE_GROUP_LIMIT],
            expected: &[PER_MESSAGE_GROUP, PER_MESSAGE_GROUP_LIMIT],
        },
        Row {
            case: "a FIFO queue carrying another attribute as well",
            supplied: &[("ContentBasedDeduplication", "true")],
            expected: &[DEDUPLICATION_SCOPE, FIFO_THROUGHPUT_LIMIT],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = emulator();
        let url = create_ok(
            &router,
            &format!("throughput-pair-{index}.fifo"),
            &fifo_attributes(row.supplied),
        )
        .await;
        let reported = all_attributes(&router, &url).await;
        for (name, value) in row.expected.iter().copied() {
            assert_eq!(
                reported.get(name).map(String::as_str),
                Some(value),
                "case {}: {name} must read back as {value:?}, got {reported:?}",
                row.case
            );
        }
    }
}

/// The counter-case: the pair "applies only to FIFO (first-in-first-out) queues", so a
/// standard queue has neither attribute and reports neither.
#[tokio::test]
async fn a_standard_queue_reports_neither_half_of_the_pair() {
    let case = "a standard queue";
    let router = emulator();
    let url = create_ok(&router, "throughput-pair-standard", &json!({})).await;
    let reported = all_attributes(&router, &url).await;
    for (name, _) in [DEDUPLICATION_SCOPE, FIFO_THROUGHPUT_LIMIT] {
        assert!(
            !reported.contains_key(name),
            "case {case}: a standard queue has no {name}, got {reported:?}"
        );
    }
}

/// A queue reports what it is CHANGED to as well: the pair a `SetQueueAttributes` writes is
/// the pair the next read answers with, so the reported value tracks the queue's state rather
/// than the create alone.
#[tokio::test]
async fn a_changed_throughput_pair_is_what_the_queue_reports() {
    let case = "the pair written after the create";
    let router = emulator();
    let url = create_ok(&router, "throughput-pair-changed.fifo", &fifo_attributes(&[])).await;

    let written: BTreeMap<&str, &str> = [PER_MESSAGE_GROUP, PER_MESSAGE_GROUP_LIMIT]
        .into_iter()
        .collect();
    ok(
        &router,
        "SetQueueAttributes",
        json!({ "QueueUrl": url, "Attributes": written }),
    )
    .await;
    let reported = all_attributes(&router, &url).await;
    for (name, value) in [PER_MESSAGE_GROUP, PER_MESSAGE_GROUP_LIMIT] {
        assert_eq!(
            reported.get(name).map(String::as_str),
            Some(value),
            "case {case}: {name} must read back as {value:?}, got {reported:?}"
        );
    }
}
