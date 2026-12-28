// SPDX-License-Identifier: CC0-1.0

//! The AMAZON ECS TASK a job runs as: what a submitted job reserves and reports when the job
//! definition behind it describes its work as `ecsProperties` rather than as a single
//! `containerProperties` container.
//!
//! # The rule
//!
//! A job definition carries its work in ONE of the bodies the registration accepts —
//! `containerProperties`, `nodeProperties`, `eksProperties` or `ecsProperties` — and
//! `SubmitJob` "submits an Batch job from a job definition", whichever of them the stored
//! revision carries. So everything a job's body decides is read off the body the definition
//! actually has: what the job RESERVES is the `VCPU` `resourceRequirements` its containers
//! declare ("the number of vCPUs reserved for the container"), and what `DescribeJobs` reports
//! for it is that body's own detail shape — `JobDetail$ecsProperties`, "an object with
//! properties that are specific to Amazon ECS-based jobs", beside `JobDetail$container` for a
//! container body and `JobDetail$eksProperties` for a pod.
//!
//! # What the detail reports
//!
//! `EcsPropertiesDetail` mirrors the registered `EcsProperties` one member at a time, so the
//! document a client reads back is the task the job runs as. The members the registered
//! properties do not carry at all belong to a task that has RUN — a container's `exitCode`,
//! `reason` and `logStreamName`, the task's own `taskArn` and `containerInstanceArn` — so they
//! stay absent for a job nothing has placed, exactly as the Amazon EKS projection beside this
//! one leaves a pod's ([`super::described_eks_properties`]).
//!
//! The one member that is DERIVED is the network mode: `EcsTaskProperties$networkMode` is "the
//! network mode to use for the task. Valid values: `host`. When not specified, the default is
//! `host`", and it "only applies to jobs running on Amazon ECS Managed Instances
//! (`MANAGED_INSTANCES` platform capability)". `EcsTaskDetails$networkMode` states the reading
//! side of the same rule — "this field is populated for jobs running on Amazon ECS Managed
//! Instances (`MANAGED_INSTANCES` platform capability) and always returns `host`" — so the
//! member is reported for a job with that capability and absent for every other job, whose
//! task has no network mode to report.
//!
//! # What the task RUNS
//!
//! A job runs the work the body of its definition declares, whichever body the registration
//! stored — so a job whose body is an Amazon ECS task runs the program that task's containers
//! declare exactly as a `containerProperties` job runs its container's
//! ([`super::container_run`]), and a job that ran reports what ran. WHICH container's program
//! decides the job is the task's own rule: `TaskContainerProperties$essential` is "if the
//! essential parameter of a container is marked as `true`, and that container fails or stops
//! for any reason, all other containers that are part of the task are stopped … All jobs must
//! have at least one essential container", so the essential container's stop IS the task's end
//! and its exit is the job's ([`task_run_container`]). The members the detail holds for a
//! container that has run — `TaskContainerDetails$exitCode`, "the exit code returned upon
//! completion", its `reason` and its `logStreamName` — are then read off the attempt that ran
//! it, and stay absent for a container no attempt of the job ran.

use super::*;

use crate::ops::types::{
    EcsPropertiesDetail, EcsTaskDetails, TaskContainerDetails, TaskContainerProperties,
};

/// The network mode of the Amazon ECS task of a job running on Amazon ECS Managed Instances:
/// the one value `EcsTaskProperties$networkMode` declares, and the default it documents for a
/// task that names none ("valid values: `host`. When not specified, the default is `host`").
pub const MANAGED_INSTANCES_NETWORK_MODE: &str = "host";

/// `EcsPropertiesDetail` for the Amazon ECS task a job runs as: "an object that contains the
/// details for the Amazon ECS resources of a job", which `DescribeJobs` reports for a job
/// submitted against an `ecsProperties` job definition.
///
/// `capabilities` is the job's own `platformCapabilities`, read through the documented default
/// ([`super::declared_platform_capabilities`]), because it is what decides whether the task has
/// a network mode to report at all.
pub fn described_ecs_properties(
    properties: &EcsProperties,
    capabilities: Option<&[String]>,
    attempt: Option<&JobAttempt>,
) -> EcsPropertiesDetail {
    let on_managed_instances = declared_platform_capabilities(capabilities)
        .contains(&PLATFORM_CAPABILITY_MANAGED_INSTANCES);
    let ran = task_run_container_position(properties);
    EcsPropertiesDetail {
        task_properties: Some(
            properties
                .task_properties
                .iter()
                .enumerate()
                .map(|(index, task)| {
                    described_ecs_task(
                        task,
                        on_managed_instances,
                        attempt,
                        ran.filter(|(ran_task, _)| *ran_task == index)
                            .map(|(_, container)| container),
                    )
                })
                .collect(),
        ),
    }
}

