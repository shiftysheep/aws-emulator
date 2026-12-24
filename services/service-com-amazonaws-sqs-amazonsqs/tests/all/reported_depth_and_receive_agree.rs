// SPDX-License-Identifier: CC0-1.0

//! `GetQueueAttributes` and `ReceiveMessage` read the SAME stored message set.
//!
//! RULE: `ApproximateNumberOfMessages` is the decimal count of the messages the addressed
//! queue currently holds available, read off the very message set a receive hands messages
//! out of — so the number the attribute reports is exactly the number of messages a drain of
//! that queue hands back, and nothing more is left behind once they are taken.
//!
//! That is the invariant a client relies on when it watches a queue's depth to learn whether
//! work reached it: a depth that disagrees with what a receive hands over leaves the consumer
//! unable to tell "nothing arrived" from "something arrived and is not counted".
//!
//! The rows span the class rather than one recorded case. They differ along:
//!
//! * the queue TYPE — a standard queue and a FIFO queue, whose stored set is sequenced per
//!   message group;
//! * HOW the messages were enqueued — one `SendMessage` per message, one `SendMessageBatch`
//!   carrying the lot, and a batch plus further sends, so the queue holds more messages than
//!   a single batch carries;
//! * HOW MANY messages the queue holds — none, one, a few, the entries one batch carries, and
//!   past that bound.
//!
//! Each row also pins the SERIALIZED form: `Attributes` is a map of attribute name to a
//! string (`QueueAttributeMap`), so the count is carried as its plain decimal text.
//!
//! `queue_depth_counts_stored_messages.rs` is about WHICH of the three counters a stored
//! message falls in, and which caller may enqueue it; this suite is about the two readings of
//! one stored set AGREEING.
//!
//! Nothing here waits on the wall clock: a send is complete when it answers, so the depth it
//! produced is readable at once, and the one wait — for the messages a receive hands over —
//! is polled for the CONDITION under a generous deadline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::MAX_BATCH_ENTRIES;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    all_attributes, create_ok, emulator, fifo_attributes, message_counts, messages, ok,
};

/// The attribute this suite is about.
const AVAILABLE: &str = "ApproximateNumberOfMessages";

/// How long a poll waits for the messages a queue is owed. Generous: nothing here measures
/// how fast the host runs.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long one receive may long-poll, in seconds — inside the documented
/// `ReceiveMessageRequest$WaitTimeSeconds` range ("an integer from 0 to 20"), so a poll
/// blocks on the queue instead of spinning on it.
const RECEIVE_WAIT_SECONDS: u64 = 1;

/// The one message group every FIFO row sends under: a FIFO send carries a
/// `MessageGroupId`, and one group is the strictest case — the group is blocked for as long
/// as any of its messages is in flight, so a drain of it has to take and delete in turn.
const GROUP: &str = "one-group";

/// How the messages of one row reach the queue.
#[derive(Debug, Clone, Copy)]
enum Arrival {
    /// One `SendMessage` per message.
    Sends,
    /// One `SendMessageBatch` carrying every message of the row.
    OneBatch,
    /// One full batch, then one `SendMessage` per remaining message: a queue holding more
    /// than a single batch carries.
    ABatchAndSends,
}

/// Put one message carrying `body` on the queue at `url`.
async fn send_one(router: &MultiServiceRouter, url: &str, fifo: bool, body: &str) {
    let mut request = json!({ "QueueUrl": url, "MessageBody": body });
    if fifo {
        request["MessageGroupId"] = json!(GROUP);
    }
    ok(router, "SendMessage", request).await;
}

/// Put every message of `bodies` on the queue at `url` in ONE `SendMessageBatch`.
async fn send_batch(router: &MultiServiceRouter, url: &str, fifo: bool, bodies: &[String]) {
    if bodies.is_empty() {
        return;
    }
    let entries: Vec<Value> = bodies
        .iter()
        .enumerate()
        .map(|(position, body)| {
            let mut entry = json!({ "Id": format!("e{position}"), "MessageBody": body });
            if fifo {
                entry["MessageGroupId"] = json!(GROUP);
            }
            entry
        })
        .collect();
    ok(
        router,
        "SendMessageBatch",
        json!({ "QueueUrl": url, "Entries": entries }),
    )
    .await;
}

/// Put `bodies` on the queue at `url` the way `how` says.
async fn enqueue(
    router: &MultiServiceRouter,
    url: &str,
    fifo: bool,
    how: Arrival,
    bodies: &[String],
) {
    match how {
        Arrival::Sends => {
            for body in bodies {
                send_one(router, url, fifo, body).await;
            }
        }
        Arrival::OneBatch => send_batch(router, url, fifo, bodies).await,
        Arrival::ABatchAndSends => {
            let split = bodies.len().min(MAX_BATCH_ENTRIES);
            send_batch(router, url, fifo, &bodies[..split]).await;
            for body in &bodies[split..] {
                send_one(router, url, fifo, body).await;
            }
        }
    }
}

