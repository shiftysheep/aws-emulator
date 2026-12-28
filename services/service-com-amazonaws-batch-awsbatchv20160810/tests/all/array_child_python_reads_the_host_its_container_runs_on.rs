// SPDX-License-Identifier: CC0-1.0

//! The HOST a container's PYTHON program reads itself to be running on, driven end to end over the
//! children of an array job: Batch, Amazon ECS, Amazon VPC, IAM and Amazon S3 on one engine.
//!
//! The RULE under test: **a container's program reads ONE host name for the machine it runs on,
//! whichever documented way it asks for it — the name the runtime that started it states for that
//! host. `socket.gethostname()` is "a string containing the hostname of the machine where the
//! Python interpreter is currently executing", `os.uname()` answers "name of machine on network" in
//! its `nodename` field, and `platform.node()` is "the computer's network name", which the standard
//! library reads off that same field — so the three answer the same name, that name is the
//! container's own, and none of them is empty for a container this emulator really ran. Each child
//! of an array job runs in a container of its own, so the children's names are not all one value.**
//!
//! Why a shard program cares: a fan-out labels each shard's output with the host that produced it,
//! which is how its operator tells a run that really fanned out from one container answering for
//! every index — and a program is free to read that label through any of the three calls above.
//!
//! Sources: the Python library documentation for `socket.gethostname`, `os.uname` and
//! `platform.node` (the three readings), `smithy_query(query="doc",shape="ContainerProperties",
//! member="command")` for the argument vector the image runs,
//! `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")` for the array's
//! `size` and a child's `index`, and `smithy_query(query="shape",shape="JobStatus")` for the
//! statuses polled for.
//!
//! What the rows span is the READING (the three calls above, asked by one program in one run) and
//! the CHILD (every child of the array, each asserted on its own). The sibling suite
//! [`crate::array_child_writes_what_its_own_run_composed`] pins the same host name as a SHELL
//! program's `hostname` utility answers it; what this one adds is the interpreter's own three
//! readings, which a program written in Python uses instead.
//!
//! Nothing here asserts on elapsed time, nothing sleeps outside a poll loop and nothing is written
//! to disk: every wait looks again for the CONDITION under a generous deadline, and what the
//! assertions read is the object each child's own program wrote.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, execution_role, iam, until_terminal, IMAGE, POLL_INTERVAL, PUBLISHED_EXECUTION_POLICY,
    SUCCEEDED, VALID,
};
use crate::wide_array_fans_out_to_what_its_children_reserve::{network, router, s3};

/// Every name this suite creates begins with this, so nothing of it collides with another suite's
/// resources in the one test binary.
const PREFIX: &str = "pyhost";

/// The bucket each child writes its own reading of its host to.
const BUCKET: &str = "pyhost-array-hosts";

/// The array's own numbers: four children, each reserving a quarter of a vCPU against the one the
/// compute environment publishes, so all four run at once and each is a container of its own.
const SIZE: i32 = 4;
const MAX_VCPUS: i64 = 1;

/// How long the setup is given to bring the compute environment and its queue to `VALID`, polled
/// for the CONDITION rather than waited out.
const SETUP_WITHIN: Duration = Duration::from_secs(120);

/// The case every assertion below names.
const CASE: &str = "an array whose children's Python programs read the host they run on";

/// The three documented readings of the host a program runs on, in the order the program writes
/// them: they must answer one name.
const READINGS: &[&str] = &["socket.gethostname()", "os.uname().nodename", "platform.node()"];

