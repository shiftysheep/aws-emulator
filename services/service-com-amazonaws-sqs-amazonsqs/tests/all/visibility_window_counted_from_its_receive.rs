// SPDX-License-Identifier: CC0-1.0

//! The window one receive puts the messages it hands over in, counted FROM THAT RECEIVE, and
//! what a batch delete made inside that window leaves on the queue once it lapses.
//!
//! RULE: the messages a receive hands over are hidden from every other retrieve for the
//! duration that receive asked for — the queue's own `VisibilityTimeout` when the request
//! named none — counted from that receive: no other receive is handed one of them while that
//! duration is still running, and each is handed over again once it has lapsed, unless a
//! delete removed it first, in which case it is never handed over again.
//!
//! Where each half comes from:
//!
//! * "The duration (in seconds) that the received messages are hidden from subsequent
//!   retrieve requests after being retrieved by a `ReceiveMessage` request. If not specified,
//!   the default visibility timeout for the queue is used, which is 30 seconds ... If the
//!   message is not deleted or its visibility timeout is not extended before the timeout
//!   expires, it becomes visible again and can be retrieved by other consumers"
//!   (`smithy_query(query="doc",shape="ReceiveMessageRequest",member="VisibilityTimeout",
//!   model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/
//!   com-amazonaws-sqs-amazonsqs.json")`), whose span is the one THIS call asked for, so one
//!   receive's window is not read off the queue's attribute and not off another receive.
//! * "An integer from 0 to 43,200 (12 hours)"
//!   (`smithy_query(query="doc",shape="QueueAttributeName",member="VisibilityTimeout")`),
//!   which is the range the rows span — including its upper end, a window no suite could wait
//!   out.
//! * "The result of the action on each message is reported individually in the response"
//!   (`smithy_query(query="operation",operation="DeleteMessageBatch")`), with `Failed` a
//!   `BatchResultErrorEntryList` whose entries carry `Id`, `SenderFault`, `Code` and `Message`
//!   (`smithy_query(query="shape",shape="BatchResultErrorEntry")`), and the code a value the
//!   queue never minted earns being the one the single-message delete answers for it,
//!   `ReceiptHandleIsInvalid` (`smithy_query(query="shape",shape="ReceiptHandleIsInvalid")`).
//!
//! The rows differ along what the rule generalises over: where the window comes from (a
//! per-receive override under the queue's own timeout, one over it, no override at all) and
//! how long it is (one second, the twenty a consumer typically asks for, the longest the
//! parameter documents).
//!
//! Nothing here sleeps and nothing here asserts on the wall clock: a visibility timeout is a
//! duration the caller chose, so the rows bring the hold the queue is holding each message
//! under closer to lapsing through the engine seam
//! [`super::support::emulator_over_engine`] hands back — exactly as
//! `super::time_driven_queue_semantics` reaches a retention period — and everything they then
//! assert goes over the wire like any other request.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::{
    queue_name_from_url, ComAmazonawsSqsAmazonsqsState,
};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{create_ok, emulator_over_engine, messages, ok, REGION};

/// The per-entry code a value the queue never minted fails under, and the sentence that
/// failure carries for a value written as no receipt handle at all — fixed text, with nothing
/// of the request in it.
const RECEIPT_HANDLE_IS_INVALID: &str = "ReceiptHandleIsInvalid";
const INVALID_HANDLE_MESSAGE: &str = "The input receipt handle is invalid.";

/// A value supplied where a receipt handle was expected that no queue of this store minted. A
/// hyphen is in no encoded token's alphabet, so it is not a handle in form either.
const STALE_HANDLE: &str = "stale-receipt-handle";

/// The body of the message each row's batch deletes, and of the one it leaves alone.
const DELETED_BODY: &str = "the-batch-deletes-this-one";
const KEPT_BODY: &str = "the-batch-leaves-this-one";

/// `at` moved `by` into the past, or `at` itself for an instant that far predates the epoch
/// (unreachable for an instant this emulator minted from the clock).
fn earlier(at: SystemTime, by: Duration) -> SystemTime {
    at.checked_sub(by).unwrap_or(at)
}

/// Bring every hold the queue at `url` is holding a message under `by` closer to lapsing: the
/// instant each in-flight message is hidden until moves `by` into the past, which is what the
/// clock passing `by` does to it.
///
/// This is how a window measured in hours is reached without waiting for it.
fn advance_the_hold(engine: &engine::InMemoryEngine, url: &str, by: Duration) {
    let name = queue_name_from_url(url)
        .unwrap_or_else(|| panic!("case advancing {url}: the url names no queue"))
        .to_string();
    let store = engine.state::<ComAmazonawsSqsAmazonsqsState>();
    let mut store = store.lock();
    let queue = store
        .queue_mut(REGION, &name)
        .unwrap_or_else(|| panic!("case advancing {url}: no queue named {name}"));
    for message in &mut queue.messages {
        if let Some(until) = message.invisible_until {
            message.invisible_until = Some(earlier(until, by));
        }
    }
}

/// One look at the queue that holds NOTHING it hands over (`VisibilityTimeout` 0), so what
/// the queue is prepared to hand over does not change under the look; answers the bodies.
async fn look_at(router: &MultiServiceRouter, url: &str) -> BTreeSet<String> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "VisibilityTimeout": 0,
        }),
    )
    .await;
    messages(&reply)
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

/// One row of the table.
struct Row {
    case: &'static str,
    /// The `VisibilityTimeout` the row's queue is created with, in the string form the
    /// attribute takes.
    queue_timeout: &'static str,
    /// The `VisibilityTimeout` the receive carries, if it carries one.
    override_timeout: Option<i64>,
    /// The window those two decide, in seconds: the override when the receive named one, and
    /// the queue's own timeout otherwise.
    window: u64,
}

