// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the DOMAIN of the throttle policy inside a delivery policy
//! document: the published floor of the delivery rate it asks for.
//!
//! The RULE asserted here: a delivery policy is schema-validated when it is written, so the
//! rate its throttle policy asks for is held to the floor SNS publishes for that member —
//! one receive per second — and a rate below the floor is refused `InvalidParameter` (HTTP
//! 400) with a sentence naming the attribute, the member by the path the document writes it
//! at and the bound it crossed, while nothing is written: a refused `Subscribe` leaves the
//! topic with no subscription, and a refused write of an existing record leaves the document
//! it already held. A rate AT the floor or above it is accepted and reads back.
//!
//! The rows differ along what the rule generalises over: how far below the floor the rate is
//! (no deliveries at all, a negative rate, a fraction of a receive), whether it is at the
//! floor or well above it, which DOCUMENT carries the throttle policy — a subscription's own
//! `throttlePolicy` and a topic's `http.defaultThrottlePolicy` — which operation carried the
//! write (`Subscribe`, `SetSubscriptionAttributes`, `CreateTopic`, `SetTopicAttributes`),
//! and which delivery protocol the subscription the document governs is of.
//!
//! Every call goes over the wire through the router the emulator serves in production, so
//! nothing but persisted state carries information between calls.

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The attribute every document here is written under.
const ATTRIBUTE: &str = "DeliveryPolicy";

/// The member a SUBSCRIPTION's delivery policy carries its throttle policy under.
const SUBSCRIPTION_PATH: &str = "throttlePolicy";

/// The member a TOPIC's delivery policy carries its HTTP/S throttle defaults under.
const TOPIC_PATH: &str = "http.defaultThrottlePolicy";

/// The member a throttle policy states its rate under, and the floor SNS publishes for it.
///
/// Source: the throttle-policy attribute of the SNS Developer Guide's delivery-policy table
/// (`maxReceivesPerSecond`, the maximum number of deliveries per second per subscription),
/// whose smallest value is one per second. The rows below are therefore driven by the
/// published floor rather than by the one rate a recorded call used.
const MEMBER: &str = "maxReceivesPerSecond";
const FLOOR: i64 = 1;

/// Rates BELOW that floor, each missing it a different way: no deliveries at all, a
/// fraction of one, and a negative rate.
const BELOW_THE_FLOOR: &[&str] = &["0", "0.5", "-1", "-250"];

/// Rates at the floor and above it, which SNS accepts.
const AT_OR_ABOVE_THE_FLOOR: &[&str] = &["1", "2", "1000"];

/// The rate the control document every refusal below is measured against asks for.
const CONTROL_RATE: &str = "7";

