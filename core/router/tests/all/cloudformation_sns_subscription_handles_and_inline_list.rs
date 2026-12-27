// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation stack publishes for an Amazon SNS SUBSCRIPTION, and what an update of
//! an `AWS::SNS::Topic`'s inline `Subscription` list does to the topic's subscribers.
//!
//! Three rules, each needing CloudFormation, Amazon SNS and Amazon SQS to agree, which is why
//! the suite lives here rather than in one of their crates:
//!
//! 1. **Where the service that owns a resource ASSIGNS its identity and that identity is an
//!    Amazon Resource Name, the names CloudFormation reads a resource's ARN off answer that
//!    ARN** — so `Ref` and `Fn::GetAtt … Arn` over one resource name the same thing, and the
//!    value a client feeds back to the owning service's own calls addresses the resource the
//!    stack made. A subscription's identity is the ARN `Subscribe` minted; a topic's is the ARN
//!    built around its name; a queue's identity is its URL, so that one's ARN is its own
//!    published `Arn` and differs from its `Ref`.
//! 2. **`Subscription` is a mutable property of `AWS::SNS::Topic`: an update that changes its
//!    entries subscribes the endpoints it adds and unsubscribes the ones it no longer names,
//!    leaving the entries both revisions name exactly as they are** — the stack reaches
//!    `UPDATE_COMPLETE` and the topic afterwards delivers to the endpoints the revision names
//!    and to no others.
//! 3. **A property a resource type's schema marks WRITE-ONLY is no attribute of the type**, so
//!    an output reading it can never resolve and the deployment carrying it fails, while an
//!    output reading a property a read of the resource DOES answer resolves.
//!
//! The rows differ along what each rule generalises over: which resource the handle is read off
//! (an identity its owning service minted, one CloudFormation computed, one that is no ARN at
//! all), and how a revision moves the inline list (one endpoint for another, an endpoint added,
//! an endpoint removed, and the same endpoints merely written in another order).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The whole emulator over one engine, the SNS awsQuery caller, and the queue drain that polls
// for what has ARRIVED — this crate writes each of them once.
use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::{drain, drain_until, router, sns};
// The poll-until-the-stack-reports helper, which signs CloudFormation for [`REGION`].
use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;
use crate::query_wire::{element, elements, members_of, outputs_of, query};

/// The Region every request here is signed for, and so the Region the stacks' resources belong
/// to. It is the one [`wait_for_stack_status`] reads a stack in.
const REGION: &str = "us-east-1";

/// The service principal Amazon SNS performs a delivery to a subscribed queue as, which the
/// queue's own policy has to allow.
const SNS_PRINCIPAL: &str = "sns.amazonaws.com";

/// The notification every row publishes, as a document so a subscriber's envelope carries
/// something a reader recognises.
fn published_document() -> Value {
    json!({"marker": "a stack-declared subscriber"})
}

/// One CloudFormation operation, which must be answered.
async fn cloudformation(case: &str, router: &MultiServiceRouter, action: &str, members: &[(&str, &str)]) -> String {
    let (status, body) = query(router, "cloudformation", REGION, "2010-05-15", action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudFormation {action}, got {status} with {body}"
    );
    body
}

/// The ARN of the topic called `name`, as this emulator mints it.
fn topic_arn(name: &str) -> String {
    format!(
        "arn:aws:sns:{REGION}:{}:{name}",
        ::engine::emulator_account_id()
    )
}

/// The ARN of the queue called `name`.
fn queue_arn(name: &str) -> String {
    format!(
        "arn:aws:sqs:{REGION}:{}:{name}",
        ::engine::emulator_account_id()
    )
}

/// The policy that lets the stack's topic send to the queues it declares, written as the
/// intrinsic that resolves to each queue's own ARN.
fn grant_to_sns(queues: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowTheStacksTopic",
            "Effect": "Allow",
            "Principal": {"Service": SNS_PRINCIPAL},
            "Action": "sqs:SendMessage",
            "Resource": queues
                .iter()
                .map(|queue| json!({"Fn::GetAtt": [queue, "Arn"]}))
                .collect::<Vec<Value>>(),
        }],
    })
}

/// Create a stack and poll it until it reports `wanted`, answering the `DescribeStacks` body
/// the first such observation was read from.
async fn create_until(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    template: &Value,
    wanted: &str,
) -> String {
    cloudformation(
        case,
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", &template.to_string())],
    )
    .await;
    let (status, described) = wait_for_stack_status(router, stack, wanted).await;
    assert_eq!(
        status, wanted,
        "case {case:?}: expected the stack to reach {wanted}, got {status:?} with {described}"
    );
    described
}

