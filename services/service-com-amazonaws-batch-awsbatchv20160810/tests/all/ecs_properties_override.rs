// SPDX-License-Identifier: CC0-1.0

//! What a submit's `ecsPropertiesOverride` leaves on the job it creates, end to end.
//!
//! RULE: **`SubmitJob$ecsPropertiesOverride` is applied OVER the Amazon ECS task the job
//! definition registered — the override at a position applies to the task registered at that
//! position, a container override applies to the container of the same name, each member it
//! states replaces that container's, each member it leaves out stays as the definition
//! registered it, and the collections keyed by a name (a container's environment variables, its
//! resource requirements) are merged entry-wise by that key — and the merged task is what
//! `DescribeJobs` reports for the submitted job.** The override binds to the JOB alone, so the
//! registered definition is left exactly as it was and a second submit of the same definition is
//! merged over the registered task again rather than over the first submit's.
//!
//! Sources: `smithy_query(query="shape",shape="EcsPropertiesOverride,TaskPropertiesOverride,
//! TaskContainerOverrides")` for the members and their reading (`TaskContainerOverrides$name` is
//! "a pointer to the container that you want to override. The container's name provides a unique
//! identifier for the container being used"; `SubmitJob$ecsPropertiesOverride` is "an object,
//! with properties that override defaults for the job definition, can only be specified for jobs
//! that are run on Amazon ECS resources"), and
//! `smithy_query(query="operation",operation="SubmitJob,DescribeJobs")` for the 200 the submit
//! answers — `ClientException`/`ServerException` are its only modelled errors — and for
//! `JobDetail$ecsProperties`, the member the merged task is read back through.
//!
//! The rows differ along what the override states (the member it replaces, a variable of a name
//! the definition registered against one it adds, a requirement of a type it registered), WHICH
//! container of the task it points at, whether it points at a container or a task the definition
//! does not declare at all, and a submit that states no override.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{batch_service_role, describe_job, Batch};

/// The image every container of the registered task runs; nothing is decided against a registry
/// here, so it is the same for both and is never overridden (the override shapes carry no image).
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The command the task's first container is registered with, and the one a submit overrides it
/// with ([`OVERRIDE_COMMAND`]).
const REGISTERED_COMMAND: [&str; 2] = ["echo", "from-definition"];

/// See [`REGISTERED_COMMAND`].
const OVERRIDE_COMMAND: [&str; 2] = ["echo", "override"];

/// The Amazon ECS task the job definition registers: ONE task of two named containers, the first
/// carrying a command, an environment variable and a vCPU and memory reservation.
fn registered_task() -> Value {
    json!({
        "taskProperties": [{
            "containers": [
                {
                    "name": "main",
                    "image": IMAGE,
                    "command": REGISTERED_COMMAND,
                    "essential": true,
                    "environment": [{"name": "REGISTERED", "value": "definition"}],
                    "resourceRequirements": [
                        {"type": "VCPU", "value": "1"},
                        {"type": "MEMORY", "value": "2048"},
                    ],
                },
                {
                    "name": "sidecar",
                    "image": IMAGE,
                    "command": ["sleep", "60"],
                    "essential": false,
                    "resourceRequirements": [
                        {"type": "VCPU", "value": "0.5"},
                        {"type": "MEMORY", "value": "1024"},
                    ],
                },
            ],
        }]
    })
}

/// A queue over Amazon ECS Managed Instances capacity, which is what places a job of the
/// `MANAGED_INSTANCES` capability; answers its ARN.
async fn managed_instances_queue(batch: &Batch, name: &str) -> String {
    batch
        .ok(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": format!("{name}-ce"),
                "type": "MANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "computeResources": {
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
                },
            }),
        )
        .await;
    let answered = batch
        .ok(
            "/v1/createjobqueue",
            json!({
                "jobQueueName": format!("{name}-queue"),
                "priority": 1,
                "computeEnvironmentOrder": [
                    {"order": 1, "computeEnvironment": format!("{name}-ce")},
                ],
            }),
        )
        .await;
    answered["jobQueueArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A `MANAGED_INSTANCES` job definition called `name` carrying [`registered_task`]; answers its
/// ARN.
async fn managed_instances_job_definition(batch: &Batch, name: &str) -> String {
    let answered = batch
        .ok(
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": name,
                "type": "container",
                "platformCapabilities": ["MANAGED_INSTANCES"],
                "ecsProperties": registered_task(),
            }),
        )
        .await;
    answered["jobDefinitionArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The container called `name` of the one task a described job reports.
fn described_container(case: &str, job: &Value, name: &str) -> Value {
    let containers = job
        .pointer("/ecsProperties/taskProperties/0/containers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    containers
        .iter()
        .find(|container| container["name"].as_str() == Some(name))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case}: expected the described job to report a container {name:?}, got {job}")
        })
}

