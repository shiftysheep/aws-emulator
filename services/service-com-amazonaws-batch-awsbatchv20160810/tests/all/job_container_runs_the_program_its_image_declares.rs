// SPDX-License-Identifier: CC0-1.0

//! What a job's container RUNS when its `command` names no program — driven end to end against the
//! services that own the facts: Batch, Amazon ECS, Amazon VPC, IAM, CloudWatch Logs and Amazon S3
//! on one engine.
//!
//! The RULE under test: **a container's program is the IMAGE'S ENTRY POINT followed by the
//! COMMAND, so a container that declares only a `command` on an image whose own entry point is a
//! program runs THAT program with the declared command as its arguments — and everything the job
//! reports follows from that run: the work it did, made as the job role its container names, and
//! the terminal `JobStatus` the program's exit status decides.**
//!
//! `ContainerProperties$command` is "the command that's passed to the container. This parameter
//! maps to `Cmd` in the Create a container section of the Docker Remote API and the `COMMAND`
//! parameter to docker run", and Batch's container properties declare no entry point at all
//! (`smithy_query(query="shape", shape="ContainerProperties")`) — so the image's own entry point is
//! what the words a job definition carries are arguments TO. The AWS CLI's official image is such
//! an image: its entry point is the `aws` program, which is why a job definition of it carries
//! `["s3", "cp", …]` rather than a vector naming a program. `ContainerProperties$jobRoleArn` is
//! "the IAM role that the container can assume for Amazon Web Services permissions", so what that
//! program may do is what the policies in force on that role allow, and `ContainerDetail$exitCode`
//! is "the exit code returned upon completion", which is what the job's own `SUCCEEDED`/`FAILED`
//! is decided from.
//!
//! Sources: `smithy_query(query="shape",shape="ContainerProperties")`,
//! `smithy_query(query="doc",shape="ContainerProperties",member="command")`,
//! `smithy_query(query="doc",shape="ContainerProperties",member="jobRoleArn")`,
//! `smithy_query(query="shape",shape="ContainerDetail")` and
//! `smithy_query(query="shape",shape="JobStatus")`.
//!
//! What the rule generalises over is the IMAGE and the run: the rows differ along the repository
//! the image is named by (the public gallery's own namespace and the registry a reference naming no
//! host resolves against), along whether the transfer the CLI is asked for is one the job role
//! allows, and — the boundary row — along an image whose entry point this emulator knows none of,
//! for which no program is invented and so no exit status is claimed.
//!
//! This rule is the one the container's own crate pins from the other side
//! (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/container_reports_its_task_role_identity.rs`
//! drives the same image's entry point under a task definition); what is read here is the BATCH
//! leg of it — a job definition that carries a `command` and no entry point, and the job that
//! command's run leaves behind.
//!
//! Nothing here asserts on elapsed time, nothing sleeps outside a poll loop and nothing is written
//! to disk: every wait looks again for the CONDITION under a generous deadline, and what the
//! assertions read is the state the job and the bucket report.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, execution_role, iam, until_terminal, FAILED, POLL_INTERVAL, PUBLISHED_EXECUTION_POLICY,
    REGION, SUCCEEDED, VALID,
};
use crate::wide_array_fans_out_to_what_its_children_reserve::{network, router, s3};

/// The bucket every transfer below addresses, created through Amazon S3's own API.
const BUCKET: &str = "entrypoint-cli-objects";

/// The key the source object is written at, under the prefix the job role is granted the read on,
/// and the bytes it holds.
const SOURCE_KEY: &str = "src/seed.txt";
const PAYLOAD: &str = "the bytes the job's container carries";

/// The prefix the job role is granted the WRITE on, and a prefix it carries no grant for at all.
const DESTINATION_PREFIX: &str = "dst";
const OUT_OF_SCOPE_PREFIX: &str = "elsewhere";

/// The AWS CLI's official image, under the two repositories it is published in: its own namespace
/// in the public gallery, and the registry a reference naming no host resolves against.
const GALLERY_CLI_IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";
const MIRRORED_CLI_IMAGE: &str = "amazon/aws-cli:2";

