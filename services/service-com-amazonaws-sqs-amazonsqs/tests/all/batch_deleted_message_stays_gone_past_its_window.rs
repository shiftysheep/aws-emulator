// SPDX-License-Identifier: CC0-1.0

//! What the queue holds AFTER a batch delete, read back over a window that reaches PAST the
//! visibility timeout the deleted message's own receive asked for.
//!
//! RULE: a message a `DeleteMessageBatch` entry reported in `Successful` is removed from the
//! queue, so the queue never hands it over again — not while the visibility window the receive
//! that minted its handle asked for is still running, and not once that window has lapsed,
//! which is the instant a message the batch had NOT deleted would have been handed over again
//! at. A message the batch did not name keeps its own window and is handed over again when that
//! window lapses, which is the observable event a read-back of the deleted one has to outlast to
//! say anything at all.
//!
//! Where each half comes from:
//!
//! * "Deletes up to ten messages from the specified queue ... The result of the action on each
//!   message is reported individually in the response"
//!   (`smithy_query(query="operation",operation="DeleteMessageBatch",
//!   model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/
//!   com-amazonaws-sqs-amazonsqs.json")`), with `Failed` a `BatchResultErrorEntryList` whose
//!   entries carry `Id`, `SenderFault`, `Code` and `Message`
//!   (`smithy_query(query="shape",shape="BatchResultErrorEntry")`), and the code a value the
//!   queue never minted earns being the one the single-message delete answers for it,
//!   `ReceiptHandleIsInvalid` (`smithy_query(query="shape",shape="ReceiptHandleIsInvalid")`).
//! * "You can provide the VisibilityTimeout parameter in your request. The parameter is applied
//!   to the messages that Amazon SQS returns in the response"
//!   (`smithy_query(query="doc",shape="ReceiveMessageRequest",member="VisibilityTimeout")`), so
//!   each receive decides for the messages IT handed over how long they stay hidden — which is
//!   what lets one message of a queue come back before another.
//! * "Changes the visibility timeout of a specified message in a queue to a new value"
//!   (`smithy_query(query="operation",operation="ChangeMessageVisibility")`), which is how the
//!   message this suite deletes is given a window that ends BEFORE the untouched one's, without
//!   a second receive and without minting a second handle.
//!
//! The rows differ along what the rule generalises over: how many messages the batch deletes,
//! how many it leaves untouched, and whether the same batch also carries a value the queue never
//! minted — so the read-back is driven off answers that are a success, a mixture, and a success
//! again.
//!
//! Nothing here asserts on the wall clock or sleeps for a span: every wait is a look repeated
//! until the CONDITION holds — the untouched messages having been handed over again — under a
//! deadline generous enough that a loaded host delays the looks instead of deciding the outcome.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support;

/// The per-entry code a value the queue never minted fails under, and the sentence that
/// failure carries for a value written as no receipt handle at all — fixed text, with nothing
/// of the request in it.
const RECEIPT_HANDLE_IS_INVALID: &str = "ReceiptHandleIsInvalid";
const INVALID_HANDLE_MESSAGE: &str = "The input receipt handle is invalid.";

/// A value supplied where a receipt handle was expected that no queue of this store minted. A
/// hyphen is in no encoded token's alphabet, so it is not a handle in form either.
const STALE_HANDLE: &str = "stale-receipt-handle";

/// How long the receive holds every message it hands over, in seconds — the window the
/// UNTOUCHED messages keep, and so the span after which they are handed over again. Short,
/// because the read-back waits for exactly that event; inside the documented
/// `ReceiveMessageRequest$VisibilityTimeout` range ("values range: 0 to 43200").
const UNTOUCHED_WINDOW: i64 = 4;

/// The window the messages the batch DELETES are moved to, in seconds. Strictly shorter than
/// [`UNTOUCHED_WINDOW`], so the instant the untouched messages come back is already past the
/// instant a message this batch deleted would have come back at — which is what makes the
/// read-back conclusive rather than merely empty.
const DELETED_WINDOW: i64 = 1;

/// The longest the read-back waits for the untouched messages to be handed over again.
/// Generous: the row waits for the CONDITION, so a loaded host delays it instead of failing it.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long one look at the queue waits before looking again.
const LOOK: Duration = Duration::from_millis(50);

/// One row of the table.
struct Row {
    case: &'static str,
    /// How many of the received messages the batch deletes.
    deleted: usize,
    /// How many it leaves untouched, whose return is what the read-back waits for.
    untouched: usize,
    /// Whether the same batch also carries a value the queue never minted.
    stale: bool,
}

/// The rows: every mixture the rule has to leave the queue in the same state after.
const ROWS: &[Row] = &[
    Row {
        case: "one deleted beside one untouched, in a batch that also names a stale value",
        deleted: 1,
        untouched: 1,
        stale: true,
    },
    Row {
        case: "two deleted beside two untouched, every entry live",
        deleted: 2,
        untouched: 2,
        stale: false,
    },
    Row {
        case: "three deleted beside one untouched, with a stale value",
        deleted: 3,
        untouched: 1,
        stale: true,
    },
];

/// The body the message at `position` of row `row` carries, so a row reads back what it sent.
fn body(row: usize, position: usize) -> String {
    format!("row-{row}-m{position}")
}

/// The `Id` the row gives the entry naming its `position`th deleted message.
fn live_id(position: usize) -> String {
    format!("live-{position}")
}

/// The `Id` the row gives its stale entry.
const STALE_ID: &str = "stale";

