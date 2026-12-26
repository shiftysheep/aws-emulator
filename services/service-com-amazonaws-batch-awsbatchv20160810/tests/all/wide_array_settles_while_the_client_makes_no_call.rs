// SPDX-License-Identifier: CC0-1.0

//! A WIDE array job settles for a client that makes NO call of this service while it waits.
//!
//! RULE under test: **every transition this service's clock owes the children of an array job is
//! materialised with no further call from any client — so an array whose children a compute
//! environment's `maxvCpus` serialises into waves reaches its terminal status, and every child
//! performs its own work, for a caller that polls nothing of AWS Batch at all.** `ComputeResource$maxvCpus`
//! is "the maximum number of vCPUs that a compute environment can support", so the children of a
//! wide array are admitted onto it a wave at a time and each wave waits for the one before it to
//! give its capacity back; what this suite pins is that NOTHING of that waiting depends on a client
//! looking: a wave left waiting behind capacity that is free is a wave the clock still owes, so the
//! array a client submitted and walked away from still finishes.
//!
//! That is what divides this suite from `wide_array_fans_out_to_what_its_children_reserve.rs`,
//! which drives the same estate while polling `DescribeJobs` every few tens of milliseconds: a
//! caller that polls that fast DRAINS the service on every look, so it cannot tell a service whose
//! own clock finishes the array from one that only moves when somebody calls. Here the only thing
//! watched while the array runs is the OBJECT STORE — the children's own output objects, which
//! belong to Amazon S3 — and the one `DescribeJobs` of this suite is made after they are all there.
//!
//! The rows differ along what the rule generalises over: the vCPUs one child reserves against the
//! maximum the environment publishes, and so how many waves the array divides into — a quarter of a
//! vCPU against four (sixteen children at once, two waves) and a whole vCPU against the same four
//! (four at once, six waves). Each row drives the SAME twenty-four children.
//!
//! Sources: `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")` for the
//! array's `size` and the parent's `statusSummary`, `smithy_query(query="shape",shape="JobStatus")`
//! for the statuses, `smithy_query(query="doc",shape="ComputeResource",member="maxvCpus")` for the
//! cap, and `smithy_query(query="doc",shape="ResourceRequirement",member="value")` for the
//! `VCPU`/`MEMORY` pairs a Fargate child is registered with.
//!
//! Nothing here asserts on elapsed time, nothing sleeps outside a poll loop and nothing is written
//! to disk: every wait looks again for the CONDITION under a generous deadline.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, execution_role, iam, IMAGE, PUBLISHED_EXECUTION_POLICY,
};
use crate::wide_array_fans_out_to_what_its_children_reserve::{network, s3};

/// The six services on ONE shared engine, the way `core/router/src/lib.rs` mounts every service —
/// with the engine KEPT, so this suite can watch the state the clock produces without calling the
/// service whose clock is under test.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// The `JobStatus` the store holds for `job_id`, read straight out of the state the clock writes —
/// which is an OBSERVATION and not a call: no handler runs for it, so nothing of this service's
/// clock is driven by looking.
fn stored_status(engine: &Arc<engine::InMemoryEngine>, job_id: &str) -> String {
    state::service_state(&**engine)
        .expect("the batch store is reachable")
        .lock()
        .jobs
        .get(job_id)
        .map(|job| job.status.clone())
        .unwrap_or_default()
}

/// What the store holds for the array `parent_id` and its children, for the message a wait that
/// ran out carries: the status each record is in, what the clock still owes it and how far the
/// Amazon ECS task behind it got.
fn stored_report(engine: &Arc<engine::InMemoryEngine>, parent_id: &str) -> String {
    let store = state::service_state(&**engine).expect("the batch store is reachable");
    let guard = store.lock();
    let mut rows: Vec<String> = Vec::new();
    rows.push(format!("owed={:?}", guard.next_owed_due_at()));
    for index in -1..SIZE {
        let id = if index < 0 {
            parent_id.to_string()
        } else {
            state::array_child_job_id(parent_id, index)
        };
        if let Some(job) = guard.jobs.get(&id) {
            rows.push(format!(
                "{index}:{} due={:?} disp={:?} run={} attempts={} started={:?} ended={:?}",
                job.status,
                job.next_phase_due_at,
                job.task_dispatch,
                job.container_run.is_some(),
                job.attempts.len(),
                job.started_at,
                job.ended_at,
            ));
        }
    }
    rows.join(" | ")
}

