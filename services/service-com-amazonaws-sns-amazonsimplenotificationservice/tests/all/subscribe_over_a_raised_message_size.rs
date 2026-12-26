// SPDX-License-Identifier: CC0-1.0

//! Which protocols a topic may be subscribed over once its own message ceiling is raised
//! above the default, end to end over the wire.
//!
//! The RULE: a topic whose `MaximumMessageSize` is greater than the documented default of
//! 262144 bytes holds only subscriptions SNS can deliver a message that large to — "each
//! subscription must be an Amazon SQS, Amazon Data Firehose, or Lambda subscription"
//! (`smithy_query(query="doc",shape="SetTopicAttributesInput",member="AttributeName")`) —
//! so a `Subscribe` over any other protocol is refused with `InvalidParameter` and nothing
//! is written, while a topic at or below that default takes every protocol the service
//! delivers over. The requirement is a property of the pair a topic and its subscriptions
//! make, so it is held whichever side moves: raising the ceiling over an ineligible
//! subscription is refused by the same sentence (`validation_rules.rs`).
//!
//! The table spans the rule rather than the one recorded value: every protocol the model
//! lists, against each kind of ceiling a topic can hold — none configured at all, the
//! documented floor, the default exactly, one byte past the default, and the documented
//! ceiling of the attribute's range.

use super::topics_subscriptions_publish::{Answer, Sns};

/// The code SNS names a refusal of a parameter by, as the modelled
/// `InvalidParameterException`'s `awsQueryError` declares it.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The default per-message ceiling of a topic: "The default is 262144 (256 KiB)"
/// (`SetTopicAttributesInput$AttributeName` doc, of `MaximumMessageSize`).
const DEFAULT_MAXIMUM_MESSAGE_SIZE: u64 = 262_144;

/// The name of the attribute that moves that ceiling.
const MAXIMUM_MESSAGE_SIZE: &str = "MaximumMessageSize";

/// What a listing reports in place of the ARN of a subscription whose subscriber has not
/// confirmed it yet: "the response also includes the pending subscription ARN value for
/// subscriptions that aren't yet confirmed"
/// (`smithy_query(query="doc",shape="SubscribeInput",member="ReturnSubscriptionArn")`).
const PENDING_CONFIRMATION: &str = "PendingConfirmation";

/// `(protocol, the endpoint form that protocol takes)` — every protocol the model lists
/// (`smithy_query(query="doc",shape="SubscribeInput",member="Protocol")`), each with an
/// endpoint of the form its own documentation gives it
/// (`smithy_query(query="doc",shape="SubscribeInput",member="Endpoint")`).
const PROTOCOLS: &[(&str, &str)] = &[
    ("http", "http://example.test/hook"),
    ("https", "https://example.test/hook"),
    ("email", "ops@example.test"),
    ("email-json", "ops@example.test"),
    ("sms", "+15550100"),
    ("sqs", "arn:aws:sqs:us-east-1:000000000000:a-queue"),
    (
        "application",
        "arn:aws:sns:us-east-1:000000000000:endpoint/GCM/an-app/\
         22222222-2222-4222-8222-222222222222",
    ),
    (
        "lambda",
        "arn:aws:lambda:us-east-1:000000000000:function:a-function",
    ),
    (
        "firehose",
        "arn:aws:firehose:us-east-1:000000000000:deliverystream/a-stream",
    ),
];

/// The protocols that CAN carry a message past the default ceiling: "each subscription
/// must be an Amazon SQS, Amazon Data Firehose, or Lambda subscription"
/// (`SetTopicAttributesInput$AttributeName` doc).
const LARGE_PAYLOAD_PROTOCOLS: &[&str] = &["sqs", "firehose", "lambda"];

/// `(case, the MaximumMessageSize the topic is created with)` — `None` for a topic that
/// configures none at all, which is judged against the documented default.
///
/// The published range of the attribute is 1024 to 1048576 bytes, so the rows carry its
/// floor, the default, the first value past the default, and its ceiling.
const CEILINGS: &[(&str, Option<&str>)] = &[
    ("no ceiling configured", None),
    ("the documented floor", Some("1024")),
    ("the documented default", Some("262144")),
    ("one byte past the default", Some("262145")),
    ("the documented ceiling", Some("1048576")),
];