/// A subscription's delivery policy asking for `rate` deliveries a second.
fn subscription_document(rate: &str) -> String {
    format!(r#"{{"{SUBSCRIPTION_PATH}":{{"{MEMBER}":{rate}}}}}"#)
}

/// A topic's delivery policy asking for `rate` deliveries a second, under the protocol
/// group a topic states its defaults in.
fn topic_document(rate: &str) -> String {
    format!(r#"{{"http":{{"defaultThrottlePolicy":{{"{MEMBER}":{rate}}}}}}}"#)
}

/// The sentence a rate below the floor is refused with, as a call GIVEN the attribute by
/// name states it: the name is the whole input, so the sentence carries no member frame.
fn refusal(path: &str) -> String {
    format!("Invalid parameter: {ATTRIBUTE}: {path}.{MEMBER} must be >= {FLOOR}")
}

/// The same sentence as a call that carried the document in its `Attributes` MAP states it:
/// framed by that member, the one such a caller has to change.
fn refusal_through_the_map(path: &str) -> String {
    format!("Invalid parameter: Attributes Reason: {ATTRIBUTE}: {path}.{MEMBER} must be >= {FLOOR}")
}

/// A refused delivery policy: `InvalidParameter` at HTTP 400, stating exactly `expected`.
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

/// Write one subscription attribute, answering the status, the code and the message.
async fn set_subscription(sns: &Sns, arn: &str, value: &str) -> (u16, String, String) {
    let answer = sns
        .call(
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

/// Write one topic attribute, answering the status, the code and the message.
async fn set_topic(sns: &Sns, topic: &str, value: &str) -> (u16, String, String) {
    let answer = sns
        .call(
            "SetTopicAttributes",
            &[
                ("TopicArn", topic),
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

/// The attributes a subscription reports.
async fn subscription_attributes(
    sns: &Sns,
    arn: &str,
) -> std::collections::HashMap<String, String> {
    let answer = sns
        .call("GetSubscriptionAttributes", &[("SubscriptionArn", arn)])
        .await;
    assert_eq!(
        answer.status, 200,
        "GetSubscriptionAttributes {arn}: expected 200, got {} / {}",
        answer.status, answer.body
    );
    attribute_map(&answer)
}

/// The attributes a topic reports.
async fn topic_attributes(sns: &Sns, topic: &str) -> std::collections::HashMap<String, String> {
    let answer = sns.call("GetTopicAttributes", &[("TopicArn", topic)]).await;
    assert_eq!(
        answer.status, 200,
        "GetTopicAttributes {topic}: expected 200, got {} / {}",
        answer.status, answer.body
    );
    attribute_map(&answer)
}

/// The rate the document `document` states, read back out of it.
fn stored_rate(document: &str, pointer: &str) -> Option<f64> {
    serde_json::from_str::<serde_json::Value>(document)
        .ok()?
        .pointer(pointer)
        .and_then(serde_json::Value::as_f64)
}

/// The document a `Subscribe` carrying `document` in its `Attributes` map is answered with,
/// as the status, the code and the message.
async fn subscribe_with(
    sns: &Sns,
    topic: &str,
    protocol: &str,
    endpoint: &str,
    document: &str,
) -> (u16, String, String, Option<String>) {
    let answer = sns
        .call(
            "Subscribe",
            &[
                ("TopicArn", topic),
                ("Protocol", protocol),
                ("Endpoint", endpoint),
                ("ReturnSubscriptionArn", "true"),
                ("Attributes.entry.1.key", ATTRIBUTE),
                ("Attributes.entry.1.value", document),
            ],
        )
        .await;
    (
        answer.status,
        answer.code(),
        answer.element("Message").unwrap_or_default(),
        answer.element("SubscriptionArn"),
    )
}

/// A SUBSCRIPTION's throttle rate is refused below the published floor and accepted at it
/// and above it, by both operations that write the attribute — and a refusal writes
/// nothing: no subscription is created, and a record that already held a policy still
/// reports it.
#[tokio::test]
async fn a_subscriptions_throttle_rate_is_held_to_the_published_floor() {
    let sns = Sns::new();
    let pointer = format!("/{SUBSCRIPTION_PATH}/{MEMBER}");
    let topic = sns.topic("throttle-floor").await;
    let endpoint = "arn:aws:sqs:us-east-1:000000000000:throttle-floor";
    let (status, code, message, arn) =
        subscribe_with(&sns, &topic, "sqs", endpoint, &subscription_document(CONTROL_RATE)).await;
    assert_eq!(
        status, 200,
        "the control subscription expected 200, got {status} / {code} {message}"
    );
    let arn = arn.expect("the control Subscribe answers with a SubscriptionArn");

    // At the floor and above it the rate is accepted and reads back, on a subscription of
    // its own so the write that carried it is the one being judged.
    for (index, rate) in AT_OR_ABOVE_THE_FLOOR.iter().enumerate() {
        let case = format!("a rate of {rate} a second");
        let accepted = sns.topic(&format!("throttle-accepted-{index:02}")).await;
        let (status, code, message, created) = subscribe_with(
            &sns,
            &accepted,
            "sqs",
            endpoint,
            &subscription_document(rate),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a rate at or above the floor expected 200, got {status} / {code} \
             {message}"
        );
        let created = created
            .unwrap_or_else(|| panic!("case {case:?}: Subscribe answered with no SubscriptionArn"));
        let stored = subscription_attributes(&sns, &created)
            .await
            .get(ATTRIBUTE)
            .cloned()
            .unwrap_or_default();
        let reported = stored_rate(&stored, &pointer);
        assert_eq!(
            reported,
            rate.parse::<f64>().ok(),
            "case {case:?}: the accepted rate must read back, got {stored}"
        );

        // And the same rate written by name on the control subscription is accepted too.
        let (status, code, message) =
            set_subscription(&sns, &arn, &subscription_document(rate)).await;
        assert_eq!(
            status, 200,
            "case {case:?} by name: expected 200, got {status} / {code} {message}"
        );
    }

    // Put the control policy back, so each refusal below is measured against it.
    let held = subscription_document(CONTROL_RATE);
    let (status, code, message) = set_subscription(&sns, &arn, &held).await;
    assert_eq!(
        status, 200,
        "restoring the control policy expected 200, got {status} / {code} {message}"
    );

    for (index, rate) in BELOW_THE_FLOOR.iter().enumerate() {
        let case = format!("a rate of {rate} a second");
        let document = subscription_document(rate);

        // The write GIVEN the attribute by name states the bound alone, and leaves the
        // document the subscription already held.
        assert_refused(
            &case,
            set_subscription(&sns, &arn, &document).await,
            &refusal(SUBSCRIPTION_PATH),
        );
        let stored = subscription_attributes(&sns, &arn)
            .await
            .get(ATTRIBUTE)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            stored_rate(&stored, &pointer),
            CONTROL_RATE.parse::<f64>().ok(),
            "case {case:?}: the refused write must leave the stored policy as it was, got \
             {stored}"
        );

        // `Subscribe` holds the document to the same floor, states the bound under the
        // member it carried the attribute in, and creates NOTHING — whichever protocol the
        // subscription it refused would have delivered over.
        for protocol in ["sqs", "https"] {
            let case = format!("{case} on a {protocol} subscription");
            let fresh = sns
                .topic(&format!("throttle-refused-{protocol}-{index:02}"))
                .await;
            let refused_endpoint = match protocol {
                "https" => "https://example.com/throttle",
                _ => endpoint,
            };
            let (status, code, message, created) =
                subscribe_with(&sns, &fresh, protocol, refused_endpoint, &document).await;
            assert_refused(
                &case,
                (status, code, message),
                &refusal_through_the_map(SUBSCRIPTION_PATH),
            );
            assert!(
                created.is_none(),
                "case {case:?}: the refused Subscribe must answer with no SubscriptionArn, got \
                 {created:?}"
            );
            let listed = sns
                .call("ListSubscriptionsByTopic", &[("TopicArn", &fresh)])
                .await;
            assert!(
                listed.elements("SubscriptionArn").is_empty(),
                "case {case:?}: the refused Subscribe must create no subscription, got {}",
                listed.body
            );
        }
    }
}

/// A TOPIC's delivery policy carries the same throttle policy one level down, so the same
/// floor holds for it — and the refusal names the member by the path a topic's document
/// writes it at.
#[tokio::test]
async fn a_topics_throttle_rate_is_held_to_the_same_floor() {
    let sns = Sns::new();
    let pointer = format!("/http/defaultThrottlePolicy/{MEMBER}");
    let topic = sns.topic("topic-throttle-floor").await;
    let held = topic_document(CONTROL_RATE);
    let (status, code, message) = set_topic(&sns, &topic, &held).await;
    assert_eq!(
        status, 200,
        "the control policy expected 200, got {status} / {code} {message}"
    );

    for rate in AT_OR_ABOVE_THE_FLOOR {
        let case = format!("a topic default of {rate} a second");
        let document = topic_document(rate);
        let (status, code, message) = set_topic(&sns, &topic, &document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a rate at or above the floor expected 200, got {status} / {code} \
             {message}"
        );
        let stored = topic_attributes(&sns, &topic)
            .await
            .get(ATTRIBUTE)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            stored_rate(&stored, &pointer),
            rate.parse::<f64>().ok(),
            "case {case:?}: the accepted rate must read back, got {stored}"
        );
    }

    let (status, code, message) = set_topic(&sns, &topic, &held).await;
    assert_eq!(
        status, 200,
        "restoring the control policy expected 200, got {status} / {code} {message}"
    );

    for (index, rate) in BELOW_THE_FLOOR.iter().enumerate() {
        let case = format!("a topic default of {rate} a second");
        let document = topic_document(rate);
        assert_refused(
            &case,
            set_topic(&sns, &topic, &document).await,
            &refusal(TOPIC_PATH),
        );
        let stored = topic_attributes(&sns, &topic)
            .await
            .get(ATTRIBUTE)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            stored_rate(&stored, &pointer),
            CONTROL_RATE.parse::<f64>().ok(),
            "case {case:?}: the refused write must leave the stored policy as it was, got \
             {stored}"
        );

        // `CreateTopic` holds the document to the same floor, so a rate cannot be smuggled
        // past it by the call that mints the topic — and the topic it names is not there to
        // read afterwards.
        let name = format!("created-throttle-{index:02}");
        let created = sns
            .call(
                "CreateTopic",
                &[
                    ("Name", &name),
                    ("Attributes.entry.1.key", ATTRIBUTE),
                    ("Attributes.entry.1.value", &document),
                ],
            )
            .await;
        assert_refused(
            &format!("{case} through CreateTopic"),
            (
                created.status,
                created.code(),
                created.element("Message").unwrap_or_default(),
            ),
            &refusal_through_the_map(TOPIC_PATH),
        );
        let listed = sns.call("ListTopics", &[]).await;
        assert!(
            !listed
                .elements("TopicArn")
                .iter()
                .any(|arn| arn.ends_with(&format!(":{name}"))),
            "case {case:?}: the refused CreateTopic must create no topic, got {}",
            listed.body
        );
    }
}
