// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a queue-limit association does to `DeleteQueue`.
//!
//! The rule under test: a queue-limit association joins ONE queue and ONE limit and is
//! reached through both of them, so while it exists EITHER end is still in use and a delete
//! of that end is refused as a conflict over the resource that is IN USE — HTTP 409
//! `ConflictException`, `reason` `RESOURCE_IN_USE`, with the blocked resource as the
//! `resourceId`/`resourceType` the model documents as "the resource in use" and the fixed
//! sentence of that error class, which interpolates no id. The limit end of it is already
//! covered by the `DeleteLimit` suites; these tests pin the QUEUE end: the queue survives
//! the refused delete with everything under it, and the identical delete goes through once
//! the association is gone — the sequence `DeleteQueueLimitAssociation` documents
//! (`UpdateQueueLimitAssociation` to a stop, polled to `STOPPED`, then the delete).
//!
//! The rows differ along how many limits are associated with the queue and along the
//! `QueueLimitAssociationStatus` each association is in, because the refusal is about the
//! association EXISTING and not about the status it is in — the same thing that blocks the
//! limit at the other end of it.
//!
//! The harness (`Emulator`) and the association, limit and poll helpers are the ones the
//! other suites in this target drive the service with, so every call goes through routing,
//! deserialization, constraint validation, the handler and serialization, exactly as the
//! router does in production.

use serde_json::Value;

use crate::delete_queue_limit_association::delete_association;
use crate::farm_queue_job::{error_code, string_at, Emulator};
use crate::limit::create_limit;
use crate::queue_limit_association::{
    associate_ok, association_path, create_association_path, limit_body, read_association,
};
use crate::update_queue_limit_association::{poll_until_status, update, STOPPED};

/// The `resourceType` this service reports for a queue: the way the API path
/// (`/2023-10-12/farms/{farmId}/queues/{queueId}`) spells the resource.
const RESOURCE_TYPE: &str = "queue";

/// The whole sentence this service answers a queue whose delete a limit association blocks.
/// Fixed text for the error class: no id of the request or of the store enters it, because
/// the blocked queue travels in `resourceId`/`resourceType`.
const IN_USE_BY_LIMITS: &str =
    "Request could not be completed: Queue is associated with one or more Limits.";

/// `DELETE /2023-10-12/farms/{farmId}/queues/{queueId}`, from
/// `smithy_query(query="operation", operation="DeleteQueue")`.
fn queue_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}")
}

async fn delete_queue(emulator: &Emulator, farm_id: &str, queue_id: &str) -> (u16, Value) {
    emulator
        .call("DELETE", &queue_path(farm_id, queue_id), None, None)
        .await
}

/// The `(limitId, status)` pairs `ListQueueLimitAssociations` reports for one queue,
/// sorted, so a row compares the SET of associations the queue still holds.
async fn associations_of_queue(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
) -> Vec<(String, String)> {
    let (status, body) = emulator
        .get(&format!(
            "{}?queueId={queue_id}",
            create_association_path(farm_id)
        ))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListQueueLimitAssociations to answer 200, got {status} with \
         {body}"
    );
    let mut pairs: Vec<(String, String)> = body["queueLimitAssociations"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a queueLimitAssociations list in {body}")
        })
        .iter()
        .map(|item| (string_at(item, "limitId"), string_at(item, "status")))
        .collect();
    pairs.sort();
    pairs
}

/// Assert the answer is the refusal this service gives for a queue a limit association
/// still holds, and that it names the queue as the resource in use.
fn assert_in_use_by_limits(case: &str, got: u16, body: &Value, queue_id: &str) {
    assert_eq!(
        got, 409,
        "case {case:?}: expected DeleteQueue to answer 409, got {got} with {body}"
    );
    assert_eq!(
        (
            error_code(body),
            string_at(body, "message"),
            string_at(body, "reason"),
            string_at(body, "resourceType"),
            string_at(body, "resourceId"),
        ),
        (
            "ConflictException".to_string(),
            IN_USE_BY_LIMITS.to_string(),
            "RESOURCE_IN_USE".to_string(),
            RESOURCE_TYPE.to_string(),
            queue_id.to_string(),
        ),
        "case {case:?}: expected the 409 to carry the class's fixed sentence and name the \
         queue in use, got {body}"
    );
}

