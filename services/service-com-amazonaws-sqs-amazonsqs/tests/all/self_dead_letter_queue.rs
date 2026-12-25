// SPDX-License-Identifier: CC0-1.0

//! What a queue that is its OWN dead-letter queue does with a message whose deliveries are
//! spent, driven over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through
//! the shared harness in [`super::support`].
//!
//! The rule under test: a message whose queue has delivered it as often as that queue's
//! `RedrivePolicy` allows is moved to the dead-letter queue the policy names — and a queue
//! whose policy names ITSELF is moved to as any other target is: the message leaves the queue
//! and arrives in it again, stamped with the ARN of the queue it was moved out of (which a
//! receive reports under `DeadLetterQueueSourceArn`) and with that queue's own delivery count
//! starting afresh, so it stays receivable. On a self-dead-lettering queue that stamp is the
//! only signal a consumer has that the message it is being handed was dead-lettered, because
//! the queue it was moved to is the queue it was already in.
//!
//! The rows span what the rule generalises over: the delivery allowance the policy spends
//! before the move (1, 2 and 3) and both queue types, with the deliveries BEFORE the move as
//! the control — a message whose allowance is not spent names no source at all.
//!
//! The visibility window is driven by receiving under `VisibilityTimeout: 0`, so no row waits
//! a timeout out.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    as_map, attribute_count, create_ok, emulator, expected_arn, fifo_attributes, messages, ok,
};

/// The attribute that names the queue a message was dead-lettered from. One of the values
/// `MessageSystemAttributeName` publishes — source: `smithy_query(query="shape",
/// shape="MessageSystemAttributeName")` on this crate's model.
const SOURCE_ARN: &str = "DeadLetterQueueSourceArn";

/// How long a row waits for the move the clock and the policy owe. Far longer than any row's
/// own schedule, so a slow machine cannot fail a row the emulator is still working through.
const DEADLINE: Duration = Duration::from_secs(20);

/// One delivery of the one message the queue at `url` holds: its `(Body, Attributes)`, or
/// `None` when the receive handed nothing over.
///
/// Every delivery releases the message at once (`VisibilityTimeout: 0`), which is what spends
/// the allowance without waiting a window out.
async fn deliver(
    router: &MultiServiceRouter,
    url: &str,
) -> Option<(String, std::collections::BTreeMap<String, String>)> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 1,
            "WaitTimeSeconds": 1,
            "VisibilityTimeout": 0,
            "MessageSystemAttributeNames": ["All"],
        }),
    )
    .await;
    messages(&reply).first().map(|message| {
        (
            message["Body"].as_str().unwrap_or_default().to_string(),
            as_map(message.get("Attributes").unwrap_or(&Value::Null)),
        )
    })
}

