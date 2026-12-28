// SPDX-License-Identifier: CC0-1.0

//! WHAT A JOB WHOSE BODY IS AN AMAZON ECS TASK ACTUALLY RUNS.
//!
//! The RULE under test, one level above the instance it was reported from (a job submitted
//! against an `ecsProperties` definition that always ended `FAILED`, reporting that nothing was
//! started for it):
//!
//! > `SubmitJob` "submits an Batch job from a job definition" — whichever of the bodies the
//! > registration accepts the stored revision carries — so a job whose body declares its work
//! > as an Amazon ECS task RUNS the program that task's containers declare, exactly as a job
//! > carrying `containerProperties` runs its container's, and the status that program exits
//! > with is the status the job ends on. Which container decides is the task's own rule:
//! > `TaskContainerProperties$essential` is "if the essential parameter of a container is
//! > marked as `true`, and that container fails or stops for any reason, all other containers
//! > that are part of the task are stopped … All jobs must have at least one essential
//! > container", so the essential container's stop IS the task's end. What that container
//! > answered is then reported where the model holds it — `TaskContainerDetails$exitCode`, "the
//! > exit code returned upon completion" — and a container no attempt of the job ran reports
//! > none of it.
//!
//! Sources: `smithy_query(query="doc", shape="SubmitJobRequest", member="jobDefinition")` and
//! `smithy_query(query="doc", shape="JobDetail", member="ecsProperties")` for the body a job
//! runs, `smithy_query(query="shape", shape="TaskContainerProperties")` for `essential`, and
//! `smithy_query(query="shape", shape="TaskContainerDetails")` for the members a container that
//! has run reports.
//!
//! The rows differ along what the rule generalises over: the STATUS the declared program exits
//! with (zero and non-zero), WHERE the essential container sits in the task (its only
//! container, and behind a non-essential one), whether a container declares a program at all,
//! and the CAPABILITY the definition asks for — so the capacity the job is placed on (Amazon
//! EC2 instances and Amazon ECS Managed Instances) is spanned too. Nothing here depends on the
//! one definition a recording happened to carry, and no row asserts on elapsed time: every wait
//! looks again for the CONDITION.
//!
//! WHAT ONLY THIS SUITE ASSERTS. [`crate::ecs_task_job_round_trip`] pins that such a definition
//! is SUBMITTABLE and that `DescribeJobs` reports the task back member for member; it never lets
//! one of those jobs run to a verdict, which is what decides whether the work the task declares
//! is performed at all.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{batch_service_role, describe_job, describe_job_queue, Batch};

/// The image every task container below names. Nothing is decided against a registry here: no
/// registry this emulator holds answers for this reference, so the fetch decides nothing and the
/// container's own program is what the job reports.
const IMAGE: &str = "example.invalid/library/busybox:1.36";

/// How long a row's job may take to reach a terminal status before the row gives up.
///
/// Generous: a job makes a handful of clock-owed moves and waits for the capacity its queue
/// provisions, and this is many times that whole walk on a loaded machine. It bounds the LOOP,
/// and nothing is asserted about how much of it was spent.
const SETTLES_WITHIN: Duration = Duration::from_secs(180);

/// How often a wait looks again — far below one span of the clock, so a status is observed
/// rather than waited out.
fn poll_gap() -> Duration {
    Duration::from_millis((u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500) / 20).max(5))
}

/// One container of the task a row registers.
struct Container {
    name: &'static str,
    /// The `command` it declares, and `&[]` for a container that declares none — whose program
    /// is the one inside the caller's own image, which this emulator starts no image for.
    command: &'static [&'static str],
    /// What it states for `essential`, and `None` where it states nothing (which the member
    /// documents as essential).
    essential: Option<bool>,
    /// The `exitCode` the described container must report, and `None` for a container that
    /// reports none — one nothing ran, or one whose program never started.
    exit_code: Option<i64>,
}

/// One row: a task body, and the verdict the job it runs must reach.
struct Row {
    case: &'static str,
    /// The `platformCapabilities` the definition declares, and `None` for the documented `EC2`
    /// default.
    capability: Option<&'static str>,
    containers: &'static [Container],
    /// The terminal `JobStatus` the job must reach.
    status: &'static str,
}

