// SPDX-License-Identifier: CC0-1.0

//! What a message a movement task drives back out of a dead-letter queue arrives as, driven
//! over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared
//! harness in [`super::support`].
//!
//! The rule under test: a message movement task DELIVERS each message it takes into the
//! destination queue, so what arrives there is a new message of that queue — a `MessageId` of
//! its own and none of the delivery history that got it dead-lettered, so its
//! `ApproximateReceiveCount` starts again at 1 and the destination queue's whole
//! `maxReceiveCount` allowance is ahead of it. On a FIFO destination the copy is deduplicated
//! under the identity of the message it recovers: its `MessageDeduplicationId` is the
//! `MessageId` of the message it was made from, so it is delivered however much of the
//! destination's deduplication window the original send still holds — while a PRODUCER's
//! resend under that same live token is still answered with the original send's `MessageId`
//! and enqueues nothing.
//!
//! The rows span what the rule generalises over: the destination queue's TYPE (standard and
//! FIFO) and the delivery allowance the source spends before the message is dead-lettered
//! (one and two), with the deliveries the source made as the control — they are what the
//! arriving copy must carry none of.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    as_map, attribute_count as count, create_ok, emulator, expected_arn, messages, ok,
};

/// How long a row waits for the state the clock and the task owe. Far longer than any row's
/// own schedule, so a slow machine cannot fail a row the emulator is still working through.
const DEADLINE: Duration = Duration::from_secs(20);

/// One delivery of one message: its `(Body, MessageId, Attributes)`.
type Delivered = (String, String, BTreeMap<String, String>);

/// Receive up to one message from the queue at `url`, releasing it at once when `release` so
/// a row can spend an allowance without waiting a window out.
async fn deliver(
    router: &MultiServiceRouter,
    url: &str,
    release: bool,
) -> Option<Delivered> {
    let mut request = json!({
        "QueueUrl": url,
        "MaxNumberOfMessages": 1,
        "WaitTimeSeconds": 1,
        "MessageSystemAttributeNames": ["All"],
    });
    if release {
        request["VisibilityTimeout"] = json!(0);
    }
    let reply = ok(router, "ReceiveMessage", request).await;
    messages(&reply).first().map(|message| {
        (
            message["Body"].as_str().unwrap_or_default().to_string(),
            message["MessageId"].as_str().unwrap_or_default().to_string(),
            as_map(message.get("Attributes").unwrap_or(&Value::Null)),
        )
    })
}