/// Subscribe `endpoint` over `protocol` to `topic`, as a client that wants the ARN back
/// even before the subscriber has confirmed.
async fn subscribe(sns: &Sns, topic: &str, protocol: &str, endpoint: &str) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![
        ("TopicArn", topic),
        ("Protocol", protocol),
        ("Endpoint", endpoint),
        ("ReturnSubscriptionArn", "true"),
    ];
    // "Specifying a valid ARN for this attribute is required for Firehose delivery stream
    // subscriptions" (`SubscribeInput$Attributes` doc, of `SubscriptionRoleArn`) — a rule
    // about the attributes rather than about the ceiling under test.
    if protocol == "firehose" {
        params.push(("Attributes.entry.1.key", "SubscriptionRoleArn"));
        params.push((
            "Attributes.entry.1.value",
            "arn:aws:iam::000000000000:role/sns-firehose",
        ));
    }
    sns.call("Subscribe", &params).await
}

/// A topic created with `ceiling` as its `MaximumMessageSize`, with its ARN, after the
/// value it was created with has been read back through `GetTopicAttributes`.
async fn topic_with_ceiling(sns: &Sns, name: &str, ceiling: Option<&str>) -> String {
    let mut params: Vec<(&str, &str)> = vec![("Name", name)];
    if let Some(ceiling) = ceiling {
        params.push(("Attributes.entry.1.key", MAXIMUM_MESSAGE_SIZE));
        params.push(("Attributes.entry.1.value", ceiling));
    }
    let created = sns.call("CreateTopic", &params).await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateTopic expected 200, got {} / {}",
        created.status, created.body
    );
    let topic = created
        .element("TopicArn")
        .unwrap_or_else(|| panic!("case {name:?}: expected a TopicArn in {}", created.body));

    let read = sns
        .call("GetTopicAttributes", &[("TopicArn", &topic)])
        .await;
    let held = super::topics_subscriptions_publish::attribute_map(&read);
    assert_eq!(
        held.get(MAXIMUM_MESSAGE_SIZE).map(String::as_str),
        ceiling,
        "case {name:?}: expected the topic to hold {ceiling:?} for {MAXIMUM_MESSAGE_SIZE}, got {:?}",
        held.get(MAXIMUM_MESSAGE_SIZE)
    );
    topic
}

/// How many subscriptions `topic` holds.
async fn subscriptions_of(sns: &Sns, case: &str, topic: &str) -> Vec<String> {
    let listed = sns
        .call("ListSubscriptionsByTopic", &[("TopicArn", topic)])
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListSubscriptionsByTopic expected 200, got {} / {}",
        listed.status, listed.body
    );
    listed.elements("SubscriptionArn")
}

