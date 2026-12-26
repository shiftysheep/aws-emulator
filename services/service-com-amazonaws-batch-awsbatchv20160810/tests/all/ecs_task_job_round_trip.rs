// SPDX-License-Identifier: CC0-1.0

//! A job definition whose body is an AMAZON ECS TASK is submittable, and the job it creates
//! reports that task.
//!
//! The RULE under test: **`SubmitJob` "submits an Batch job from a job definition" — whichever
//! of the bodies `RegisterJobDefinition` accepts the stored revision carries — so a definition
//! registered with `ecsProperties` is submitted exactly as a `containerProperties` one is, and
//! `DescribeJobs` reports the job's body back through that body's own detail member
//! (`JobDetail$ecsProperties`, "an object with properties that are specific to Amazon ECS-based
//! jobs").** A service that registers a revision and then refuses to submit it leaves a client
//! holding a definition nothing can run.
//!
//! Beside it, the one member of that detail AWS DERIVES rather than echoes:
//! `EcsTaskDetails$networkMode` is "populated for jobs running on Amazon ECS Managed Instances
//! (`MANAGED_INSTANCES` platform capability) and always returns `host`", and
//! `EcsTaskProperties$networkMode` states the writing side of the same rule ("valid values:
//! `host`. When not specified, the default is `host`. … This parameter only applies to jobs
//! running on Amazon ECS Managed Instances").
//!
//! Sources: `smithy_query(query="doc", shape="JobDetail", member="ecsProperties")`,
//! `smithy_query(query="shape", shape="EcsPropertiesDetail,EcsTaskDetails,TaskContainerDetails")`
//! and `smithy_query(query="shape", shape="EcsProperties,EcsTaskProperties,TaskContainerProperties")`
//! for the two sides of the projection.
//!
//! The rows differ along what the rule generalises over: the CAPABILITY the definition asks for
//! and so the capacity its queue is attached to (Amazon ECS Managed Instances against the
//! documented `EC2` default), the NUMBER of containers the task declares, the vCPU reservation
//! they state (a whole vCPU, a fraction, several containers adding up), and whether the task
//! states its own `networkMode`.
//!
//! What is NOT asserted here: the refusal that keeps a definition of another capability OFF a
//! Managed Instances queue, which [`super::refused_before_anything_is_created`] already spans
//! (with and without `containerOverrides`, and over a DISABLED environment), and the
//! registration rules for such a definition, which
//! [`super::job_definition_validation`] covers.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{batch_service_role, describe_job_queue, Batch};

/// The image every task container below runs. Nothing is decided against the registry here:
/// the suite asserts what the submit stores and the read reports.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// One container of the task a row registers.
struct Container {
    name: &'static str,
    /// The `VCPU` `resourceRequirements` value it declares, as the member is written.
    vcpus: &'static str,
}

/// One row: a definition whose body is an Amazon ECS task, and the capacity its queue is over.
struct Row {
    case: &'static str,
    /// The `platformCapabilities` the definition declares, and `None` for the documented
    /// `EC2` default.
    capability: Option<&'static str>,
    /// The `computeResources` of the compute environment the queue orders, whose `type`
    /// decides which capability it can place.
    compute_resources: fn() -> Value,
    /// The containers of the one task the definition carries.
    containers: &'static [Container],
    /// The `networkMode` the task states, and `None` where it states none.
    stated_network_mode: Option<&'static str>,
    /// The `networkMode` the described job must report for the task.
    reported_network_mode: Option<&'static str>,
}

/// The compute resources of an Amazon ECS Managed Instances environment: the capacity the
/// provider owns, so the networking lives on `managedInstancesProvider`.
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