// ---------------------------------------------------------------------------
// Rule 1: the handle a stack publishes for a resource whose identity its owning
// service assigned
// ---------------------------------------------------------------------------

/// The template that publishes, for one topic, one queue and one subscription on them, both
/// halves of every handle: what `Ref` returns and what `Fn::GetAtt` reads the resource's ARN as.
fn handles_template(topic: &str, queue: &str) -> Value {
    json!({
        "Resources": {
            "Topic": {"Type": "AWS::SNS::Topic", "Properties": {"TopicName": topic}},
            "Queue": {"Type": "AWS::SQS::Queue", "Properties": {"QueueName": queue}},
            "Grant": {
                "Type": "AWS::SQS::QueuePolicy",
                "Properties": {
                    "Queues": [{"Ref": "Queue"}],
                    "PolicyDocument": grant_to_sns(&["Queue"]),
                },
            },
            "Sub": {
                "Type": "AWS::SNS::Subscription",
                "Properties": {
                    "TopicArn": {"Ref": "Topic"},
                    "Protocol": "sqs",
                    "Endpoint": {"Fn::GetAtt": ["Queue", "Arn"]},
                },
            },
        },
        "Outputs": {
            "SubRef": {"Value": {"Ref": "Sub"}},
            "SubArn": {"Value": {"Fn::GetAtt": ["Sub", "Arn"]}},
            "TopicRef": {"Value": {"Ref": "Topic"}},
            "TopicArn": {"Value": {"Fn::GetAtt": ["Topic", "TopicArn"]}},
            "QueueRef": {"Value": {"Ref": "Queue"}},
            "QueueArn": {"Value": {"Fn::GetAtt": ["Queue", "Arn"]}},
        },
    })
}

/// RULE 1: an `Fn::GetAtt` reading a resource's ARN answers the ARN the resource really has —
/// the identifier its owning service assigned, where that identifier IS the ARN — and that value
/// reads back through the owning service's own call.
#[tokio::test]
async fn a_resources_published_arn_is_the_one_its_owning_service_assigned() {
    let router = router();
    let (topic, queue) = ("subscription-handles-topic", "subscription-handles-queue");
    let described = create_until(
        "the handles of a stack's own resources",
        &router,
        "subscription-handles-stack",
        &handles_template(topic, queue),
        "CREATE_COMPLETE",
    )
    .await;
    let outputs = outputs_of(&described);
    let read = |key: &str| {
        outputs
            .get(key)
            .unwrap_or_else(|| panic!("the stack published no {key}: {described}"))
            .clone()
    };

    // (case, the output carrying what `Ref` returns, the output carrying the ARN, whether the
    // two name the same thing).
    let rows: &[(&str, &str, &str, bool)] = &[
        (
            "a subscription, whose identity Amazon SNS minted and is its ARN",
            "SubRef",
            "SubArn",
            true,
        ),
        (
            "a topic, whose identity is the ARN built around its name",
            "TopicRef",
            "TopicArn",
            true,
        ),
        (
            "a queue, whose identity is its url rather than an ARN",
            "QueueRef",
            "QueueArn",
            false,
        ),
    ];
    for (case, ref_key, arn_key, same) in rows {
        let published = read(ref_key);
        let arn = read(arn_key);
        assert_eq!(
            published == arn,
            *same,
            "case {case:?}: expected Ref {published:?} and the ARN {arn:?} to {}name the same \
             resource",
            if *same { "" } else { "not " }
        );
    }
    assert_eq!(
        read("TopicArn"),
        topic_arn(topic),
        "the topic's ARN must be the one this emulator mints for its name"
    );
    assert_eq!(
        read("QueueArn"),
        queue_arn(queue),
        "the queue's ARN must be the one this emulator mints for its name"
    );
    let subscription = read("SubArn");
    let id = subscription
        .strip_prefix(&format!("{}:", topic_arn(topic)))
        .unwrap_or_default();
    assert!(
        !id.is_empty() && !id.contains(':'),
        "the subscription's ARN must be its topic's ARN with the id Amazon SNS minted appended, \
         got {subscription:?}"
    );

    // And the published ARN is one Amazon SNS itself resolves: the attribute read answers the
    // subscription the stack created.
    let answered = sns(
        &router,
        "the published subscription ARN",
        REGION,
        "GetSubscriptionAttributes",
        &[("SubscriptionArn", &subscription)],
    )
    .await;
    assert!(
        answered.contains(&topic_arn(topic)),
        "Amazon SNS must resolve the ARN the stack published to the subscription on the stack's \
         topic, got {answered}"
    );
}

// ---------------------------------------------------------------------------
// Rule 2: an update of the inline Subscription list
// ---------------------------------------------------------------------------

