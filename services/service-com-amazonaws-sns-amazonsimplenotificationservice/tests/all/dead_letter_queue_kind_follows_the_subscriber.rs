// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the KIND of queue a subscription's dead-letter queue may be, driven
//! over the wire through the router the emulator serves in production.
//!
//! The RULE asserted here: a FIFO queue takes a message only from a sender that states the
//! ordering members a FIFO queue requires, so the dead-letter queue a FIFO SUBSCRIPTION's
//! `RedrivePolicy` names has to be a FIFO queue — and which subscriptions are FIFO ones is
//! said by their own ENDPOINT, not by the kind of the topic they are subscriptions of. A FIFO
//! topic delivers to a standard queue, and such a subscriber is a standard one; a standard
//! subscriber holds its undeliverable messages in whichever queue its policy names. A FIFO
//! subscriber named a target of any other kind is refused `InvalidParameter` (HTTP 400,
//! `smithy_query(query="operation", operation="Subscribe")`) with the sentence stating which
//! queue kind that subscription has to use, and nothing is written.
//!
//! The rows differ along what the rule generalises over: the kind of the TOPIC, the kind of the
//! subscribed ENDPOINT and the kind of the dead-letter queue — every combination the topology
//! rules admit, including the pairings the topic's kind alone would get wrong (a standard queue
//! subscribed to a FIFO topic, with a standard dead-letter queue) and the one the subscriber's
//! kind alone would (a standard subscriber with a FIFO dead-letter queue, which SNS accepts).

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The code SNS names a refusal of a parameter by.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The reason SNS states for the dead-letter queue of a FIFO subscription that is not a FIFO
/// queue. A subscription that is NOT a FIFO one states no such requirement: its dead-letter
/// queue may be of either kind. Recorded evidence: a standard SQS subscriber naming a FIFO
/// dead-letter queue answers with a subscription ARN.
const FOR_FIFO: &str = "must use a FIFO queue as DLQ for a FIFO Subscription to a FIFO Topic.";

/// A `RedrivePolicy` naming `queue_arn` as the dead-letter target.
fn redrive(queue_arn: &str) -> String {
    format!(r#"{{"deadLetterTargetArn":"{queue_arn}"}}"#)
}

/// One row: the case, the topic's name, the subscribed endpoint, the dead-letter queue, and
/// the reason the write is refused with (`None` when the kinds agree).
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);

const STANDARD_DLQ: &str = "arn:aws:sqs:us-east-1:000000000000:held-plain";
const FIFO_DLQ: &str = "arn:aws:sqs:us-east-1:000000000000:held-ordered.fifo";

const ROWS: &[Row] = &[
    (
        "a standard queue on a standard topic with a standard DLQ",
        "dlq-standard-topic",
        "arn:aws:sqs:us-east-1:000000000000:plain-sub",
        STANDARD_DLQ,
        None,
    ),
    (
        "a standard queue on a standard topic with a FIFO DLQ",
        "dlq-standard-topic-two",
        "arn:aws:sqs:us-east-1:000000000000:plain-sub-two",
        FIFO_DLQ,
        None,
    ),
    (
        "a FIFO queue on a FIFO topic with a FIFO DLQ",
        "dlq-ordered-topic.fifo",
        "arn:aws:sqs:us-east-1:000000000000:ordered-sub.fifo",
        FIFO_DLQ,
        None,
    ),
    (
        "a FIFO queue on a FIFO topic with a standard DLQ",
        "dlq-ordered-topic-two.fifo",
        "arn:aws:sqs:us-east-1:000000000000:ordered-sub-two.fifo",
        STANDARD_DLQ,
        Some(FOR_FIFO),
    ),
    (
        "a STANDARD queue on a FIFO topic with a standard DLQ",
        "dlq-ordered-topic-three.fifo",
        "arn:aws:sqs:us-east-1:000000000000:plain-sub-three",
        STANDARD_DLQ,
        None,
    ),
    (
        "a STANDARD queue on a FIFO topic with a FIFO DLQ",
        "dlq-ordered-topic-four.fifo",
        "arn:aws:sqs:us-east-1:000000000000:plain-sub-four",
        FIFO_DLQ,
        None,
    ),
];

/// The attribute value `arn`'s subscription reports for `name`, or `None` when it reports
/// none.
async fn reported(sns: &Sns, arn: &str, name: &str) -> Option<String> {
    attribute_map(
        &sns.call("GetSubscriptionAttributes", &[("SubscriptionArn", arn)])
            .await,
    )
    .get(name)
    .cloned()
}

