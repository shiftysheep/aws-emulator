// SPDX-License-Identifier: CC0-1.0

//! TEARING DOWN the estate a fanned-out array job ran on: the job queue and the compute
//! environment behind it, deleted by the client that built them.
//!
//! The RULE under test: **a job queue and a compute environment a client DISABLES and then
//! DELETES stop existing, whatever work ran on them — `DeleteJobQueue` states the precondition
//! ("You must first disable submissions for a queue with the UpdateJobQueue operation") and
//! what the removal takes with it ("All jobs in the queue are eventually terminated when you
//! delete a job queue"), so a client that polls `DescribeJobQueues` for the queue's absence
//! sees it GONE, the jobs that ran on it are terminal, and the compute environment behind it
//! goes the same way.** An array job's children do not keep that estate alive: the children a
//! submit spawned hold capacity and run as tasks of their own, and a client that waits for the
//! array and then takes its estate down has to see every record go.
//!
//! That is the LAST step of a client that fans a workload out: build the network, the roles,
//! the compute environment and the queue, run the array, read what it produced, and then
//! remove what it built. The suites beside this one drive everything up to that point — the
//! fan-out itself ([`crate::wide_array_fans_out_to_what_its_children_reserve`]), the waves the
//! published maximum divides it into
//! ([`crate::wide_array_drains_under_its_capacity_cap`]) — and
//! `teardown_and_quota_shares.rs` drives the removal for a queue holding PLAIN jobs. What is
//! driven here is the removal of an estate an ARRAY ran on, where the children held the
//! environment's vCPUs, ran as Amazon ECS tasks and wrote to log streams of their own: the
//! case a client that polls for the records' absence is in.
//!
//! The rows differ along WHEN the teardown is asked for, which is what the rule generalises
//! over: an array that has already settled, and one whose children are still live — where the
//! removal is also what ends them ("all jobs in the queue are eventually terminated").
//!
//! Sources: `smithy_query(query="doc",shape="DeleteJobQueueRequest")` for the precondition and
//! the ending of the queue's jobs,
//! `smithy_query(query="doc",shape="DeleteComputeEnvironmentRequest")` for the same
//! precondition on the environment, `smithy_query(query="shape",shape="JQStatus,CEStatus")`
//! for the statuses a describe reports, and `smithy_query(query="shape",shape="JobStatus")` for
//! the statuses a job ends in.
//!
//! Nothing here asserts on elapsed time and nothing sleeps outside a poll loop: every wait
//! looks again for the CONDITION under a generous deadline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The network a Fargate placement needs and the signed Batch calls are this test binary's own,
// declared once beside the suites that first needed them: the VPC, subnet, security group and
// the way off the VPC that the image fetch travels, and the Batch call in both its
// must-answer-200 and its judged-by-the-caller form.
use crate::compute_environment_state_and_job_dependencies::{network, Network};
use crate::fargate_job_execution_role_and_task_tags::{
    batch, batch_answered, execution_role, router, FAILED, IMAGE, POLL_INTERVAL,
    PUBLISHED_EXECUTION_POLICY, SUCCEEDED, VALID,
};

/// How long a wait is given before the case fails: many times the spans the job plane, the
/// Amazon ECS tasks behind it and their container runs really take, so a loaded host delays a
/// case instead of breaking it.
const SETTLES_WITHIN: Duration = Duration::from_secs(240);

/// `ArrayProperties$size` for the rows: more children than the published maximum holds at
/// once, so the array really divides into waves and the estate really is busy while it runs.
const SIZE: i32 = 4;

/// `ComputeResource$maxvCpus` the rows publish, against the whole vCPU each child reserves:
/// two children at a time, so [`SIZE`] of them are two waves.
const MAX_VCPUS: i64 = 2;

/// One row: when the client asks for its estate back.
struct Row {
    case: &'static str,
    /// Every name the row creates begins with this, so two rows never collide in the one
    /// engine this suite drives.
    prefix: &'static str,
    /// Whether the row waits for the array to settle before it takes the estate down.
    settled_first: bool,
}

/// The rows differ along WHEN the teardown is asked for — after the array has settled, and
/// while its children are still live, which is the arm where the removal is also what ends
/// them.
const ROWS: &[Row] = &[
    Row {
        case: "an array that has settled before its estate is taken down",
        prefix: "arrteardownsettled",
        settled_first: true,
    },
    Row {
        case: "an array whose children are still live when its estate is taken down",
        prefix: "arrteardownlive",
        settled_first: false,
    },
];

/// The `JobDetail` this store answers for `id`.
async fn described(router: &MultiServiceRouter, id: &str) -> Value {
    let body = batch(router, "/v1/describejobs", json!({"jobs": [id]})).await;
    body["jobs"][0].clone()
}

