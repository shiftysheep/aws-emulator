// SPDX-License-Identifier: CC0-1.0

//! What each child of an array job RUNS ON: a container of its own.
//!
//! RULE under test: **every child of an array job is an independent run on a container of its OWN,
//! so what a child's program reports about where it ran is that container's — each child writes its
//! own `ArrayPropertiesDetail$index` and the hostname its own container was given, and an array of
//! `size` children leaves `size` distinct hostnames behind.** One execution reported under several
//! child ids is not an array job: it would leave ONE hostname, however many ids the parent counts.
//!
//! `ArrayProperties$size` is "the size of the array job", `ArrayPropertiesDetail$index` is "the job
//! index within the array that's associated with this job … returned for array job children" and
//! `$statusSummary` is "a summary of the number of array job children in each available job status
//! … returned for parent array jobs". The hostname is not a modelled member: it is what the
//! container runtime publishes to the program inside the container, read there through the
//! environment AWS Batch's own reserved variables are read through. Sources:
//! `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")` and
//! `smithy_query(query="shape",shape="JobStatus")`.
//!
//! What this suite adds beside its siblings: `wide_array_fans_out_to_what_its_children_reserve`
//! asserts that each child reads its own shard and writes its own DIGEST, and that the children
//! report distinct `taskArn`s; `wide_array_drains_under_its_capacity_cap` and
//! `fractional_vcpu_reservations_fill_the_published_maximum` own which of them run together. None of
//! them asks what the children's own programs SAW of the machines they ran on, which is the one
//! observation a client has that does not come from AWS Batch's own records — and the one a single
//! execution reported under many ids cannot fake.
//!
//! The rows differ along what the rule generalises over: `ArrayProperties$size`, the member the rule
//! is about — the narrowest array that can show two containers at all, and a wider one. Both are
//! held all at once by the maximum their compute environment publishes, so what they vary is the
//! width and nothing else.
//!
//! Nothing here asserts on elapsed time and nothing sleeps outside a poll loop: every wait looks
//! again for the CONDITION under a generous deadline.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, execution_role, iam, IMAGE, POLL_INTERVAL, PUBLISHED_EXECUTION_POLICY, SUCCEEDED, VALID,
};
// The six services this rule is read across, the network the placements name and the object calls:
// ONE reading of each, shared with the suite that owns the fan-out rather than copied here.
use crate::wide_array_fans_out_to_what_its_children_reserve::{network, router, s3};

/// The bucket every row's children write their report to.
const BUCKET: &str = "ownhost-array-reports";

/// `ComputeResource$maxvCpus` the rows' compute environment publishes, against the quarter of a vCPU
/// each child reserves — so every row's children are held all at once.
const MAX_VCPUS: i64 = 4;

/// How long a row is given to settle, polled for the CONDITION rather than waited out: many times
/// the spans the job plane and the Amazon ECS tasks behind it really take.
const SETTLES_WITHIN: Duration = Duration::from_secs(240);

/// The PYTHON program every child runs: it writes its own index and the hostname its own container
/// was given under its own key.
///
/// ONE program for the whole array — the job definition declares one — so what makes each run
/// different is the container it runs in and the reserved array-index variable AWS Batch sets on it.
fn report_program() -> String {
    format!(
        "import os, boto3\n\
         index = os.environ[\"AWS_BATCH_JOB_ARRAY_INDEX\"]\n\
         report = \"IDX=%s HOST=%s\" % (index, os.environ.get(\"HOSTNAME\", \"\"))\n\
         key = \"out/\" + os.environ[\"ROW\"] + \"-\" + index\n\
         boto3.client(\"s3\").put_object(Bucket=\"{BUCKET}\", Key=key, Body=report.encode())\n"
    )
}