/// One task of that detail: the registered task properties, member for member, with what the
/// attempt that ran this task reported where the task's own members hold it.
///
/// `ran` is the container of THIS task whose program that attempt performed
/// ([`task_run_container_position`]), and `None` for a task holding none of it.
fn described_ecs_task(
    task: &EcsTaskProperties,
    on_managed_instances: bool,
    attempt: Option<&JobAttempt>,
    ran: Option<usize>,
) -> EcsTaskDetails {
    let attempt = attempt.filter(|_| ran.is_some());
    EcsTaskDetails {
        containers: Some(
            task.containers
                .iter()
                .enumerate()
                .map(|(index, container)| {
                    described_task_container(container, attempt.filter(|_| ran == Some(index)))
                })
                .collect(),
        ),
        // The task a placement RAN: a job nothing has placed has neither, so the members stay
        // absent rather than naming a task or a host that does not exist. An attempt carries the
        // task its placement made ([`JobAttempt::task_arn`]), which is the task this detail is
        // of.
        container_instance_arn: None,
        task_arn: attempt.map(|attempt| attempt.task_arn.clone()),
        ephemeral_storage: task.ephemeral_storage.clone(),
        execution_role_arn: task.execution_role_arn.clone(),
        platform_version: task.platform_version.clone(),
        ipc_mode: task.ipc_mode.clone(),
        task_role_arn: task.task_role_arn.clone(),
        pid_mode: task.pid_mode.clone(),
        network_configuration: task.network_configuration.clone(),
        runtime_platform: task.runtime_platform.clone(),
        volumes: Some(task.volumes.clone().unwrap_or_default()),
        enable_execute_command: task.enable_execute_command,
        // The documented reading of the network mode: reported for a job on Amazon ECS Managed
        // Instances — what the task stated, else the documented default — and absent for a job
        // the member does not apply to.
        network_mode: on_managed_instances.then(|| {
            task.network_mode
                .clone()
                .unwrap_or_else(|| MANAGED_INSTANCES_NETWORK_MODE.to_string())
        }),
    }
}

/// One container of that task: "the details for the container in this task attempt", with the
/// collections a read materialises present and empty, the way every other document this
/// service describes reports its lists ([`super::described_container`]).
///
/// `ran` is the attempt whose container this one WAS, and `None` for a container no attempt of
/// the job ran: `TaskContainerDetails$exitCode` is "the exit code returned upon completion" and
/// its `reason` "a short (255 max characters) human-readable string to provide additional
/// details for a running or stopped container", so a container that ran reports what it
/// answered with and one that did not reports nothing at all.
fn described_task_container(
    container: &TaskContainerProperties,
    ran: Option<&JobAttempt>,
) -> TaskContainerDetails {
    let mut described = TaskContainerDetails {
        command: container.command.clone(),
        depends_on: container.depends_on.clone(),
        environment: container.environment.clone(),
        essential: container.essential,
        firelens_configuration: container.firelens_configuration.clone(),
        image: Some(container.image.clone()),
        linux_parameters: container.linux_parameters.clone(),
        log_configuration: container.log_configuration.clone(),
        mount_points: container.mount_points.clone(),
        name: container.name.clone(),
        privileged: container.privileged,
        readonly_root_filesystem: container.readonly_root_filesystem,
        repository_credentials: container.repository_credentials.clone(),
        resource_requirements: container.resource_requirements.clone(),
        secrets: container.secrets.clone(),
        ulimits: container.ulimits.clone(),
        user: container.user.clone(),
        start_timeout: container.start_timeout,
        stop_timeout: container.stop_timeout,
        // What a container that has RUN answered with, read off the attempt that ran it; a
        // container no attempt ran reports none of it.
        exit_code: ran.and_then(|attempt| attempt.exit_code),
        reason: ran.and_then(|attempt| attempt.status_reason.clone()),
        log_stream_name: ran.and_then(|attempt| attempt.log_stream_name.clone()),
        network_interfaces: ran.map(|attempt| attempt.network_interfaces.clone()),
    };
    materialize_list(&mut described.command);
    materialize_list(&mut described.depends_on);
    materialize_list(&mut described.environment);
    materialize_list(&mut described.mount_points);
    materialize_list(&mut described.resource_requirements);
    materialize_list(&mut described.secrets);
    materialize_list(&mut described.ulimits);
    materialize_list(&mut described.network_interfaces);
    materialize_nested_container_collections(
        described.log_configuration.as_mut(),
        described.linux_parameters.as_mut(),
    );
    described
}