/// The table both tests below drive.
const ROWS: &[Row] = &[
    Row {
        case: "a Managed Instances task of one container",
        capability: Some("MANAGED_INSTANCES"),
        compute_resources: managed_instances_resources,
        containers: &[Container {
            name: "main",
            vcpus: "1",
        }],
        stated_network_mode: None,
        reported_network_mode: Some("host"),
    },
    Row {
        case: "a Managed Instances task of three containers, one of them fractional",
        capability: Some("MANAGED_INSTANCES"),
        compute_resources: managed_instances_resources,
        containers: &[
            Container {
                name: "main",
                vcpus: "2",
            },
            Container {
                name: "sidecar",
                vcpus: "0.5",
            },
            Container {
                name: "logs",
                vcpus: "0.25",
            },
        ],
        stated_network_mode: None,
        reported_network_mode: Some("host"),
    },
    Row {
        case: "a Managed Instances task stating its own network mode",
        capability: Some("MANAGED_INSTANCES"),
        compute_resources: managed_instances_resources,
        containers: &[Container {
            name: "main",
            vcpus: "4",
        }],
        stated_network_mode: Some("host"),
        reported_network_mode: Some("host"),
    },
    Row {
        // The boundary of the derived member: a definition that declares no capability asks
        // for the documented `EC2` default, whose jobs the member does not apply to.
        case: "an Amazon ECS task on Amazon EC2 capacity, declaring no capability",
        capability: None,
        compute_resources: ec2_resources,
        containers: &[Container {
            name: "main",
            vcpus: "1",
        }],
        stated_network_mode: None,
        reported_network_mode: None,
    },
];

/// The `ecsProperties` a row registers: ONE task, carrying its containers.
fn ecs_properties(row: &Row) -> Value {
    let containers: Vec<Value> = row
        .containers
        .iter()
        .map(|container| {
            json!({
                "name": container.name,
                "image": IMAGE,
                "command": ["echo", container.name],
                "resourceRequirements": [
                    {"type": "VCPU", "value": container.vcpus},
                    {"type": "MEMORY", "value": "2048"},
                ],
            })
        })
        .collect();
    let mut task = json!({"containers": containers});
    if let Some(mode) = row.stated_network_mode {
        task["networkMode"] = json!(mode);
    }
    json!({"taskProperties": [task]})
}

