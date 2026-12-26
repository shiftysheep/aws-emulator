// SPDX-License-Identifier: CC0-1.0

//! How a registered job-definition revision is PROJECTED on a read, and the platform
//! default the register applies to it before it is stored.
//!
//! AWS Batch does not describe a job definition as the sparse document the register was
//! sent: it materialises the record's collections, so a member nothing was supplied for
//! comes back as an EMPTY map or list rather than as a missing member — the same way the
//! tag plane materialises `tags` ([`super::materialized_tags`]). A client that reads a
//! revision back to diff it against desired state therefore never sees a collection move
//! between `[]` and absent, and one that indexes a collection needs no null guard.
//!
//! The projection lives here, once, because every reader of a stored revision owes the
//! same document: the maps the definition itself carries (`parameters`, `tags`), every
//! list member of each `ContainerProperties` object it carries — its own lists and those of
//! the structures it nests — and every list of the Amazon EKS pod document it carries (the
//! pod's own lists and each of its containers'), wherever it carries them. The rule it
//! applies is the one the read projection beside it states for every document this service
//! describes, and it materialises each list through that module's helper.
//! Nothing is invented by it — an empty collection says exactly what the sparse member
//! said — and nothing is written: it projects a CLONE of the stored record.
//!
//! The members a `ContainerProperties` object is reported with WHATEVER the record holds —
//! its interface-configuration list and the two deprecated resource reservations — need no
//! projection step at all: they are written by that structure's own serializer
//! (`crate::ops::types::container_properties_wire`), on every read of every definition.
//!
//! Beside it is the one default the register applies, which is a WRITE: the Fargate
//! platform version the definition's containers will actually run on, stored at
//! registration so every later read reports it.

use super::*;

use crate::ops::types::{FargatePlatformConfiguration, LinuxParameters, LogConfiguration};

/// The Fargate platform version a container that names none runs on.
///
/// Both members that carry one say the same thing — "If one isn't specified, the `LATEST`
/// platform version is used by default" (`FargatePlatformConfiguration$platformVersion`
/// and `EcsTaskProperties$platformVersion`) — so the value is the model's, not a choice
/// made here.
pub const DEFAULT_FARGATE_PLATFORM_VERSION: &str = "LATEST";

/// Apply the documented Fargate platform-version default to every container-properties
/// object a job definition that runs on Fargate carries.
///
/// Called where the revision is WRITTEN, because the default is applied at registration:
/// the version decides how the job will really run, so the stored record carries it and
/// every read of the revision — and every job submitted against it — reports the same
/// one. A request that states a version keeps it.
///
/// `nodeProperties` is not walked: a multi-node definition cannot run on Fargate
/// ("If the job is run on Fargate resources, then `multinode` isn't supported"), so a
/// definition reaching here with the Fargate capability carries none.
pub fn apply_fargate_platform_defaults(
    container_properties: Option<&mut ContainerProperties>,
    ecs_properties: Option<&mut EcsProperties>,
) {
    if let Some(container) = container_properties {
        let stated = container
            .fargate_platform_configuration
            .take()
            .unwrap_or_default();
        container.fargate_platform_configuration = Some(FargatePlatformConfiguration {
            platform_version: Some(
                stated
                    .platform_version
                    .unwrap_or_else(|| DEFAULT_FARGATE_PLATFORM_VERSION.to_string()),
            ),
        });
    }
    if let Some(ecs) = ecs_properties {
        for task in &mut ecs.task_properties {
            if task.platform_version.is_none() {
                task.platform_version = Some(DEFAULT_FARGATE_PLATFORM_VERSION.to_string());
            }
        }
    }
}

/// The `JobDefinition` a reader reports for the stored revision `definition`: the record
/// itself, with its collections materialised.
///
/// The definition's own maps (`parameters`, `tags`) come back present and empty where the
/// register supplied neither, and so does every collection of each `ContainerProperties`
/// object the revision carries — the top-level `containerProperties` and the `container`
/// of each `nodeProperties.nodeRangeProperties` entry, which is the same shape and so owes
/// the same document. The Amazon EKS pod a revision carries is materialised the same way,
/// in both places it can sit: the top-level `eksProperties` and a node range's.
///
/// Members that are not collections are untouched: a scalar nothing was supplied for stays
/// absent, because an absent scalar is not an empty one.
pub fn described_job_definition(definition: &JobDefinition) -> JobDefinition {
    let mut detail = definition.clone();
    detail.parameters = Some(detail.parameters.take().unwrap_or_default());
    detail.tags = materialized_tags(&detail.tags);
    if let Some(container) = detail.container_properties.as_mut() {
        materialize_container_collections(container);
    }
    if let Some(eks) = detail.eks_properties.as_mut() {
        materialize_eks_pod_collections(eks);
    }
    if let Some(node) = detail.node_properties.as_mut() {
        for range in &mut node.node_range_properties {
            if let Some(container) = range.container.as_mut() {
                materialize_container_collections(container);
            }
            if let Some(eks) = range.eks_properties.as_mut() {
                materialize_eks_pod_collections(eks);
            }
        }
    }
    detail
}