/// A MANAGED Fargate compute environment publishing [`MAX_VCPUS`] and a queue over it, polled until
/// both report `VALID`; answers the queue's name.
async fn queue_over(router: &MultiServiceRouter, subnet: &str, security_group: &str) -> String {
    let environment = format!("{PREFIX}-ce");
    let queue = format!("{PREFIX}-queue");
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
            "setup: the compute environment and the queue never both reached {VALID}, last \
             {environments} {queues}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The PYTHON program every child runs: it asks for the host it is on in each of the three
/// documented ways and writes the three answers, one per line, under its own index's key.
fn host_program() -> String {
    format!(
        "import os, platform, socket\n\
         index = os.environ[\"AWS_BATCH_JOB_ARRAY_INDEX\"]\n\
         read = [socket.gethostname(), os.uname().nodename, platform.node()]\n\
         import boto3\n\
         boto3.client(\"s3\").put_object(Bucket=\"{BUCKET}\", Key=\"hosts/\" + index, \
         Body=\"\\n\".join(read).encode())\n"
    )
}

/// A Fargate `containerProperties` running `program` as `job_role`.
fn container(program: String, execution_role: &str, job_role: &str) -> Value {
    json!({
        "image": IMAGE,
        // The interpreter an image built on a language runtime invokes, over the program itself.
        "command": ["python3", "-c", program],
        // "For jobs that run on Fargate resources, you must provide an execution role"
        // (`ContainerProperties$executionRoleArn`).
        "executionRoleArn": execution_role,
        "jobRoleArn": job_role,
        "networkConfiguration": {"assignPublicIp": "ENABLED"},
        // One of the `VCPU`/`MEMORY` pairs `ResourceRequirement$value` documents for Fargate.
        "resourceRequirements": [
            {"type": "VCPU", "value": "0.25"},
            {"type": "MEMORY", "value": "512"},
        ],
    })
}

/// RULE: each child's program reads ONE host name — its own container's — through every documented
/// call, and the children of an array do not all report one host.
#[tokio::test]
async fn an_array_childs_python_program_reads_the_host_its_container_runs_on() {
    let router = router();
    let (status, text) = s3(&router, "PUT", &format!("/{BUCKET}"), b"").await;
    assert_eq!(status, 200, "setup: CreateBucket answered {status}: {text}");

    let (subnet, security_group) = network(&router).await;
    let task_execution_role =
        execution_role(&router, &format!("{PREFIX}Exec"), &[PUBLISHED_EXECUTION_POLICY]).await;
    let job_role = execution_role(&router, &format!("{PREFIX}Job"), &[]).await;
    // The JOB role the children's own calls are judged against: it may write under the prefix
    // each child leaves its reading at, which is what `ContainerProperties$jobRoleArn` scopes.
    iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", format!("{PREFIX}Job")),
            ("PolicyName", format!("{PREFIX}HostWrites")),
            (
                "PolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": "s3:PutObject",
                        "Resource": format!("arn:aws:s3:::{BUCKET}/hosts/*"),
                    }],
                })
                .to_string(),
            ),
        ],
    )
    .await;
    let queue = queue_over(&router, &subnet, &security_group).await;
    let definition = format!("{PREFIX}-jd");
    batch(
        &router,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": &definition,
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": container(
                host_program(),
                &task_execution_role,
                &job_role,
            ),
        }),
    )
    .await;
    let answered = batch(
        &router,
        "/v1/submitjob",
        json!({
            "jobName": format!("{PREFIX}-array"),
            "jobQueue": &queue,
            "jobDefinition": &definition,
            "arrayProperties": {"size": SIZE},
        }),
    )
    .await;
    let parent_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {CASE:?}: expected the array's jobId in {answered}"))
        .to_string();
    let parent = until_terminal(&router, CASE, &parent_id).await;
    assert_eq!(
        parent["status"].as_str(),
        Some(SUCCEEDED),
        "case {CASE:?}: every child's program exits zero, so the parent settles {SUCCEEDED}, got \
         {parent}"
    );

    // WHAT EACH CHILD READ: the three calls of its own run, in the order the program wrote them.
    let mut hosts: BTreeSet<String> = BTreeSet::new();
    for index in 0..SIZE {
        let child = format!("{CASE}: child {index}");
        let (status, written) = s3(&router, "GET", &format!("/{BUCKET}/hosts/{index}"), b"").await;
        assert_eq!(
            status, 200,
            "case {child}: the child ran, so it left hosts/{index}, got {status}: {written}"
        );
        let read: Vec<&str> = written.lines().collect();
        assert_eq!(
            read.len(),
            READINGS.len(),
            "case {child}: expected one line per reading {READINGS:?}, got {written:?}"
        );
        for (reading, answered) in READINGS.iter().zip(read.iter()) {
            assert!(
                !answered.trim().is_empty(),
                "case {child}: {reading} answers the host its container runs on, never nothing, \
                 got {answered:?} in {written:?}"
            );
            assert_eq!(
                answered, &read[0],
                "case {child}: {reading} and {} name ONE host, got {answered:?} against {:?}",
                READINGS[0], read[0]
            );
        }
        hosts.insert(read[0].to_string());
    }
    assert_eq!(
        hosts.len(),
        SIZE as usize,
        "case {CASE:?}: each child runs in a container of its own, so the {SIZE} children report \
         {SIZE} hosts, got {hosts:?}"
    );
}