/// The queue a row submits onto, settled: its compute environment and the queue over it, each
/// polled until it reports `VALID` — the CONDITION, with a deadline far above the span the
/// clock owes either move.
async fn settled_queue(batch: &Batch, case: &str, suffix: &str, resources: Value) -> String {
    let environment = format!("ce-ecs-task-{suffix}");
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
    let queue = format!("jq-ecs-task-{suffix}");
    let answered = batch
        .ok(
            "/v1/createjobqueue",
            json!({
                "jobQueueName": &queue,
                "priority": 1,
                "computeEnvironmentOrder": [
                    {"order": 1, "computeEnvironment": &environment},
                ],
            }),
        )
        .await;
    let arn = answered["jobQueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a job queue ARN, got {answered}"))
        .to_string();
    for _ in 0..600 {
        let described = describe_job_queue(batch, &queue).await;
        if described["status"].as_str() == Some(state::STATUS_VALID) {
            return arn;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("case {case}: the job queue {queue} never reached VALID");
}

/// Register a row's definition; answers its ARN.
async fn registered(batch: &Batch, row: &Row, suffix: &str) -> String {
    let mut request = json!({
        "jobDefinitionName": format!("jd-ecs-task-{suffix}"),
        "type": "container",
        "ecsProperties": ecs_properties(row),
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

/// RULE: a definition whose body is an Amazon ECS task is SUBMITTABLE on a queue that can place
/// its capability, and the job it creates reports the queue, the revision and the capability it
/// was submitted with.
#[tokio::test]
async fn an_ecs_task_definition_is_submittable_on_the_capacity_that_places_it() {
    let batch = Batch::new();
    for (index, row) in ROWS.iter().enumerate() {
        let suffix = format!("submit-{index}");
        let case = row.case;
        let queue_arn = settled_queue(&batch, case, &suffix, (row.compute_resources)()).await;
        let definition_arn = registered(&batch, row, &suffix).await;

        let answered = batch
            .ok(
                "/v1/submitjob",
                json!({
                    "jobName": format!("job-ecs-task-{index}"),
                    "jobQueue": &queue_arn,
                    "jobDefinition": &definition_arn,
                }),
            )
            .await;
        let job_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: an accepted submit answers a job id, got {answered}"))
            .to_string();
        // The id is a fresh identifier of this service's own form, not an echo of anything the
        // request carried.
        assert_eq!(
            job_id.len(),
            36,
            "case {case}: expected a UUID-shaped job id, got {job_id:?}"
        );

        let described = batch
            .ok("/v1/describejobs", json!({"jobs": [&job_id]}))
            .await;
        let job = described["jobs"][0].clone();
        for (member, reported, expected) in [
            ("jobQueue", job["jobQueue"].as_str(), Some(queue_arn.as_str())),
            (
                "jobDefinition",
                job["jobDefinition"].as_str(),
                Some(definition_arn.as_str()),
            ),
        ] {
            assert_eq!(
                reported, expected,
                "case {case}: expected {member} {expected:?}, got {reported:?} in {described}"
            );
        }
        let capabilities = job["platformCapabilities"].clone();
        let wanted = match row.capability {
            // What the definition DECLARED is what the job reports; a definition that declared
            // none reports none, rather than the default the rules read through.
            Some(capability) => json!([capability]),
            None => Value::Null,
        };
        assert_eq!(
            capabilities, wanted,
            "case {case}: expected platformCapabilities {wanted}, got {capabilities} in {described}"
        );
    }
}

/// RULE: `DescribeJobs` reports the Amazon ECS task the job runs as — every container the
/// definition registered, member for member — with the collections a read materialises present
/// and empty, the members of a task that has RUN absent, and the network mode reported for a
/// job on Amazon ECS Managed Instances alone.
#[tokio::test]
async fn a_described_job_reports_the_amazon_ecs_task_it_runs_as() {
    let batch = Batch::new();
    for (index, row) in ROWS.iter().enumerate() {
        let suffix = format!("read-{index}");
        let case = row.case;
        let queue_arn = settled_queue(&batch, case, &suffix, (row.compute_resources)()).await;
        let definition_arn = registered(&batch, row, &suffix).await;
        let answered = batch
            .ok(
                "/v1/submitjob",
                json!({
                    "jobName": format!("job-ecs-read-{index}"),
                    "jobQueue": &queue_arn,
                    "jobDefinition": &definition_arn,
                }),
            )
            .await;
        let job_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: an accepted submit answers a job id, got {answered}"))
            .to_string();

        let described = batch
            .ok("/v1/describejobs", json!({"jobs": [&job_id]}))
            .await;
        let job = described["jobs"][0].clone();
        let tasks = job["ecsProperties"]["taskProperties"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            tasks.len(),
            1,
            "case {case}: expected the one task the definition carries, got {described}"
        );
        let task = tasks[0].clone();

        // The network mode: reported for a Managed Instances job, absent for every other.
        let reported = task.get("networkMode").and_then(Value::as_str);
        assert_eq!(
            reported, row.reported_network_mode,
            "case {case}: expected networkMode {:?}, got {reported:?} in {described}",
            row.reported_network_mode
        );

        // Every container the definition registered, in the order it registered them.
        let containers = task["containers"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            containers.len(),
            row.containers.len(),
            "case {case}: expected {} containers, got {described}",
            row.containers.len()
        );
        for (declared, reported) in row.containers.iter().zip(&containers) {
            let name = declared.name;
            assert_eq!(
                reported["name"].as_str(),
                Some(name),
                "case {case}: expected the container {name}, got {reported}"
            );
            assert_eq!(
                reported["image"].as_str(),
                Some(IMAGE),
                "case {case}, container {name}: expected the registered image, got {reported}"
            );
            assert_eq!(
                reported["command"],
                json!(["echo", name]),
                "case {case}, container {name}: expected the registered command, got {reported}"
            );
            let vcpus: Vec<&str> = reported["resourceRequirements"]
                .as_array()
                .map(|requirements| {
                    requirements
                        .iter()
                        .filter(|requirement| requirement["type"] == json!("VCPU"))
                        .filter_map(|requirement| requirement["value"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                vcpus,
                vec![declared.vcpus],
                "case {case}, container {name}: expected the VCPU reservation as written, got \
                 {reported}"
            );
            // The collections a read materialises come back present and empty, so a client
            // that iterates one reads "nothing configured" rather than failing on a member
            // that is not there.
            for member in ["environment", "mountPoints", "secrets", "ulimits", "dependsOn"] {
                assert_eq!(
                    reported[member],
                    json!([]),
                    "case {case}, container {name}: expected an empty {member}, got {reported}"
                );
            }
            // And what only a container that has RUN answers with stays absent for a job
            // nothing has placed.
            for member in ["exitCode", "reason", "logStreamName"] {
                assert!(
                    reported.get(member).is_none_or(Value::is_null),
                    "case {case}, container {name}: expected no {member} before the task ran, \
                     got {reported}"
                );
            }
        }
        for member in ["taskArn", "containerInstanceArn"] {
            assert!(
                task.get(member).is_none_or(Value::is_null),
                "case {case}: expected no {member} before the task ran, got {described}"
            );
        }
    }
}