/// An image whose own entry point this emulator knows nothing of, for which no program is invented.
const UNKNOWN_IMAGE: &str = "registry.example.com/simparity/batch-worker:1";

/// The status the AWS CLI exits with when its transfer was not made: "1 -- Limited errors … For
/// `s3` commands, this means at least one or more s3 transfers failed" (AWS CLI return codes).
const TRANSFER_FAILED: i64 = 1;

/// How long the setup is given to bring the compute environment and its queue to `VALID`, polled
/// for the CONDITION rather than waited out.
const SETUP_WITHIN: Duration = Duration::from_secs(120);

/// What one row's run must leave behind.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ends {
    /// The transfer was made: the program exited zero and the object stands at its destination.
    Made,
    /// The object store refused it: the program exited non-zero and nothing was written.
    Refused,
    /// Nothing performed the program at all, so no exit status is claimed for it.
    NothingPerformedIt,
}

/// One row: the image the container runs, the destination the CLI is asked to write, and what that
/// run must come to.
struct Row {
    case: &'static str,
    /// A name of this row's own, so no two rows' resources collide in the one test binary.
    prefix: &'static str,
    /// `ContainerProperties$image`.
    image: &'static str,
    /// The prefix the CLI is asked to copy the source object to.
    destination_prefix: &'static str,
    ends: Ends,
}

const ROWS: &[Row] = &[
    Row {
        case: "the CLI image of the public gallery, copying inside the role's grant",
        prefix: "entrypoint-gallery",
        image: GALLERY_CLI_IMAGE,
        destination_prefix: DESTINATION_PREFIX,
        ends: Ends::Made,
    },
    Row {
        case: "the same CLI image named with no registry host, copying inside the role's grant",
        prefix: "entrypoint-mirror",
        image: MIRRORED_CLI_IMAGE,
        destination_prefix: DESTINATION_PREFIX,
        ends: Ends::Made,
    },
    Row {
        case: "the CLI image copying OUTSIDE the role's grant",
        prefix: "entrypoint-denied",
        image: GALLERY_CLI_IMAGE,
        destination_prefix: OUT_OF_SCOPE_PREFIX,
        ends: Ends::Refused,
    },
    Row {
        case: "an image whose own entry point this emulator knows none of",
        prefix: "entrypoint-unknown",
        image: UNKNOWN_IMAGE,
        destination_prefix: DESTINATION_PREFIX,
        ends: Ends::NothingPerformedIt,
    },
];

/// A MANAGED Fargate compute environment and a queue over it, polled until both report `VALID`;
/// answers the queue's name.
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
                "maxvCpus": 4,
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