/// The container of an Amazon ECS task body whose RUN is the job's, as a [`ContainerDetail`] —
/// and `None` for a body that declares no essential container at all.
///
/// A job runs the work the body of its definition declares, whichever body the registration
/// stored, so a job whose body is an Amazon ECS task runs the program that task's containers
/// declare exactly as a `containerProperties` job runs its container's. WHICH container's
/// program decides the job is the task's own rule (see this module's header): the essential
/// container's stop ends the task, a container that states nothing is essential ("if this
/// parameter is omitted, a container is assumed to be essential" — the same reading
/// [`task_has_essential_container`] makes), and the FIRST such container is the one whose stop
/// the task ends on.
///
/// Only the members the RUN reads are carried over, because this is the container the program
/// is performed from and not a document anybody reads back: the task's own detail is what
/// `DescribeJobs` reports ([`described_ecs_properties`]).
pub(super) fn task_run_container(properties: &EcsProperties) -> Option<ContainerDetail> {
    let (task, container) = task_run_container_position(properties)?;
    let container = properties
        .task_properties
        .get(task)?
        .containers
        .get(container)?;
    Some(ContainerDetail {
        command: container.command.clone(),
        environment: container.environment.clone(),
        image: Some(container.image.clone()),
        resource_requirements: container.resource_requirements.clone(),
        ..ContainerDetail::default()
    })
}

/// WHERE in this body the container above is: the index of its task and of the container inside
/// that task, or `None` for a body declaring no essential container at all.
///
/// The ONE reading of "which container's run is the task's", so the program that is performed
/// ([`task_run_container`]) and the container the detail reports it on
/// ([`described_ecs_properties`]) cannot disagree.
pub(super) fn task_run_container_position(properties: &EcsProperties) -> Option<(usize, usize)> {
    properties
        .task_properties
        .iter()
        .enumerate()
        .find_map(|(task_index, task)| {
            task.containers
                .iter()
                .position(|container| container.essential.unwrap_or(true))
                .map(|container_index| (task_index, container_index))
        })
}

