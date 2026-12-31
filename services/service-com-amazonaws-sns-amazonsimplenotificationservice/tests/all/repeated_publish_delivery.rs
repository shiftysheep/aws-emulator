// SPDX-License-Identifier: CC0-1.0

//! What a REPEATED publish of the same body reaches a subscribed Amazon SQS queue as — end to
//! end over the wire, read where a consumer reads it: on the queue.
//!
//! The RULES asserted here:
//!
//! * **a standard topic deduplicates nothing.** Deduplication is a FIFO property — "This
//!   parameter applies only to FIFO (first-in-first-out) topics"
//!   (`smithy_query(query="doc",shape="PublishInput",member="MessageDeduplicationId")`) — so
//!   publishing one body twice to a standard topic answers two DISTINCT `MessageId`s and hands
//!   the subscribed queue BOTH notifications, each envelope carrying the published body and its
//!   own publish's `MessageId`. Nothing in the publish or the delivery path may suppress a
//!   message because its body was seen before.
//! * **a FIFO topic hands a subscribed FIFO queue the identity each publish was accepted
//!   under.** "If a message with a particular MessageDeduplicationId is sent successfully,
//!   subsequent messages within the deduplication scope and interval, with the same
//!   MessageDeduplicationId, are accepted successfully but aren't delivered" (same doc), and
//!   "Amazon SNS uses a SHA-256 hash to generate the MessageDeduplicationId using the body of
//!   the message"
//!   (`smithy_query(query="doc",shape="GetTopicAttributesResponse",member="Attributes")`) for a
//!   topic whose `ContentBasedDeduplication` is enabled. So two identical bodies published under
//!   DISTINCT deduplication ids both reach the queue — which deduplicates on the id it was
//!   handed, not on the body it was handed — while a content-deduplicating topic derives one id
//!   from the body and the second copy is accepted and not delivered. Each delivered message
//!   carries its `MessageGroupId` and its `MessageDeduplicationId` as system attributes.
//!
//! The rows differ along what the rules generalise over: how many times the identical body is
//! published, the body itself (a word, a JSON document, text carrying a newline), whether the
//! subscription asked for raw delivery, whether the publish carries the `MessageGroupId` a
//! standard topic forwards to a standard queue, and — for the FIFO half — whether the topic
//! derives the deduplication id from the body or the publisher supplies one.

use serde_json::{json, Value};

use crate::sqs_subscription_delivery::{
    element, emulator, given_queue, given_queue_without_policy, grant_to_sns, set_queue_policy,
    sns, sqs, Emulator,
};

/// Subscribe the queue `queue_arn` to `topic`, with `raw` asking for raw delivery, and answer
/// the subscription's ARN.
async fn subscribe_queue(emulator: &Emulator, topic: &str, queue_arn: &str, raw: bool) -> String {
    element(
        &sns(
            emulator,
            "Subscribe",
            &[
                ("TopicArn", topic),
                ("Protocol", "sqs"),
                ("Endpoint", queue_arn),
                ("ReturnSubscriptionArn", "true"),
                ("Attributes.entry.1.key", "RawMessageDelivery"),
                (
                    "Attributes.entry.1.value",
                    if raw { "true" } else { "false" },
                ),
            ],
        )
        .await,
        "SubscriptionArn",
    )
}

/// Everything the queue at `url` holds right now, as `(body, system attributes)`, taking each
/// message off the queue so a later read sees only what arrived after it.
///
/// The system attributes are asked for by name — "A list of attributes that need to be returned
/// along with each message. These attributes include: All – Returns all values"
/// (`smithy_query(query="doc",shape="ReceiveMessageRequest",member="MessageSystemAttributeNames")`)
/// — because the ordering members a FIFO delivery carries are reported there.
async fn drain_with_attributes(emulator: &Emulator, url: &str) -> Vec<(String, Value)> {
    let mut held: Vec<(String, Value)> = Vec::new();
    loop {
        let received = sqs(
            emulator,
            "ReceiveMessage",
            &json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": 10,
                "MessageSystemAttributeNames": ["All"],
            }),
        )
        .await;
        let messages = received["Messages"].as_array().cloned().unwrap_or_default();
        if messages.is_empty() {
            return held;
        }
        for message in messages {
            held.push((
                message["Body"].as_str().unwrap_or_default().to_string(),
                message["Attributes"].clone(),
            ));
            sqs(
                emulator,
                "DeleteMessage",
                &json!({
                    "QueueUrl": url,
                    "ReceiptHandle": message["ReceiptHandle"].as_str().unwrap_or_default(),
                }),
            )
            .await;
        }
    }
}

/// The `MessageId` the notification `body` carries, or the body itself for a raw delivery.
fn envelope_message_id(body: &str) -> Option<String> {
    serde_json::from_str::<Value>(body)
        .ok()?
        .get("MessageId")?
        .as_str()
        .map(str::to_string)
}