/// One look at the queue that holds NOTHING it hands over (`VisibilityTimeout` 0), so what the
/// queue holds does not change under the read-back; answers each message's body.
async fn look_at(router: &MultiServiceRouter, url: &str) -> Vec<String> {
    let reply = support::ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "VisibilityTimeout": 0,
        }),
    )
    .await;
    support::messages(&reply)
        .iter()
        .map(|message| {
            message["Body"]
                .as_str()
                .unwrap_or_else(|| panic!("no Body in {message}"))
                .to_string()
        })
        .collect()
}

/// The `Id`s a batch answer lists under `member`, in the order it carries them.
fn entry_ids(answer: &Value, member: &str) -> Vec<String> {
    answer
        .get(member)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("no Id in {entry}"))
                .to_string()
        })
        .collect()
}

/// RULE: the batch answers each entry on its own, and what it deleted is gone for good — read
/// back over a window that reaches past the deleted messages' own visibility timeout, inside
/// which an undeleted message would have had to be handed over again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_batch_deleted_message_never_comes_back_once_its_own_window_has_lapsed() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = support::emulator();
        let url =
            support::create_ok(&router, &format!("batch-durability-{index}"), &json!({})).await;

        let sent = row.deleted + row.untouched;
        for position in 0..sent {
            let _ = support::ok(
                &router,
                "SendMessage",
                json!({ "QueueUrl": url, "MessageBody": body(index, position) }),
            )
            .await;
        }

        // ONE receive hands every message over and starts one window for all of them, so
        // nothing here depends on the order a standard queue chooses to sample in.
        let received = support::ok(
            &router,
            "ReceiveMessage",
            json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": 10,
                "VisibilityTimeout": UNTOUCHED_WINDOW,
            }),
        )
        .await;
        let mut handed: Vec<(String, String)> = support::messages(&received)
            .iter()
            .map(|message| {
                (
                    message["Body"].as_str().unwrap_or_default().to_string(),
                    message["ReceiptHandle"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        handed.sort_by(|left, right| left.0.cmp(&right.0));
        let bodies: Vec<String> = handed.iter().map(|one| one.0.clone()).collect();
        let expected: Vec<String> = (0..sent).map(|at| body(index, at)).collect();
        assert_eq!(
            bodies, expected,
            "case {case:?}: expected one receive to hand over every message sent, got {bodies:?}"
        );

        // The messages the batch is about to delete are moved to a SHORTER window, so the
        // instant the untouched ones come back is already past the instant these would have.
        for (_, handle) in handed.iter().take(row.deleted) {
            let _ = support::ok(
                &router,
                "ChangeMessageVisibility",
                json!({
                    "QueueUrl": url,
                    "ReceiptHandle": handle,
                    "VisibilityTimeout": DELETED_WINDOW,
                }),
            )
            .await;
        }

        let mut entries: Vec<Value> = handed
            .iter()
            .take(row.deleted)
            .enumerate()
            .map(|(at, (_, handle))| json!({ "Id": live_id(at), "ReceiptHandle": handle }))
            .collect();
        if row.stale {
            entries.push(json!({ "Id": STALE_ID, "ReceiptHandle": STALE_HANDLE }));
        }
        let answer = support::ok(
            &router,
            "DeleteMessageBatch",
            json!({ "QueueUrl": url, "Entries": entries }),
        )
        .await;
        let expected_successful: Vec<String> = (0..row.deleted).map(live_id).collect();
        assert_eq!(
            entry_ids(&answer, "Successful"),
            expected_successful,
            "case {case:?}: expected every live entry to succeed, got {answer}"
        );
        let failed = answer
            .get("Failed")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if row.stale {
            assert_eq!(
                failed.len(),
                1,
                "case {case:?}: expected the stale entry to be the one failure, got {answer}"
            );
            let entry = &failed[0];
            assert_eq!(
                (
                    entry["Id"].as_str(),
                    entry["Code"].as_str(),
                    entry["Message"].as_str(),
                    entry["SenderFault"].as_bool(),
                ),
                (
                    Some(STALE_ID),
                    Some(RECEIPT_HANDLE_IS_INVALID),
                    Some(INVALID_HANDLE_MESSAGE),
                    Some(true),
                ),
                "case {case:?}: expected the entry Amazon SQS fails a stale handle with, got \
                 {entry}"
            );
        } else {
            assert!(
                failed.is_empty(),
                "case {case:?}: expected no entry to fail, got {answer}"
            );
        }

        // The read-back: look until every untouched message has been handed over again — the
        // event that proves the shorter window the deleted ones were moved to has lapsed too —
        // and require at every look that no deleted body is ever among what the queue hands over.
        let gone: BTreeSet<String> = handed
            .iter()
            .take(row.deleted)
            .map(|one| one.0.clone())
            .collect();
        let untouched: BTreeSet<String> = handed
            .iter()
            .skip(row.deleted)
            .map(|one| one.0.clone())
            .collect();
        let began = Instant::now();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        loop {
            for one in look_at(&router, &url).await {
                seen.insert(one);
            }
            assert!(
                seen.is_disjoint(&gone),
                "case {case:?}: expected a deleted message never to be handed over again, got \
                 {seen:?}"
            );
            if untouched.iter().all(|one| seen.contains(one)) {
                break;
            }
            assert!(
                began.elapsed() < PATIENCE,
                "case {case:?}: expected {untouched:?} to be handed over again, got {seen:?}"
            );
            ::tokio::time::sleep(LOOK).await;
        }

        // And past that instant the queue holds exactly the messages the batch left: the
        // deleted ones are not waiting behind them.
        let left: BTreeSet<String> = look_at(&router, &url).await.into_iter().collect();
        assert_eq!(
            left, untouched,
            "case {case:?}: expected the queue to hold exactly the untouched messages"
        );
    }
}