/// What the bucket holds at `key`, and `None` for a key no object stands at.
async fn held_object(router: &MultiServiceRouter, key: &str) -> Option<String> {
    let (status, body) = s3(router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
    (status == 200).then_some(body)
}

/// RULE: a container that declares only a `command` on an image whose own entry point is a program
/// runs THAT program with the command as its arguments — so the transfer the CLI is asked for is
/// really made, as the job role, and the job's terminal status is the status that program exited
/// with.
#[tokio::test]
async fn a_job_container_runs_the_program_its_image_declares() {
    let router = router();

    // The bucket and the source object, written by this client before anything is submitted.
    let (status, text) = s3(&router, "PUT", &format!("/{BUCKET}"), b"").await;
    assert_eq!(status, 200, "setup: CreateBucket answered {status}: {text}");
    let (status, text) = s3(
        &router,
        "PUT",
        &format!("/{BUCKET}/{SOURCE_KEY}"),
        PAYLOAD.as_bytes(),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: PutObject {SOURCE_KEY} answered {status}: {text}"
    );

    let (subnet, security_group) = network(&router).await;
    // The EXECUTION role carries the policy AWS publishes for a task execution role; the JOB role
    // may read under `src/` and write under `dst/`, and nothing else — the scope the out-of-scope
    // row is refused by.
    let execution = execution_role(&router, "entryPointExec", &[PUBLISHED_EXECUTION_POLICY]).await;
    let job_role = execution_role(&router, "entryPointJob", &[]).await;
    iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", "entryPointJob".to_string()),
            ("PolicyName", "entryPointTransfer".to_string()),
            (
                "PolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        {
                            "Effect": "Allow",
                            "Action": "s3:GetObject",
                            "Resource": format!("arn:aws:s3:::{BUCKET}/src/*"),
                        },
                        {
                            "Effect": "Allow",
                            "Action": "s3:PutObject",
                            "Resource": format!("arn:aws:s3:::{BUCKET}/{DESTINATION_PREFIX}/*"),
                        },
                    ],
                })
                .to_string(),
            ),
        ],
    )
    .await;

    // Every row is submitted BEFORE any is waited on, so the spans the clocks owe them run
    // together rather than one row after another.
    let mut submitted: Vec<(&Row, String, String)> = Vec::with_capacity(ROWS.len());
    for row in ROWS {
        let queue = queue_over(&router, row, &subnet, &security_group).await;
        let definition = format!("{}-jd", row.prefix);
        let key = format!("{}/{}", row.destination_prefix, row.prefix);
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": &definition,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": {
                    "image": row.image,
                    // No program is named here: these are the ARGUMENTS the image's own entry
                    // point is given.
                    "command": [
                        "s3",
                        "cp",
                        format!("s3://{BUCKET}/{SOURCE_KEY}"),
                        format!("s3://{BUCKET}/{key}"),
                        "--region",
                        REGION,
                    ],
                    "executionRoleArn": &execution,
                    "jobRoleArn": &job_role,
                    "networkConfiguration": {"assignPublicIp": "ENABLED"},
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
                "jobName": format!("{}-job", row.prefix),
                "jobQueue": &queue,
                "jobDefinition": &definition,
            }),
        )
        .await;
        let job_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: expected the jobId in {answered}", row.case))
            .to_string();
        submitted.push((row, job_id, key));
    }

    for (row, job_id, key) in submitted {
        let case = row.case;
        let detail: Value = until_terminal(&router, case, &job_id).await;
        let held = held_object(&router, &key).await;
        match row.ends {
            Ends::Made => {
                assert_eq!(
                    detail["status"].as_str(),
                    Some(SUCCEEDED),
                    "case {case:?}: the transfer the image's entry point made exits zero, so the \
                     job settles {SUCCEEDED}, got {detail}"
                );
                assert_eq!(
                    detail["container"]["exitCode"].as_i64(),
                    Some(0),
                    "case {case:?}: expected the status that program exited with, got {detail}"
                );
                assert_eq!(
                    held.as_deref(),
                    Some(PAYLOAD),
                    "case {case:?}: expected the source object's bytes at {key}"
                );
            }
            Ends::Refused => {
                assert_eq!(
                    detail["status"].as_str(),
                    Some(FAILED),
                    "case {case:?}: a transfer the object store refused exits non-zero, so the \
                     job settles {FAILED}, got {detail}"
                );
                assert_eq!(
                    detail["container"]["exitCode"].as_i64(),
                    Some(TRANSFER_FAILED),
                    "case {case:?}: expected the status the CLI reports a failed transfer with, \
                     got {detail}"
                );
                assert!(
                    held.is_none(),
                    "case {case:?}: a refused write leaves nothing behind, got {held:?}"
                );
            }
            Ends::NothingPerformedIt => {
                assert_eq!(
                    detail["status"].as_str(),
                    Some(FAILED),
                    "case {case:?}: a container whose program nothing performed runs no work, so \
                     the job settles {FAILED}, got {detail}"
                );
                assert_eq!(
                    detail["container"]["exitCode"].as_i64(),
                    None,
                    "case {case:?}: nothing exited, so no exit code is claimed, got {detail}"
                );
                assert!(
                    held.is_none(),
                    "case {case:?}: a program nothing performed wrote nothing, got {held:?}"
                );
            }
        }
    }
}
