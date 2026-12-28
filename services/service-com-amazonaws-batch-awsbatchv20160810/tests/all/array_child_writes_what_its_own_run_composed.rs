// SPDX-License-Identifier: CC0-1.0

//! What ONE child of an array job WROTE, read back against what that child's own run was given:
//! its own index, the object that index names, and the machine it ran on — driven end to end
//! against the services that own those facts (Batch, Amazon ECS, Amazon VPC, IAM and Amazon S3 on
//! one engine).
//!
//! The RULE under test: **every child of an array job runs in a container of its OWN — its own
//! Amazon ECS task, on its own host — so the values its program composes its output from are that
//! child's and no other's: the index AWS Batch sets on the child's container, the digest the
//! program computed from the object that index names, and the hostname of the machine the
//! container runs on. An array of N children therefore leaves N objects, each carrying the digest
//! of its own input and its own index, and the hostnames across them are not one value.**
//!
//! `ArrayPropertiesDetail$index` is "the job index within the array that's associated with this
//! job. This parameter is returned for array job children" and `ArrayPropertiesDetail$statusSummary`
//! is "a summary of the number of array job children in each available job status";
//! `AttemptContainerDetail$taskArn` is "the Amazon Resource Name (ARN) of the Amazon ECS task
//! that's associated with the job attempt" and "each container attempt receives a task ARN when
//! they reach the STARTING status"; `ContainerDetail$exitCode` is "the exit code returned upon
//! completion", and `ComputeResource$maxvCpus` is "the maximum number of vCPUs that a compute
//! environment can support", which is what divides a wide array into waves.
//!
//! Sources: `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")`,
//! `smithy_query(query="shape",shape="AttemptDetail,AttemptContainerDetail")`,
//! `smithy_query(query="shape",shape="JobStatus")`,
//! `smithy_query(query="doc",shape="ComputeResource",member="maxvCpus")` and
//! `smithy_query(query="doc",shape="ResourceRequirement",member="value")`.
//!
//! What the rule generalises over is the child and the width: the rows differ along how many
//! children the array carries and how many of them the published maximum holds at once (four of
//! them, and sixteen), and every child of every row is asserted — a child that was reported but
//! never run leaves its own object absent, one run under another's index leaves the wrong digest
//! under its key, and a fan-out that really ran as ONE container would leave one hostname across
//! all of them. What the sibling suites pin is the array's shape
//! ([`crate::wide_array_fans_out_to_what_its_children_reserve`] for the per-child task, attempt and
//! job-role scope, [`crate::wide_array_drains_under_its_capacity_cap`] for the waves); what this
//! one adds is the CONTENT a child composed from its own run — the lines it wrote and the host it
//! wrote them on.
//!
//! Nothing here asserts on elapsed time, nothing sleeps outside a poll loop and nothing is written
//! to disk: every wait looks again for the CONDITION under a generous deadline, and what the
//! assertions read is the state the jobs and the bucket report.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, execution_role, iam, until_terminal, FAILED, IMAGE, POLL_INTERVAL,
    PUBLISHED_EXECUTION_POLICY, SUCCEEDED, VALID,
};
use crate::wide_array_fans_out_to_what_its_children_reserve::{network, router, s3};

/// How long the setup is given to bring the compute environment and its queue to `VALID`, polled
/// for the CONDITION rather than waited out: many times the span such a create really takes, so a
/// loaded host delays the row instead of breaking it. What a SETTLING job is given is the shared
/// harness's own deadline ([`until_terminal`]).
const SETUP_WITHIN: Duration = Duration::from_secs(120);

/// Every `JobStatus` the model declares, which is how an array's children are enumerated:
/// `ListJobs` narrows to `RUNNING` when the request names no status, and a settled array's children
/// are in none of the live ones. Source: `smithy_query(query="shape",shape="JobStatus")`.
const JOB_STATUSES: &[&str] = &[
    "SUBMITTED",
    "PENDING",
    "RUNNABLE",
    "STARTING",
    "RUNNING",
    "SUCCEEDED",
    "FAILED",
];