/// The published message the notification `body` carries, or the body itself for a raw
/// delivery.
fn published_body(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|envelope| {
            envelope
                .get("Message")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.to_string())
}

/// RULE: a standard topic deduplicates nothing — every publish of one body reaches the
/// subscribed queue, under its own `MessageId`.
#[tokio::test]
async fn a_standard_topic_delivers_every_publish_of_one_body() {
    let emulator = emulator();

    // (case, the body published again and again, how many times, whether raw delivery is asked,
    //  the MessageGroupId the publish carries)
    let rows: &[(&str, &str, usize, bool, Option<&str>)] = &[
        ("the same word twice", "repeated", 2, false, None),
        (
            "the same JSON document twice",
            r#"{"nonce":"same"}"#,
            2,
            false,
            None,
        ),
        ("the same word three times", "thrice", 3, false, None),
        (
            "the same body twice, raw",
            "repeated-raw",
            2,
            true,
            None,
        ),
        (
            "the same body twice, under one message group",
            "repeated-grouped",
            2,
            false,
            Some("tenant-1"),
        ),
        (
            "text carrying a newline, twice",
            "first line\nsecond line",
            2,
            false,
            None,
        ),
    ];

    for (index, (case, body, times, raw, group)) in rows.iter().enumerate() {
        let topic = element(
            &sns(
                &emulator,
                "CreateTopic",
                &[("Name", &format!("repeated-publish-{index}"))],
            )
            .await,
            "TopicArn",
        );
        let (url, queue_arn) =
            given_queue(&emulator, &format!("repeated-publish-queue-{index}")).await;
        subscribe_queue(&emulator, &topic, &queue_arn, *raw).await;

        let mut sent: Vec<String> = Vec::new();
        for _ in 0..*times {
            let mut params: Vec<(&str, &str)> =
                vec![("TopicArn", &topic), ("Message", body)];
            if let Some(group) = group {
                params.push(("MessageGroupId", group));
            }
            let answered = sns(&emulator, "Publish", &params).await;
            sent.push(element(&answered, "MessageId"));
        }

        // Every publish was accepted under an identity of its own.
        let mut distinct = sent.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            *times,
            "case {case:?}: each publish must answer its own MessageId, got {sent:?}"
        );

        let held = drain_with_attributes(&emulator, &url).await;
        assert_eq!(
            held.len(),
            *times,
            "case {case:?}: expected {times} notification(s) on the subscribed queue, got {held:?}"
        );
        for (delivered, _) in &held {
            assert_eq!(
                published_body(delivered),
                *body,
                "case {case:?}: every notification must carry the published body, got {delivered:?}"
            );
        }
        if !*raw {
            let mut carried: Vec<String> = held
                .iter()
                .filter_map(|(delivered, _)| envelope_message_id(delivered))
                .collect();
            carried.sort();
            let mut expected = sent.clone();
            expected.sort();
            assert_eq!(
                carried, expected,
                "case {case:?}: the notifications must carry the MessageIds the publishes \
                 answered, got {carried:?} for {expected:?}"
            );
        }
    }
}

