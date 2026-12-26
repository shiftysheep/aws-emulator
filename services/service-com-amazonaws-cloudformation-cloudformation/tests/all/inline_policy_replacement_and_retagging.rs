// SPDX-License-Identifier: CC0-1.0

//! What a stack UPDATE does to a resource type whose resource is the POLICY of another
//! resource: where its identity goes when the declaration re-points it, and whether a
//! tags-only update touches it at all.
//!
//! RULE 1: a resource type whose primary identifier IS the resource it is attached to
//! (`crate::state::template::composite_identity_properties` records the property that carries
//! it) is identified by the resource its CURRENT declaration names, so an update that
//! re-points it replaces the resource and the record published after the update carries the
//! NEW parent's identifier — which is what `DescribeStackResource`,
//! `ListStackResources` and the policy's own `Ref` report.
//!
//! RULE 2: a stack's `Tags` reach only the resources their owning service holds tags ON, so a
//! tags-only update emits per-resource events for the taggable resources of the stack alone
//! and leaves a resource no tag can reach untouched.
//!
//! The rows span both halves of the inline-policy pair and both services that publish one:
//! `AWS::SQS::QueueInlinePolicy` (identified by the `Queue` it belongs to, which is that
//! queue's url) and `AWS::SNS::TopicInlinePolicy` (identified by its `TopicArn`); the
//! retagging case adds the two PLURAL policy types beside them (`AWS::SQS::QueuePolicy`,
//! `AWS::SNS::TopicPolicy`), which carry no tags either, and the taggable queue and topic the
//! policies are declared on.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::declared_topic_policy_decides_the_alarm_action::sqs;
use crate::harness::{call, create_stack, member, settled_stack, xml_blocks, xml_text, REGION};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The `Sid` every declared document carries, which is what says the grant really landed.
const SID: &str = "DeclaredByTheStack";

/// A router carrying CloudFormation, Amazon SQS and Amazon SNS on ONE engine.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// One row of the replacement table: an inline policy type, the type of the resource it is
/// attached to and how a declaration of each is written.
struct Attached {
    case: &'static str,
    stack: &'static str,
    /// The inline policy type under test.
    policy_type: &'static str,
    /// The type of the resource the policy is attached to.
    parent_type: &'static str,
    /// The property a declaration of the parent states its own name in.
    parent_name_property: &'static str,
    /// The property the policy names the resource it belongs to in — the one part of its
    /// primary identifier.
    parent_property: &'static str,
    /// The action the declared document allows, which must be one of the parent service's.
    action: &'static str,
}

/// Both halves of the inline-policy pair, one per owning service.
fn attached_rows() -> Vec<Attached> {
    vec![
        Attached {
            case: "an AWS::SQS::QueueInlinePolicy moved to the stack's other queue",
            stack: "inline-policy-moved-queue",
            policy_type: "AWS::SQS::QueueInlinePolicy",
            parent_type: "AWS::SQS::Queue",
            parent_name_property: "QueueName",
            parent_property: "Queue",
            action: "sqs:ReceiveMessage",
        },
        Attached {
            case: "an AWS::SNS::TopicInlinePolicy moved to the stack's other topic",
            stack: "inline-policy-moved-topic",
            policy_type: "AWS::SNS::TopicInlinePolicy",
            parent_type: "AWS::SNS::Topic",
            parent_name_property: "TopicName",
            parent_property: "TopicArn",
            action: "sns:Subscribe",
        },
    ]
}

/// A policy document allowing `action` to everyone on the resource `Ref`-ed by `parent`.
fn document(action: &str, parent: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": SID,
            "Effect": "Allow",
            "Principal": {"AWS": "*"},
            "Action": action,
            "Resource": {"Ref": parent},
        }],
    })
}

/// The template one replacement row deploys: two parents of the row's type and the inline
/// policy attached to the one `attached_to` names.
fn attached_template(row: &Attached, attached_to: &str) -> String {
    let parent = |suffix: &str| {
        json!({
            "Type": row.parent_type,
            "Properties": {row.parent_name_property: format!("{}-{suffix}", row.stack)},
        })
    };
    json!({
        "Resources": {
            "First": parent("first"),
            "Second": parent("second"),
            "Grant": {
                "Type": row.policy_type,
                "Properties": {
                    row.parent_property: {"Ref": attached_to},
                    "PolicyDocument": document(row.action, attached_to),
                },
            },
        },
        "Outputs": {
            "FirstRef": {"Value": {"Ref": "First"}},
            "SecondRef": {"Value": {"Ref": "Second"}},
            "GrantRef": {"Value": {"Ref": "Grant"}},
        },
    })
    .to_string()
}