/// The capability whose jobs run on Amazon ECS Managed Instances capacity, as
/// `PlatformCapability` spells it.
const MANAGED_INSTANCES: &str = "MANAGED_INSTANCES";

const ROWS: &[Row] = &[
    Row {
        case: "one essential container whose program exits zero",
        capability: None,
        containers: &[Container {
            name: "main",
            command: &["/bin/sh", "-c", "exit 0"],
            essential: Some(true),
            exit_code: Some(0),
        }],
        status: state::JOB_SUCCEEDED,
    },
    Row {
        case: "one essential container whose program exits non-zero",
        capability: None,
        containers: &[Container {
            name: "main",
            command: &["/bin/sh", "-c", "exit 7"],
            essential: Some(true),
            exit_code: Some(7),
        }],
        status: state::JOB_FAILED,
    },
    Row {
        case: "the essential container behind a non-essential one",
        capability: None,
        containers: &[
            Container {
                name: "sidecar",
                command: &["/bin/sh", "-c", "exit 0"],
                essential: Some(false),
                exit_code: None,
            },
            Container {
                name: "main",
                command: &["/bin/sh", "-c", "exit 4"],
                essential: None,
                exit_code: Some(4),
            },
        ],
        status: state::JOB_FAILED,
    },
    Row {
        case: "an essential container that declares no program at all",
        capability: None,
        containers: &[Container {
            name: "main",
            command: &[],
            essential: Some(true),
            exit_code: None,
        }],
        status: state::JOB_FAILED,
    },
    Row {
        case: "an Amazon ECS Managed Instances task whose program exits zero",
        capability: Some(MANAGED_INSTANCES),
        containers: &[Container {
            name: "main",
            command: &["/bin/sh", "-c", "exit 0"],
            essential: None,
            exit_code: Some(0),
        }],
        status: state::JOB_SUCCEEDED,
    },
];

/// The compute resources of an Amazon EC2 environment, which places `EC2` jobs.
fn ec2_resources() -> Value {
    json!({
        "type": "EC2",
        "maxvCpus": 16,
        "minvCpus": 0,
        "subnets": ["subnet-0b1c2d3e4f5a6b7c8"],
        "securityGroupIds": ["sg-0b1c2d3e4f5a6b7c8"],
    })
}

/// The compute resources of an Amazon ECS Managed Instances environment, whose capacity the
/// provider owns — so the networking lives on `managedInstancesProvider`.
fn managed_instances_resources() -> Value {
    json!({
        "type": state::CR_TYPE_ECS_MANAGED_INSTANCES,
        "maxvCpus": 16,
        "managedInstancesProvider": {
            "infrastructureRoleArn": format!(
                "arn:aws:iam::{}:role/batch-managed-instances",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "instanceLaunchTemplate": {
                "ec2InstanceProfileArn": format!(
                    "arn:aws:iam::{}:instance-profile/ecsInstanceRole",
                    engine::EMULATOR_ACCOUNT_ID
                ),
                "networkConfiguration": {
                    "subnets": ["subnet-0b1c2d3e4f5a6b7c8"],
                    "securityGroups": ["sg-0b1c2d3e4f5a6b7c8"],
                },
            },
        },
    })
}

/// RULE: the job runs the program the task's essential container declares, ends on the status
/// that program exited with, and reports that exit on the container that ran it.
///
/// Every row's job is submitted FIRST and read afterwards, so the suite costs one job's walk
/// rather than one per row: each reserves a vCPU of its own out of a maximum that holds all of
/// them, so none waits on another.
#[tokio::test]
async fn a_job_whose_body_is_a_task_runs_what_that_task_declares() {
    let batch = Batch::new();
    let ec2_queue = settled_queue(&batch, "ec2", ec2_resources()).await;
    let managed_queue = settled_queue(&batch, "mi", managed_instances_resources()).await;

    let mut submitted: Vec<(usize, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let definition = registered(&batch, row, index).await;
        let queue = if row.capability == Some(MANAGED_INSTANCES) {
            &managed_queue
        } else {
            &ec2_queue
        };
        let answered = batch
            .ok(
                "/v1/submitjob",
                json!({
                    "jobName": format!("job-task-run-{index}"),
                    "jobQueue": queue,
                    "jobDefinition": &definition,
                }),
            )
            .await;
        let job_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: an accepted submit answers a job id, got {answered}",
                    row.case
                )
            })
            .to_string();
        submitted.push((index, job_id));
    }

    for (index, job_id) in submitted {
        let row = &ROWS[index];
        let case = row.case;
        let detail = until_terminal(&batch, case, &job_id).await;
        assert_eq!(
            detail["status"].as_str(),
            Some(row.status),
            "case {case}: expected the job to end {}, got {detail}",
            row.status
        );
        // The attempt the placement started reports the run: a container that exited carries
        // its status, and one that never started carries none.
        let attempt_exit = detail["attempts"][0]["container"]["exitCode"].as_i64();
        let essential_exit = row
            .containers
            .iter()
            .find(|container| container.essential.unwrap_or(true))
            .and_then(|container| container.exit_code);
        assert_eq!(
            attempt_exit, essential_exit,
            "case {case}: expected the attempt to report the essential container's exit \
             {essential_exit:?}, got {detail}"
        );
        // And the task's own detail reports it on the container that ran, container by
        // container.
        let containers = detail["ecsProperties"]["taskProperties"][0]["containers"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            containers.len(),
            row.containers.len(),
            "case {case}: expected the task's containers to be reported, got {detail}"
        );
        for (declared, reported) in row.containers.iter().zip(containers.iter()) {
            assert_eq!(
                reported["name"].as_str(),
                Some(declared.name),
                "case {case}: expected the container {:?} in order, got {reported}",
                declared.name
            );
            assert_eq!(
                reported["exitCode"].as_i64(),
                declared.exit_code,
                "case {case}: expected the container {:?} to report exitCode {:?}, got \
                 {reported}",
                declared.name,
                declared.exit_code
            );
        }
    }
}

