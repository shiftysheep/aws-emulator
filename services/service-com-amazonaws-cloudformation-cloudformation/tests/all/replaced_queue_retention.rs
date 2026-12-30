// SPDX-License-Identifier: CC0-1.0

//! What an update that REPLACES an `AWS::SQS::Queue` reports, and what becomes of the queue it
//! replaced — asserted through Amazon SQS's own wire.
//!
//! RULE under test: **an update that asks a resource for a value one of its create-only
//! properties cannot take REPLACES that resource inside the update, so every event the stack
//! records for the logical id belongs to the UPDATE family — `UPDATE_IN_PROGRESS` announcing
//! that a new physical resource is being created, `UPDATE_IN_PROGRESS` reporting that create
//! initiated, then `UPDATE_COMPLETE` carrying the NEW physical id — and what becomes of the OLD
//! physical resource in the update's cleanup phase is that resource's own
//! `UpdateReplacePolicy`: `Retain` asks nothing of the owning service and records one
//! `DELETE_SKIPPED` against the old physical id, while any other value deletes the old resource
//! and records `DELETE_IN_PROGRESS` then `DELETE_COMPLETE` against it.**
//!
//! That rule is a property of the update engine rather than of one resource type, and this
//! suite pins it on a type whose physical id is not the name the declaration states at all: a
//! queue is addressed by the URL Amazon SQS mints for it, so every event of the replacement
//! names a URL, and the resource that has to outlive a `Retain` is a queue still HOLDING
//! messages. Where the engine reported such a replacement as a first create, a client following
//! `DescribeStackEvents` could not tell a replacement from a create; where it ignored the
//! attribute, the retained queue and everything on it would be destroyed by a routine rename
//! while the stream reported a successful delete rather than a skip.
//!
//! The rows differ along what the rule generalises over: the `UpdateReplacePolicy` value the
//! declaration carries (absent, and each of the three the attribute takes,
//! `state::deletion_policy` carrying them with the sentence each is published under) and WHICH
//! create-only property the update restates — the `QueueName` the declaration gives, and the
//! `FifoQueue` designator Amazon SQS fixes at creation ("You can provide this attribute only
//! during queue creation. You can't change it for an existing queue"), which is the type's
//! second create-only property. `replacement_update_retention.rs` and
//! `replaced_function_retention.rs` are the same rule over other types and owning services.
//!
//! Every assertion is a client's: the stack is read through `DescribeStackEvents` and
//! `DescribeStackResources`, and each queue through Amazon SQS's `GetQueueUrl`,
//! `GetQueueAttributes` and `ReceiveMessage` — so a queue reported as retained is one Amazon
//! SQS really still holds, still carrying what was sent to it before the update.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    deletion_policy, resource_status, status, RESOURCE_CREATION_INITIATED,
    RESOURCE_REPLACEMENT_IN_PROGRESS,
};

use crate::declared_topic_policy_decides_the_alarm_action::sqs;
use crate::harness::{call, create_stack, member, settled_stack_status, xml_text, REGION};
use crate::replacement_update_retention::{recorded_resources, replacement_events, Event};

/// The logical id every revision below declares the queue under.
const QUEUE_LOGICAL_ID: &str = "Inbox";

/// How Amazon SQS words its refusal of a queue it does not hold, as the `awsJson1_0` wire
/// carries the shape's name in the body's `__type`.
const QUEUE_DOES_NOT_EXIST: &str = "QueueDoesNotExist";

/// The attribute that says how many messages a queue is holding, which is what says a retained
/// queue kept what was on it.
const APPROXIMATE_MESSAGES: &str = "ApproximateNumberOfMessages";

/// The message put on the queue the create made, before the update that replaces it: a retained
/// queue must still hand this back afterwards.
const MARKER_BODY: &str = "the message the replaced queue keeps";

/// A router carrying CloudFormation beside Amazon SQS, which owns the type the templates below
/// declare, both on ONE engine — the shape `core/router/src/lib.rs` mounts every service in.
/// Its own router rather than the shared harness's, which does not mount Amazon SQS.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// One revision's template: the queue under the `QueueName` `name`, designated FIFO where the
/// revision asks for that, carrying `policy` as its `UpdateReplacePolicy` when the row declares
/// one.
fn template(name: &str, fifo: bool, policy: Option<&str>) -> String {
    let mut properties = json!({"QueueName": name});
    if fifo {
        properties["FifoQueue"] = Value::Bool(true);
    }
    let mut declaration = json!({"Type": "AWS::SQS::Queue", "Properties": properties});
    if let (Some(policy), Some(members)) = (policy, declaration.as_object_mut()) {
        members.insert(
            "UpdateReplacePolicy".to_string(),
            Value::String(policy.to_string()),
        );
    }
    json!({"Resources": {QUEUE_LOGICAL_ID: declaration}}).to_string()
}