/// The `OutputValue` the settled stack reports for `key`.
fn output(described: &str, key: &str) -> String {
    xml_blocks(described, "member")
        .iter()
        .find(|entry| xml_text(entry, "OutputKey").as_deref() == Some(key))
        .and_then(|entry| xml_text(entry, "OutputValue"))
        .unwrap_or_default()
}

/// The `PhysicalResourceId` `DescribeStackResource` reports for one logical resource.
async fn described_physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource({logical_id}) must answer 200, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// The `PhysicalResourceId` `ListStackResources` reports for one logical resource.
async fn listed_physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (code, body) = call(router, "ListStackResources", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListStackResources must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .find(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .and_then(|entry| xml_text(entry, "PhysicalResourceId"))
        .unwrap_or_default()
}

/// The `Policy` attribute Amazon SQS reports for the queue at `url`.
async fn queue_policy(router: &MultiServiceRouter, case: &str, url: &str) -> String {
    let (code, reported) = sqs(
        router,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["All"]}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetQueueAttributes must answer 200, got {code} {reported}"
    );
    reported
        .pointer("/Attributes/Policy")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE 1: re-pointing an inline policy at another resource replaces it, and the replacement
/// is published under the NEW resource's identifier — by every reader of the stack's
/// resources and by the policy's own `Ref`.
#[tokio::test]
async fn a_repointed_inline_policy_is_published_under_its_new_resource() {
    for row in attached_rows() {
        let case = row.case;
        let router = router();

        let (code, created) = create_stack(
            &router,
            row.stack,
            &attached_template(&row, "First"),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {settled:?} ({described})"
        );
        let first = output(&described, "FirstRef");
        let second = output(&described, "SecondRef");
        assert!(
            !first.is_empty() && !second.is_empty() && first != second,
            "case {case:?}: expected two distinct parents, got {first:?} and {second:?}"
        );
        let before = described_physical_id(&router, case, row.stack, "Grant").await;
        assert_eq!(
            before, first,
            "case {case:?}: expected the policy to start out identified by the first resource, \
             got {before:?}"
        );

        let (code, updated) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &attached_template(&row, "Second")),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::UPDATE_COMPLETE,
            "case {case:?}: expected the update to complete, got {settled:?} ({described})"
        );

        // The replaced policy is identified by the resource it is on NOW.
        let after = described_physical_id(&router, case, row.stack, "Grant").await;
        assert_eq!(
            after, second,
            "case {case:?}: expected DescribeStackResource to report the second resource's \
             identifier, got {after:?}"
        );
        let listed = listed_physical_id(&router, case, row.stack, "Grant").await;
        assert_eq!(
            listed, second,
            "case {case:?}: expected ListStackResources to report the same identifier, got \
             {listed:?}"
        );
        let published = output(&described, "GrantRef");
        assert_eq!(
            published, second,
            "case {case:?}: expected the policy's own Ref to resolve to the second resource's \
             identifier, got {published:?}"
        );

        // ...and the grant really moved with it, read back through the owning service, for the
        // row whose owning service this target calls (`crate::declared_topic_policy_decides_
        // the_alarm_action::sqs` is its one Amazon SQS caller).
        if row.parent_property == "Queue" {
            let on_second = queue_policy(&router, case, &second).await;
            assert!(
                on_second.contains(SID),
                "case {case:?}: expected the declared policy on the second queue, got \
                 {on_second:?}"
            );
            let on_first = queue_policy(&router, case, &first).await;
            assert!(
                !on_first.contains(SID),
                "case {case:?}: expected the grant to be gone from the first queue, got \
                 {on_first:?}"
            );
        }
    }
}

/// One row of the retagging table: a logical id, the type declared under it and whether its
/// owning service holds tags on a resource of that type.
struct Declared {
    logical_id: &'static str,
    resource_type: &'static str,
    taggable: bool,
}

/// The template the retagging case deploys: a queue and a topic — both taggable — and the
/// four policy types declared on them, none of which carries tags.
///
/// Source for each `taggable`: the type's own entry in the "AWS resource and property types
/// reference". `AWS::SQS::Queue` and `AWS::SNS::Topic` each publish a `Tags` property; none of
/// the four policy types publishes one, their resource being the `Policy` attribute of the
/// resource they are declared on.
const RETAGGED: &[Declared] = &[
    Declared {
        logical_id: "OrdersQueue",
        resource_type: "AWS::SQS::Queue",
        taggable: true,
    },
    Declared {
        logical_id: "OrdersTopic",
        resource_type: "AWS::SNS::Topic",
        taggable: true,
    },
    Declared {
        logical_id: "OrdersPolicy",
        resource_type: "AWS::SQS::QueueInlinePolicy",
        taggable: false,
    },
    Declared {
        logical_id: "OrdersQueuePolicy",
        resource_type: "AWS::SQS::QueuePolicy",
        taggable: false,
    },
    Declared {
        logical_id: "OrdersTopicPolicy",
        resource_type: "AWS::SNS::TopicInlinePolicy",
        taggable: false,
    },
    Declared {
        logical_id: "OrdersTopicPolicies",
        resource_type: "AWS::SNS::TopicPolicy",
        taggable: false,
    },
];