/// A message driven back out of a dead-letter queue arrives as a new message of its
/// destination: a fresh id, a receive count that starts again, and — on a FIFO queue — a
/// deduplication token naming the message it recovers.
#[tokio::test]
async fn a_redriven_message_arrives_as_a_new_message_of_its_destination() {
    // (case, the deliveries the source queue allows, whether the pair is FIFO)
    let rows: &[(&str, i64, bool)] = &[
        ("one delivery allowed, a standard pair", 1, false),
        ("two deliveries allowed, a standard pair", 2, false),
        ("one delivery allowed, a FIFO pair", 1, true),
        ("two deliveries allowed, a FIFO pair", 2, true),
    ];

    for (index, (case, allowed, fifo)) in rows.iter().copied().enumerate() {
        let router = emulator();
        let suffix = if fifo { ".fifo" } else { "" };
        let dead_letter_name = format!("fresh-{index}-dlq{suffix}");
        let source_name = format!("fresh-{index}-source{suffix}");
        let dead_letter_arn = expected_arn(&dead_letter_name);
        let source_arn = expected_arn(&source_name);

        let mut dead_letter_attributes = json!({"VisibilityTimeout": "0"});
        let mut source_attributes = json!({
            "VisibilityTimeout": "0",
            "RedrivePolicy": json!({
                "deadLetterTargetArn": &dead_letter_arn,
                "maxReceiveCount": allowed.to_string(),
            })
            .to_string(),
        });
        if fifo {
            dead_letter_attributes["FifoQueue"] = json!("true");
            source_attributes["FifoQueue"] = json!("true");
            source_attributes["ContentBasedDeduplication"] = json!("false");
        }
        let dead_letter_url = create_ok(&router, &dead_letter_name, &dead_letter_attributes).await;
        let source_url = create_ok(&router, &source_name, &source_attributes).await;

        // The one message, and the token a FIFO producer sent it under: its deduplication
        // window is still open for the whole row, which is what makes the redriven copy's own
        // token the thing under test.
        let body = format!("{case}: the poison message");
        let token = format!("token-{index}");
        let mut send = json!({"QueueUrl": &source_url, "MessageBody": &body});
        if fifo {
            send["MessageGroupId"] = json!("group");
            send["MessageDeduplicationId"] = json!(&token);
        }
        let sent = ok(&router, "SendMessage", send).await;
        let original_id = sent["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a send mints a MessageId, got {sent}"))
            .to_string();

        // Spend the allowance, counting what each delivery of the SOURCE queue reported.
        for delivery in 1..=allowed {
            let (_, delivered_id, attributes) = deliver(&router, &source_url, true)
                .await
                .unwrap_or_else(|| panic!("case {case}: delivery {delivery} handed nothing over"));
            assert_eq!(
                (
                    delivered_id.as_str(),
                    attributes.get("ApproximateReceiveCount").map(String::as_str)
                ),
                (original_id.as_str(), Some(delivery.to_string().as_str())),
                "case {case}: delivery {delivery} must be the message that was sent, counted \
                 as that delivery, got {attributes:?}"
            );
        }

        // The next receive drives it to the dead-letter queue instead of handing it over.
        let deadline = Instant::now() + DEADLINE;
        while count(&router, &dead_letter_url, "ApproximateNumberOfMessages").await < 1 {
            assert!(
                Instant::now() < deadline,
                "case {case}: expected the message to reach the dead-letter queue within \
                 {DEADLINE:?}"
            );
            deliver(&router, &source_url, true).await;
        }

        // Driven back to the queue it came from.
        ok(
            &router,
            "StartMessageMoveTask",
            json!({"SourceArn": &dead_letter_arn, "DestinationArn": &source_arn}),
        )
        .await;
        let deadline = Instant::now() + DEADLINE;
        let (delivered, moved_id, attributes) = loop {
            assert!(
                Instant::now() < deadline,
                "case {case}: expected the task to drive the message back within {DEADLINE:?}"
            );
            if let Some(delivered) = deliver(&router, &source_url, false).await {
                break delivered;
            }
        };

        assert_eq!(
            delivered, body,
            "case {case}: the redriven message must carry the body it was sent with"
        );
        assert_ne!(
            moved_id, original_id,
            "case {case}: a redriven message is a new message, so it is delivered under an id \
             of its own"
        );
        assert_eq!(
            attributes.get("ApproximateReceiveCount").map(String::as_str),
            Some("1"),
            "case {case}: a redriven message starts its deliveries again, got {attributes:?}"
        );
        if fifo {
            assert_eq!(
                attributes.get("MessageDeduplicationId").map(String::as_str),
                Some(original_id.as_str()),
                "case {case}: the copy is deduplicated under the identity of the message it \
                 recovers, got {attributes:?}"
            );
        }

        // The producer's own resend under the token it sent the message with is still the
        // deduplicated send it always was: the original send's id, and nothing enqueued.
        if fifo {
            let before = count(&router, &source_url, "ApproximateNumberOfMessages").await;
            let resend = ok(
                &router,
                "SendMessage",
                json!({
                    "QueueUrl": &source_url,
                    "MessageBody": &body,
                    "MessageGroupId": "group",
                    "MessageDeduplicationId": &token,
                }),
            )
            .await;
            assert_eq!(
                resend["MessageId"].as_str(),
                Some(original_id.as_str()),
                "case {case}: a resend inside the deduplication window answers for the send \
                 the token already admitted, got {resend}"
            );
            let held = count(&router, &source_url, "ApproximateNumberOfMessages").await;
            assert_eq!(
                held, before,
                "case {case}: a deduplicated resend enqueues nothing, so the queue holds the \
                 {before} message(s) it held before it, got {held}"
            );
        }
    }
}
