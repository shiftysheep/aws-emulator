// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for RELEASING A MESSAGE A PURGE TOOK, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! The rule under test: **a `ChangeMessageVisibility` carrying a receipt handle whose message
//! a `PurgeQueue` discarded is ACCEPTED — HTTP 200, and the entry's own success in a batch —
//! and changes nothing: the purge already took the message, so the release has nothing left to
//! do and nothing to tell the caller to repair.** "`PurgeQueue` deletes available messages in a
//! queue (including in-flight messages)" and "you can't retrieve any messages deleted from a
//! queue", so the purge — not the consumer holding the handle — is what ended that delivery; a
//! consumer releasing its in-flight work after a purge (a normal shutdown or abort path) is
//! doing exactly what it should and must not take a hard error it has to special-case.
//!
//! The rows span what the rule generalises over: the QUEUE TYPE (standard and FIFO), how many
//! messages the purge took, the TIMEOUT the release asks for (zero, which is how a consumer
//! hands work straight back, and a span of its own), the OPERATION (the single release and the
//! batch), and — the other half of the rule — that nothing is delivered afterwards until a
//! fresh send, which is what distinguishes an accepted no-op from a release that put a message
//! back.
//!
//! The handle of a message a DELETE took keeps its refusal, which
//! [`super::visibility_change`]'s table pins: a delete is the consumer's own doing, where a
//! purge is the queue's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    call, create_ok, emulator, error_code, fifo_attributes, message_counts, messages, ok,
};

/// One row of the table.
struct Row {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    /// Whether the queue is a FIFO queue.
    fifo: bool,
    /// How many messages are sent, received and then purged.
    held: usize,
    /// The `VisibilityTimeout` the release asks for.
    timeout: i64,
}

/// Every row of the table.
const ROWS: &[Row] = &[
    Row {
        case: "a standard queue, one message released to zero",
        fifo: false,
        held: 1,
        timeout: 0,
    },
    Row {
        case: "a standard queue, three messages released for a span of their own",
        fifo: false,
        held: 3,
        timeout: 30,
    },
    Row {
        case: "a FIFO queue, one message released to zero",
        fifo: true,
        held: 1,
        timeout: 0,
    },
    Row {
        case: "a FIFO queue, two messages released for a span of their own",
        fifo: true,
        held: 2,
        timeout: 600,
    },
];

/// Send `held` messages to the queue at `url`; a FIFO send names a message group of its own
/// per message, so every one of them can be handed over at once.
async fn fill(router: &MultiServiceRouter, url: &str, fifo: bool, held: usize) {
    for index in 0..held {
        let mut body = json!({
            "QueueUrl": url,
            "MessageBody": format!("purged-release-{index}"),
        });
        if fifo {
            body["MessageGroupId"] = json!(format!("group-{index}"));
            body["MessageDeduplicationId"] = json!(format!("token-{index}"));
        }
        let _ = ok(router, "SendMessage", body).await;
    }
}

/// Take every message the queue at `url` holds, and answer the receipt handles it minted.
async fn in_flight_handles(router: &MultiServiceRouter, url: &str, wanted: usize) -> Vec<String> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({"QueueUrl": url, "MaxNumberOfMessages": 10, "VisibilityTimeout": 600}),
    )
    .await;
    let handles: Vec<String> = messages(&reply)
        .iter()
        .map(|message| {
            message["ReceiptHandle"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        handles.len(),
        wanted,
        "case the receive from {url}: expected {wanted} handles, got {reply}"
    );
    handles
}

/// A release carrying the handle of a message the purge took is served, and the queue stays
/// empty: the accepted call put nothing back.
#[tokio::test]
async fn a_release_of_a_purged_message_is_accepted_and_delivers_nothing() {
    for (index, row) in ROWS.iter().enumerate() {
        let router = emulator();
        let suffix = if row.fifo { ".fifo" } else { "" };
        let attributes = if row.fifo {
            fifo_attributes(&[])
        } else {
            json!({})
        };
        let url = create_ok(
            &router,
            &format!("purged-release-{index}{suffix}"),
            &attributes,
        )
        .await;
        fill(&router, &url, row.fifo, row.held).await;
        let handles = in_flight_handles(&router, &url, row.held).await;

        let _ = ok(&router, "PurgeQueue", json!({"QueueUrl": &url})).await;

        for handle in &handles {
            let (status, answer) = call(
                &router,
                "ChangeMessageVisibility",
                &json!({
                    "QueueUrl": &url,
                    "ReceiptHandle": handle,
                    "VisibilityTimeout": row.timeout,
                }),
            )
            .await;
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (200, "<no __type>"),
                "case {}: the release of a purged message must be served, got {status} with \
                 {answer}",
                row.case
            );
        }

        // Nothing came back: the queue the purge emptied is still empty, and a receive hands
        // nothing over.
        assert_eq!(
            message_counts(&router, &url).await,
            (0, 0, 0),
            "case {}: an accepted release must put no message back",
            row.case
        );
        let handed = messages(
            &ok(
                &router,
                "ReceiveMessage",
                json!({"QueueUrl": &url, "MaxNumberOfMessages": 10}),
            )
            .await,
        );
        assert!(
            handed.is_empty(),
            "case {}: a receive after the release must hand nothing over, got {handed:?}",
            row.case
        );

        // And the queue still works: a fresh send is delivered, so the accepted release left
        // the queue usable rather than merely quiet.
        fill(&router, &url, row.fifo, 1).await;
        let handed = messages(
            &ok(
                &router,
                "ReceiveMessage",
                json!({"QueueUrl": &url, "MaxNumberOfMessages": 10}),
            )
            .await,
        );
        assert_eq!(
            handed.len(),
            1,
            "case {}: a send after the purge must be delivered, got {handed:?}",
            row.case
        );
    }
}

/// The same handle in a BATCH release is that entry's own success, beside an entry naming a
/// handle no receive of this queue ever minted, which still fails.
#[tokio::test]
async fn a_batched_release_of_a_purged_message_succeeds_for_that_entry() {
    let router = emulator();
    let url = create_ok(&router, "purged-release-batch", &json!({})).await;
    fill(&router, &url, false, 2).await;
    let handles = in_flight_handles(&router, &url, 2).await;

    let _ = ok(&router, "PurgeQueue", json!({"QueueUrl": &url})).await;

    let answered = ok(
        &router,
        "ChangeMessageVisibilityBatch",
        json!({
            "QueueUrl": &url,
            "Entries": [
                {"Id": "purged-0", "ReceiptHandle": &handles[0], "VisibilityTimeout": 0},
                {"Id": "purged-1", "ReceiptHandle": &handles[1], "VisibilityTimeout": 30},
                {"Id": "unissued", "ReceiptHandle": "no-such-handle", "VisibilityTimeout": 30},
            ],
        }),
    )
    .await;

    assert_eq!(
        reported_ids(&answered, "Successful"),
        vec!["purged-0".to_string(), "purged-1".to_string()],
        "case the batch: every purged handle must be its entry's own success, got {answered}"
    );
    assert_eq!(
        reported_ids(&answered, "Failed"),
        vec!["unissued".to_string()],
        "case the batch: a handle no receive minted must still fail, got {answered}"
    );
    assert_eq!(
        message_counts(&router, &url).await,
        (0, 0, 0),
        "case the batch: the accepted entries must put no message back"
    );
}

/// The `Id`s one member of a batch answer reports, in the order it reports them.
fn reported_ids(answer: &Value, member: &str) -> Vec<String> {
    answer
        .get(member)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["Id"].as_str())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}