/// The queues every inline-list row declares, so only the LIST differs between revisions.
const QUEUES: &[(&str, &str)] = &[("QueueA", "inline-list-queue-a"), ("QueueB", "inline-list-queue-b")];

/// The template of one revision: the topic with the inline `Subscription` entries naming
/// `subscribed`, both queues, and the policy that lets the topic send to them.
fn inline_list_template(topic: &str, subscribed: &[&str]) -> Value {
    let mut resources = serde_json::Map::new();
    for (logical_id, name) in QUEUES {
        resources.insert(
            (*logical_id).to_string(),
            json!({"Type": "AWS::SQS::Queue", "Properties": {"QueueName": name}}),
        );
    }
    let logical_ids: Vec<&str> = QUEUES.iter().map(|(logical_id, _)| *logical_id).collect();
    resources.insert(
        "Grant".to_string(),
        json!({
            "Type": "AWS::SQS::QueuePolicy",
            "Properties": {
                "Queues": logical_ids
                    .iter()
                    .map(|queue| json!({"Ref": queue}))
                    .collect::<Vec<Value>>(),
                "PolicyDocument": grant_to_sns(&logical_ids),
            },
        }),
    );
    resources.insert(
        "Topic".to_string(),
        json!({
            "Type": "AWS::SNS::Topic",
            "Properties": {
                "TopicName": topic,
                "Subscription": subscribed
                    .iter()
                    .map(|queue| json!({
                        "Protocol": "sqs",
                        "Endpoint": {"Fn::GetAtt": [queue, "Arn"]},
                    }))
                    .collect::<Vec<Value>>(),
            },
        }),
    );
    json!({
        "Resources": Value::Object(resources),
        "Outputs": {"TopicArn": {"Value": {"Ref": "Topic"}}},
    })
}

/// The queue name one logical id names.
fn queue_name(logical_id: &str) -> &'static str {
    QUEUES
        .iter()
        .find(|(declared, _)| *declared == logical_id)
        .map(|(_, name)| *name)
        .expect("the row names a queue the template declares")
}

/// Every subscription Amazon SNS reports on `topic`, as the endpoint-to-ARN map a client reads
/// the listing as.
async fn subscriptions_of(
    case: &str,
    router: &MultiServiceRouter,
    topic: &str,
) -> BTreeMap<String, String> {
    let listed = sns(
        router,
        case,
        REGION,
        "ListSubscriptionsByTopic",
        &[("TopicArn", topic)],
    )
    .await;
    members_of(&listed)
        .into_iter()
        .map(|member| {
            (
                element(member, "Endpoint"),
                element(member, "SubscriptionArn"),
            )
        })
        .collect()
}