/// A subscription's dead-letter queue is a queue of the SUBSCRIPTION's own kind, through
/// `Subscribe`'s attribute map and through `SetSubscriptionAttributes`' named attribute alike.
#[tokio::test]
async fn a_dead_letter_queue_is_of_the_subscriptions_own_kind() {
    let sns = Sns::new();

    for (case, topic_name, endpoint, dead_letter, reason) in ROWS {
        let topic = sns.topic(topic_name).await;
        let policy = redrive(dead_letter);

        // Through `Subscribe`, which reads the attribute out of its `Attributes` MAP.
        let subscribed = sns
            .call(
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", "sqs"),
                    ("Endpoint", endpoint),
                    ("Attributes.entry.1.key", "RedrivePolicy"),
                    ("Attributes.entry.1.value", &policy),
                    ("ReturnSubscriptionArn", "true"),
                ],
            )
            .await;
        match reason {
            None => {
                assert_eq!(
                    subscribed.status, 200,
                    "case {case:?}: expected 200, got {} / {}",
                    subscribed.status, subscribed.body
                );
                let arn = subscribed.element("SubscriptionArn").unwrap_or_else(|| {
                    panic!("case {case:?}: no SubscriptionArn in {}", subscribed.body)
                });
                // A same-account `sqs` endpoint needs no confirmation, so the subscription
                // reads back as confirmed and holding the policy it was given.
                assert_eq!(
                    reported(&sns, &arn, "PendingConfirmation").await.as_deref(),
                    Some("false"),
                    "case {case:?}: the subscription must read back confirmed"
                );
                assert_eq!(
                    reported(&sns, &arn, "RedrivePolicy").await.as_deref(),
                    Some(policy.as_str()),
                    "case {case:?}: the policy must read back as it was written"
                );
            }
            Some(reason) => {
                assert_eq!(
                    subscribed.status, 400,
                    "case {case:?}: expected 400, got {} / {}",
                    subscribed.status, subscribed.body
                );
                assert_eq!(
                    subscribed.code(),
                    INVALID_PARAMETER,
                    "case {case:?}: expected {INVALID_PARAMETER}, got {}",
                    subscribed.body
                );
                assert_eq!(
                    subscribed.element("Message").as_deref(),
                    Some(
                        format!("Invalid parameter: Attributes Reason: RedrivePolicy: {reason}")
                            .as_str()
                    ),
                    "case {case:?}: unexpected sentence, got {}",
                    subscribed.body
                );
                // Nothing was written: the endpoint holds no subscription of this topic at
                // all, so a later caller sees none.
                let listed = sns
                    .call("ListSubscriptionsByTopic", &[("TopicArn", &topic)])
                    .await;
                assert!(
                    !listed.elements("Endpoint").iter().any(|held| held == endpoint),
                    "case {case:?}: the refused Subscribe must create no subscription, got {}",
                    listed.body
                );
            }
        }

        // And through `SetSubscriptionAttributes`, which is given the attribute BY NAME: the
        // same rule, stated without the `Attributes` frame, on a subscription of the same
        // endpoint KIND that holds no policy yet — so the queue's name keeps the suffix that
        // says which kind it is.
        let named_endpoint = match endpoint.strip_suffix(".fifo") {
            Some(stem) => format!("{stem}-named.fifo"),
            None => format!("{endpoint}-named"),
        };
        let plain = sns
            .call(
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", "sqs"),
                    ("Endpoint", &named_endpoint),
                    ("ReturnSubscriptionArn", "true"),
                ],
            )
            .await;
        assert_eq!(
            plain.status, 200,
            "case {case:?}: the plain Subscribe expected 200, got {} / {}",
            plain.status, plain.body
        );
        let arn = plain
            .element("SubscriptionArn")
            .unwrap_or_else(|| panic!("case {case:?}: no SubscriptionArn in {}", plain.body));
        let written = sns
            .call(
                "SetSubscriptionAttributes",
                &[
                    ("SubscriptionArn", &arn),
                    ("AttributeName", "RedrivePolicy"),
                    ("AttributeValue", &policy),
                ],
            )
            .await;
        match reason {
            None => {
                assert_eq!(
                    written.status, 200,
                    "case {case:?} through SetSubscriptionAttributes: expected 200, got {} / {}",
                    written.status, written.body
                );
                assert_eq!(
                    reported(&sns, &arn, "RedrivePolicy").await.as_deref(),
                    Some(policy.as_str()),
                    "case {case:?} through SetSubscriptionAttributes: the policy must read \
                     back as it was written"
                );
            }
            Some(reason) => {
                assert_eq!(
                    written.status, 400,
                    "case {case:?} through SetSubscriptionAttributes: expected 400, got {} / {}",
                    written.status, written.body
                );
                assert_eq!(
                    written.element("Message").as_deref(),
                    Some(format!("Invalid parameter: RedrivePolicy: {reason}").as_str()),
                    "case {case:?} through SetSubscriptionAttributes: unexpected sentence, \
                     got {}",
                    written.body
                );
                assert_eq!(
                    reported(&sns, &arn, "RedrivePolicy").await,
                    None,
                    "case {case:?}: a refused write must leave the subscription holding no \
                     policy"
                );
            }
        }
    }
}
