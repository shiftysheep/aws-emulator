// SPDX-License-Identifier: CC0-1.0

//! What a receive reports under `MessageDeduplicationId`, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! THE RULE, from the attribute's own entry in `ReceiveMessage`'s
//! `MessageSystemAttributeNames` documentation ("`MessageDeduplicationId` – Returns the value
//! provided by the producer that calls the `SendMessage` action",
//! `smithy_query(query="doc", shape="ReceiveMessageRequest", member="MessageSystemAttributeNames")`):
//! the value reported is the one the PRODUCER of that message provided, reported unchanged for
//! as long as the queue holds it. A message whose producer provided no such value has none to
//! report: a queue with `ContentBasedDeduplication` DERIVES a token from the body to
//! deduplicate the send with, and that token is the queue's own bookkeeping rather than a
//! value any producer chose, so it is not reported as one.
//!
//! A dead-letter move ENQUEUES the message in another queue, identity and all, so the value
//! its sender provided travels with it; a FIFO dead-letter queue taking in a message whose
//! sender named none records the identity it took the message in under, because no message of
//! a FIFO queue is held without a deduplication id. A digest of the body is never reported
//! either way.
//!
//! Why that matters to a client: a consumer correlates a received message with the
//! deduplication id its producer chose — an idempotency key, an upstream event id — so a
//! value the producer never wrote identifies nothing the sender knows about.
//!
//! The rows span what the rule generalises over: whether the producer provided a value, the
//! FORM of the value it provided (a plain token, punctuation, the published maximum length),
//! whether the queue derives tokens from the body, which operation sent the message
//! (`SendMessage` and `SendMessageBatch`) and whether the message was read from the queue it
//! was sent to or from a dead-letter queue a `RedrivePolicy` moved it to.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    as_map, attribute_count, create_ok, emulator, expected_arn, fifo_attributes, messages, ok,
};

/// The token `ContentBasedDeduplication` derives for a body, re-derived here from the rule the
/// member documents — "Amazon SQS uses a SHA-256 hash to generate the MessageDeduplicationId
/// using the body of the message (but not the attributes of the message)" — rather than from
/// the emulator's own helper, so a row cannot pass because both sides share a mistake.
fn content_token(body: &str) -> String {
    hex::encode(Sha256::digest(body.as_bytes()))
}

/// The attribute under test.
const REPORTED: &str = "MessageDeduplicationId";

/// "The maximum length of MessageDeduplicationId is 128 characters"
/// (`SendMessageRequest$MessageDeduplicationId`), so a value at that bound is one a producer
/// may provide and one a receive must report back whole.
const MAX_TOKEN_LENGTH: usize = 128;

/// How long a row waits for the state the clock and a redrive owe. Far longer than any row's
/// own schedule, so a slow machine cannot fail a row the emulator is still working through.
const DEADLINE: Duration = Duration::from_secs(20);

/// Receive one message from the queue at `url`, asking for every system attribute.
async fn received_message(router: &MultiServiceRouter, url: &str) -> Option<Value> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 1,
            "VisibilityTimeout": 0,
            "MessageSystemAttributeNames": ["All"],
        }),
    )
    .await;
    messages(&reply).first().cloned()
}

/// The same, as the `Attributes` map of the message handed over.
async fn received_attributes(
    router: &MultiServiceRouter,
    url: &str,
) -> Option<BTreeMap<String, String>> {
    received_message(router, url)
        .await
        .map(|message| as_map(message.get("Attributes").unwrap_or(&Value::Null)))
}

/// RULE: the value reported is the one the producer provided, and a message whose producer
/// provided none reports none.
#[tokio::test]
async fn a_receive_reports_the_deduplication_id_its_producer_provided() {
    let at_the_bound = "d".repeat(MAX_TOKEN_LENGTH);
    // (case, whether the queue derives tokens from the body, the value the producer provides,
    // what the receive must report)
    let rows: &[(&str, bool, Option<&str>, Option<&str>)] = &[
        (
            "a plain token the producer provided",
            false,
            Some("idempotency-key-1"),
            Some("idempotency-key-1"),
        ),
        (
            "a token of punctuation the producer provided",
            false,
            Some("!-_."),
            Some("!-_."),
        ),
        (
            "a token at the published maximum length",
            false,
            Some(at_the_bound.as_str()),
            Some(at_the_bound.as_str()),
        ),
        (
            "a token the producer provided to a content-deduplicating queue",
            true,
            Some("upstream-event-7"),
            Some("upstream-event-7"),
        ),
        (
            "a send whose producer provided none, deduplicated by content",
            true,
            None,
            None,
        ),
    ];

    for (index, (case, content_based, provided, expected)) in rows.iter().copied().enumerate() {
        let router = emulator();
        let attributes = if content_based {
            fifo_attributes(&[("ContentBasedDeduplication", "true")])
        } else {
            fifo_attributes(&[])
        };
        let url = create_ok(&router, &format!("reported-token-{index}.fifo"), &attributes).await;

        let mut request = json!({
            "QueueUrl": url,
            "MessageBody": format!("body for {case}"),
            "MessageGroupId": "group",
        });
        if let Some(provided) = provided {
            request[REPORTED] = json!(provided);
        }
        ok(&router, "SendMessage", request).await;

        let reported = received_attributes(&router, &url)
            .await
            .unwrap_or_else(|| panic!("case {case}: the queue handed no message over"));
        assert_eq!(
            reported.get(REPORTED).map(String::as_str),
            expected,
            "case {case}: {REPORTED} must report {expected:?}, got {reported:?}"
        );
    }
}