/// One row: the width of the array and the capacity it is given.
struct Row {
    case: &'static str,
    /// A name of this row's own, so no two rows' resources collide in the one test binary.
    prefix: &'static str,
    /// `ArrayProperties$size`, the children the submit spawns.
    size: i32,
    /// `ComputeResource$maxvCpus`, the maximum the environment publishes.
    max_vcpus: i64,
    /// How many of those children that maximum holds at one instant — the maximum over the
    /// quarter-vCPU each child reserves, stated from those two numbers rather than read out of the
    /// implementation.
    concurrency: usize,
}

const ROWS: &[Row] = &[
    Row {
        // A narrow fan-out whose children are held four at a time, so the array is two waves.
        case: "an eight-child array held four at a time",
        prefix: "ownrun-narrow",
        size: 8,
        max_vcpus: 1,
        concurrency: 4,
    },
    Row {
        // The width a sharded fan-out submits, against four published vCPUs: sixteen at a time.
        case: "a twenty-four child array held sixteen at a time",
        prefix: "ownrun-wide",
        size: 24,
        max_vcpus: 4,
        concurrency: 16,
    },
];

/// The body of input shard `index`, whose SHA-256 its own child must write back.
fn shard_body(prefix: &str, index: i32) -> String {
    format!("the-bytes-{prefix}-shard-{index}-and-nothing-else")
}