/// Materialise every collection the Amazon EKS pod document of a revision carries.
///
/// The pod's own members are the four lists `EksPodProperties` declares
/// (`smithy_query(query = "shape", shape = "EksPodProperties")`): `imagePullSecrets`,
/// `containers`, `initContainers` and `volumes`. Each container of either container list
/// carries three more (`smithy_query(query = "shape", shape = "EksContainer")`): `args`,
/// `env` and `volumeMounts`. A container's fourth list, `command`, is reported only where the
/// definition stated it: what a read-back of a registered pod is recorded to materialise is
/// the pod's own lists and those three.
///
/// A pod the register supplied nothing for stays ABSENT, as every structure a revision does
/// not carry does: only the collections of a pod that is there are materialised.
fn materialize_eks_pod_collections(properties: &mut EksProperties) {
    let Some(pod) = properties.pod_properties.as_mut() else {
        return;
    };
    materialize_list(&mut pod.image_pull_secrets);
    materialize_list(&mut pod.containers);
    materialize_list(&mut pod.init_containers);
    materialize_list(&mut pod.volumes);
    for container in pod
        .containers
        .iter_mut()
        .flatten()
        .chain(pod.init_containers.iter_mut().flatten())
    {
        materialize_list(&mut container.args);
        materialize_list(&mut container.env);
        materialize_list(&mut container.volume_mounts);
    }
}

/// Materialise every collection ONE container-properties object carries.
///
/// Its own members are all seven lists `ContainerProperties` declares
/// (`smithy_query(query = "shape", shape = "ContainerProperties")`): `command`, `volumes`,
/// `environment`, `mountPoints`, `ulimits`, `resourceRequirements` and `secrets`.
///
/// The collections of the structures it NESTS are materialised the same way, because they
/// are part of the same projected container: a log configuration reports its `options` map
/// and its `secretOptions` list, and Linux parameters report their `devices` and `tmpfs`
/// lists (each device its `permissions`, each tmpfs its `mountOptions`). A nested structure
/// nothing was supplied for stays ABSENT — an absent structure is not an empty one, and
/// only the collections of a structure that is there are materialised.
fn materialize_container_collections(container: &mut ContainerProperties) {
    materialize_list(&mut container.command);
    materialize_list(&mut container.volumes);
    materialize_list(&mut container.environment);
    materialize_list(&mut container.mount_points);
    materialize_list(&mut container.ulimits);
    materialize_list(&mut container.resource_requirements);
    materialize_list(&mut container.secrets);
    materialize_nested_container_collections(
        container.log_configuration.as_mut(),
        container.linux_parameters.as_mut(),
    );
}

/// Materialise the collections of the two structures a container NESTS, wherever that
/// container arrived: a log configuration reports its `options` map and its `secretOptions`
/// list, and Linux parameters report their `devices` and `tmpfs` lists (each device its
/// `permissions`, each tmpfs its `mountOptions`).
///
/// Both shapes are shared between the container of a definition and the container of an
/// Amazon ECS task ([`super::described_ecs_properties`]), so the rule is applied once here and
/// read by each of their projections.
pub(super) fn materialize_nested_container_collections(
    log_configuration: Option<&mut LogConfiguration>,
    linux_parameters: Option<&mut LinuxParameters>,
) {
    if let Some(logging) = log_configuration {
        if logging.options.is_none() {
            logging.options = Some(HashMap::new());
        }
        materialize_list(&mut logging.secret_options);
    }
    if let Some(parameters) = linux_parameters {
        materialize_list(&mut parameters.devices);
        materialize_list(&mut parameters.tmpfs);
        for device in parameters.devices.iter_mut().flatten() {
            materialize_list(&mut device.permissions);
        }
        for mount in parameters.tmpfs.iter_mut().flatten() {
            materialize_list(&mut mount.mount_options);
        }
    }
}