/// Stop the association of `queue_id` and `limit_id` and delete it, the way
/// `DeleteQueueLimitAssociation` documents: ask for a stop, poll the read until it reports
/// `STOPPED`, then delete.
async fn detach(emulator: &Emulator, case: &str, farm_id: &str, queue_id: &str, limit_id: &str) {
    poll_until_status(emulator, case, farm_id, queue_id, limit_id, STOPPED).await;
    let (got, body) = delete_association(emulator, farm_id, queue_id, limit_id).await;
    assert_eq!(
        got, 200,
        "case {case:?}: expected the stopped association to be deleted, got {got} with {body}"
    );
}

/// What a row associates with its queue: one limit per entry, with the status the
/// association is asked for before the delete lands (`None` leaves it `ACTIVE`).
type Association = (&'static str, Option<&'static str>);

/// One row: the case, and the associations its queue holds.
struct Case {
    case: &'static str,
    associations: Vec<Association>,
}

#[tokio::test]
async fn delete_queue_is_refused_while_a_limit_is_associated_with_it() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Queue in use by limits").await;

    // The rows differ along how many limits the queue is associated with and along the
    // status of each association — the queue's work subject to the limit, each documented
    // way of winding that usage down, and the terminal status the wind-down reaches —
    // because what blocks the delete is the association existing, not its status.
    let cases: Vec<Case> = vec![
        Case {
            case: "one association, subjecting the queue's work to the limit",
            associations: vec![("amount.maya", None)],
        },
        Case {
            case: "one association, asked to stop and complete its tasks",
            associations: vec![("amount.nuke", Some("STOP_LIMIT_USAGE_AND_COMPLETE_TASKS"))],
        },
        Case {
            case: "one association, asked to stop and cancel its tasks",
            associations: vec![("amount.houdini", Some("STOP_LIMIT_USAGE_AND_CANCEL_TASKS"))],
        },
        Case {
            case: "three associations, every one of them active",
            associations: vec![
                ("amount.blender", None),
                ("amount.katana", None),
                ("amount.mari", None),
            ],
        },
        Case {
            case: "two associations, one active and one stopping",
            associations: vec![
                ("amount.arnold", None),
                ("amount.vray", Some("STOP_LIMIT_USAGE_AND_COMPLETE_TASKS")),
            ],
        },
    ];

    for (index, Case { case, associations }) in cases.iter().enumerate() {
        let queue_id = emulator.queue(&farm_id, case).await;
        // A queue of the same farm holding its own association, so each row also shows the
        // refusal following the queue the request names and not the farm's associations as
        // a whole.
        let bystander = emulator.queue(&farm_id, &format!("{case} bystander")).await;
        let bystander_limit = create_limit(
            &emulator,
            &farm_id,
            // `amountRequirementName` is `amount.` plus an identifier, and two limits
            // carrying the same one are not both associated with one queue, so each row's
            // bystander limit declares its own.
            limit_body("Bystander", &format!("amount.bystander{index}")),
        )
        .await;
        associate_ok(&emulator, &farm_id, &bystander, &bystander_limit).await;

        let mut limits: Vec<String> = Vec::new();
        for (amount_requirement_name, asked_for) in associations {
            let limit_id = create_limit(
                &emulator,
                &farm_id,
                limit_body(case, amount_requirement_name),
            )
            .await;
            associate_ok(&emulator, &farm_id, &queue_id, &limit_id).await;
            if let Some(status) = asked_for {
                update(&emulator, case, &farm_id, &queue_id, &limit_id, status).await;
            }
            limits.push(limit_id);
        }

        let (got, body) = delete_queue(&emulator, &farm_id, &queue_id).await;
        assert_in_use_by_limits(case, got, &body, &queue_id);
        // The sentence is fixed text for the class: no id is interpolated into it.
        let message = string_at(&body, "message");
        assert!(
            !message.contains(&queue_id) && !limits.iter().any(|limit| message.contains(limit)),
            "case {case:?}: expected the message to interpolate no id, got {message:?}"
        );

        // The refused delete removed nothing: the queue is still readable and every
        // association it holds is still listed under it.
        let (got, read) = emulator.get(&queue_path(&farm_id, &queue_id)).await;
        assert_eq!(
            (got, string_at(&read, "queueId")),
            (200, queue_id.clone()),
            "case {case:?}: expected the refused queue to stay readable, got {got} with {read}"
        );
        let listed = associations_of_queue(&emulator, case, &farm_id, &queue_id).await;
        assert_eq!(
            listed.len(),
            limits.len(),
            "case {case:?}: expected the queue to still hold {} association(s), got {listed:?}",
            limits.len()
        );
        for limit_id in &limits {
            let held = read_association(&emulator, &farm_id, &queue_id, limit_id).await;
            assert_eq!(
                string_at(&held, "queueId"),
                queue_id,
                "case {case:?}: expected {limit_id} to still be associated with the queue, got \
                 {held}"
            );
        }

        // The refusal follows the state, not the request: once every association is stopped
        // and deleted the identical delete succeeds, and the queue reads back as the
        // modelled 404.
        for limit_id in &limits {
            update(
                &emulator,
                case,
                &farm_id,
                &queue_id,
                limit_id,
                "STOP_LIMIT_USAGE_AND_CANCEL_TASKS",
            )
            .await;
        }
        for limit_id in &limits {
            detach(&emulator, case, &farm_id, &queue_id, limit_id).await;
        }
        let (got, body) = delete_queue(&emulator, &farm_id, &queue_id).await;
        assert_eq!(
            got, 200,
            "case {case:?}: expected the unblocked DeleteQueue to answer 200, got {got} with \
             {body}"
        );
        assert!(
            body.is_null() || body.as_object().is_some_and(|members| members.is_empty()),
            "case {case:?}: expected an empty DeleteQueue response, got {body}"
        );
        let (got, read) = emulator.get(&queue_path(&farm_id, &queue_id)).await;
        assert_eq!(
            (
                got,
                error_code(&read),
                string_at(&read, "message"),
                string_at(&read, "resourceType"),
                string_at(&read, "resourceId"),
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                format!("Resource of type {RESOURCE_TYPE} with id {queue_id} does not exist."),
                RESOURCE_TYPE.to_string(),
                queue_id.clone(),
            ),
            "case {case:?}: expected the deleted queue to be gone, got {got} with {read}"
        );

        // The queue nothing deleted is untouched, association and all.
        let other = read_association(&emulator, &farm_id, &bystander, &bystander_limit).await;
        assert_eq!(
            string_at(&other, "queueId"),
            bystander,
            "case {case:?}: expected another queue's association to be untouched, got {other}"
        );
    }
}

