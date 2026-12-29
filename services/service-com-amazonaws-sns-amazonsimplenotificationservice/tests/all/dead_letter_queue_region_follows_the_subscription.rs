// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHERE the dead-letter queue of a subscription may live.
//!
//! The RULE asserted here: "RedrivePolicy – When specified, sends undeliverable messages to
//! the specified Amazon SQS dead-letter queue" (`SubscribeInput$Attributes` doc), and SNS
//! sends to that queue from the region the subscription lives in — the region its topic's
//! ARN names — so a `deadLetterTargetArn` naming a queue of ANOTHER region is refused
//! `InvalidParameter` (HTTP 400) with a sentence naming the document's member and the rule
//! it broke, and nothing is written: a refused `Subscribe` leaves the topic with no
//! subscription, and a refused write of an existing subscription leaves the policy it
//! already held. A target in the subscription's OWN region is accepted and reads back.
//!
//! The rows differ along what the rule generalises over: which region the subscription
//! lives in, which other region the target names, and which operation carried the write
//! (`Subscribe`, carrying the document in its `Attributes` map, and
//! `SetSubscriptionAttributes`, given the attribute by name).
//!
//! Every call goes over the wire through the router the emulator serves in production, so
//! nothing but persisted state carries information between calls.

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The attribute every document here is written under.
const ATTRIBUTE: &str = "RedrivePolicy";

/// The reason a target of another region is refused for.
const REASON: &str = "deadLetterTargetArn must be in the same region as the subscription";

/// The regions a subscription of these rows lives in, each paired with the other regions a
/// dead-letter target of it is tried in.
const HOMES: &[(&str, &[&str])] = &[
    ("us-east-1", &["eu-west-1", "ap-southeast-2"]),
    ("eu-west-1", &["us-east-1", "us-west-2"]),
];

/// The ARN of the queue `name` in `region`.
fn queue_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sqs:{region}:000000000000:{name}")
}

/// A redrive policy naming `queue` as the dead-letter target.
fn policy(queue: &str) -> String {
    format!(r#"{{"deadLetterTargetArn":"{queue}"}}"#)
}

/// The attributes a subscription reports.
async fn subscription_attributes(
    sns: &Sns,
    region: &str,
    arn: &str,
) -> std::collections::HashMap<String, String> {
    let answer = sns
        .call_in_region(
            region,
            "GetSubscriptionAttributes",
            &[("SubscriptionArn", arn)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "GetSubscriptionAttributes {arn}: expected 200, got {} / {}",
        answer.status, answer.body
    );
    attribute_map(&answer)
}

/// Write the attribute by name, answering the status, the code and the message.
async fn set_subscription(
    sns: &Sns,
    region: &str,
    arn: &str,
    value: &str,
) -> (u16, String, String) {
    let answer = sns
        .call_in_region(
            region,
            "SetSubscriptionAttributes",
            &[
                ("SubscriptionArn", arn),
                ("AttributeName", ATTRIBUTE),
                ("AttributeValue", value),
            ],
        )
        .await;
    (
        answer.status,
        answer.code(),
        answer.element("Message").unwrap_or_default(),
    )
}

/// A refused write: `InvalidParameter` at HTTP 400, stating exactly `expected`.
fn assert_refused(case: &str, (status, code, message): (u16, String, String), expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} / {code} {message}"
    );
    assert_eq!(
        code, "InvalidParameter",
        "case {case:?}: expected the InvalidParameter code, got {code} {message}"
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// A topic of `region`, with its ARN.
async fn topic_in(sns: &Sns, region: &str, name: &str) -> String {
    let created = sns
        .call_in_region(region, "CreateTopic", &[("Name", name)])
        .await;
    assert_eq!(
        created.status, 200,
        "CreateTopic {name} in {region}: expected 200, got {} / {}",
        created.status, created.body
    );
    created
        .element("TopicArn")
        .unwrap_or_else(|| panic!("CreateTopic {name} in {region}: no ARN in {}", created.body))
}

/// A dead-letter target of the subscription's own region is accepted; one of any other
/// region is refused by both operations that write the attribute, and writes nothing.
#[tokio::test]
async fn a_dead_letter_queue_must_be_in_the_subscriptions_own_region() {
    let sns = Sns::new();

    for (home, elsewhere) in HOMES {
        let topic = topic_in(&sns, home, &format!("dlq-region-{home}")).await;
        let endpoint = queue_arn(home, "dlq-region-subscriber");
        let subscribed = sns
            .call_in_region(
                home,
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", "sqs"),
                    ("Endpoint", &endpoint),
                    ("ReturnSubscriptionArn", "true"),
                ],
            )
            .await;
        assert_eq!(
            subscribed.status, 200,
            "case {home:?}: Subscribe expected 200, got {} / {}",
            subscribed.status, subscribed.body
        );
        let arn = subscribed
            .element("SubscriptionArn")
            .unwrap_or_else(|| panic!("case {home:?}: no SubscriptionArn in {}", subscribed.body));

        // The control: a target of the subscription's own region is accepted and reads
        // back, so every refusal below is measured against a stored policy.
        let held = policy(&queue_arn(home, "dlq-region-held"));
        let (status, code, message) = set_subscription(&sns, home, &arn, &held).await;
        assert_eq!(
            status, 200,
            "case {home:?}: a same-region target expected 200, got {status} / {code} {message}"
        );
        assert_eq!(
            subscription_attributes(&sns, home, &arn)
                .await
                .get(ATTRIBUTE)
                .map(String::as_str),
            Some(held.as_str()),
            "case {home:?}: the accepted policy must read back"
        );

        for (index, away) in elsewhere.iter().enumerate() {
            let case = format!("a {home} subscription with a {away} dead-letter queue");
            let document = policy(&queue_arn(away, "dlq-region-away"));

            // Given the attribute BY NAME: the name is the whole input, so the sentence
            // carries no member frame, and the stored policy is left as it was.
            assert_refused(
                &case,
                set_subscription(&sns, home, &arn, &document).await,
                &format!("Invalid parameter: {ATTRIBUTE}: {REASON}"),
            );
            assert_eq!(
                subscription_attributes(&sns, home, &arn)
                    .await
                    .get(ATTRIBUTE)
                    .map(String::as_str),
                Some(held.as_str()),
                "case {case:?}: the refused write must leave the stored policy as it was"
            );

            // Carried in a `Subscribe` request's `Attributes` MAP: framed by that member,
            // and the topic is left with no subscription at all.
            let fresh = topic_in(&sns, home, &format!("dlq-region-fresh-{index:02}")).await;
            let answer = sns
                .call_in_region(
                    home,
                    "Subscribe",
                    &[
                        ("TopicArn", &fresh),
                        ("Protocol", "sqs"),
                        ("Endpoint", &endpoint),
                        ("ReturnSubscriptionArn", "true"),
                        ("Attributes.entry.1.key", ATTRIBUTE),
                        ("Attributes.entry.1.value", &document),
                    ],
                )
                .await;
            assert_refused(
                &format!("{case} through Subscribe"),
                (
                    answer.status,
                    answer.code(),
                    answer.element("Message").unwrap_or_default(),
                ),
                &format!("Invalid parameter: Attributes Reason: {ATTRIBUTE}: {REASON}"),
            );
            let listed = sns
                .call_in_region(home, "ListSubscriptionsByTopic", &[("TopicArn", &fresh)])
                .await;
            assert!(
                listed.elements("SubscriptionArn").is_empty(),
                "case {case:?}: the refused Subscribe must create no subscription, got {}",
                listed.body
            );
        }
    }
}