/// RULE 2: a revision that moves the topic's inline `Subscription` list is deployed in place —
/// the stack completes, the topic ends up with exactly the endpoints the revision names, an
/// entry both revisions name keeps the subscription it already had, and a publish afterwards
/// reaches the named endpoints and no others.
#[tokio::test]
async fn an_inline_subscription_list_update_moves_delivery_in_place() {
    // (case, the list the stack is created with, the list the revision names).
    let rows: &[(&str, &[&str], &[&str])] = &[
        ("one endpoint for another", &["QueueA"], &["QueueB"]),
        ("an endpoint added", &["QueueA"], &["QueueA", "QueueB"]),
        ("an endpoint removed", &["QueueA", "QueueB"], &["QueueB"]),
        (
            "the same endpoints in another order",
            &["QueueA", "QueueB"],
            &["QueueB", "QueueA"],
        ),
    ];

    for (index, (case, held, wanted)) in rows.iter().enumerate() {
        let router = router();
        let stack = format!("inline-list-stack-{index}");
        let topic = format!("inline-list-topic-{index}");
        create_until(
            case,
            &router,
            &stack,
            &inline_list_template(&topic, held),
            "CREATE_COMPLETE",
        )
        .await;
        let arn = topic_arn(&topic);
        let before = subscriptions_of(case, &router, &arn).await;
        let held_endpoints: Vec<String> = held
            .iter()
            .map(|queue| queue_arn(queue_name(queue)))
            .collect();
        for endpoint in &held_endpoints {
            assert!(
                before.contains_key(endpoint),
                "case {case:?}: the created stack must have subscribed {endpoint:?}, got {before:?}"
            );
        }

        cloudformation(
            case,
            &router,
            "UpdateStack",
            &[
                ("StackName", &stack),
                (
                    "TemplateBody",
                    &inline_list_template(&topic, wanted).to_string(),
                ),
            ],
        )
        .await;
        let (status, described) = wait_for_stack_status(&router, &stack, "UPDATE_COMPLETE").await;
        assert_eq!(
            status, "UPDATE_COMPLETE",
            "case {case:?}: the Subscription-list update must be deployed in place, got \
             {status:?} with {described}"
        );

        let after = subscriptions_of(case, &router, &arn).await;
        let wanted_endpoints: Vec<String> = wanted
            .iter()
            .map(|queue| queue_arn(queue_name(queue)))
            .collect();
        let reported: Vec<String> = after.keys().cloned().collect();
        let mut expected = wanted_endpoints.clone();
        expected.sort();
        expected.dedup();
        assert_eq!(
            reported, expected,
            "case {case:?}: the topic must deliver to exactly the endpoints the revision names"
        );
        for endpoint in &wanted_endpoints {
            if let (Some(kept), Some(was)) = (after.get(endpoint), before.get(endpoint)) {
                assert_eq!(
                    kept, was,
                    "case {case:?}: {endpoint:?} is named by both revisions, so its subscription \
                     must be the one that already existed"
                );
            }
        }

        // What the topic publishes now reaches exactly those endpoints.
        sns(
            &router,
            case,
            REGION,
            "Publish",
            &[
                ("TopicArn", &arn),
                ("Message", &published_document().to_string()),
            ],
        )
        .await;
        for (logical_id, name) in QUEUES {
            let url = format!(
                "https://sqs.{REGION}.amazonaws.com/{}/{name}",
                ::engine::emulator_account_id()
            );
            if wanted.contains(logical_id) {
                let delivered = drain_until(&router, case, REGION, &url, 1).await;
                assert_eq!(
                    delivered,
                    vec![published_document()],
                    "case {case:?}: {name} is subscribed, so it must receive what the topic \
                     published"
                );
                continue;
            }
            let delivered = drain(&router, case, REGION, &url).await;
            assert!(
                delivered.is_empty(),
                "case {case:?}: {name} is no longer subscribed, so the publish must not reach \
                 it, got {delivered:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 3: a write-only property is no attribute
// ---------------------------------------------------------------------------

/// The same single-subscription stack as above with ONE output: the attribute `read` names off
/// the subscription.
fn attribute_output_template(topic: &str, queue: &str, read: &str) -> Value {
    let mut template = handles_template(topic, queue);
    template["Resources"]["Sub"]["Properties"]["Region"] = json!(REGION);
    template["Outputs"] = json!({"Read": {"Value": {"Fn::GetAtt": ["Sub", read]}}});
    template
}

/// RULE 3: a property the type's schema marks WRITE-ONLY is no attribute of a resource of that
/// type, so a deployment whose output reads one cannot be carried through — while an output
/// reading a property a read of the resource does answer resolves.
#[tokio::test]
async fn an_output_reading_a_write_only_property_fails_the_deployment() {
    // (case, the attribute the output reads, the status the stack settles in, the value the
    // output carries where the read resolves).
    let rows: &[(&str, &str, &str, Option<&str>)] = &[
        (
            "the Region the subscription's topic resides in, which no read of one answers",
            "Region",
            "ROLLBACK_COMPLETE",
            None,
        ),
        (
            "the protocol the subscription is delivered over, which a read does answer",
            "Protocol",
            "CREATE_COMPLETE",
            Some("sqs"),
        ),
    ];

    for (index, (case, read, settles_in, resolved)) in rows.iter().enumerate() {
        let router = router();
        let stack = format!("write-only-read-stack-{index}");
        let described = create_until(
            case,
            &router,
            &stack,
            &attribute_output_template(
                &format!("write-only-read-topic-{index}"),
                &format!("write-only-read-queue-{index}"),
                read,
            ),
            settles_in,
        )
        .await;
        match resolved {
            Some(value) => assert_eq!(
                outputs_of(&described).get("Read").map(String::as_str),
                Some(*value),
                "case {case:?}: the output must carry the attribute's value, got {described}"
            ),
            None => {
                assert!(
                    !outputs_of(&described).contains_key("Read"),
                    "case {case:?}: a rolled-back stack publishes no output, got {described}"
                );
                // What the deployment failed on is on the stack's own event: the attribute the
                // output read, which the schema has as an input and not as a readable property.
                let events =
                    cloudformation(case, &router, "DescribeStackEvents", &[("StackName", &stack)])
                        .await;
                let said = elements(&events, "ResourceStatusReason");
                let expected = format!(
                    "Requested attribute {read} must be a readonly property in schema for \
                     AWS::SNS::Subscription"
                );
                assert!(
                    said.iter().any(|reason| reason.contains(&expected)),
                    "case {case:?}: the failure must say the attribute is not a readonly \
                     property, expected {expected:?}, got {said:?}"
                );
            }
        }
    }
}