/// Every protocol against every kind of ceiling: a topic carrying more than the default
/// takes only the protocols that can deliver a message that large, and one at or below the
/// default takes them all.
#[tokio::test]
async fn a_raised_message_ceiling_admits_only_the_protocols_that_can_carry_it() {
    let sns = Sns::new();

    for (index, (ceiling_case, ceiling)) in CEILINGS.iter().enumerate() {
        let configured: u64 = ceiling
            .map(|value| value.parse().expect("the row's ceiling is a byte count"))
            .unwrap_or(DEFAULT_MAXIMUM_MESSAGE_SIZE);
        let raised = configured > DEFAULT_MAXIMUM_MESSAGE_SIZE;

        for (protocol, endpoint) in PROTOCOLS {
            let case = format!("{protocol} on a topic with {ceiling_case}");
            // One topic per row: a refused Subscribe has to leave a topic that holds
            // NOTHING, which an accepted row's subscriber would hide.
            let topic = topic_with_ceiling(
                &sns,
                &format!("sized-{index}-{}", protocol.replace('-', "")),
                *ceiling,
            )
            .await;

            let answer = subscribe(&sns, &topic, protocol, endpoint).await;
            let eligible = LARGE_PAYLOAD_PROTOCOLS.contains(protocol);
            if raised && !eligible {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected 400, got {} / {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.code(),
                    INVALID_PARAMETER,
                    "case {case:?}: expected the {INVALID_PARAMETER} code, got {}",
                    answer.body
                );
                assert_eq!(
                    answer.element("Message").as_deref(),
                    Some(
                        format!(
                            "Invalid parameter: {MAXIMUM_MESSAGE_SIZE} greater than \
                             {DEFAULT_MAXIMUM_MESSAGE_SIZE} bytes is not supported for the \
                             following protocol: [{protocol}]"
                        )
                        .as_str()
                    ),
                    "case {case:?}: expected the protocol refusal, got {}",
                    answer.body
                );
                let held = subscriptions_of(&sns, &case, &topic).await;
                assert!(
                    held.is_empty(),
                    "case {case:?}: a refused Subscribe must leave no subscription, got {held:?}"
                );
            } else {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected 200, got {} / {}",
                    answer.status, answer.body
                );
                let arn = answer.element("SubscriptionArn").unwrap_or_else(|| {
                    panic!("case {case:?}: expected a SubscriptionArn in {}", answer.body)
                });
                let held = subscriptions_of(&sns, &case, &topic).await;
                assert_eq!(
                    held.len(),
                    1,
                    "case {case:?}: expected the topic to hold the one subscription this call \
                     created, got {held:?}"
                );
                // A subscription its subscriber has still to confirm is listed under the
                // pending value rather than under its ARN, which the protocols addressed by
                // a URL or an address are.
                assert!(
                    held[0] == arn || held[0] == PENDING_CONFIRMATION,
                    "case {case:?}: expected the topic to hold {arn:?} or \
                     {PENDING_CONFIRMATION:?}, got {held:?}"
                );
            }
        }
    }
}

/// The same requirement, reached the other way round: a topic that already holds an
/// ineligible subscription refuses the write that would raise its ceiling, and the
/// subscription that could not be created above the default IS created once the topic
/// keeps the default.
#[tokio::test]
async fn the_requirement_holds_whichever_side_of_the_pair_moves() {
    let sns = Sns::new();

    // The protocol the recorded refusal names, on a topic that keeps the default: the
    // control that the refusal above is about the CEILING and not about the protocol.
    let default_sized = topic_with_ceiling(&sns, "sized-pair-default", None).await;
    let accepted = subscribe(
        &sns,
        &default_sized,
        "https",
        "https://example.test/hook",
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "a topic at the default takes an https subscription, got {} / {}",
        accepted.status, accepted.body
    );

    // And that same topic now refuses the write that would raise its ceiling past the
    // default, with the sentence naming the protocol it could not deliver to.
    let raised = sns
        .call(
            "SetTopicAttributes",
            &[
                ("TopicArn", &default_sized),
                ("AttributeName", MAXIMUM_MESSAGE_SIZE),
                ("AttributeValue", "262145"),
            ],
        )
        .await;
    assert_eq!(
        raised.status, 400,
        "raising the ceiling over an https subscription must be refused, got {} / {}",
        raised.status, raised.body
    );
    assert_eq!(
        raised.element("Message").as_deref(),
        Some(
            format!(
                "Invalid parameter: {MAXIMUM_MESSAGE_SIZE} greater than \
                 {DEFAULT_MAXIMUM_MESSAGE_SIZE} bytes is not supported for the following \
                 protocol: [https]"
            )
            .as_str()
        ),
        "expected the protocol refusal, got {}",
        raised.body
    );

    // The topic kept the ceiling it held, so the subscription it holds is still one it can
    // deliver to.
    let read = sns
        .call("GetTopicAttributes", &[("TopicArn", &default_sized)])
        .await;
    let held = super::topics_subscriptions_publish::attribute_map(&read);
    assert_eq!(
        held.get(MAXIMUM_MESSAGE_SIZE),
        None,
        "a refused write stores no ceiling, got {:?}",
        held.get(MAXIMUM_MESSAGE_SIZE)
    );
}