/// Every `resourceRequirements` entry the containers of these Amazon ECS tasks declare.
///
/// One job runs the whole body its definition carries, so what the job reserves is what ALL of
/// its containers ask for together — the same reading [`job_reserved_millivcpus`] makes
/// of a container body's own requirements.
pub fn ecs_task_resource_requirements(properties: &EcsProperties) -> Vec<&ResourceRequirement> {
    properties
        .task_properties
        .iter()
        .flat_map(|task| task.containers.iter())
        .flat_map(|container| container.resource_requirements.iter().flatten())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A task whose one container declares `vcpus` vCPUs, with nothing else stated.
    fn task(vcpus: &str) -> EcsTaskProperties {
        EcsTaskProperties {
            containers: vec![TaskContainerProperties {
                image: "public.ecr.aws/amazonlinux/amazonlinux:2023".to_string(),
                name: Some("main".to_string()),
                resource_requirements: Some(vec![
                    ResourceRequirement {
                        value: vcpus.to_string(),
                        r#type: RESOURCE_TYPE_VCPU.to_string(),
                    },
                    ResourceRequirement {
                        value: "2048".to_string(),
                        r#type: "MEMORY".to_string(),
                    },
                ]),
                ..TaskContainerProperties::default()
            }],
            ..EcsTaskProperties::default()
        }
    }

    /// RULE: the network mode is reported for a job with the Amazon ECS Managed Instances
    /// capability and for no other, and a task that states none reports the documented default.
    #[test]
    fn the_network_mode_follows_the_jobs_platform_capability() {
        /// One row: the job's `platformCapabilities`, the `networkMode` its task stated, and
        /// the one the detail must report.
        struct Row<'a> {
            case: &'a str,
            capabilities: Option<&'a [String]>,
            stated: Option<&'a str>,
            reported: Option<&'a str>,
        }

        let managed = vec![PLATFORM_CAPABILITY_MANAGED_INSTANCES.to_string()];
        let fargate = vec![PLATFORM_CAPABILITY_FARGATE.to_string()];
        let rows: &[Row] = &[
            Row {
                case: "MANAGED_INSTANCES, the task stating none",
                capabilities: Some(managed.as_slice()),
                stated: None,
                reported: Some(MANAGED_INSTANCES_NETWORK_MODE),
            },
            Row {
                case: "MANAGED_INSTANCES, the task stating host",
                capabilities: Some(managed.as_slice()),
                stated: Some("host"),
                reported: Some("host"),
            },
            Row {
                case: "FARGATE",
                capabilities: Some(fargate.as_slice()),
                stated: None,
                reported: None,
            },
            Row {
                case: "no capability at all, which defaults to EC2",
                capabilities: None,
                stated: None,
                reported: None,
            },
        ];

        for row in rows {
            let mut properties = EcsProperties {
                task_properties: vec![task("1")],
            };
            properties.task_properties[0].network_mode = row.stated.map(str::to_string);
            let described = described_ecs_properties(&properties, row.capabilities, None);
            let reported = described
                .task_properties
                .as_ref()
                .and_then(|tasks| tasks.first())
                .and_then(|task| task.network_mode.clone());
            assert_eq!(
                reported.as_deref(),
                row.reported,
                "case {}: expected networkMode {:?}, got {reported:?}",
                row.case,
                row.reported
            );
        }
    }

    /// RULE: the detail mirrors the registered task, with its collections present and empty and
    /// the members of a task that has run left absent.
    #[test]
    fn the_detail_mirrors_the_registered_task() {
        let properties = EcsProperties {
            task_properties: vec![task("2")],
        };
        let described = described_ecs_properties(&properties, None, None);
        let tasks = described.task_properties.unwrap_or_default();
        assert_eq!(
            tasks.len(),
            1,
            "case one task: expected one reported task, got {tasks:?}"
        );
        let containers = tasks[0].containers.clone().unwrap_or_default();
        assert_eq!(
            containers.len(),
            1,
            "case one container: expected one reported container, got {containers:?}"
        );
        let container = &containers[0];
        assert_eq!(
            container.image.as_deref(),
            Some("public.ecr.aws/amazonlinux/amazonlinux:2023"),
            "case the image: expected the registered image, got {container:?}"
        );
        for (member, materialised) in [
            ("command", container.command.is_some()),
            ("environment", container.environment.is_some()),
            ("mountPoints", container.mount_points.is_some()),
            (
                "resourceRequirements",
                container.resource_requirements.is_some(),
            ),
            ("networkInterfaces", container.network_interfaces.is_some()),
            ("volumes", tasks[0].volumes.is_some()),
        ] {
            assert!(
                materialised,
                "case {member}: expected a present list on {container:?}"
            );
        }
        for (member, absent) in [
            ("taskArn", tasks[0].task_arn.is_none()),
            (
                "containerInstanceArn",
                tasks[0].container_instance_arn.is_none(),
            ),
            ("exitCode", container.exit_code.is_none()),
            ("logStreamName", container.log_stream_name.is_none()),
        ] {
            assert!(
                absent,
                "case {member}: a job nothing has placed reports none, got {tasks:?}"
            );
        }
    }

    /// RULE: what the task's containers ask for is what the job reserves — every container of
    /// every task the body carries, read exactly as written.
    #[test]
    fn the_reservation_is_every_containers_request() {
        let properties = EcsProperties {
            task_properties: vec![task("1"), task("0.5")],
        };
        let requirements = ecs_task_resource_requirements(&properties);
        let vcpus: Vec<&str> = requirements
            .iter()
            .filter(|requirement| requirement.r#type == RESOURCE_TYPE_VCPU)
            .map(|requirement| requirement.value.as_str())
            .collect();
        assert_eq!(
            vcpus,
            vec!["1", "0.5"],
            "case two tasks: expected every container's VCPU request, got {vcpus:?}"
        );

        // And the job built from such a body reserves their SUM, in thousandths of a vCPU —
        // the same reading a container body's own requirements get, so a job of either body
        // occupies the capacity it asked for. The rows differ along the body the job carries
        // and the fractions its containers state.
        for (case, body, expected) in [
            ("one whole vCPU", vec![task("1")], 1_000),
            ("a quarter of a vCPU", vec![task("0.25")], 250),
            ("two tasks adding up", vec![task("1"), task("0.5")], 1_500),
            (
                // A task whose containers state no reservation holds this service's floor of
                // one whole vCPU, spelled out here rather than imported so a wrong constant
                // cannot make the row pass.
                "a container stating none",
                vec![task("0")],
                1_000,
            ),
        ] {
            let job = Job {
                ecs_properties: Some(EcsProperties {
                    task_properties: body,
                }),
                ..Job::default()
            };
            let reserved = job_reserved_millivcpus(&job);
            assert_eq!(
                reserved, expected,
                "case {case}: expected {expected} millivCPUs reserved, got {reserved}"
            );
        }
    }
}