/// The rows: every way the window a receive opens is decided, across the range the parameter
/// documents.
const ROWS: &[Row] = &[
    Row {
        case: "an override well under the queue's own timeout",
        queue_timeout: "300",
        override_timeout: Some(20),
        window: 20,
    },
    Row {
        case: "an override well over the queue's own timeout",
        queue_timeout: "5",
        override_timeout: Some(60),
        window: 60,
    },
    Row {
        case: "no override at all, so the queue's own timeout decides",
        queue_timeout: "45",
        override_timeout: None,
        window: 45,
    },
    Row {
        case: "the shortest window past zero",
        queue_timeout: "300",
        override_timeout: Some(1),
        window: 1,
    },
    Row {
        case: "the longest window the parameter documents",
        queue_timeout: "30",
        override_timeout: Some(43_200),
        window: 43_200,
    },
];

/// RULE: a receive hides what it hands over for the window IT asked for, counted from itself —
/// nothing else is handed those messages while it runs — and once it lapses the queue hands
/// over every one of them a delete did not remove, and none that it did.
#[tokio::test]
async fn a_receive_holds_what_it_hands_over_for_its_own_window_and_a_delete_outlives_it() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator_over_engine();
        let url = create_ok(
            &router,
            &format!("visibility-window-{index}"),
            &json!({ "VisibilityTimeout": row.queue_timeout }),
        )
        .await;
        for body in [DELETED_BODY, KEPT_BODY] {
            ok(
                &router,
                "SendMessage",
                json!({ "QueueUrl": url, "MessageBody": body }),
            )
            .await;
        }

        // ONE receive hands both messages over and opens ONE window over them.
        let mut request = json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 });
        if let Some(timeout) = row.override_timeout {
            request["VisibilityTimeout"] = json!(timeout);
        }
        let received = ok(&router, "ReceiveMessage", request).await;
        let handed: Vec<(String, String)> = messages(&received)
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
        let bodies: BTreeSet<String> = handed.iter().map(|one| one.0.clone()).collect();
        assert_eq!(
            bodies,
            [DELETED_BODY.to_string(), KEPT_BODY.to_string()]
                .into_iter()
                .collect::<BTreeSet<String>>(),
            "case {case:?}: expected one receive to hand over both messages, got {bodies:?}"
        );
        let handle_of = |wanted: &str| -> String {
            handed
                .iter()
                .find(|one| one.0 == wanted)
                .map(|one| one.1.clone())
                .unwrap_or_else(|| panic!("case {case:?}: no handle for {wanted}"))
        };

        // While the window runs, no other retrieve is handed one of them.
        let held = look_at(&router, &url).await;
        assert!(
            held.is_empty(),
            "case {case:?}: expected the window of {} second(s) to hide both messages, got \
             {held:?}",
            row.window
        );
        let mut advanced = Duration::ZERO;
        if row.window >= 2 {
            // One second short of the window: still the receive's, still hidden.
            advanced = Duration::from_secs(row.window - 1);
            advance_the_hold(&engine, &url, advanced);
            let nearly = look_at(&router, &url).await;
            assert!(
                nearly.is_empty(),
                "case {case:?}: expected both messages still hidden one second short of the \
                 window of {} second(s), got {nearly:?}",
                row.window
            );
        }

        // The batch delete, made while the window is still running: one entry naming a
        // message the queue holds, one carrying a value it never minted.
        let answer = ok(
            &router,
            "DeleteMessageBatch",
            json!({
                "QueueUrl": url,
                "Entries": [
                    { "Id": "live", "ReceiptHandle": handle_of(DELETED_BODY) },
                    { "Id": "stale", "ReceiptHandle": STALE_HANDLE },
                ],
            }),
        )
        .await;
        assert_eq!(
            entry_ids(&answer, "Successful"),
            vec!["live".to_string()],
            "case {case:?}: expected the entry naming a held message to succeed, got {answer}"
        );
        let failed = answer
            .get("Failed")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            failed.len(),
            1,
            "case {case:?}: expected the stale entry to be the one failure, got {answer}"
        );
        assert_eq!(
            (
                failed[0]["Id"].as_str(),
                failed[0]["Code"].as_str(),
                failed[0]["Message"].as_str(),
                failed[0]["SenderFault"].as_bool(),
            ),
            (
                Some("stale"),
                Some(RECEIPT_HANDLE_IS_INVALID),
                Some(INVALID_HANDLE_MESSAGE),
                Some(true),
            ),
            "case {case:?}: expected the entry Amazon SQS fails a stale handle with, got {}",
            failed[0]
        );

        // Past the window: the message the batch did not name is handed over again, and the
        // one it deleted is not — not then, and not on any look after it.
        let rest = Duration::from_secs(row.window + 1).saturating_sub(advanced);
        advance_the_hold(&engine, &url, rest);
        let back = look_at(&router, &url).await;
        assert_eq!(
            back,
            [KEPT_BODY.to_string()].into_iter().collect::<BTreeSet<_>>(),
            "case {case:?}: expected exactly the undeleted message once the window of {} \
             second(s) had lapsed, got {back:?}",
            row.window
        );
        let still = look_at(&router, &url).await;
        assert_eq!(
            still,
            [KEPT_BODY.to_string()].into_iter().collect::<BTreeSet<_>>(),
            "case {case:?}: expected the deleted message to stay gone, got {still:?}"
        );
    }
}
