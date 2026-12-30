// SPDX-License-Identifier: CC0-1.0

//! Tearing an estate down IN THE DOCUMENTED ORDER: what a job queue the client has already
//! deleted still holds back, and what it does not.
//!
//! The RULE under test: **a resource whose own deletion this service has ALREADY ACCEPTED
//! holds nothing back.** `DeleteComputeEnvironment` states the precondition in its own words —
//! "before you can delete a compute environment, you must set its state to `DISABLED` with the
//! `UpdateComputeEnvironment` API operation and disassociate it from any job queues with the
//! `UpdateJobQueue` API operation" — and `DeleteSchedulingPolicy` refuses a policy a queue
//! still names the same way. So the refusal is about an association that is still THERE to be
//! disassociated: a queue whose own `DeleteJobQueue` has been accepted is on its way out (its
//! status is `DELETING` and its removal is owed by the clock), nothing is submitted to it any
//! more, and the resources it named are free. Refusing them for it would leave a client that
//! tears its estate down in the order the documentation gives — the queue, then the compute
//! environment behind it — waiting for a removal that is never going to be asked for again.
//!
//! The rows differ along what the rule generalises over: the STATE the associating queue is in
//! when the resource behind it is deleted (still there, deletion accepted, already gone), and
//! WHICH resource the queue holds — the compute environment of its `computeEnvironmentOrder`
//! and the scheduling policy of its `schedulingPolicyArn`, the two relationship refusals this
//! service answers.
//!
//! Sources: `smithy_query(query="doc",shape="DeleteComputeEnvironmentRequest")` for the
//! precondition and `smithy_query(query="shape",shape="JQStatus")` for the statuses a queue
//! passes through; the per-status predicate behind both refusals is pinned as a unit test
//! beside the rule (`crate::state::queue_associations`).
//!
//! Nothing here asserts on elapsed time and nothing sleeps outside a poll loop: every wait
//! looks again for the CONDITION under a generous deadline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::job_lifecycle::{compute_environment, error_message, job_queue, Batch};

/// How long a removal the clock owes is given before a case fails: many times the span this
/// service owes such a move, so a loaded host delays a case instead of breaking it.
const REMOVED_WITHIN: Duration = Duration::from_secs(60);

/// How often a wait looks again. It is a poll interval, not a span the rule depends on.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The sentence AWS Batch refuses the delete of an ENVIRONMENT with while a job queue still
/// names it. Fixed text that names no queue, so nothing of the request is in it.
const RELATIONSHIP_REFUSAL: &str = "Cannot delete, found existing JobQueue relationship.";

/// The same refusal for a SCHEDULING POLICY, which AWS words without the terminator.
const POLICY_RELATIONSHIP_REFUSAL: &str = "Cannot delete, found existing JobQueue relationship";

/// What the associating queue is doing when the resource behind it is deleted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Queue {
    /// The client never deleted the queue: the association is still there to be disassociated.
    StillThere,
    /// The client deleted the queue and asks for the resource behind it at once, without
    /// waiting for the record to go.
    DeletionAccepted,
    /// The client deleted the queue and waited for it to stop existing first.
    AlreadyGone,
}

/// One row: the state the queue is in, and whether the resource behind it may then be deleted.
struct Row {
    case: &'static str,
    /// Every name the row creates begins with this, so two rows never collide in one engine.
    prefix: &'static str,
    queue: Queue,
    /// Whether the delete of the resource the queue names is accepted.
    deletable: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a queue the client has not deleted still holds its resources",
        prefix: "held",
        queue: Queue::StillThere,
        deletable: false,
    },
    Row {
        case: "a queue whose deletion was accepted holds nothing back",
        prefix: "deleting",
        queue: Queue::DeletionAccepted,
        deletable: true,
    },
    Row {
        case: "a queue that has already stopped existing holds nothing back",
        prefix: "gone",
        queue: Queue::AlreadyGone,
        deletable: true,
    },
];