#[tokio::test]
async fn delete_queue_succeeds_while_no_limit_is_associated_with_it() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Queue no limit holds").await;
    let shared_limit = create_limit(
        &emulator,
        &farm_id,
        limit_body("Shared", "amount.shared"),
    )
    .await;

    // The rule's other half: a queue no association names is deleted. The rows differ along
    // why the queue holds none — it never did, another queue of the same farm holds the
    // association instead, and the association it held was stopped and deleted.
    let cases: [&str; 3] = [
        "a queue no association ever named",
        "a queue whose sibling holds the association",
        "a queue whose association was deleted",
    ];

    for case in cases {
        let queue_id = emulator.queue(&farm_id, case).await;
        match case {
            "a queue whose sibling holds the association" => {
                let sibling = emulator.queue(&farm_id, &format!("{case} sibling")).await;
                associate_ok(&emulator, &farm_id, &sibling, &shared_limit).await;
            }
            "a queue whose association was deleted" => {
                let limit_id = create_limit(
                    &emulator,
                    &farm_id,
                    limit_body(case, "amount.detached"),
                )
                .await;
                associate_ok(&emulator, &farm_id, &queue_id, &limit_id).await;
                update(
                    &emulator,
                    case,
                    &farm_id,
                    &queue_id,
                    &limit_id,
                    "STOP_LIMIT_USAGE_AND_COMPLETE_TASKS",
                )
                .await;
                detach(&emulator, case, &farm_id, &queue_id, &limit_id).await;
                let (got, read) = emulator
                    .get(&association_path(&farm_id, &queue_id, &limit_id))
                    .await;
                assert_eq!(
                    got, 404,
                    "case {case:?}: expected the deleted association to be gone, got {got} with \
                     {read}"
                );
            }
            _ => {}
        }

        let (got, body) = delete_queue(&emulator, &farm_id, &queue_id).await;
        assert_eq!(
            got, 200,
            "case {case:?}: expected DeleteQueue to answer 200, got {got} with {body}"
        );
        let (got, read) = emulator.get(&queue_path(&farm_id, &queue_id)).await;
        assert_eq!(
            (got, error_code(&read)),
            (404, "ResourceNotFoundException".to_string()),
            "case {case:?}: expected the deleted queue to be gone, got {got} with {read}"
        );
    }
}