/// A MANAGED Fargate compute environment publishing `max_vcpus` and a queue over it, polled until
/// both report `VALID`; answers the queue's name.
async fn queue_over(
    router: &MultiServiceRouter,
    row: &Row,
    subnet: &str,
    security_group: &str,
) -> String {
    let environment = format!("{}-ce", row.prefix);
    let queue = format!("{}-queue", row.prefix);
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": &environment,
            "type": "MANAGED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": row.max_vcpus,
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
    let deadline = Instant::now() + SETUP_WITHIN;
    loop {
        let environments = batch(
            router,
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [&environment]}),
        )
        .await;
        let queues = batch(
            router,
            "/v1/describejobqueues",
            json!({"jobQueues": [&queue]}),
        )
        .await;
        if environments["computeEnvironments"][0]["status"].as_str() == Some(VALID)
            && queues["jobQueues"][0]["status"].as_str() == Some(VALID)
        {
            return queue;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: the compute environment and the queue never both reached {VALID}, last \
             {environments} {queues}",
            row.case
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ids `ListJobs` enumerates for the array `parent_id` across EVERY `JobStatus`, paired with
/// the `index` each of those summaries reports — the children as the service itself enumerates
/// them, rather than as this suite could spell them.
async fn listed_children(router: &MultiServiceRouter, parent_id: &str) -> Vec<(String, i64)> {
    let mut children: Vec<(String, i64)> = Vec::new();
    for status in JOB_STATUSES {
        let body = batch(
            router,
            "/v1/listjobs",
            json!({"arrayJobId": parent_id, "jobStatus": status}),
        )
        .await;
        for summary in body["jobSummaryList"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
        {
            let id = summary["jobId"]
                .as_str()
                .unwrap_or_else(|| panic!("expected a summary to name its job, got {summary}"))
                .to_string();
            let index = summary["arrayProperties"]["index"]
                .as_i64()
                .unwrap_or_else(|| panic!("expected a child to report its index, got {summary}"));
            children.push((id, index));
        }
    }
    children.sort_by_key(|(_, index)| *index);
    children
}

/// The keys the bucket holds under `prefix`, read through Amazon S3's own listing — which must be
/// the WHOLE listing, because a key set read from a truncated page is a key set this suite would
/// assert the wrong thing about.
async fn keys_under(router: &MultiServiceRouter, bucket: &str, prefix: &str) -> BTreeSet<String> {
    let (status, body) = s3(router, "GET", &format!("/{bucket}?prefix={prefix}"), b"").await;
    assert_eq!(
        status, 200,
        "listing {bucket} under {prefix} answered {status}: {body}"
    );
    assert!(
        body.contains("<IsTruncated>false</IsTruncated>"),
        "listing {bucket} under {prefix} must answer the whole set in one page, got {body}"
    );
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

/// RULE: every child of an array job runs in a container of its own, so what its program wrote is
/// composed from that child's own index, its own input and its own host — and the hosts across the
/// children are not one value.
#[tokio::test]
async fn every_array_child_writes_what_its_own_run_composed() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let bucket = format!("{}-bucket", row.prefix);

        // The bucket and the input shards, written by this client before anything is submitted.
        let (status, text) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateBucket answered {status}: {text}"
        );
        let mut digests: Vec<String> = Vec::with_capacity(row.size as usize);
        for index in 0..row.size {
            let body = shard_body(row.prefix, index);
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
            &format!("{}Exec", row.prefix),
            &[PUBLISHED_EXECUTION_POLICY],
        )
        .await;
        let job_role_name = format!("{}Job", row.prefix);
        let job_role = execution_role(&router, &job_role_name, &[]).await;
        iam(
            &router,
            "PutRolePolicy",
            &[
                ("RoleName", job_role_name.clone()),
                ("PolicyName", format!("{}Access", row.prefix)),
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
        let queue = queue_over(&router, row, &subnet, &security_group).await;

        // ONE program for the whole array: what makes each run different is the index AWS Batch
        // sets on the child's own container and the machine that container runs on.
        let program = format!(
            "DIGEST=$(aws s3 cp s3://{bucket}/in/shard-$AWS_BATCH_JOB_ARRAY_INDEX - | sha256sum | \
             cut -c1-64); printf '%s\\nIDX=%s HOST=%s\\n' \"$DIGEST\" \
             \"$AWS_BATCH_JOB_ARRAY_INDEX\" \"$(hostname)\" | aws s3 cp - \
             s3://{bucket}/out/shard-$AWS_BATCH_JOB_ARRAY_INDEX"
        );
        let definition = format!("{}-jd", row.prefix);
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
                    // One of the `VCPU`/`MEMORY` pairs `ResourceRequirement$value` documents for
                    // Fargate; the quarter-vCPU is what the row's concurrency is stated over.
                    "resourceRequirements": [
                        {"type": "VCPU", "value": "0.25"},
                        {"type": "MEMORY", "value": "512"},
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
                "arrayProperties": {"size": row.size},
            }),
        )
        .await;
        let parent_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the array's jobId in {answered}"))
            .to_string();

        // THE PARENT settles on what its children add up to.
        let parent = until_terminal(&router, case, &parent_id).await;
        assert_eq!(
            parent["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: every child's program exits zero, so the parent settles {SUCCEEDED}, \
             got {parent}"
        );
        let summary = &parent["arrayProperties"]["statusSummary"];
        assert_eq!(
            summary[SUCCEEDED].as_i64(),
            Some(i64::from(row.size)),
            "case {case:?}: expected all {} children counted as {SUCCEEDED}, got {parent}",
            row.size
        );
        assert_eq!(
            summary[FAILED].as_i64(),
            Some(0),
            "case {case:?}: no child failed, so {FAILED} counts none, got {parent}"
        );

        // THE CHILDREN AS THE SERVICE ENUMERATES THEM: `arrayJobId` "lists all child jobs from
        // within the specified array", and the indexes those summaries carry are the array's own
        // 0..size-1 with no gap, no duplicate and nothing extra.
        let children = listed_children(&router, &parent_id).await;
        assert_eq!(
            children.iter().map(|(_, index)| *index).collect::<Vec<i64>>(),
            (0..i64::from(row.size)).collect::<Vec<i64>>(),
            "case {case:?}: expected the settled array to enumerate its own {} children, got \
             {children:?}",
            row.size
        );
        let child_ids: Vec<String> = children.iter().map(|(id, _)| id.clone()).collect();

        // EACH CHILD is a run of its own: its own index, its own task and one attempt. One
        // `DescribeJobs` call, so every value below is read from one instant of the store.
        let answered = batch(&router, "/v1/describejobs", json!({"jobs": &child_ids})).await;
        let details: Vec<Value> = child_ids
            .iter()
            .map(|id| {
                answered["jobs"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .find(|detail| detail["jobId"].as_str() == Some(id.as_str()))
                    .cloned()
                    .unwrap_or_else(|| panic!("case {case:?}: expected {id} in {answered}"))
            })
            .collect();
        let mut tasks: BTreeSet<String> = BTreeSet::new();
        let mut windows: Vec<(i64, i64)> = Vec::with_capacity(details.len());
        for (index, detail) in details.iter().enumerate() {
            let child = format!("{case}: child {index}");
            assert_eq!(
                detail["status"].as_str(),
                Some(SUCCEEDED),
                "case {child}: expected the child to settle {SUCCEEDED}, got {detail}"
            );
            assert_eq!(
                detail["arrayProperties"]["index"].as_i64(),
                i32::try_from(index).ok().map(i64::from),
                "case {child}: expected the child to report its own index, got {detail}"
            );
            assert_eq!(
                detail["container"]["exitCode"].as_i64(),
                Some(0),
                "case {child}: expected the status its program exited with, got {detail}"
            );
            assert_eq!(
                detail["attempts"].as_array().map(Vec::len),
                Some(1),
                "case {child}: one placement is one attempt, got {detail}"
            );
            let task = detail["container"]["taskArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {child}: expected the task it ran as, got {detail}"))
                .to_string();
            tasks.insert(task);
            let started = detail["startedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {child}: a child whose container ran reports startedAt, got {detail}")
            });
            let stopped = detail["stoppedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {child}: a child whose container ran reports stoppedAt, got {detail}")
            });
            windows.push((started, stopped));
        }
        assert_eq!(
            tasks.len(),
            details.len(),
            "case {case:?}: {} children are {} Amazon ECS tasks, got {tasks:?}",
            row.size,
            row.size
        );
        // More children than the published maximum holds is a fan-out that really drained in
        // waves: ANOTHER child started only once the earliest-stopping one had stopped. The child
        // that stopped first is left out of the comparison, so a window of its own cannot satisfy
        // the check on its own.
        let earliest_stop_at = windows
            .iter()
            .enumerate()
            .min_by_key(|(_, (_, stop))| *stop)
            .map(|(at, _)| at)
            .unwrap_or_default();
        let earliest_stop = windows
            .get(earliest_stop_at)
            .map(|(_, stop)| *stop)
            .unwrap_or_default();
        assert!(
            windows
                .iter()
                .enumerate()
                .any(|(at, (start, _))| at != earliest_stop_at && *start >= earliest_stop),
            "case {case:?}: {} children against the {} the maximum holds at once, so one of them \
             starts only once another has stopped, got the windows {windows:?}",
            row.size,
            row.concurrency
        );

        // WHAT EACH CHILD WROTE: exactly its own two lines — the digest of its own input, and the
        // index and host of its own run.
        let wanted: BTreeSet<String> = (0..row.size)
            .map(|index| format!("out/shard-{index}"))
            .collect();
        assert_eq!(
            keys_under(&router, &bucket, "out/").await,
            wanted,
            "case {case:?}: expected one object per child under out/ and nothing else"
        );
        let mut hosts: BTreeSet<String> = BTreeSet::new();
        for index in 0..row.size {
            let child = format!("{case}: child {index}");
            let (status, text) =
                s3(&router, "GET", &format!("/{bucket}/out/shard-{index}"), b"").await;
            assert_eq!(
                status, 200,
                "case {child}: the child ran, so out/shard-{index} exists, got {status}: {text}"
            );
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(
                lines.len(),
                2,
                "case {child}: expected the two lines its program wrote, got {text:?}"
            );
            assert_eq!(
                lines[0], digests[index as usize],
                "case {child}: expected the SHA-256 of in/shard-{index} on the first line, got \
                 {text:?}"
            );
            let marked = lines[1]
                .strip_prefix(&format!("IDX={index} "))
                .unwrap_or_else(|| {
                    panic!("case {child}: expected the second line to name its own index, got {text:?}")
                });
            let host = marked.strip_prefix("HOST=").unwrap_or_else(|| {
                panic!("case {child}: expected the host its container ran on, got {text:?}")
            });
            assert!(
                !host.is_empty(),
                "case {child}: expected a hostname, got {text:?}"
            );
            hosts.insert(host.to_string());
        }
        // Each child is its own container on its own host, so the hosts the children reported are
        // not one value — which is what a fan-out reported as many jobs but run as one would be.
        assert!(
            hosts.len() > 1,
            "case {case:?}: {} children run in {} containers of their own, so the hosts they \
             report are not one value, got {hosts:?}",
            row.size,
            row.size
        );
    }
}