/// Wait until the describe at `uri` holds no record of `name`: the CONDITION rather than a
/// span, under [`REMOVED_WITHIN`].
async fn until_absent(batch: &Batch, case: &str, uri: &str, body: Value, what: &str) {
    let deadline = Instant::now() + REMOVED_WITHIN;
    loop {
        let (status, described) = batch.call(uri, body.clone()).await;
        let held = described
            .as_object()
            .and_then(|object| object.values().find_map(Value::as_array))
            .map(Vec::len)
            .unwrap_or_default();
        if status == 200 && held == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what} to stop existing inside {REMOVED_WITHIN:?}, last \
             {status} {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// How many records the describe at `uri` holds for `name`.
async fn held(batch: &Batch, uri: &str, body: Value) -> usize {
    let (_, described) = batch.call(uri, body).await;
    described
        .as_object()
        .and_then(|object| object.values().find_map(Value::as_array))
        .map(Vec::len)
        .unwrap_or_default()
}

/// Disable the queue `name` and take it to the state `row` asks for.
async fn queue_in_state(batch: &Batch, case: &str, name: &str, state: Queue) {
    if state == Queue::StillThere {
        return;
    }
    let (status, disabled) = batch
        .call(
            "/v1/updatejobqueue",
            json!({"jobQueue": name, "state": "DISABLED"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: disabling a queue is what its delete requires, got {disabled}"
    );
    let (status, deleted) = batch
        .call("/v1/deletejobqueue", json!({"jobQueue": name}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: deleting the disabled queue is accepted, got {deleted}"
    );
    if state == Queue::AlreadyGone {
        until_absent(
            batch,
            case,
            "/v1/describejobqueues",
            json!({"jobQueues": [name]}),
            "the queue",
        )
        .await;
    }
}

/// RULE: a job queue whose own deletion has been accepted no longer holds the COMPUTE
/// ENVIRONMENT its order names, so a client that deletes the queue and then the environment
/// behind it is served rather than refused for a queue it has already deleted.
#[tokio::test]
async fn a_deleted_queue_does_not_hold_its_compute_environment() {
    for row in ROWS {
        let case = row.case;
        let batch = Batch::new();
        let environment = format!("{}-ce", row.prefix);
        let queue = format!("{}-queue", row.prefix);
        let environment_arn = compute_environment(&batch, &environment).await;
        job_queue(&batch, &queue, &environment_arn).await;
        queue_in_state(&batch, case, &queue, row.queue).await;

        let (status, disabled) = batch
            .call(
                "/v1/updatecomputeenvironment",
                json!({"computeEnvironment": &environment, "state": "DISABLED"}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: disabling the environment is what its delete requires, got {disabled}"
        );
        let (status, answered) = batch
            .call(
                "/v1/deletecomputeenvironment",
                json!({"computeEnvironment": &environment}),
            )
            .await;
        if row.deletable {
            assert_eq!(
                status, 200,
                "case {case:?}: the delete is accepted, got {answered}"
            );
            until_absent(
                &batch,
                case,
                "/v1/describecomputeenvironments",
                json!({"computeEnvironments": [&environment]}),
                "the compute environment",
            )
            .await;
        } else {
            assert_eq!(
                (status, error_message(&answered).as_str()),
                (400, RELATIONSHIP_REFUSAL),
                "case {case:?}: a queue that is still there refuses the delete, got {answered}"
            );
            assert_eq!(
                held(
                    &batch,
                    "/v1/describecomputeenvironments",
                    json!({"computeEnvironments": [&environment]}),
                )
                .await,
                1,
                "case {case:?}: a refused delete leaves the environment where it was"
            );
        }
    }
}

/// RULE: the same for the SCHEDULING POLICY a queue names — the other relationship refusal
/// this service answers, decided by the same predicate.
#[tokio::test]
async fn a_deleted_queue_does_not_hold_its_scheduling_policy() {
    for row in ROWS {
        let case = row.case;
        let batch = Batch::new();
        let environment = format!("{}-sp-ce", row.prefix);
        let queue = format!("{}-sp-queue", row.prefix);
        let environment_arn = compute_environment(&batch, &environment).await;
        let policy = batch
            .ok(
                "/v1/createschedulingpolicy",
                json!({"name": format!("{}-sp", row.prefix)}),
            )
            .await;
        let policy_arn = policy["arn"].as_str().unwrap_or_default().to_string();
        batch
            .ok(
                "/v1/createjobqueue",
                json!({
                    "jobQueueName": &queue,
                    "priority": 1,
                    "schedulingPolicyArn": &policy_arn,
                    "computeEnvironmentOrder": [
                        {"order": 1, "computeEnvironment": &environment_arn},
                    ],
                }),
            )
            .await;
        queue_in_state(&batch, case, &queue, row.queue).await;

        let (status, answered) = batch
            .call("/v1/deleteschedulingpolicy", json!({"arn": &policy_arn}))
            .await;
        if row.deletable {
            assert_eq!(
                status, 200,
                "case {case:?}: the delete is accepted, got {answered}"
            );
            assert_eq!(
                held(&batch, "/v1/describeschedulingpolicies", json!({"arns": [&policy_arn]}))
                    .await,
                0,
                "case {case:?}: an accepted delete removes the policy"
            );
        } else {
            assert_eq!(
                (status, error_message(&answered).as_str()),
                (400, POLICY_RELATIONSHIP_REFUSAL),
                "case {case:?}: a queue that is still there refuses the delete, got {answered}"
            );
            assert_eq!(
                held(&batch, "/v1/describeschedulingpolicies", json!({"arns": [&policy_arn]}))
                    .await,
                1,
                "case {case:?}: a refused delete leaves the policy where it was"
            );
        }
    }
}