/// Wait until `predicate` holds of the `JobDetail` of `id`, and answer that detail: the
/// CONDITION rather than a span, under [`SETTLES_WITHIN`].
async fn until_job(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    what: &str,
    predicate: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let detail = described(router, id).await;
        if predicate(&detail) {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what} of {id} inside {SETTLES_WITHIN:?}, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether `status` is one of the terminal `JobStatus` values.
fn is_terminal(status: &str) -> bool {
    status == SUCCEEDED || status == FAILED
}

/// Build the row's estate — network, execution role, compute environment and queue, both
/// polled to `VALID` — and answer the names of the environment, the queue and the job
/// definition the row submits.
async fn estate(router: &MultiServiceRouter, row: &Row) -> (String, String, String) {
    let Network {
        subnet,
        security_group,
    } = network(router, row.prefix).await;
    let role = execution_role(
        router,
        &format!("{}Exec", row.prefix),
        &[PUBLISHED_EXECUTION_POLICY],
    )
    .await;
    let environment = format!("{}-ce", row.prefix);
    let queue = format!("{}-queue", row.prefix);
    let definition = format!("{}-jd", row.prefix);
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": &environment,
            "type": "MANAGED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": MAX_VCPUS,
                "subnets": [subnet],
                "securityGroupIds": [security_group],
            },
        }),
    )
    .await;
    batch(
        router,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": &queue,
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
        }),
    )
    .await;
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let environments = batch(
            router,
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [&environment]}),
        )
        .await;
        let queues = batch(router, "/v1/describejobqueues", json!({"jobQueues": [&queue]})).await;
        if environments["computeEnvironments"][0]["status"].as_str() == Some(VALID)
            && queues["jobQueues"][0]["status"].as_str() == Some(VALID)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: the estate never reached {VALID}, last {environments} {queues}",
            row.case
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    batch(
        router,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": &definition,
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": {
                "image": IMAGE,
                // A program whose own wait keeps the children live long enough for the row
                // that tears the estate down UNDER them; the settled row waits it out.
                "command": ["sh", "-c", "echo SHARD=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 10"],
                "executionRoleArn": role,
                "networkConfiguration": {"assignPublicIp": "ENABLED"},
                "resourceRequirements": [
                    {"type": "VCPU", "value": "1"},
                    {"type": "MEMORY", "value": "2048"},
                ],
            },
        }),
    )
    .await;
    (environment, queue, definition)
}

/// Disable `resource` and delete it, then poll `describe_uri` until this service holds none —
/// the sequence a client takes its estate down with; answers what the two mutations said.
async fn removed(
    router: &MultiServiceRouter,
    case: &str,
    update_uri: &str,
    delete_uri: &str,
    describe_uri: &str,
    member: &str,
    name: &str,
) {
    let (disabled_status, disabled) = batch_answered(
        router,
        update_uri,
        json!({member: name, "state": "DISABLED"}),
    )
    .await;
    assert_eq!(
        disabled_status, 200,
        "case {case:?}: disabling {name} is what a delete requires, got {disabled_status} with \
         {disabled}"
    );
    let (deleted_status, deleted) =
        batch_answered(router, delete_uri, json!({member: name})).await;
    assert_eq!(
        deleted_status, 200,
        "case {case:?}: deleting the disabled {name} is accepted, got {deleted_status} with \
         {deleted}"
    );
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let described = batch(
            router,
            describe_uri,
            json!({format!("{member}s"): [name]}),
        )
        .await;
        let held = described
            .as_object()
            .and_then(|body| body.values().find_map(Value::as_array))
            .map(Vec::len)
            .unwrap_or_default();
        if held == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name} to stop existing inside {SETTLES_WITHIN:?}, last \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the estate an array job ran on is the client's to remove — a queue and a compute
/// environment it disables and deletes stop existing, and the array's children end whether they
/// had finished or were still live.
#[tokio::test]
async fn the_estate_an_array_ran_on_is_removed_when_its_client_deletes_it() {
    let router = router();
    for row in ROWS {
        let case = row.case;
        let (environment, queue, definition) = estate(&router, row).await;

        let submitted = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("{}-job", row.prefix),
                "jobQueue": &queue,
                "jobDefinition": &definition,
                "arrayProperties": {"size": SIZE},
            }),
        )
        .await;
        let parent = submitted["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the array's jobId in {submitted}"))
            .to_string();
        let children: Vec<String> = (0..SIZE).map(|i| format!("{parent}:{i}")).collect();

        if row.settled_first {
            let settled = until_job(&router, case, &parent, "a terminal status", |detail| {
                is_terminal(detail["status"].as_str().unwrap_or_default())
            })
            .await;
            assert_eq!(
                settled["status"].as_str(),
                Some(SUCCEEDED),
                "case {case:?}: every child's program exits zero, so the array settles \
                 {SUCCEEDED}, got {settled}"
            );
        } else {
            // The estate is taken down while the array is still being worked through: at
            // least one child has been placed, so the environment's vCPUs are held and a task
            // is running the container.
            until_job(&router, case, &children[0], "a placed child", |detail| {
                !detail["attempts"]
                    .as_array()
                    .map(Vec::is_empty)
                    .unwrap_or(true)
            })
            .await;
        }

        removed(
            &router,
            case,
            "/v1/updatejobqueue",
            "/v1/deletejobqueue",
            "/v1/describejobqueues",
            "jobQueue",
            &queue,
        )
        .await;

        // Every child of the array is terminal once the queue that held it is gone: the ones
        // that had finished keep the end they reached, and a child the removal ended is
        // terminal too ("all jobs in the queue are eventually terminated").
        for child in &children {
            until_job(&router, case, child, "a terminal status", |detail| {
                is_terminal(detail["status"].as_str().unwrap_or_default())
            })
            .await;
        }
        let parent_detail = until_job(&router, case, &parent, "a terminal status", |detail| {
            is_terminal(detail["status"].as_str().unwrap_or_default())
        })
        .await;
        let summary = parent_detail["arrayProperties"]["statusSummary"].clone();
        let counted: i64 = ["SUCCEEDED", "FAILED"]
            .iter()
            .filter_map(|status| summary[*status].as_i64())
            .sum();
        assert_eq!(
            counted,
            i64::from(SIZE),
            "case {case:?}: the summary counts every child of the array in a terminal status, \
             got {parent_detail}"
        );

        // And the compute environment the queue ordered goes the same way.
        removed(
            &router,
            case,
            "/v1/updatecomputeenvironment",
            "/v1/deletecomputeenvironment",
            "/v1/describecomputeenvironments",
            "computeEnvironment",
            &environment,
        )
        .await;
    }
}