/// The terminal `JobStatus` members and the `CEStatus`/`JQStatus` a create settles into, spelled
/// out rather than imported so a wrong constant in the implementation cannot make this pass.
/// Source: `smithy_query(query="shape",shape="JobStatus,CEStatus,JQStatus")`.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";
const VALID: &str = "VALID";

/// The `JobStatus` values no child of a settled array is in any more.
const LIVE_STATUSES: &[&str] = &["SUBMITTED", "PENDING", "RUNNABLE", "STARTING", "RUNNING"];

/// How many children every row submits.
const SIZE: i32 = 24;

/// The maximum every row's compute environment publishes, which is what serialises those children
/// into waves.
const MAX_VCPUS: i64 = 4;

/// How long a row is given to settle, polled for the CONDITION rather than waited out: many times
/// the spans the job plane and the Amazon ECS tasks behind it really take, so a loaded host delays
/// the row instead of breaking it.
const SETTLES_WITHIN: Duration = Duration::from_secs(180);

/// How long the setup is given to bring the compute environment and its queue to `VALID`.
const SETUP_WITHIN: Duration = Duration::from_secs(120);

/// How long one look waits before the next. It is a look at the OBJECT STORE, never at AWS Batch:
/// what this suite asserts is that the array settles without this client calling that service.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// One row: what each child reserves, and how many of them the published maximum holds at once.
struct Row {
    case: &'static str,
    /// A name of this row's own, so the two rows' resources never collide.
    prefix: &'static str,
    /// `ResourceRequirement$value` for `VCPU`, as the member carries it.
    vcpus: &'static str,
    /// The `MEMORY` it is paired with, which Fargate pairs with that vCPU value.
    memory: &'static str,
    /// How many children that maximum holds at one instant — `maxvCpus` over the reservation,
    /// stated from the two numbers rather than read out of the implementation.
    concurrency: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "twenty-four quarter-vCPU children against four published vCPUs",
        prefix: "quarter",
        vcpus: "0.25",
        memory: "512",
        concurrency: 16,
    },
    Row {
        case: "twenty-four whole-vCPU children against four published vCPUs",
        prefix: "whole",
        vcpus: "1",
        memory: "2048",
        concurrency: 4,
    },
];

/// The body of input shard `index`, whose SHA-256 its own child must write back.
fn shard_body(index: i32) -> String {
    format!("the-bytes-of-shard-{index}-and-nothing-else")
}

/// The keys the bucket `bucket` holds under `prefix`, read through Amazon S3's own listing.
async fn keys_under(router: &MultiServiceRouter, bucket: &str, prefix: &str) -> BTreeSet<String> {
    let (status, body) = s3(router, "GET", &format!("/{bucket}?prefix={prefix}"), b"").await;
    if status != 200 {
        return BTreeSet::new();
    }
    let mut keys = BTreeSet::new();
    let mut rest = body.as_str();
    while let Some(from) = rest.find("<Key>") {
        rest = &rest[from + "<Key>".len()..];
        let Some(to) = rest.find("</Key>") else {
            break;
        };
        keys.insert(rest[..to].to_string());
        rest = &rest[to..];
    }
    keys
}

