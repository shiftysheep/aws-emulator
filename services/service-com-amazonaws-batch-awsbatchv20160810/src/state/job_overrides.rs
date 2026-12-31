// SPDX-License-Identifier: CC0-1.0

//! What a submit's OVERRIDES add up to over the job definition it names: the container the
//! request's `containerOverrides` leave behind, the parameters its `parameters` leave behind,
//! the Kubernetes pod its `eksPropertiesOverride` leaves behind, and the Amazon ECS task its
//! `ecsPropertiesOverride` leaves behind.
//!
//! One rule for all four, the one AWS Batch documents for every override member of
//! `SubmitJob`: the override REPLACES the member it states and leaves every member it does not
//! state as the definition registered it, and the collections keyed by a name — environment
//! variables, resource requirements, the pod's and the task's containers — are merged
//! entry-wise by that key rather than replaced wholesale. The merged result is what the job is
//! created with, so what `DescribeJobs` reports for it is the properties the job actually runs,
//! while the registered revision `DescribeJobDefinitions` reports is left exactly as it was.

use super::*;

use crate::ops::types::{EcsPropertiesOverride, TaskContainerOverrides, TaskContainerProperties};

/// The container a job actually gets: the definition's `containerProperties` with
/// the submit request's `containerOverrides` applied over it.
///
/// `command`, `vcpus`, `memory` and `instanceType` are replaced by the override
/// when it carries one; `environment` and `resourceRequirements` are merged
/// entry-wise (an override entry replaces the definition's entry of the same
/// name/type and is otherwise added), which is what AWS Batch documents for them.
pub fn effective_container(
    properties: Option<&ContainerProperties>,
    overrides: Option<&ContainerOverrides>,
) -> Option<ContainerDetail> {
    let properties = properties?;
    let mut detail = ContainerDetail {
        image: properties.image.clone(),
        vcpus: properties.vcpus,
        memory: properties.memory,
        command: properties.command.clone(),
        job_role_arn: properties.job_role_arn.clone(),
        execution_role_arn: properties.execution_role_arn.clone(),
        volumes: properties.volumes.clone(),
        environment: properties.environment.clone(),
        mount_points: properties.mount_points.clone(),
        readonly_root_filesystem: properties.readonly_root_filesystem,
        ulimits: properties.ulimits.clone(),
        privileged: properties.privileged,
        user: properties.user.clone(),
        instance_type: properties.instance_type.clone(),
        resource_requirements: properties.resource_requirements.clone(),
        linux_parameters: properties.linux_parameters.clone(),
        log_configuration: properties.log_configuration.clone(),
        secrets: properties.secrets.clone(),
        network_configuration: properties.network_configuration.clone(),
        fargate_platform_configuration: properties.fargate_platform_configuration.clone(),
        ephemeral_storage: properties.ephemeral_storage.clone(),
        runtime_platform: properties.runtime_platform.clone(),
        repository_credentials: properties.repository_credentials.clone(),
        enable_execute_command: properties.enable_execute_command,
        ..ContainerDetail::default()
    };
    if let Some(overrides) = overrides {
        if let Some(command) = overrides.command.as_ref().filter(|it| !it.is_empty()) {
            detail.command = Some(command.clone());
        }
        if let Some(vcpus) = overrides.vcpus {
            detail.vcpus = Some(vcpus);
        }
        if let Some(memory) = overrides.memory {
            detail.memory = Some(memory);
        }
        if let Some(instance_type) = overrides.instance_type.as_ref() {
            detail.instance_type = Some(instance_type.clone());
        }
        if let Some(environment) = overrides.environment.as_deref() {
            detail.environment = Some(merged_environment(
                detail.environment.as_deref(),
                environment,
            ));
        }
        if let Some(requirements) = overrides.resource_requirements.as_deref() {
            detail.resource_requirements = Some(merged_requirements(
                detail.resource_requirements.as_deref(),
                requirements,
            ));
        }
    }
    Some(detail)
}