/// The template of the retagging case.
fn retagged_template(stack: &str) -> String {
    json!({
        "Resources": {
            "OrdersQueue": {
                "Type": "AWS::SQS::Queue",
                "Properties": {"QueueName": format!("{stack}-queue")},
            },
            "OrdersTopic": {
                "Type": "AWS::SNS::Topic",
                "Properties": {"TopicName": format!("{stack}-topic")},
            },
            "OrdersPolicy": {
                "Type": "AWS::SQS::QueueInlinePolicy",
                "Properties": {
                    "Queue": {"Ref": "OrdersQueue"},
                    "PolicyDocument": document("sqs:ReceiveMessage", "OrdersQueue"),
                },
            },
            "OrdersQueuePolicy": {
                "Type": "AWS::SQS::QueuePolicy",
                "Properties": {
                    "Queues": [{"Ref": "OrdersQueue"}],
                    "PolicyDocument": document("sqs:SendMessage", "OrdersQueue"),
                },
            },
            "OrdersTopicPolicy": {
                "Type": "AWS::SNS::TopicInlinePolicy",
                "Properties": {
                    "TopicArn": {"Ref": "OrdersTopic"},
                    "PolicyDocument": document("sns:Subscribe", "OrdersTopic"),
                },
            },
            "OrdersTopicPolicies": {
                "Type": "AWS::SNS::TopicPolicy",
                "Properties": {
                    "Topics": [{"Ref": "OrdersTopic"}],
                    "PolicyDocument": document("sns:Publish", "OrdersTopic"),
                },
            },
        },
    })
    .to_string()
}

/// The logical ids the stack recorded an UPDATE event for, each once, in logical-id order —
/// the per-resource account of what an update touched. The stack's own events are left out:
/// what a client reads to learn which RESOURCES changed is keyed by their logical ids.
pub(crate) async fn updated_logical_ids(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents must answer 200, got {code} {body}"
    );
    let mut touched: Vec<String> = xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "ResourceStatus")
                .is_some_and(|reported| reported.starts_with("UPDATE_"))
        })
        .filter_map(|event| xml_text(event, "LogicalResourceId"))
        .filter(|logical_id| logical_id != stack)
        .collect();
    touched.sort();
    touched.dedup();
    touched
}

/// RULE 2: a tags-only update emits per-resource events for the taggable resources alone — a
/// resource no tag can reach is not touched by one.
#[tokio::test]
async fn a_tags_only_update_touches_only_the_taggable_resources() {
    let case = "a tags-only update of a stack of taggable and untaggable resources";
    let stack = "inline-policy-retagged";
    let router = router();

    let (code, created) = create_stack(
        &router,
        stack,
        &retagged_template(stack),
        &[
            member("Tags.member.1.Key", "owner"),
            member("Tags.member.1.Value", "platform"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let described = settled_stack(case, &router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled:?} ({described})"
    );
    let before = updated_logical_ids(&router, case, stack).await;
    assert!(
        before.is_empty(),
        "case {case:?}: expected no resource to have been updated yet, got {before:?}"
    );

    // The SAME template body with one changed stack tag: nothing any resource declares moves.
    let (code, updated) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &retagged_template(stack)),
            member("Tags.member.1.Key", "owner"),
            member("Tags.member.1.Value", "orders"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
    );
    let described = settled_stack(case, &router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the update to complete, got {settled:?} ({described})"
    );

    let touched = updated_logical_ids(&router, case, stack).await;
    let mut expected: Vec<String> = RETAGGED
        .iter()
        .filter(|declared| declared.taggable)
        .map(|declared| declared.logical_id.to_string())
        .collect();
    expected.sort();
    assert_eq!(
        touched, expected,
        "case {case:?}: expected the tags-only update to touch the taggable resources alone \
         ({expected:?}), got {touched:?}; the untaggable ones are {:?}",
        RETAGGED
            .iter()
            .filter(|declared| !declared.taggable)
            .map(|declared| (declared.logical_id, declared.resource_type))
            .collect::<Vec<_>>()
    );
}