/// The same rule through the batch form: each entry is a send of its own, so what the entry
/// provided is what the message it enqueued reports.
#[tokio::test]
async fn a_batch_entry_reports_the_deduplication_id_the_entry_provided() {
    let case = "a batch of a provided token beside one deduplicated by content";
    let router = emulator();
    let url = create_ok(
        &router,
        "reported-token-batch.fifo",
        &fifo_attributes(&[("ContentBasedDeduplication", "true")]),
    )
    .await;

    ok(
        &router,
        "SendMessageBatch",
        json!({
            "QueueUrl": url,
            "Entries": [
                {
                    "Id": "provided",
                    "MessageBody": "the entry that provided one",
                    "MessageGroupId": "provided",
                    "MessageDeduplicationId": "batch-key-1",
                },
                {
                    "Id": "derived",
                    "MessageBody": "the entry that provided none",
                    "MessageGroupId": "derived",
                },
            ],
        }),
    )
    .await;

    // Each group holds one message, and each is read under the token its own entry provided.
    let mut reported: BTreeMap<String, Option<String>> = BTreeMap::new();
    for _ in 0..2 {
        let Some(attributes) = received_attributes(&router, &url).await else {
            break;
        };
        reported.insert(
            attributes
                .get("MessageGroupId")
                .cloned()
                .unwrap_or_default(),
            attributes.get(REPORTED).cloned(),
        );
    }
    assert_eq!(
        reported.get("provided").cloned().flatten().as_deref(),
        Some("batch-key-1"),
        "case {case}: the entry that provided a token must report it, got {reported:?}"
    );
    assert_eq!(
        reported.get("derived"),
        Some(&None),
        "case {case}: the entry that provided none must report none, got {reported:?}"
    );
}

/// A dead-letter move ENQUEUES the message in the dead-letter queue, identity and all, so the
/// value its sender provided travels with it and is what a consumer of that queue reads. A
/// message whose sender provided none — one its own queue derived a token for from the body —
/// is taken into a FIFO dead-letter queue under the identity of the message the copy was made
/// from, because no message of a FIFO queue is held without a deduplication id; what is never
/// reported either way is a digest of the body.
///
/// The rows span how the producer's own send stood: one that provided a token of its own, and
/// one a content-deduplicating queue derived a token for.
#[tokio::test]
async fn a_dead_lettered_message_reports_the_token_its_sender_provided() {
    // (case, whether the queues derive tokens from the body, the token the producer provided)
    let rows: &[(&str, bool, Option<&str>)] = &[
        (
            "a producer that provided a token of its own",
            false,
            Some("poison-key-1"),
        ),
        ("a send deduplicated by content", true, None),
    ];

    for (index, (case, content_based, provided)) in rows.iter().copied().enumerate() {
        let router = emulator();
        let dead_letter_name = format!("reported-token-dlq-{index}.fifo");
        let dead_letter_arn = expected_arn(&dead_letter_name);
        let mut dead_letter_attributes = fifo_attributes(&[]);
        let mut source_attributes = fifo_attributes(&[
            ("VisibilityTimeout", "0"),
            (
                "RedrivePolicy",
                &json!({
                    "deadLetterTargetArn": &dead_letter_arn,
                    "maxReceiveCount": "1",
                })
                .to_string(),
            ),
        ]);
        if content_based {
            dead_letter_attributes["ContentBasedDeduplication"] = json!("true");
            source_attributes["ContentBasedDeduplication"] = json!("true");
        }
        let dead_letter_url = create_ok(&router, &dead_letter_name, &dead_letter_attributes).await;
        let source_url = create_ok(
            &router,
            &format!("reported-token-source-{index}.fifo"),
            &source_attributes,
        )
        .await;

        let mut request = json!({
            "QueueUrl": &source_url,
            "MessageBody": format!("the poison message for {case}"),
            "MessageGroupId": "group",
        });
        if let Some(provided) = provided {
            request[REPORTED] = json!(provided);
        }
        ok(&router, "SendMessage", request).await;

        // Spend the one delivery the source queue allows, then keep polling until the redrive
        // the next receive owes has moved the message across.
        let deadline = Instant::now() + DEADLINE;
        while attribute_count(&router, &dead_letter_url, "ApproximateNumberOfMessages").await < 1 {
            assert!(
                Instant::now() < deadline,
                "case {case}: expected the message to reach the dead-letter queue within \
                 {DEADLINE:?}"
            );
            received_attributes(&router, &source_url).await;
        }

        let message = received_message(&router, &dead_letter_url)
            .await
            .unwrap_or_else(|| panic!("case {case}: the dead-letter queue handed no message over"));
        let message_id = message["MessageId"].as_str().unwrap_or_default().to_string();
        let reported = as_map(message.get("Attributes").unwrap_or(&Value::Null));
        let expected = provided.unwrap_or(message_id.as_str());
        assert_eq!(
            reported.get(REPORTED).map(String::as_str),
            Some(expected),
            "case {case}: the dead-lettered message must report {expected:?} — its sender's own \
             value, or the identity it was taken in under where the sender named none — got \
             {reported:?}"
        );
        // And never a digest of the body, which is what the queue deduplicated the send with
        // when the sender named nothing.
        assert_ne!(
            reported.get(REPORTED).map(String::as_str),
            Some(content_token(&format!("the poison message for {case}")).as_str()),
            "case {case}: a token the queue derived from the body is no value any producer \
             provided, got {reported:?}"
        );
    }
}