/// RULE: a twenty-four wide array job whose children a `maxvCpus` cap serialises into waves reaches
/// its terminal status — and every child performs its own work — while the client that submitted it
/// makes no call of AWS Batch at all.
#[tokio::test]
async fn a_wide_array_settles_while_its_client_makes_no_call_of_this_service() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_and_engine();
        let bucket = format!("{}-shards", row.prefix);

        // The bucket and the input shards, written by this client before anything is submitted.
        let (status, text) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateBucket answered {status}: {text}"
        );
        let mut digests: Vec<String> = Vec::with_capacity(SIZE as usize);
        for index in 0..SIZE {
            let body = shard_body(index);
            let (status, text) = s3(
                &router,
                "PUT",
                &format!("/{bucket}/in/shard-{index}"),
                body.as_bytes(),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: PutObject in/shard-{index} answered {status}: {text}"
            );
            digests.push(format!("{:x}", Sha256::digest(body.as_bytes())));
        }

        let (subnet, security_group) = network(&router).await;
        // The EXECUTION role carries the policy AWS publishes for a task execution role; the JOB
        // role may read under `in/` and write under `out/`, which is all a child does.
        let execution = execution_role(
            &router,
            &format!("{}ArrayExec", row.prefix),
            &[PUBLISHED_EXECUTION_POLICY],
        )
        .await;
        let job_role_name = format!("{}ArrayJob", row.prefix);
        let job_role = execution_role(&router, &job_role_name, &[]).await;
        iam(
            &router,
            "PutRolePolicy",
            &[
                ("RoleName", job_role_name.clone()),
                ("PolicyName", format!("{}ShardAccess", row.prefix)),
                (
                    "PolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Action": "s3:GetObject",
                                "Resource": format!("arn:aws:s3:::{bucket}/in/*"),
                            },
                            {
                                "Effect": "Allow",
                                "Action": "s3:PutObject",
                                "Resource": format!("arn:aws:s3:::{bucket}/out/*"),
                            },
                        ],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;

        // A MANAGED Fargate compute environment publishing the maximum that serialises the
        // children, and a queue over it.
        let environment = format!("{}-array-ce", row.prefix);
        let queue = format!("{}-array-queue", row.prefix);
        batch(
            &router,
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
            &router,
            "/v1/createjobqueue",
            json!({
                "jobQueueName": &queue,
                "priority": 1,
                "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
            }),
        )
        .await;
        let setup_deadline = Instant::now() + SETUP_WITHIN;
        loop {
            let environments = batch(
                &router,
                "/v1/describecomputeenvironments",
                json!({"computeEnvironments": [&environment]}),
            )
            .await;
            let queues = batch(
                &router,
                "/v1/describejobqueues",
                json!({"jobQueues": [&queue]}),
            )
            .await;
            if environments["computeEnvironments"][0]["status"].as_str() == Some(VALID)
                && queues["jobQueues"][0]["status"].as_str() == Some(VALID)
            {
                break;
            }
            assert!(
                Instant::now() < setup_deadline,
                "case {case:?}: the compute environment and queue never both reached {VALID}, \
                 last {environments} {queues}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // Each child reads ITS OWN shard and writes that shard's digest back under `out/`.
        let program = format!(
            "DIGEST=$(aws s3 cp s3://{bucket}/in/shard-$AWS_BATCH_JOB_ARRAY_INDEX - | sha256sum | \
             cut -c1-64); printf '%s' \"$DIGEST\" | aws s3 cp - \
             s3://{bucket}/out/shard-$AWS_BATCH_JOB_ARRAY_INDEX"
        );
        let definition = format!("{}-array-jd", row.prefix);
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": &definition,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": {
                    "image": IMAGE,
                    "command": ["sh", "-c", program],
                    "executionRoleArn": execution,
                    "jobRoleArn": job_role,
                    "networkConfiguration": {"assignPublicIp": "ENABLED"},
                    "resourceRequirements": [
                        {"type": "VCPU", "value": row.vcpus},
                        {"type": "MEMORY", "value": row.memory},
                    ],
                },
            }),
        )
        .await;

        let answered = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("{}-array", row.prefix),
                "jobQueue": &queue,
                "jobDefinition": &definition,
                "arrayProperties": {"size": SIZE},
            }),
        )
        .await;
        let parent_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the array's jobId in {answered}"))
            .to_string();

        // FROM HERE UNTIL THE WHOLE ARRAY HAS SETTLED, NOTHING CALLS AWS BATCH: the only thing
        // that can move these children is this service's own clock. What is watched meanwhile is
        // the object store the children write to — another service's records — and the status the
        // clock itself writes into this service's store, which looking at drives nothing.
        let wanted: BTreeSet<String> = (0..SIZE).map(|index| format!("out/shard-{index}")).collect();
        let deadline = Instant::now() + SETTLES_WITHIN;
        loop {
            let held = keys_under(&router, &bucket, "out/").await;
            let settled = stored_status(&engine, &parent_id);
            if held == wanted && (settled == SUCCEEDED || settled == FAILED) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected every child of the array to write its own object and the \
                 array to settle with no call of AWS Batch from this client; the array reads \
                 {settled:?}, the bucket holds {} of its objects and the store holds {}",
                held.len(),
                stored_report(&engine, &parent_id)
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // Each object holds the digest of its OWN shard, so each child really performed its own
        // work rather than one run being reported under several ids.
        for index in 0..SIZE {
            let (status, body) = s3(
                &router,
                "GET",
                &format!("/{bucket}/out/shard-{index}"),
                b"",
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetObject out/shard-{index} answered {status}: {body}"
            );
            assert_eq!(
                body,
                digests[index as usize],
                "case {case:?}: expected out/shard-{index} to hold the digest of in/shard-{index}"
            );
        }

        // Only NOW is AWS Batch asked anything about the array: the parent is what its children
        // add up to, and the summary counts the outcomes those children really had.
        let described = batch(&router, "/v1/describejobs", json!({"jobs": [&parent_id]})).await;
        let parent = described["jobs"][0].clone();
        assert_eq!(
            parent["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: expected the parent to report {SUCCEEDED}, got {parent}"
        );
        let summary = &parent["arrayProperties"]["statusSummary"];
        // The parent runs no container of its own, so it records no attempt: what ran is its
        // children's ("this parameter isn't applicable to jobs that are running on Fargate
        // resources and shouldn't be provided" is about another member; `JobDetail$attempts` is
        // "a list of job attempts that are associated with this job", and a parent makes none).
        assert_eq!(
            parent["attempts"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: an array parent runs no container, so it records no attempt, got \
             {parent}"
        );
        assert_eq!(
            summary[SUCCEEDED].as_i64(),
            Some(i64::from(SIZE)),
            "case {case:?}: expected all {SIZE} children counted as {SUCCEEDED}, got {parent}"
        );
        assert_eq!(
            summary[FAILED].as_i64(),
            Some(0),
            "case {case:?}: expected no child counted as {FAILED}, got {parent}"
        );
        for live in LIVE_STATUSES {
            assert_eq!(
                summary[*live].as_i64(),
                Some(0),
                "case {case:?}: every child is terminal, so {live} counts none, got {parent}"
            );
        }

        // The children really were serialised by the published maximum: the windows the children
        // ran in are never deeper than what that maximum holds, so the array drained in waves
        // while nothing polled it.
        let ids: Vec<String> = (0..SIZE)
            .map(|index| state::array_child_job_id(&parent_id, index))
            .collect();
        let children = batch(&router, "/v1/describejobs", json!({"jobs": ids})).await;
        let listed = children["jobs"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            listed.len(),
            SIZE as usize,
            "case {case:?}: expected the array's {SIZE} children, got {children}"
        );
        let windows: Vec<(i64, i64)> = listed
            .iter()
            .map(|child| {
                let started = child["startedAt"].as_i64().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a child to report startedAt, got {child}")
                });
                let stopped = child["stoppedAt"].as_i64().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a child to report stoppedAt, got {child}")
                });
                (started, stopped)
            })
            .collect();
        let deepest = windows
            .iter()
            .map(|(start, _)| {
                windows
                    .iter()
                    .filter(|(other_start, other_stop)| other_start <= start && start < other_stop)
                    .count()
            })
            .max()
            .unwrap_or_default();
        assert!(
            deepest <= row.concurrency,
            "case {case:?}: expected no more than the {} children the published maximum holds to \
             run at once, got {deepest} over {windows:?}",
            row.concurrency
        );
    }
}