/// `base` with every `overrides` entry replacing the entry of the same name, or
/// appended when there is none.
fn merged_environment(base: Option<&[KeyValuePair]>, overrides: &[KeyValuePair]) -> Vec<KeyValuePair> {
    let mut merged = base.unwrap_or_default().to_vec();
    for pair in overrides {
        match merged.iter_mut().find(|entry| entry.name == pair.name) {
            Some(entry) => entry.value = pair.value.clone(),
            None => merged.push(pair.clone()),
        }
    }
    merged
}

/// `base` with every `overrides` requirement replacing the requirement of the
/// same type, or appended when there is none.
fn merged_requirements(
    base: Option<&[ResourceRequirement]>,
    overrides: &[ResourceRequirement],
) -> Vec<ResourceRequirement> {
    let mut merged = base.unwrap_or_default().to_vec();
    for requirement in overrides {
        match merged
            .iter_mut()
            .find(|entry| entry.r#type == requirement.r#type)
        {
            Some(entry) => entry.value = requirement.value.clone(),
            None => merged.push(requirement.clone()),
        }
    }
    merged
}

/// The job definition's parameter defaults with the submit request's parameters
/// applied over them, as AWS Batch documents for `SubmitJob$parameters`.
pub fn merged_parameters(
    defaults: Option<&HashMap<String, String>>,
    overrides: Option<&HashMap<String, String>>,
) -> Option<HashMap<String, String>> {
    if defaults.is_none() && overrides.is_none() {
        return None;
    }
    let mut merged = defaults.cloned().unwrap_or_default();
    if let Some(overrides) = overrides {
        for (key, value) in overrides {
            merged.insert(key.clone(), value.clone());
        }
    }
    Some(merged)
}

/// The Kubernetes pod a job actually runs as: the definition's `eksProperties` with the submit
/// request's `eksPropertiesOverride` applied over it.
///
/// `EksContainerOverride` is "any Kubernetes overrides to a job definition that's used in a
/// SubmitJob API operation", and its `name` is "a pointer to the container that you want to
/// override. The name must match a unique container name that you wish to override" — so the
/// pod's container lists are merged BY NAME rather than replaced, and each member the override
/// states (`image`, `command`, `args`, `resources`) replaces that container's while the ones it
/// leaves out stay as the definition registered them. `env` is the one list of a container that
/// is itself merged by name ("you can add new environment variables, which are added to the
/// container at launch. Or, you can override the existing environment variables from the Docker
/// image or the job definition"), the same entry-wise reading [`merged_environment`] makes for a
/// container job. The pod's `metadata` is replaced where the override states one.
///
/// A submit that states no override runs the definition's pod as registered, and an override on
/// a definition that declares no pod has nothing to apply to.
pub fn effective_eks_properties(
    properties: Option<&EksProperties>,
    overrides: Option<&EksPropertiesOverride>,
) -> Option<EksProperties> {
    let mut properties = properties?.clone();
    let Some(overrides) = overrides.and_then(|overrides| overrides.pod_properties.as_ref()) else {
        return Some(properties);
    };
    let pod = properties
        .pod_properties
        .get_or_insert_with(EksPodProperties::default);
    if let Some(containers) = overrides.containers.as_deref() {
        pod.containers = Some(merged_eks_containers(pod.containers.as_deref(), containers));
    }
    if let Some(containers) = overrides.init_containers.as_deref() {
        pod.init_containers = Some(merged_eks_containers(
            pod.init_containers.as_deref(),
            containers,
        ));
    }
    if let Some(metadata) = overrides.metadata.as_ref() {
        pod.metadata = Some(merged_eks_metadata(pod.metadata.as_ref(), metadata));
    }
    Some(properties)
}

/// The pod's metadata with the override's over it: the LABELS are merged by key — an override
/// label replaces the definition's label of the same key and is otherwise added, which is the
/// entry-wise reading every keyed collection a submit overrides gets — so a submit that states
/// one label leaves the definition's others on the pod.
fn merged_eks_metadata(base: Option<&EksMetadata>, overrides: &EksMetadata) -> EksMetadata {
    let mut merged = base.cloned().unwrap_or_default();
    if let Some(labels) = overrides.labels.as_ref() {
        let into = merged.labels.get_or_insert_with(HashMap::default);
        for (key, value) in labels {
            into.insert(key.clone(), value.clone());
        }
    }
    if let Some(annotations) = overrides.annotations.as_ref() {
        let into = merged.annotations.get_or_insert_with(HashMap::default);
        for (key, value) in annotations {
            into.insert(key.clone(), value.clone());
        }
    }
    if let Some(namespace) = overrides.namespace.as_ref() {
        merged.namespace = Some(namespace.clone());
    }
    merged
}

/// The container AWS Batch names the one container of a pod whose definition names none: "if the
/// name isn't specified, the default name `Default` is used" (`EksContainer$name`).
///
/// It is what makes an override that states no `name` point at the pod's own single container,
/// which is how a definition and an override that both leave the name out meet.
const DEFAULT_EKS_CONTAINER_NAME: &str = "Default";

/// `base` with every `overrides` entry applied to the container of the same name, or appended as
/// a container of its own when the pod declares none by that name.
fn merged_eks_containers(
    base: Option<&[EksContainer]>,
    overrides: &[EksContainerOverride],
) -> Vec<EksContainer> {
    let mut merged = base.unwrap_or_default().to_vec();
    for container in overrides {
        let name = container
            .name
            .as_deref()
            .unwrap_or(DEFAULT_EKS_CONTAINER_NAME);
        match merged.iter_mut().find(|entry| {
            entry.name.as_deref().unwrap_or(DEFAULT_EKS_CONTAINER_NAME) == name
        }) {
            Some(entry) => apply_eks_container_override(entry, container),
            None => {
                let mut entry = EksContainer {
                    name: container.name.clone(),
                    ..EksContainer::default()
                };
                apply_eks_container_override(&mut entry, container);
                merged.push(entry);
            }
        }
    }
    merged
}

/// Apply ONE container override to the container it points at: each member it states replaces
/// that container's, its environment variables are merged entry-wise by name, and a member it
/// leaves out keeps what the definition registered.
fn apply_eks_container_override(container: &mut EksContainer, overrides: &EksContainerOverride) {
    if let Some(image) = overrides.image.as_ref() {
        container.image = image.clone();
    }
    if let Some(command) = overrides.command.as_ref() {
        container.command = Some(command.clone());
    }
    if let Some(args) = overrides.args.as_ref() {
        container.args = Some(args.clone());
    }
    if let Some(resources) = overrides.resources.as_ref() {
        container.resources = Some(resources.clone());
    }
    if let Some(env) = overrides.env.as_deref() {
        container.env = Some(merged_eks_environment(container.env.as_deref(), env));
    }
}

/// `base` with every `overrides` variable replacing the variable of the same name, or appended
/// when the container declares none by that name.
fn merged_eks_environment(
    base: Option<&[EksContainerEnvironmentVariable]>,
    overrides: &[EksContainerEnvironmentVariable],
) -> Vec<EksContainerEnvironmentVariable> {
    let mut merged = base.unwrap_or_default().to_vec();
    for variable in overrides {
        match merged.iter_mut().find(|entry| entry.name == variable.name) {
            Some(entry) => entry.value = variable.value.clone(),
            None => merged.push(variable.clone()),
        }
    }
    merged
}

/// The Amazon ECS task a job actually runs as: the definition's `ecsProperties` with the submit
/// request's `ecsPropertiesOverride` applied over it.
///
/// The same one rule as every other override member of `SubmitJob` (this module's header), read
/// through the shapes the task body is made of:
///
/// * `EcsPropertiesOverride$taskProperties` is a plain list beside the definition's own, and
///   `TaskPropertiesOverride` carries nothing that identifies a task, so the override at a
///   position applies to the task the definition registered at that position. An entry past the
///   last task the definition declares points at no task and so has nothing to override.
/// * `TaskContainerOverrides$name` is "a pointer to the container that you want to override. The
///   container's name provides a unique identifier for the container being used", so the
///   containers of that task are merged BY NAME, and an override naming a container the task
///   does not declare points at none either.
/// * Each member the container override states replaces that container's — `command` — while
///   `environment` and `resourceRequirements` are merged entry-wise by name and by type, the
///   same reading [`merged_environment`] and [`merged_requirements`] make for a container job,
///   and every member it leaves out stays as the definition registered it.
///
/// The merge binds to the JOB alone: the registered revision is untouched, so a submit's
/// override is reported by `DescribeJobs` for that job and never by `DescribeJobDefinitions`.
/// A submit that states no override runs the definition's task as registered, and an override on
/// a definition that declares no Amazon ECS task has nothing to apply to.
pub fn effective_ecs_properties(
    properties: Option<&EcsProperties>,
    overrides: Option<&EcsPropertiesOverride>,
) -> Option<EcsProperties> {
    let mut properties = properties?.clone();
    let Some(tasks) = overrides.and_then(|overrides| overrides.task_properties.as_deref()) else {
        return Some(properties);
    };
    for (position, task) in tasks.iter().enumerate() {
        let Some(registered) = properties.task_properties.get_mut(position) else {
            continue;
        };
        for container in task.containers.iter().flatten() {
            let Some(registered) = registered
                .containers
                .iter_mut()
                .find(|entry| entry.name == container.name)
            else {
                continue;
            };
            apply_task_container_override(registered, container);
        }
    }
    Some(properties)
}

/// Apply ONE container override to the container of the task it points at: the `command` it
/// states replaces that container's, its environment variables and resource requirements are
/// merged entry-wise, and a member it leaves out keeps what the definition registered.
fn apply_task_container_override(
    container: &mut TaskContainerProperties,
    overrides: &TaskContainerOverrides,
) {
    if let Some(command) = overrides.command.as_ref() {
        container.command = Some(command.clone());
    }
    if let Some(environment) = overrides.environment.as_deref() {
        container.environment = Some(merged_environment(
            container.environment.as_deref(),
            environment,
        ));
    }
    if let Some(requirements) = overrides.resource_requirements.as_deref() {
        container.resource_requirements = Some(merged_requirements(
            container.resource_requirements.as_deref(),
            requirements,
        ));
    }
}

/// `EksPropertiesDetail` for the pod a job runs as: "the details for the Kubernetes resources of
/// a job", which `DescribeJobs` reports for a job of an Amazon EKS job definition.
///
/// The members of the detail shapes that the properties do not carry at all — a container's
/// `exitCode` and `reason`, the pod's `podName` and `nodeName` — belong to a pod that has RUN,
/// so they stay absent for a job nothing has placed rather than being invented here.
pub fn described_eks_properties(properties: &EksProperties) -> EksPropertiesDetail {
    EksPropertiesDetail {
        pod_properties: properties.pod_properties.as_ref().map(|pod| {
            EksPodPropertiesDetail {
                service_account_name: pod.service_account_name.clone(),
                host_network: pod.host_network,
                dns_policy: pod.dns_policy.clone(),
                image_pull_secrets: pod.image_pull_secrets.clone(),
                containers: Some(described_eks_containers(pod.containers.as_deref())),
                init_containers: Some(described_eks_containers(pod.init_containers.as_deref())),
                volumes: Some(pod.volumes.clone().unwrap_or_default()),
                pod_name: None,
                node_name: None,
                metadata: pod.metadata.clone(),
                share_process_namespace: pod.share_process_namespace,
                security_context: pod.security_context.clone(),
            }
        }),
    }
}

/// The containers of a described pod, each as the detail shape reports it.
fn described_eks_containers(containers: Option<&[EksContainer]>) -> Vec<EksContainerDetail> {
    containers
        .unwrap_or_default()
        .iter()
        .map(|container| EksContainerDetail {
            name: Some(
                container
                    .name
                    .clone()
                    .unwrap_or_else(|| DEFAULT_EKS_CONTAINER_NAME.to_string()),
            ),
            image: Some(container.image.clone()),
            image_pull_policy: container.image_pull_policy.clone(),
            command: container.command.clone(),
            args: container.args.clone(),
            env: container.env.clone(),
            resources: container.resources.clone(),
            // The outcome members of a container that has RUN; a described job reports none
            // until its pod has.
            exit_code: None,
            reason: None,
            volume_mounts: container.volume_mounts.clone(),
            security_context: container.security_context.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::ops::types::{EksPodPropertiesOverride, TaskPropertiesOverride};

    use super::*;

    /// The Amazon ECS task a job definition registers: `tasks` tasks, each of one container
    /// named for its position, carrying a command and a vCPU reservation.
    fn registered_task(tasks: usize) -> EcsProperties {
        EcsProperties {
            task_properties: (0..tasks)
                .map(|position| EcsTaskProperties {
                    containers: vec![TaskContainerProperties {
                        name: Some(format!("container-{position}")),
                        image: "public.ecr.aws/amazonlinux/amazonlinux:2023".to_string(),
                        command: Some(vec!["echo".to_string(), "registered".to_string()]),
                        resource_requirements: Some(vec![ResourceRequirement {
                            value: "1".to_string(),
                            r#type: RESOURCE_TYPE_VCPU.to_string(),
                        }]),
                        ..TaskContainerProperties::default()
                    }],
                    ..EcsTaskProperties::default()
                })
                .collect(),
        }
    }

    /// The command of the container at `container` of the task at `task`.
    fn task_command(properties: &EcsProperties, task: usize, container: usize) -> Vec<String> {
        properties.task_properties[task].containers[container]
            .command
            .clone()
            .unwrap_or_default()
    }

    /// RULE: a submit's `ecsPropertiesOverride` applies the override at a POSITION to the task
    /// the definition registered at that position and, inside it, to the container of the same
    /// NAME; an entry pointing at a task or a container the definition does not declare applies
    /// to nothing, and the definition's own task is left untouched by the merge.
    #[test]
    fn a_task_override_points_by_position_and_by_name() {
        let overridden = vec!["echo".to_string(), "override".to_string()];
        /// One row: which task position the override carries an entry for, the container name it
        /// points at, and the task position whose command the merge must have replaced.
        struct Row<'a> {
            case: &'a str,
            tasks: usize,
            entries: Vec<(usize, &'a str)>,
            replaced: Option<usize>,
        }

        let rows: Vec<Row> = vec![
            Row {
                case: "the first task's own container",
                tasks: 1,
                entries: vec![(0, "container-0")],
                replaced: Some(0),
            },
            Row {
                case: "the SECOND task's container, by position",
                tasks: 2,
                entries: vec![(1, "container-1")],
                replaced: Some(1),
            },
            Row {
                case: "a container of another task's name",
                tasks: 2,
                entries: vec![(0, "container-1")],
                replaced: None,
            },
            Row {
                case: "a container no task declares",
                tasks: 2,
                entries: vec![(0, "absent")],
                replaced: None,
            },
            Row {
                case: "a task position the definition does not declare",
                tasks: 1,
                entries: vec![(1, "container-0")],
                replaced: None,
            },
        ];

        for row in rows {
            let registered = registered_task(row.tasks);
            let mut task_properties = vec![TaskPropertiesOverride::default(); row.tasks.max(2)];
            for (position, name) in &row.entries {
                task_properties[*position] = TaskPropertiesOverride {
                    containers: Some(vec![TaskContainerOverrides {
                        name: Some((*name).to_string()),
                        command: Some(overridden.clone()),
                        ..TaskContainerOverrides::default()
                    }]),
                };
            }
            let merged = effective_ecs_properties(
                Some(&registered),
                Some(&EcsPropertiesOverride {
                    task_properties: Some(task_properties),
                }),
            )
            .expect("a definition that declares an Amazon ECS task");

            for position in 0..row.tasks {
                let built = task_command(&merged, position, 0);
                let expected = if row.replaced == Some(position) {
                    overridden.clone()
                } else {
                    task_command(&registered, position, 0)
                };
                assert_eq!(
                    built, expected,
                    "case {}: expected task {position} to report {expected:?}, got {built:?}",
                    row.case
                );
            }
            // The registered revision is never the thing that changes.
            assert_eq!(
                task_command(&registered, 0, 0),
                vec!["echo".to_string(), "registered".to_string()],
                "case {}: expected the registered task untouched, got {registered:?}",
                row.case
            );
        }
    }

    /// RULE: each member a container override states replaces that container's, its environment
    /// variables and resource requirements are merged entry-wise by name and by type, and a
    /// submit that states no override runs the task exactly as registered.
    #[test]
    fn a_container_override_replaces_only_what_it_states() {
        let merged = effective_ecs_properties(
            Some(&registered_task(1)),
            Some(&EcsPropertiesOverride {
                task_properties: Some(vec![TaskPropertiesOverride {
                    containers: Some(vec![TaskContainerOverrides {
                        name: Some("container-0".to_string()),
                        environment: Some(vec![KeyValuePair {
                            name: Some("ADDED".to_string()),
                            value: Some("override".to_string()),
                        }]),
                        resource_requirements: Some(vec![ResourceRequirement {
                            value: "2".to_string(),
                            r#type: RESOURCE_TYPE_VCPU.to_string(),
                        }]),
                        ..TaskContainerOverrides::default()
                    }]),
                }]),
            }),
        )
        .expect("a definition that declares an Amazon ECS task");
        let container = merged.task_properties[0].containers[0].clone();
        assert_eq!(
            container.command,
            Some(vec!["echo".to_string(), "registered".to_string()]),
            "case a member the override leaves out: expected the registered command, got \
             {container:?}"
        );
        assert_eq!(
            container
                .environment
                .as_deref()
                .map(<[KeyValuePair]>::len),
            Some(1),
            "case a variable the definition does not carry: expected it added, got {container:?}"
        );
        let requirements = container.resource_requirements.clone().unwrap_or_default();
        assert_eq!(
            requirements.len(),
            1,
            "case a requirement of the same type: expected it replaced, got {requirements:?}"
        );
        assert_eq!(
            requirements[0].value, "2",
            "case a requirement of the same type: expected the override's value, got \
             {requirements:?}"
        );

        let registered = registered_task(1);
        let unchanged = effective_ecs_properties(Some(&registered), None)
            .expect("a definition that declares an Amazon ECS task");
        assert_eq!(
            task_command(&unchanged, 0, 0),
            task_command(&registered, 0, 0),
            "case no override at all: expected the task as registered, got {unchanged:?}"
        );
        assert!(
            effective_ecs_properties(
                None,
                Some(&EcsPropertiesOverride {
                    task_properties: Some(Vec::new()),
                })
            )
            .is_none(),
            "case a definition that declares no Amazon ECS task: expected nothing to apply to"
        );
    }

    /// The pod a job definition registers: one container by name, with an image, a command and
    /// one environment variable.
    fn registered_pod(name: Option<&str>) -> EksProperties {
        EksProperties {
            pod_properties: Some(EksPodProperties {
                containers: Some(vec![EksContainer {
                    name: name.map(str::to_string),
                    image: "public.ecr.aws/amazonlinux/amazonlinux:2".to_string(),
                    command: Some(vec!["sleep".to_string(), "60".to_string()]),
                    env: Some(vec![EksContainerEnvironmentVariable {
                        name: "REGISTERED".to_string(),
                        value: Some("definition".to_string()),
                    }]),
                    ..EksContainer::default()
                }]),
                service_account_name: Some("batch".to_string()),
                ..EksPodProperties::default()
            }),
        }
    }

    /// One container override, as a submit carries it.
    fn container_override(name: Option<&str>) -> EksContainerOverride {
        EksContainerOverride {
            name: name.map(str::to_string),
            image: Some("public.ecr.aws/amazonlinux/amazonlinux:2023".to_string()),
            command: Some(vec!["echo".to_string(), "overridden".to_string()]),
            env: Some(vec![EksContainerEnvironmentVariable {
                name: "SUBMITTED".to_string(),
                value: Some("override".to_string()),
            }]),
            ..EksContainerOverride::default()
        }
    }

    /// The pod's one container, out of merged properties.
    fn only_container(properties: &EksProperties) -> EksContainer {
        let containers = properties
            .pod_properties
            .as_ref()
            .and_then(|pod| pod.containers.as_deref())
            .unwrap_or_default();
        assert_eq!(
            containers.len(),
            1,
            "expected the merge to leave one container, got {containers:?}"
        );
        containers[0].clone()
    }

    /// RULE: a submit's `eksPropertiesOverride` replaces each member of the pod container it
    /// points at and leaves every member it does not state as the definition registered it, and
    /// a container override points at the container of the same name — the pod's single
    /// `Default` container when neither side names one.
    #[test]
    fn an_override_replaces_only_what_it_states() {
        // (case, the container the definition registered, the container the override names)
        let rows: &[(&str, Option<&str>, Option<&str>)] = &[
            ("both name the container", Some("main"), Some("main")),
            ("neither names it", None, None),
            ("only the definition names it", Some("Default"), None),
            ("only the override names it", None, Some("Default")),
        ];

        for (case, registered, overridden) in rows {
            let merged = effective_eks_properties(
                Some(&registered_pod(*registered)),
                Some(&EksPropertiesOverride {
                    pod_properties: Some(EksPodPropertiesOverride {
                        containers: Some(vec![container_override(*overridden)]),
                        ..EksPodPropertiesOverride::default()
                    }),
                }),
            )
            .expect("a definition that declares a pod");
            let container = only_container(&merged);
            assert_eq!(
                container.image, "public.ecr.aws/amazonlinux/amazonlinux:2023",
                "case {case}: expected the overridden image, got {:?}",
                container.image
            );
            assert_eq!(
                container.command.as_deref(),
                Some(["echo".to_string(), "overridden".to_string()].as_slice()),
                "case {case}: expected the overridden command, got {:?}",
                container.command
            );
            let env = container.env.clone().unwrap_or_default();
            assert_eq!(
                env.len(),
                2,
                "case {case}: expected the definition's variable beside the override's, got \
                 {env:?}"
            );
            assert_eq!(
                merged
                    .pod_properties
                    .as_ref()
                    .and_then(|pod| pod.service_account_name.as_deref()),
                Some("batch"),
                "case {case}: expected the registered serviceAccountName to stand, got {merged:?}"
            );
        }
    }

    /// RULE: an override that names a container the pod does not declare adds it, an override
    /// variable of the same name replaces the definition's value, and a submit that states no
    /// override runs the pod exactly as registered.
    #[test]
    fn an_override_adds_what_the_pod_does_not_declare() {
        let added = effective_eks_properties(
            Some(&registered_pod(Some("main"))),
            Some(&EksPropertiesOverride {
                pod_properties: Some(EksPodPropertiesOverride {
                    containers: Some(vec![container_override(Some("sidecar"))]),
                    ..EksPodPropertiesOverride::default()
                }),
            }),
        )
        .expect("a definition that declares a pod");
        let containers = added
            .pod_properties
            .as_ref()
            .and_then(|pod| pod.containers.as_deref())
            .unwrap_or_default();
        assert_eq!(
            containers.len(),
            2,
            "case a container the pod does not declare: expected it appended, got {containers:?}"
        );

        let replaced = effective_eks_properties(
            Some(&registered_pod(Some("main"))),
            Some(&EksPropertiesOverride {
                pod_properties: Some(EksPodPropertiesOverride {
                    containers: Some(vec![EksContainerOverride {
                        name: Some("main".to_string()),
                        env: Some(vec![EksContainerEnvironmentVariable {
                            name: "REGISTERED".to_string(),
                            value: Some("override".to_string()),
                        }]),
                        ..EksContainerOverride::default()
                    }]),
                    ..EksPodPropertiesOverride::default()
                }),
            }),
        )
        .expect("a definition that declares a pod");
        let container = only_container(&replaced);
        let env = container.env.clone().unwrap_or_default();
        assert_eq!(
            env.len(),
            1,
            "case a variable of the same name: expected it replaced, got {env:?}"
        );
        assert_eq!(
            env[0].value.as_deref(),
            Some("override"),
            "case a variable of the same name: expected the override's value, got {:?}",
            env[0].value
        );
        assert_eq!(
            container.image, "public.ecr.aws/amazonlinux/amazonlinux:2",
            "case a variable of the same name: expected the registered image to stand, got {:?}",
            container.image
        );

        let registered = registered_pod(Some("main"));
        let unchanged = effective_eks_properties(Some(&registered), None)
            .expect("a definition that declares a pod");
        assert_eq!(
            only_container(&unchanged).image,
            only_container(&registered).image,
            "case no override at all: expected the pod as registered, got {unchanged:?}"
        );
        assert!(
            effective_eks_properties(
                None,
                Some(&EksPropertiesOverride {
                    pod_properties: Some(EksPodPropertiesOverride::default()),
                })
            )
            .is_none(),
            "case a definition that declares no pod: expected nothing to apply to"
        );
    }

    /// RULE: a described job reports the merged pod as the detail shapes carry it, with the
    /// collections a read materialises present and empty and the outcome members of a pod that
    /// has not run absent.
    #[test]
    fn the_described_pod_is_the_merged_one() {
        let merged = effective_eks_properties(
            Some(&registered_pod(Some("main"))),
            Some(&EksPropertiesOverride {
                pod_properties: Some(EksPodPropertiesOverride {
                    containers: Some(vec![container_override(Some("main"))]),
                    ..EksPodPropertiesOverride::default()
                }),
            }),
        )
        .expect("a definition that declares a pod");
        let described = described_eks_properties(&merged);
        let pod = described.pod_properties.expect("the described pod");
        let containers = pod.containers.clone().unwrap_or_default();
        assert_eq!(
            containers.len(),
            1,
            "case the merged pod: expected one described container, got {containers:?}"
        );
        assert_eq!(
            containers[0].image.as_deref(),
            Some("public.ecr.aws/amazonlinux/amazonlinux:2023"),
            "case the merged pod: expected the overridden image, got {:?}",
            containers[0].image
        );
        assert_eq!(
            containers[0].name.as_deref(),
            Some("main"),
            "case the merged pod: expected the container's name, got {:?}",
            containers[0].name
        );
        assert!(
            containers[0].exit_code.is_none() && containers[0].reason.is_none(),
            "case a pod that has not run: expected no outcome members, got {:?}",
            containers[0]
        );
        assert!(
            pod.init_containers.as_deref().is_some_and(<[_]>::is_empty),
            "case a pod with no init containers: expected an empty list, got {:?}",
            pod.init_containers
        );
        assert!(
            pod.pod_name.is_none() && pod.node_name.is_none(),
            "case a pod nothing has placed: expected no pod or node name, got {pod:?}"
        );
    }
}