/// Take `wanted` messages off the queue at `url`, deleting each one as it comes over, and
/// answer the bodies they carried.
///
/// Deleting in turn is what lets a FIFO group make progress — its next message is handed
/// over only once the one before it has left — and leaves the queue holding nothing, which
/// is the state the row asserts at the end.
async fn drain(router: &MultiServiceRouter, case: &str, url: &str, wanted: usize) -> Vec<String> {
    let deadline = Instant::now() + PATIENCE;
    let mut taken: Vec<String> = Vec::with_capacity(wanted);
    while taken.len() < wanted && Instant::now() < deadline {
        for message in messages(&receive(router, url).await) {
            let handle = message["ReceiptHandle"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a received message must carry a ReceiptHandle: {message}")
            });
            ok(
                router,
                "DeleteMessage",
                json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            )
            .await;
            taken.push(
                message["Body"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a received message must carry a Body: {message}")
                    })
                    .to_string(),
            );
        }
    }
    taken
}

/// One receive off the queue at `url`.
async fn receive(router: &MultiServiceRouter, url: &str) -> Value {
    ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": RECEIVE_WAIT_SECONDS,
        }),
    )
    .await
}

/// The `ApproximateNumberOfMessages` the queue at `url` reports, exactly as the attribute
/// map carries it.
async fn reported_depth(router: &MultiServiceRouter, case: &str, url: &str) -> String {
    let attributes = all_attributes(router, url).await;
    attributes
        .get(AVAILABLE)
        .unwrap_or_else(|| panic!("case {case:?}: no {AVAILABLE} among {attributes:?}"))
        .clone()
}

/// The depth a queue reports is the number of messages a drain of it hands back — for every
/// queue type, however the messages were enqueued and however many there are.
#[tokio::test]
async fn the_reported_depth_is_what_a_drain_hands_back() {
    // (case, a FIFO queue, how the messages were enqueued, how many)
    let rows: [(&str, bool, Arrival, usize); 8] = [
        (
            "a standard queue nothing was sent to",
            false,
            Arrival::Sends,
            0,
        ),
        ("one send to a standard queue", false, Arrival::Sends, 1),
        (
            "three sends to a standard queue",
            false,
            Arrival::Sends,
            3,
        ),
        (
            "one batch of the entries a call carries",
            false,
            Arrival::OneBatch,
            MAX_BATCH_ENTRIES,
        ),
        (
            "more messages than one batch carries",
            false,
            Arrival::ABatchAndSends,
            MAX_BATCH_ENTRIES + 1,
        ),
        ("a FIFO queue nothing was sent to", true, Arrival::Sends, 0),
        ("one send to a FIFO queue", true, Arrival::Sends, 1),
        ("a batch onto a FIFO queue", true, Arrival::OneBatch, 4),
    ];

    for (index, (case, fifo, how, count)) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = if fifo {
            format!("depth-agreement-{index}.fifo")
        } else {
            format!("depth-agreement-{index}")
        };
        let attributes = if fifo {
            // Each body below is its own text, so the token the queue derives from the
            // content is its own too and no send is taken for a duplicate.
            fifo_attributes(&[("ContentBasedDeduplication", "true")])
        } else {
            json!({})
        };
        let url = create_ok(&router, &name, &attributes).await;

        // A queue holding nothing reports the count of nothing, as the plain decimal text a
        // string-valued attribute map carries.
        let empty = reported_depth(&router, case, &url).await;
        assert_eq!(
            empty, "0",
            "case {case:?}: a queue holding nothing must report {AVAILABLE} \"0\", got \
             {empty:?}"
        );

        let bodies: Vec<String> = (0..count).map(|position| format!("event-{position}")).collect();
        enqueue(&router, &url, fifo, how, &bodies).await;

        let reported = reported_depth(&router, case, &url).await;
        assert_eq!(
            reported,
            count.to_string(),
            "case {case:?}: expected {AVAILABLE} to carry the decimal {count}, got {reported:?}"
        );

        // The number it reported is the number a drain really hands back…
        let mut taken = drain(&router, case, &url, count).await;
        taken.sort();
        let mut expected = bodies.clone();
        expected.sort();
        assert_eq!(
            taken, expected,
            "case {case:?}: expected the drain to hand back the {count} message(s) the queue \
             reported, got {taken:?}"
        );

        // …and nothing the attribute did not count is left behind: a further receive hands
        // over no message at all, and every counter is back to nothing.
        let leftover = messages(&receive(&router, &url).await);
        assert!(
            leftover.is_empty(),
            "case {case:?}: a drained queue must hand over nothing more, got {leftover:?}"
        );
        let drained = message_counts(&router, &url).await;
        assert_eq!(
            drained,
            (0, 0, 0),
            "case {case:?}: a drained queue must count no message at all, got {drained:?}"
        );
    }
}