/// Register one row's definition; answers its ARN.
async fn registered(batch: &Batch, row: &Row, index: usize) -> String {
    let containers: Vec<Value> = row
        .containers
        .iter()
        .map(|container| {
            let mut declared = json!({
                "name": container.name,
                "image": IMAGE,
                "resourceRequirements": [
                    {"type": "VCPU", "value": "1"},
                    {"type": "MEMORY", "value": "2048"},
                ],
            });
            if !container.command.is_empty() {
                declared["command"] = json!(container.command);
            }
            if let Some(essential) = container.essential {
                declared["essential"] = json!(essential);
            }
            declared
        })
        .collect();
    let mut request = json!({
        "jobDefinitionName": format!("jd-task-run-{index}"),
        "type": "container",
        "ecsProperties": {"taskProperties": [{"containers": containers}]},
    });
    if let Some(capability) = row.capability {
        request["platformCapabilities"] = json!([capability]);
    }
    let answered = batch.ok("/v1/registerjobdefinition", request).await;
    answered["jobDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {}: expected a job definition ARN, got {answered}",
                row.case
            )
        })
        .to_string()
}

/// A queue over one compute environment of `resources`, both polled until they report `VALID` —
/// the CONDITION, with a deadline far above the spans the clock owes those moves.
async fn settled_queue(batch: &Batch, suffix: &str, resources: Value) -> String {
    let environment = format!("ce-task-run-{suffix}");
    batch
        .ok(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": &environment,
                "type": "MANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "computeResources": resources,
            }),
        )
        .await;
    let queue = format!("jq-task-run-{suffix}");
    let answered = batch
        .ok(
            "/v1/createjobqueue",
            json!({
                "jobQueueName": &queue,
                "priority": 1,
                "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
            }),
        )
        .await;
    let arn = answered["jobQueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {suffix}: expected a job queue ARN, got {answered}"))
        .to_string();
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let described = describe_job_queue(batch, &queue).await;
        if described["status"].as_str() == Some(state::STATUS_VALID) {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {suffix}: the job queue never reached VALID, last {described}"
        );
        tokio::time::sleep(poll_gap()).await;
    }
}

/// Read `job_id` until it reports a terminal status, and answer its detail.
async fn until_terminal(batch: &Batch, case: &str, job_id: &str) -> Value {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let detail = describe_job(batch, job_id).await;
        if detail["status"]
            .as_str()
            .is_some_and(state::is_terminal_status)
        {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the job never reached a terminal status, last {detail}"
        );
        tokio::time::sleep(poll_gap()).await;
    }
}