/// The environment variables of a described container, as `(name, value)` pairs in order.
fn variables(container: &Value) -> Vec<(String, String)> {
    container["environment"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|variable| {
            (
                variable["name"].as_str().unwrap_or_default().to_string(),
                variable["value"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The `VCPU` reservation of a described container, as the member is written.
fn vcpus(container: &Value) -> Option<String> {
    container["resourceRequirements"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .find(|requirement| requirement["type"].as_str() == Some("VCPU"))
        .and_then(|requirement| requirement["value"].as_str().map(str::to_string))
}

/// One row: the override a submit carries, and what the job then reports for the task.
struct Row {
    case: &'static str,
    /// The `ecsPropertiesOverride` the submit carries, or `None` for a submit that states none.
    overrides: Option<Value>,
    /// The command the described `main` container must report.
    command: Vec<&'static str>,
    /// The environment variables it must report, in order.
    variables: Vec<(&'static str, &'static str)>,
    /// The `VCPU` value it must report.
    vcpus: &'static str,
    /// The command the described `sidecar` container must report.
    sidecar_command: Vec<&'static str>,
}

/// RULE: see this module's note — the override replaces what it states on the container it points
/// at, leaves every other member and every other container as the definition registered them, and
/// merges the keyed collections entry-wise; the merged task is what `DescribeJobs` reports, and
/// the registered definition is untouched.
#[tokio::test]
async fn an_ecs_properties_override_merges_over_the_registered_task() {
    let batch = Batch::new();
    let queue = managed_instances_queue(&batch, "tasks").await;
    let definition = managed_instances_job_definition(&batch, "jd-ecs-override").await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a submit that states no override",
            overrides: None,
            command: REGISTERED_COMMAND.to_vec(),
            variables: vec![("REGISTERED", "definition")],
            vcpus: "1",
            sidecar_command: vec!["sleep", "60"],
        },
        Row {
            case: "an override of the command of the task's first container",
            overrides: Some(json!({
                "taskProperties": [{
                    "containers": [{"name": "main", "command": OVERRIDE_COMMAND}],
                }]
            })),
            command: OVERRIDE_COMMAND.to_vec(),
            variables: vec![("REGISTERED", "definition")],
            vcpus: "1",
            sidecar_command: vec!["sleep", "60"],
        },
        Row {
            case: "an override adding a variable the definition does not carry",
            overrides: Some(json!({
                "taskProperties": [{
                    "containers": [{
                        "name": "main",
                        "environment": [{"name": "SUBMITTED", "value": "override"}],
                    }],
                }]
            })),
            command: REGISTERED_COMMAND.to_vec(),
            variables: vec![("REGISTERED", "definition"), ("SUBMITTED", "override")],
            vcpus: "1",
            sidecar_command: vec!["sleep", "60"],
        },
        Row {
            case: "an override of a variable and a requirement the definition does carry",
            overrides: Some(json!({
                "taskProperties": [{
                    "containers": [{
                        "name": "main",
                        "environment": [{"name": "REGISTERED", "value": "override"}],
                        "resourceRequirements": [{"type": "VCPU", "value": "2"}],
                    }],
                }]
            })),
            command: REGISTERED_COMMAND.to_vec(),
            variables: vec![("REGISTERED", "override")],
            vcpus: "2",
            sidecar_command: vec!["sleep", "60"],
        },
        Row {
            case: "an override pointing at the task's SECOND container",
            overrides: Some(json!({
                "taskProperties": [{
                    "containers": [{"name": "sidecar", "command": OVERRIDE_COMMAND}],
                }]
            })),
            command: REGISTERED_COMMAND.to_vec(),
            variables: vec![("REGISTERED", "definition")],
            vcpus: "1",
            sidecar_command: OVERRIDE_COMMAND.to_vec(),
        },
        Row {
            case: "an override naming a container the task does not declare",
            overrides: Some(json!({
                "taskProperties": [{
                    "containers": [{"name": "absent", "command": OVERRIDE_COMMAND}],
                }]
            })),
            command: REGISTERED_COMMAND.to_vec(),
            variables: vec![("REGISTERED", "definition")],
            vcpus: "1",
            sidecar_command: vec!["sleep", "60"],
        },
        Row {
            case: "an override at a task position the definition does not declare",
            overrides: Some(json!({
                "taskProperties": [
                    {},
                    {"containers": [{"name": "main", "command": OVERRIDE_COMMAND}]},
                ]
            })),
            command: REGISTERED_COMMAND.to_vec(),
            variables: vec![("REGISTERED", "definition")],
            vcpus: "1",
            sidecar_command: vec!["sleep", "60"],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let mut submit = json!({
            "jobName": format!("task-job-{index}"),
            "jobQueue": &queue,
            "jobDefinition": &definition,
        });
        if let Some(overrides) = row.overrides.as_ref() {
            submit["ecsPropertiesOverride"] = overrides.clone();
        }
        let (status, submitted) = batch.call("/v1/submitjob", submit).await;
        assert_eq!(
            status, 200,
            "case {}: expected the submit to be accepted, got {status} with {submitted}",
            row.case
        );
        let job_id = submitted["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected a jobId in {submitted}", row.case))
            .to_string();
        assert_eq!(
            job_id.len(),
            36,
            "case {}: expected a UUID-shaped job id, got {job_id:?}",
            row.case
        );

        let job = describe_job(&batch, &job_id).await;
        let main = described_container(row.case, &job, "main");
        assert_eq!(
            main["command"],
            json!(row.command),
            "case {}: expected the command {:?}, got {main}",
            row.case,
            row.command
        );
        let reported = variables(&main);
        let expected: Vec<(String, String)> = row
            .variables
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {}: expected the variables {expected:?}, got {reported:?}",
            row.case
        );
        let reserved = vcpus(&main);
        assert_eq!(
            reserved.as_deref(),
            Some(row.vcpus),
            "case {}: expected the VCPU reservation {:?}, got {reserved:?}",
            row.case,
            row.vcpus
        );
        // The members the override never states stay as the definition registered them: the
        // image the override shapes cannot carry, the memory requirement beside the vCPU one,
        // and the other container of the same task.
        assert_eq!(
            main["image"].as_str(),
            Some(IMAGE),
            "case {}: expected the registered image, got {main}",
            row.case
        );
        assert!(
            main["resourceRequirements"]
                .as_array()
                .is_some_and(|requirements| requirements.iter().any(|requirement| {
                    requirement["type"].as_str() == Some("MEMORY")
                        && requirement["value"].as_str() == Some("2048")
                })),
            "case {}: expected the registered MEMORY requirement to stand, got {main}",
            row.case
        );
        let sidecar = described_container(row.case, &job, "sidecar");
        assert_eq!(
            sidecar["command"],
            json!(row.sidecar_command),
            "case {}: expected the sidecar command {:?}, got {sidecar}",
            row.case,
            row.sidecar_command
        );
    }

    // The registered definition is untouched by every submit above: an override is per
    // submission, so a read of the definition still reports the task it was registered with.
    let described = batch
        .ok(
            "/v1/describejobdefinitions",
            json!({"jobDefinitions": [definition.clone()]}),
        )
        .await;
    assert_eq!(
        described.pointer("/jobDefinitions/0/ecsProperties/taskProperties/0/containers/0/command"),
        Some(&json!(REGISTERED_COMMAND)),
        "case the registered definition: expected the task as registered, got {described}"
    );
    assert_eq!(
        described
            .pointer("/jobDefinitions/0/ecsProperties/taskProperties/0/containers/0/environment")
            .cloned()
            .unwrap_or(Value::Null),
        json!([{"name": "REGISTERED", "value": "definition"}]),
        "case the registered definition: expected the registered environment, got {described}"
    );
}