/// The `NAME=value` words a child wrote, as a map.
fn reported(text: &str) -> BTreeMap<String, String> {
    text.split_whitespace()
        .filter_map(|word| word.split_once('='))
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

/// Look again until `job_id` reports a terminal `JobStatus`, and answer the record that read.
async fn until_terminal(router: &MultiServiceRouter, case: &str, job_id: &str) -> Value {
    let giving_up_at = Instant::now() + SETTLES_WITHIN;
    loop {
        let read = batch(router, "/v1/describejobs", json!({"jobs": [job_id]})).await;
        let detail = read["jobs"][0].clone();
        let status = detail["status"].as_str().unwrap_or_default().to_string();
        if status == SUCCEEDED || status == "FAILED" {
            return detail;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: {job_id} never reached a terminal status; last read {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The widths the rule is driven over: the narrowest array that can show two containers at all, and
/// a wider one.
const WIDTHS: &[i32] = &[2, 9];

/// RULE: each child of an array job runs on a container of its own, so the array's own objects carry
/// one index and one hostname each — and as many distinct hostnames as the array is wide.
#[tokio::test]
async fn every_child_of_an_array_runs_on_a_container_of_its_own() {
    let router = router();
    let (subnet, security_group) = network(&router).await;
    let execution = execution_role(&router, "OwnHostExec", &[PUBLISHED_EXECUTION_POLICY]).await;
    let job_role = execution_role(&router, "OwnHostJob", &[]).await;
    iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", "OwnHostJob".to_string()),
            ("PolicyName", "ReportAccess".to_string()),
            (
                "PolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": "s3:PutObject",
                        "Resource": format!("arn:aws:s3:::{BUCKET}/out/*"),
                    }],
                })
                .to_string(),
            ),
        ],
    )
    .await;
    let (status, text) = s3(&router, "PUT", &format!("/{BUCKET}"), b"").await;
    assert_eq!(status, 200, "setup: CreateBucket answered {status}: {text}");

    batch(
        &router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": "ownhost-ce",
            "type": "MANAGED",
            "state": "ENABLED",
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
            "jobQueueName": "ownhost-queue",
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": "ownhost-ce"}],
        }),
    )
    .await;
    let giving_up_at = Instant::now() + SETTLES_WITHIN;
    loop {
        let environments = batch(
            &router,
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": ["ownhost-ce"]}),
        )
        .await;
        let queues = batch(
            &router,
            "/v1/describejobqueues",
            json!({"jobQueues": ["ownhost-queue"]}),
        )
        .await;
        if environments["computeEnvironments"][0]["status"].as_str() == Some(VALID)
            && queues["jobQueues"][0]["status"].as_str() == Some(VALID)
        {
            break;
        }
        assert!(
            Instant::now() < giving_up_at,
            "setup: the compute environment and queue never both reached {VALID}, last \
             {environments} {queues}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    batch(
        &router,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": "ownhost-jd",
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": {
                "image": IMAGE,
                // The interpreter an image built on a language runtime invokes, over the program.
                "command": ["python3", "-c", report_program()],
                // "For jobs that run on Fargate resources, you must provide an execution role"
                // (`ContainerProperties$executionRoleArn`); the JOB role is what the container's
                // own calls are judged against.
                "executionRoleArn": execution,
                "jobRoleArn": job_role,
                "networkConfiguration": {"assignPublicIp": "ENABLED"},
                "resourceRequirements": [
                    {"type": "VCPU", "value": "0.25"},
                    {"type": "MEMORY", "value": "512"},
                ],
            },
        }),
    )
    .await;

    // Every row is submitted BEFORE any is waited on, so the spans the clock owes them run together
    // rather than one row after another. Each row writes under a prefix of its own.
    let mut submitted: Vec<(i32, String)> = Vec::with_capacity(WIDTHS.len());
    for width in WIDTHS {
        let answered = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("ownhost-{width}"),
                "jobQueue": "ownhost-queue",
                "jobDefinition": "ownhost-jd",
                "arrayProperties": {"size": width},
                // The key every child of THIS row writes, so two rows never share an object: the
                // override is the job's own, and the program reads it out of its environment.
                "containerOverrides": {
                    "environment": [{"name": "ROW", "value": width.to_string()}],
                },
            }),
        )
        .await;
        submitted.push((
            *width,
            answered["jobId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {width}: expected the array's jobId in {answered}"))
                .to_string(),
        ));
    }

    for (width, parent_id) in submitted {
        let case = format!("an array of {width} children");
        let parent = until_terminal(&router, &case, &parent_id).await;
        assert_eq!(
            parent["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: every child's program exits zero, so the parent settles {SUCCEEDED}, \
             got {parent}"
        );
        assert_eq!(
            parent["arrayProperties"]["statusSummary"][SUCCEEDED].as_i64(),
            Some(i64::from(width)),
            "case {case:?}: expected all {width} children counted as {SUCCEEDED}, got {parent}"
        );

        // What the children THEMSELVES reported: one object per index, each naming its own index
        // and the hostname of the container it ran in.
        let mut hostnames: BTreeSet<String> = BTreeSet::new();
        for index in 0..width {
            let (status, body) =
                s3(&router, "GET", &format!("/{BUCKET}/out/{width}-{index}"), b"").await;
            assert_eq!(
                status, 200,
                "case {case:?}: child {index} wrote no report of its own: {body}"
            );
            let members = reported(&body);
            assert_eq!(
                members.get("IDX").map(String::as_str),
                Some(index.to_string().as_str()),
                "case {case:?}: expected the report under out/{width}-{index} to name its own \
                 index, got {body:?}"
            );
            let host = members.get("HOST").cloned().unwrap_or_default();
            assert!(
                !host.is_empty(),
                "case {case:?}: child {index} ran in a container, so its program reads a hostname \
                 for it, got {body:?}"
            );
            hostnames.insert(host);
        }
        assert_eq!(
            hostnames.len(),
            width as usize,
            "case {case:?}: each child runs on a container of its own, so {width} children leave \
             {width} distinct hostnames; one execution reported under {width} ids would leave one, \
             got {hostnames:?}"
        );
    }
}