/// A message that exhausts its allowance on a queue that is its own dead-letter queue stays
/// receivable there and names that queue as the one it was dead-lettered from.
#[tokio::test]
async fn a_self_dead_lettering_queue_stamps_the_message_it_dead_letters_into_itself() {
    // (case, the deliveries the policy allows, whether the queue is a FIFO one)
    let rows: &[(&str, i64, bool)] = &[
        ("one delivery allowed, a standard queue", 1, false),
        ("two deliveries allowed, a standard queue", 2, false),
        ("three deliveries allowed, a standard queue", 3, false),
        ("one delivery allowed, a FIFO queue", 1, true),
        ("two deliveries allowed, a FIFO queue", 2, true),
    ];

    for (index, (case, allowed, fifo)) in rows.iter().copied().enumerate() {
        let router = emulator();
        let suffix = if fifo { ".fifo" } else { "" };
        let name = format!("selfdlq-{index}{suffix}");
        let arn = expected_arn(&name);
        let mut attributes = if fifo { fifo_attributes(&[]) } else { json!({}) };
        attributes["VisibilityTimeout"] = json!("0");
        let url = create_ok(&router, &name, &attributes).await;
        // The queue drives its own messages to ITSELF: its `RedrivePolicy` names its own ARN,
        // which is a target that exists only once the queue does — so the policy is written
        // onto the queue rather than supplied at the create.
        ok(
            &router,
            "SetQueueAttributes",
            json!({
                "QueueUrl": &url,
                "Attributes": {
                    "RedrivePolicy": json!({
                        "deadLetterTargetArn": &arn,
                        "maxReceiveCount": allowed.to_string(),
                    })
                    .to_string(),
                },
            }),
        )
        .await;

        let body = format!("{case}: the poison message");
        let mut send = json!({"QueueUrl": &url, "MessageBody": &body});
        if fifo {
            send["MessageGroupId"] = json!("group");
            send["MessageDeduplicationId"] = json!(format!("token-{index}"));
        }
        ok(&router, "SendMessage", send).await;

        // Up to the allowance, the message is an ordinary one: nothing has dead-lettered it,
        // so it names no source queue.
        for delivery in 1..=allowed {
            let (delivered, attributes) = deliver(&router, &url)
                .await
                .unwrap_or_else(|| panic!("case {case}: delivery {delivery} handed nothing over"));
            assert_eq!(
                (delivered.as_str(), attributes.get(SOURCE_ARN)),
                (body.as_str(), None),
                "case {case}: delivery {delivery} of {allowed} is before the move, so the \
                 message names no source, got {attributes:?}"
            );
        }

        // Past it, the queue moves the message to the dead-letter queue its policy names —
        // itself — and the message arrives stamped with the queue it was moved out of.
        let deadline = Instant::now() + DEADLINE;
        let stamped = loop {
            assert!(
                Instant::now() < deadline,
                "case {case}: expected the move the policy owes within {DEADLINE:?}"
            );
            if let Some((delivered, attributes)) = deliver(&router, &url).await {
                if let Some(source) = attributes.get(SOURCE_ARN) {
                    assert_eq!(
                        delivered, body,
                        "case {case}: the stamped message must be the one sent"
                    );
                    break source.clone();
                }
            }
        };
        assert_eq!(
            stamped, arn,
            "case {case}: expected the dead-lettered message to name {arn}, got {stamped}"
        );

        // And it is still the queue's to hand over: a self-dead-lettering queue keeps the
        // message receivable, with the allowance its new arrival starts with.
        let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
        assert_eq!(
            held, 1,
            "case {case}: the queue must still hold the message it dead-lettered into \
             itself, got {held}"
        );
        let (again, attributes) = deliver(&router, &url)
            .await
            .unwrap_or_else(|| panic!("case {case}: the dead-lettered message must stay \
                                       receivable"));
        assert_eq!(
            (again.as_str(), attributes.get(SOURCE_ARN).map(String::as_str)),
            (body.as_str(), Some(arn.as_str())),
            "case {case}: the message must be handed over again, still naming its source, \
             got {attributes:?}"
        );
    }
}

/// The same queue with no `RedrivePolicy` of its own is the control: its messages are handed
/// over as often as a consumer asks and never name a source queue.
#[tokio::test]
async fn a_queue_that_dead_letters_nowhere_stamps_nothing() {
    let router = emulator();
    let url = create_ok(&router, "selfdlq-control", &json!({"VisibilityTimeout": "0"})).await;
    let body = "the control message".to_string();
    ok(
        &router,
        "SendMessage",
        json!({"QueueUrl": &url, "MessageBody": &body}),
    )
    .await;

    for delivery in 1..=4 {
        let (delivered, attributes) = deliver(&router, &url)
            .await
            .unwrap_or_else(|| panic!("case the control: delivery {delivery} handed nothing over"));
        assert_eq!(
            (delivered.as_str(), attributes.get(SOURCE_ARN)),
            (body.as_str(), None),
            "case the control: delivery {delivery} must name no source, got {attributes:?}"
        );
    }
}