/// A FIFO queue called `name` an SNS FIFO topic may deliver to, with content-based
/// deduplication of its own: its url and the ARN a subscription names it by.
async fn given_deduplicating_fifo_queue(emulator: &Emulator, name: &str) -> (String, String) {
    let created = sqs(
        emulator,
        "CreateQueue",
        &json!({
            "QueueName": name,
            "Attributes": {
                "FifoQueue": "true",
                "ContentBasedDeduplication": "true",
            },
        }),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue {name}: no QueueUrl in {created}"))
        .to_string();
    let arn = crate::sqs_subscription_delivery::queue_arn(emulator, &url).await;
    set_queue_policy(emulator, &url, &grant_to_sns(&arn)).await;
    (url, arn)
}

/// RULE: a FIFO topic hands its subscribed FIFO queue each publish's group and deduplication
/// ids, so a content-deduplicating QUEUE keeps two identical bodies the topic sent under
/// distinct ids — while a content-deduplicating TOPIC derives one id from the body and the
/// second copy is accepted without being delivered.
#[tokio::test]
async fn a_fifo_topic_hands_its_queue_the_identity_of_each_publish() {
    let emulator = emulator();
    let group = "orders";
    let (url, queue_arn) = given_deduplicating_fifo_queue(&emulator, "fifo-identity-queue.fifo")
        .await;

    // (case, whether the topic derives the deduplication id from the body, the ids the publisher
    //  supplies for the two identical bodies, the sentinel body that follows them, how many of
    //  the identical copies must arrive)
    let rows: &[(&str, bool, &[&str], &str, usize)] = &[
        (
            "a topic whose publisher supplies distinct deduplication ids",
            false,
            &["explicit-1", "explicit-2"],
            "explicit-end",
            2,
        ),
        (
            "a topic that derives the deduplication id from the body",
            true,
            &[],
            "hashed-end",
            1,
        ),
    ];

    for (index, (case, content_based, ids, sentinel, arriving)) in rows.iter().enumerate() {
        let name = format!("fifo-identity-{index}.fifo");
        let topic = element(
            &sns(
                &emulator,
                "CreateTopic",
                &[
                    ("Name", &name),
                    ("Attributes.entry.1.key", "FifoTopic"),
                    ("Attributes.entry.1.value", "true"),
                    ("Attributes.entry.2.key", "ContentBasedDeduplication"),
                    (
                        "Attributes.entry.2.value",
                        if *content_based { "true" } else { "false" },
                    ),
                ],
            )
            .await,
            "TopicArn",
        );
        subscribe_queue(&emulator, &topic, &queue_arn, true).await;

        // The two identical bodies, then a body of its own to show the stream goes on.
        let body = "identical-body";
        let copies = if *content_based { 2 } else { ids.len() };
        let mut answered: Vec<String> = Vec::new();
        for copy in 0..copies {
            let mut params: Vec<(&str, &str)> = vec![
                ("TopicArn", &topic),
                ("Message", body),
                ("MessageGroupId", group),
            ];
            if let Some(id) = ids.get(copy) {
                params.push(("MessageDeduplicationId", id));
            }
            let publish = sns(&emulator, "Publish", &params).await;
            answered.push(element(&publish, "MessageId"));
        }
        let mut sentinel_params: Vec<(&str, &str)> = vec![
            ("TopicArn", &topic),
            ("Message", sentinel),
            ("MessageGroupId", group),
        ];
        let sentinel_id = format!("{sentinel}-id");
        if !*content_based {
            sentinel_params.push(("MessageDeduplicationId", &sentinel_id));
        }
        sns(&emulator, "Publish", &sentinel_params).await;

        let held = drain_with_attributes(&emulator, &url).await;
        let bodies: Vec<&str> = held.iter().map(|(body, _)| body.as_str()).collect();
        assert_eq!(
            bodies.iter().filter(|held| **held == body).count(),
            *arriving,
            "case {case:?}: expected {arriving} copy/copies of the identical body, got {bodies:?}"
        );
        assert!(
            bodies.contains(sentinel),
            "case {case:?}: the sentinel {sentinel:?} must reach the queue, got {bodies:?}"
        );

        // Every delivered message carries the ordering members the publish was accepted under.
        for (delivered, attributes) in &held {
            assert_eq!(
                attributes["MessageGroupId"].as_str(),
                Some(group),
                "case {case:?}: {delivered:?} must carry the publish's MessageGroupId, got \
                 {attributes}"
            );
            let deduplication_id = attributes["MessageDeduplicationId"].as_str();
            assert!(
                deduplication_id.is_some_and(|id| !id.is_empty()),
                "case {case:?}: {delivered:?} must carry a MessageDeduplicationId, got \
                 {attributes}"
            );
        }
        // The ids the publisher supplied are the ids the queue was handed.
        if !*content_based {
            let carried: Vec<String> = held
                .iter()
                .filter(|(body_held, _)| body_held == body)
                .filter_map(|(_, attributes)| {
                    attributes["MessageDeduplicationId"]
                        .as_str()
                        .map(str::to_string)
                })
                .collect();
            for id in ids.iter() {
                assert!(
                    carried.iter().any(|held| held == id),
                    "case {case:?}: the queue must be handed the deduplication id {id:?}, got \
                     {carried:?}"
                );
            }
        }
        // And each publish was accepted under its own identity, the duplicate answering with the
        // id of the copy that WAS delivered.
        let mut distinct = answered.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            *arriving,
            "case {case:?}: expected {arriving} distinct MessageId(s) across the copies, got \
             {answered:?}"
        );
    }
}

/// RULE, the gate in front of both: a queue whose policy does NOT grant this service the send
/// receives nothing — so the deliveries above are the grant's doing and not a path that ignores
/// it.
#[tokio::test]
async fn a_queue_that_grants_nothing_receives_no_repeated_publish() {
    let emulator = emulator();
    let topic = element(
        &sns(&emulator, "CreateTopic", &[("Name", "repeated-ungranted")]).await,
        "TopicArn",
    );
    let (url, queue_arn) =
        given_queue_without_policy(&emulator, "repeated-ungranted-queue").await;
    subscribe_queue(&emulator, &topic, &queue_arn, false).await;

    for _ in 0..2 {
        sns(
            &emulator,
            "Publish",
            &[("TopicArn", &topic), ("Message", "ungranted")],
        )
        .await;
    }
    let held = drain_with_attributes(&emulator, &url).await;
    assert!(
        held.is_empty(),
        "a queue granting nothing must receive no notification, got {held:?}"
    );
}