/// The URL Amazon SQS reports for the queue called `name`, which is the physical resource id
/// the stack publishes for it; `None` where that service answers that it holds no such queue.
async fn queue_url(case: &str, router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (code, body) = sqs(router, "GetQueueUrl", &json!({"QueueName": name})).await;
    match code {
        200 => Some(
            body.get("QueueUrl")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        _ => {
            assert!(
                body.to_string().contains(QUEUE_DOES_NOT_EXIST),
                "case {case:?}: GetQueueUrl({name:?}) must answer 200 for a queue Amazon SQS \
                 holds and {QUEUE_DOES_NOT_EXIST} for one it does not, got {code}: {body}"
            );
            None
        }
    }
}

/// Every attribute Amazon SQS reports for the queue at `url`, or `None` where that service
/// answers that it no longer holds it — which is what says a replaced queue was really deleted
/// rather than merely dropped from the stack's records.
async fn held_attributes(
    case: &str,
    router: &MultiServiceRouter,
    url: &str,
) -> Option<BTreeMap<String, String>> {
    let (code, body) = sqs(
        router,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["All"]}),
    )
    .await;
    match code {
        200 => Some(
            body.get("Attributes")
                .and_then(Value::as_object)
                .map(|attributes| {
                    attributes
                        .iter()
                        .map(|(name, value)| {
                            (
                                name.clone(),
                                value.as_str().unwrap_or_default().to_string(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        _ => {
            assert!(
                body.to_string().contains(QUEUE_DOES_NOT_EXIST),
                "case {case:?}: GetQueueAttributes({url:?}) must answer 200 for a queue Amazon \
                 SQS holds and {QUEUE_DOES_NOT_EXIST} for one it does not, got {code}: {body}"
            );
            None
        }
    }
}

/// Put [`MARKER_BODY`] on the queue at `url`, so what a retained queue keeps can be read back
/// off it after the update.
async fn send_the_marker(case: &str, router: &MultiServiceRouter, url: &str) {
    let (code, body) = sqs(
        router,
        "SendMessage",
        &json!({"QueueUrl": url, "MessageBody": MARKER_BODY}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: SendMessage to {url:?} must answer 200, got {code} {body}"
    );
}

/// The bodies waiting on the queue at `url` right now.
async fn waiting_bodies(case: &str, router: &MultiServiceRouter, url: &str) -> Vec<String> {
    let (code, body) = sqs(
        router,
        "ReceiveMessage",
        &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: ReceiveMessage from {url:?} must answer 200, got {code} {body}"
    );
    body.get("Messages")
        .and_then(Value::as_array)
        .map(|messages| {
            messages
                .iter()
                .map(|message| {
                    message
                        .get("Body")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One row: the `UpdateReplacePolicy` the queue's declaration carries, the two `QueueName`s the
/// two revisions ask for, and whether the second revision also designates the queue FIFO.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// `None` is a declaration that states no `UpdateReplacePolicy` at all.
    policy: Option<&'static str>,
    first: &'static str,
    second: &'static str,
    /// Whether the REPLACEMENT is designated FIFO, which is the type's second create-only
    /// property. A FIFO queue's name must end with `.fifo`, so such a row renames as well.
    fifo_replacement: bool,
    /// Whether the OLD queue must survive the replacement — true exactly for `Retain`.
    retains_the_old: bool,
}

/// The rows: every value `UpdateReplacePolicy` takes and a declaration stating none, over the
/// two create-only properties of the type.
///
/// The policy values are `Delete`, `Retain` and `Snapshot`, as `state::deletion_policy` carries
/// them; a declaration stating none gets `Delete`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a queue renamed under UpdateReplacePolicy Retain",
            stack: "replaced-queue-retain",
            policy: Some(deletion_policy::RETAIN),
            first: "replaced-queue-retain-one",
            second: "replaced-queue-retain-two",
            fifo_replacement: false,
            retains_the_old: true,
        },
        Row {
            case: "a queue renamed with no UpdateReplacePolicy declared",
            stack: "replaced-queue-default",
            policy: None,
            first: "replaced-queue-default-one",
            second: "replaced-queue-default-two",
            fifo_replacement: false,
            retains_the_old: false,
        },
        Row {
            case: "a queue renamed under UpdateReplacePolicy Delete",
            stack: "replaced-queue-delete",
            policy: Some(deletion_policy::DELETE),
            first: "replaced-queue-delete-one",
            second: "replaced-queue-delete-two",
            fifo_replacement: false,
            retains_the_old: false,
        },
        Row {
            // "For resources that support snapshots, CloudFormation creates a snapshot for the
            // resource before deleting it" — Amazon SQS takes no snapshot of a queue, so there
            // is none to take and the old queue is deleted.
            case: "a queue renamed under UpdateReplacePolicy Snapshot, a type its service takes \
                   no snapshot of",
            stack: "replaced-queue-snapshot",
            policy: Some(deletion_policy::SNAPSHOT),
            first: "replaced-queue-snapshot-one",
            second: "replaced-queue-snapshot-two",
            fifo_replacement: false,
            retains_the_old: false,
        },
        Row {
            case: "a standard queue turned FIFO under UpdateReplacePolicy Retain",
            stack: "replaced-queue-fifo-retain",
            policy: Some(deletion_policy::RETAIN),
            first: "replaced-queue-fifo-retain-one",
            second: "replaced-queue-fifo-retain-two.fifo",
            fifo_replacement: true,
            retains_the_old: true,
        },
        Row {
            case: "a standard queue turned FIFO with no UpdateReplacePolicy declared",
            stack: "replaced-queue-fifo-default",
            policy: None,
            first: "replaced-queue-fifo-default-one",
            second: "replaced-queue-fifo-default-two.fifo",
            fifo_replacement: true,
            retains_the_old: false,
        },
    ]
}

/// RULE: see the module header — a replaced queue is announced as the update's own, and the
/// fate of the queue it replaced is that declaration's `UpdateReplacePolicy`.
#[tokio::test]
async fn a_replaced_queue_is_announced_and_its_update_replace_policy_honoured() {
    for row in rows() {
        let Row {
            case,
            stack,
            policy,
            first,
            second,
            fifo_replacement,
            retains_the_old,
        } = row;
        let router = router();

        // The revision that CREATES the queue, under the first name.
        let (code, body) =
            create_stack(&router, stack, &template(first, false, policy), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the create must be accepted, got {code} {body}"
        );
        // A DELETED stack is no longer reported under its NAME, so the read that waits out the
        // deletion below addresses it by the id the create minted.
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            !stack_id.is_empty(),
            "case {case:?}: expected CreateStack to report a StackId, got {body}"
        );
        let created = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            created,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {created:?}"
        );
        let old_url = queue_url(case, &router, first)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected Amazon SQS to hold {first:?}"));
        assert!(
            held_attributes(case, &router, &old_url).await.is_some(),
            "case {case:?}: expected Amazon SQS to report the queue at {old_url:?}"
        );
        // ...with a message on it, which is what a retained queue has to keep.
        send_the_marker(case, &router, &old_url).await;

        // ...and the revision that restates a create-only property — the `QueueName`, and on
        // the FIFO rows the designator as well — which is a value the queue that exists cannot
        // take: the update REPLACES it.
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", stack),
                member("TemplateBody", &template(second, fifo_replacement, policy)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the update must be accepted, got {code} {body}"
        );
        let updated = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            updated,
            status::UPDATE_COMPLETE,
            "case {case:?}: expected the replacing update to complete, got {updated:?}"
        );
        let new_url = queue_url(case, &router, second)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected Amazon SQS to hold {second:?}"));
        assert_ne!(
            new_url, old_url,
            "case {case:?}: expected the replacement to be a queue of its own"
        );

        // The replacement is reported as the UPDATE's own: announced with the reason that says
        // a new physical resource is being created, initiated, then complete under the NEW
        // physical id — and no event of the replacement belongs to the CREATE family.
        let events = replacement_events(case, &router, stack, QUEUE_LOGICAL_ID).await;
        let announced = vec![
            Event {
                status: resource_status::UPDATE_IN_PROGRESS.to_string(),
                reason: Some(RESOURCE_REPLACEMENT_IN_PROGRESS.to_string()),
                physical_id: Some(String::new()),
            },
            Event {
                status: resource_status::UPDATE_IN_PROGRESS.to_string(),
                reason: Some(RESOURCE_CREATION_INITIATED.to_string()),
                physical_id: Some(new_url.clone()),
            },
            Event {
                status: resource_status::UPDATE_COMPLETE.to_string(),
                reason: None,
                physical_id: Some(new_url.clone()),
            },
        ];
        assert_eq!(
            events.get(..announced.len()).unwrap_or_default(),
            announced.as_slice(),
            "case {case:?}: expected the replacement to be announced, initiated and completed \
             as {announced:?}, got {events:?}"
        );

        // What the cleanup phase did with the OLD queue, as the event stream reports it: the
        // statuses the policy owes, in order, and nothing else...
        let cleanup: Vec<Event> = events[announced.len()..].to_vec();
        let owed: Vec<&str> = if retains_the_old {
            vec![resource_status::DELETE_SKIPPED]
        } else {
            vec![
                resource_status::DELETE_IN_PROGRESS,
                resource_status::DELETE_COMPLETE,
            ]
        };
        assert_eq!(
            cleanup
                .iter()
                .map(|event| event.status.as_str())
                .collect::<Vec<&str>>(),
            owed,
            "case {case:?}: expected the cleanup of the replaced queue to report {owed:?} and \
             nothing else, got {cleanup:?}"
        );
        // ...and the event that CONCLUDES it names the OLD queue, carrying no reason: nothing
        // failed, so there is nothing to explain.
        let concluded = cleanup.last().expect("the cleanup reports a conclusion");
        assert_eq!(
            (concluded.physical_id.as_deref(), concluded.reason.as_deref()),
            (Some(old_url.as_str()), None),
            "case {case:?}: expected {} to name {old_url:?} with no reason, got {concluded:?}",
            concluded.status
        );

        // ...and as Amazon SQS answers: the replacement is there, and the queue it replaced is
        // exactly where the policy leaves it — still holding the message that was sent to it,
        // because a retained resource is left alone rather than re-created.
        assert!(
            held_attributes(case, &router, &new_url).await.is_some(),
            "case {case:?}: expected Amazon SQS to hold the replacement at {new_url:?}"
        );
        let old = held_attributes(case, &router, &old_url).await;
        assert_eq!(
            old.is_some(),
            retains_the_old,
            "case {case:?}: expected {old_url:?} to {} the update's cleanup, got {old:?}",
            if retains_the_old {
                "outlive"
            } else {
                "be deleted by"
            }
        );
        if retains_the_old {
            let holding = old
                .as_ref()
                .and_then(|attributes| attributes.get(APPROXIMATE_MESSAGES).cloned());
            assert_eq!(
                holding.as_deref(),
                Some("1"),
                "case {case:?}: expected the retained queue to still report one message, got \
                 {holding:?}"
            );
            let bodies = waiting_bodies(case, &router, &old_url).await;
            assert_eq!(
                bodies,
                vec![MARKER_BODY.to_string()],
                "case {case:?}: expected the retained queue to still hand back what was sent to \
                 it, got {bodies:?}"
            );
        }

        // The stack records exactly one resource under the logical id, and it is the
        // replacement: the record of the queue it replaced is gone either way.
        let recorded = recorded_resources(case, &router, stack).await;
        let under_the_logical_id: Vec<&(String, String)> = recorded
            .iter()
            .filter(|(logical, _)| logical == QUEUE_LOGICAL_ID)
            .collect();
        assert_eq!(
            under_the_logical_id.len(),
            1,
            "case {case:?}: expected exactly one record under {QUEUE_LOGICAL_ID:?}, got \
             {recorded:?}"
        );
        assert_eq!(
            under_the_logical_id[0].1, new_url,
            "case {case:?}: expected the record to name the replacement, got {:?}",
            under_the_logical_id[0].1
        );

        // And a retained queue outlives the stack as well: the stack released it, so the
        // stack's own deletion owes no call about it, while the replacement it still manages is
        // deleted.
        let (code, body) = call(&router, "DeleteStack", &[member("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the deletion must be accepted, got {code} {body}"
        );
        let deleted = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            deleted,
            status::DELETE_COMPLETE,
            "case {case:?}: expected the deletion to complete, got {deleted:?}"
        );
        assert!(
            held_attributes(case, &router, &new_url).await.is_none(),
            "case {case:?}: expected the stack's own deletion to delete {new_url:?}"
        );
        let old = held_attributes(case, &router, &old_url).await;
        assert_eq!(
            old.is_some(),
            retains_the_old,
            "case {case:?}: expected {old_url:?} to {} the stack's deletion, got {old:?}",
            if retains_the_old {
                "outlive"
            } else {
                "have been gone before"
            }
        );
    }
}
