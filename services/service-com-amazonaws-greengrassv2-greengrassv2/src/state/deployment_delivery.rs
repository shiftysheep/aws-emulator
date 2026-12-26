// SPDX-License-Identifier: CC0-1.0

//! How a deployment is DELIVERED to the target it was created for.
//!
//! `CreateDeployment` takes "the ARN of the target IoT thing or thing group"
//! (`CreateDeployment$targetArn`), and the two target forms are carried to their devices
//! by different machinery:
//!
//! * a THING GROUP's deployment is rolled out by an AWS IoT JOB — which is why the
//!   response reports that job's `iotJobId` and `iotJobArn`, "the ID of the IoT job that
//!   applies the deployment to target devices" — and targeting a device with a job IS
//!   creating that device's job execution, so each member of the group gains one, `QUEUED`
//!   ([`queue_group_member_executions`]);
//! * a THING's deployment carries no IoT job at all: it is published as the DESIRED STATE
//!   of that one device's reserved `AWSManagedGreengrassV2Deployment` named shadow, which
//!   is where the Greengrass nucleus reads its next deployment from
//!   ([`publish_to_core_device`]).
//!
//! Both halves write into the plane that OWNS the record: the executions into the shared
//! IoT job-execution store the jobs plane reads, and the shadow into the IoT data plane's
//! shadow store, through that service's own write
//! ([`service_com_amazonaws_iotdataplane_iotmoonrakerservice::state::managed_deployment_shadow`]).
//! Nothing about either is kept beside the deployment here: a device's execution and a
//! device's shadow are read back through the APIs of the planes that hold them.

use ::serde_json::{Map, Value};

use super::DeploymentEntry;

/// The status a published deployment asks the core device to reach — the deployment is to
/// be applied in full, which is what the device reports back as its own state.
pub const DESIRED_STATUS: &str = "COMPLETED";

/// The member each component of the published deployment carries its version under.
const VERSION_MEMBER: &str = "version";

/// The members the published fleet configuration carries.
const DEPLOYMENT_ID_MEMBER: &str = "deploymentId";
const DEPLOYMENT_NAME_MEMBER: &str = "deploymentName";
const COMPONENTS_MEMBER: &str = "components";
const CONFIGURATION_ARN_MEMBER: &str = "configurationArn";

/// The ARN that names the deployment's configuration AS APPLIED to one target: the
/// `configuration:<targetKind>/<targetName>:<revision>` resource of this service, whose
/// revision is the target's own deployment revision — the same number `GetDeployment`
/// reports as `revisionId`, so the configuration a device was handed and the revision the
/// control plane recorded are one.
pub fn configuration_arn(region: &str, target_resource: &str, revision_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("configuration:{target_resource}:{revision_id}"),
    )
}

/// The deployment as the core device is handed it: the identity of the deployment, the
/// components it is to run — each as the one version to run — and the configuration ARN
/// that names this revision of the target's deployment.
///
/// Rendered as the JSON TEXT the shadow member carries (the member is a string, not a
/// nested document), from the deployment record alone, so what a device reads and what
/// `GetDeployment` reports cannot disagree.
pub fn fleet_config(deployment: &DeploymentEntry, configuration_arn: &str) -> String {
    let components = Value::Object(
        deployment
            .components
            .iter()
            .map(|(name, specification)| {
                (
                    name.clone(),
                    Value::Object(Map::from_iter([(
                        VERSION_MEMBER.to_string(),
                        Value::from(specification.component_version.clone()),
                    )])),
                )
            })
            .collect::<Map<String, Value>>(),
    );
    let document = Value::Object(Map::from_iter([
        (
            DEPLOYMENT_ID_MEMBER.to_string(),
            Value::from(deployment.deployment_id.clone()),
        ),
        (
            DEPLOYMENT_NAME_MEMBER.to_string(),
            Value::from(super::effective_deployment_name(deployment)),
        ),
        (COMPONENTS_MEMBER.to_string(), components),
        (
            CONFIGURATION_ARN_MEMBER.to_string(),
            Value::from(configuration_arn),
        ),
    ]));
    document.to_string()
}

/// Publish `deployment` as the next deployment of the core device `thing_name`, in the
/// IoT data plane's shadow store.
///
/// The one delivery a thing-targeted deployment has: with no IoT job to roll it out, a
/// device that is never handed this shadow receives no deployment at all. Answers whether
/// the shadow was written.
pub fn publish_to_core_device<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    thing_name: &str,
    deployment: &DeploymentEntry,
) -> bool {
    let configuration_arn = configuration_arn(
        region,
        &format!("thing/{thing_name}"),
        &deployment.revision_id,
    );
    ::service_com_amazonaws_iotdataplane_iotmoonrakerservice::state::managed_deployment_shadow::
        publish_deployment(
            engine,
            thing_name,
            DESIRED_STATUS,
            &fleet_config(deployment, &configuration_arn),
        )
}

/// The fleet configuration the IoT job of a thing-GROUP deployment hands each device, or
/// `None` when that document is longer than a `JobDocument` may be.
///
/// A group's deployment reaches its devices THROUGH the job, so the job carries the very
/// document a single core device is handed in its managed shadow ([`fleet_config`]): a device
/// reads the same deployment whichever way it reached it.
///
/// "The job document content" is modelled `JobDocument` (`len 0..32768`), and a deployment
/// names as many components as its creator chose, so the rendered configuration is held to
/// that maximum — a job carrying a document no create of the jobs plane could have stored
/// would be a record that plane cannot report. A deployment past it is still recorded and
/// still rolled out; its job simply carries no document, which is the state a job created
/// from a `documentSource` is already in.
pub fn job_document(
    region: &str,
    target_resource: &str,
    deployment: &DeploymentEntry,
) -> Option<String> {
    let document = fleet_config(
        deployment,
        &configuration_arn(region, target_resource, &deployment.revision_id),
    );
    (document.len() <= ::service_com_amazonaws_iot_awsiotservice::state::MAX_JOB_DOCUMENT_BYTES)
        .then_some(document)
}

/// Queue one `QUEUED` execution of `iot_job_id` for every device the thing group
/// `thing_group_name` holds.
///
/// The group's membership belongs to the AWS IoT control plane, so it is READ from that
/// plane's own store — never copied beside the deployment — and the executions are written
/// to the shared execution store that plane's `DescribeJobExecution` answers from, through
/// its own queueing ([`service_com_amazonaws_iot_awsiotservice::state::queue_job_executions`]),
/// so a device's work is one record whichever plane created it.
///
/// A member list this process cannot read (no IoT control plane in the assembly) queues
/// nothing, and a store ceiling that refuses the fan-out is logged: the deployment is
/// already recorded and this call answers no caller.
///
/// LOCK ORDER: this service's store is released first; then the IoT registry, the shared
/// jobs store and the execution store, the order every writer of them takes.
pub fn queue_group_member_executions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    thing_group_name: &str,
    iot_job_id: &str,
    in_progress_timeout_minutes: Option<i64>,
    now: i64,
) {
    let Some(registry) = ::service_com_amazonaws_iot_awsiotservice::state::service_state(engine)
    else {
        return;
    };
    let members = registry.lock().things_in_thing_group(thing_group_name);
    if members.is_empty() {
        return;
    }
    let Some(executions) =
        ::service_com_amazonaws_iot_awsiotservice::state::job_execution_store(engine)
    else {
        return;
    };
    let mut pending = executions.lock();
    if let Err(quota) = ::service_com_amazonaws_iot_awsiotservice::state::queue_job_executions(
        &mut pending,
        iot_job_id,
        None,
        in_progress_timeout_minutes,
        &members,
        now,
    ) {
        ::tracing::warn!(
            thing_group_name,
            iot_job_id,
            quota,
            "the deployment's job executions were not queued for the group's devices"
        );
    }
}

/// Cancel the executions of `iot_job_id` a cancel of the deployment reaches, in the plane
/// that OWNS them.
///
/// `CancelDeployment` "cancels the deployment for devices that haven't yet received it. If
/// a device already received the deployment, this operation doesn't change anything for
/// that device", so the executions a device has not STARTED are the ones it moves — the
/// very set an unforced cancel of the job reaches
/// ([`::service_common::iot_job_executions::JobExecutionStore::cancel_job_executions`]) —
/// and an execution a device is already running, or has finished, is left as it stands.
///
/// LOCK ORDER: this service's store is released first; then the shared execution store, as
/// [`super::iot_job_store`] documents. A store this process cannot read cancels nothing.
pub fn cancel_group_member_executions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    iot_job_id: &str,
    now: i64,
) {
    let Some(executions) =
        ::service_com_amazonaws_iot_awsiotservice::state::job_execution_store(engine)
    else {
        return;
    };
    executions
        .lock()
        .cancel_job_executions(iot_job_id, false, now);
}

/// Cancel the IoT job `iot_job_id` names and the executions of it a cancel reaches, in the
/// planes that OWN them.
///
/// The one place the deployment surface stops a job it owns, reached from both calls that
/// stop one: `CancelDeployment`, and the create of a NEWER revision for the same target,
/// which "replaces the previous deployment" and therefore stops the job that was rolling the
/// replaced revision out. The job moves to the terminal `CANCELED` status, and a job already
/// in a terminal status keeps the one it reached — nothing that is finished is reopened or
/// re-cancelled.
///
/// LOCK ORDER: this service's store is released first; then the shared jobs store and the
/// shared execution store, as [`super::iot_job_store`] documents. A job the jobs store no
/// longer holds still has its executions cleared of the work no device is to pick up.
pub fn cancel_deployment_job<Eng: Send + Sync + 'static>(engine: &Eng, iot_job_id: &str, now: i64) {
    if let Some(jobs) = super::iot_job_store(engine) {
        if let Some(job) = jobs.lock().job_mut(iot_job_id) {
            if !::service_common::iot_jobs::is_terminal_job_status(&job.status) {
                job.set_status(::service_common::iot_jobs::JOB_STATUS_CANCELED, now);
            }
        }
    }
    cancel_group_member_executions(engine, iot_job_id, now);
}

/// Delete the IoT job `iot_job_id` names and the executions it created, in the planes that
/// OWN them.
///
/// The counterpart of the create: the job a deployment is rolled out by is the deployment's
/// own — the jobs plane refuses a caller's mutation of it and directs that caller back to
/// this surface — so when the deployment is deleted the job it was applying goes with it,
/// and the devices' records of that work go with the job, exactly as deleting a job through
/// the jobs plane takes "its related job executions" with it. A deployment that never had a
/// job, and one whose job is no longer there, delete on their own.
///
/// LOCK ORDER: this service's store is released first; then the shared jobs store and the
/// shared execution store, the order every writer of them takes.
pub fn delete_deployment_job<Eng: Send + Sync + 'static>(engine: &Eng, iot_job_id: &str) {
    let Some(jobs) = super::iot_job_store(engine) else {
        return;
    };
    let removed = jobs.lock().remove(iot_job_id);
    if !removed {
        return;
    }
    let Some(executions) =
        ::service_com_amazonaws_iot_awsiotservice::state::job_execution_store(engine)
    else {
        return;
    };
    executions.lock().remove_job_executions(iot_job_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::ComponentDeploymentSpecification;

    /// A deployment record as `CreateDeployment` stores one.
    fn deployment(
        deployment_id: &str,
        deployment_name: Option<&str>,
        target_arn: &str,
        revision_id: &str,
        components: &[(&str, &str)],
    ) -> DeploymentEntry {
        DeploymentEntry {
            deployment_id: deployment_id.to_string(),
            revision_id: revision_id.to_string(),
            deployment_name: deployment_name.map(str::to_string),
            target_arn: target_arn.to_string(),
            parent_target_arn: None,
            components: components
                .iter()
                .map(|(name, version)| {
                    (
                        (*name).to_string(),
                        ComponentDeploymentSpecification {
                            component_version: (*version).to_string(),
                            configuration_update: None,
                            run_with: None,
                        },
                    )
                })
                .collect(),
            deployment_policies: None,
            iot_job_configuration: None,
            iot_job_id: None,
            iot_job_arn: None,
            deployment_status: super::super::DEPLOYMENT_STATUS_ACTIVE.to_string(),
            is_latest_for_target: true,
            creation_timestamp: ::std::time::SystemTime::UNIX_EPOCH,
            tags: Default::default(),
        }
    }

    /// RULE: the configuration ARN of a deployment as applied to one target is this
    /// service's `configuration:<targetKind>/<targetName>:<revision>` resource, in the
    /// Region the request was signed for.
    ///
    /// The rows differ along what the rule generalises over: the Region, the target kind,
    /// the punctuation an IoT name admits, and the revision — the target's first and a
    /// later one.
    #[test]
    fn the_configuration_arn_names_the_targets_revision() {
        let account = crate::state::account_id();
        let cases: [(&str, &str, &str, &str); 4] = [
            ("the first revision", "us-east-1", "thing/MyCore", "1"),
            ("a later revision", "eu-west-2", "thing/MyCore", "7"),
            (
                "a name at the punctuation IoT admits",
                "us-west-2",
                "thing/Edge_core-1",
                "2",
            ),
            (
                "a thing group's configuration",
                "ap-south-1",
                "thinggroup/Fleet",
                "3",
            ),
        ];
        for (case, region, target_resource, revision_id) in cases {
            let minted = configuration_arn(region, target_resource, revision_id);
            let expected = format!(
                "arn:aws:greengrass:{region}:{account}:configuration:{target_resource}:{revision_id}"
            );
            assert_eq!(
                minted, expected,
                "case {case:?}: expected {expected:?}, got {minted:?}"
            );
        }
    }

    /// One row of the published-deployment table: the case, the name its creator gave the
    /// deployment, the components it names and the name the published document carries.
    struct PublishedCase {
        case: &'static str,
        deployment_name: Option<&'static str>,
        components: &'static [(&'static str, &'static str)],
        expected_name: &'static str,
    }

    /// RULE: the deployment a core device is handed carries that deployment's id and name,
    /// one entry per component naming the version to run, and the configuration ARN of the
    /// revision — and nothing else.
    ///
    /// The rows differ along what the rule generalises over: how many components the
    /// deployment names (none, one, several), and whether the creator named the deployment
    /// — an unnamed one is reported under the name every reader of it reports
    /// (`effective_deployment_name`).
    #[test]
    fn the_published_deployment_carries_the_deployment_it_delivers() {
        let cases: [PublishedCase; 3] = [
            PublishedCase {
                case: "one component",
                deployment_name: Some("hello-world"),
                components: &[("com.example.App", "1.0.0")],
                expected_name: "hello-world",
            },
            PublishedCase {
                case: "several components",
                deployment_name: Some("fleet-wide"),
                components: &[("com.example.App", "2.1.0"), ("aws.greengrass.Cli", "2.9.1")],
                expected_name: "fleet-wide",
            },
            PublishedCase {
                case: "no components, and no name",
                deployment_name: None,
                components: &[],
                expected_name: "Deployment for MyCore",
            },
        ];
        for PublishedCase {
            case,
            deployment_name,
            components,
            expected_name,
        } in cases
        {
            let entry = deployment(
                "d-1",
                deployment_name,
                "arn:aws:iot:us-east-1:000000000000:thing/MyCore",
                "1",
                components,
            );
            let arn = configuration_arn("us-east-1", "thing/MyCore", "1");
            let rendered = fleet_config(&entry, &arn);
            let document: Value = ::serde_json::from_str(&rendered)
                .unwrap_or_else(|error| panic!("case {case:?}: {rendered:?} is JSON: {error}"));
            // Sorted, because the member ORDER of a serialized document is not part of the
            // rule: what is pinned is that these four members and no others are published.
            let mut members: Vec<String> = document
                .as_object()
                .map(|members| members.keys().cloned().collect())
                .unwrap_or_default();
            members.sort();
            assert_eq!(
                members,
                vec![
                    COMPONENTS_MEMBER.to_string(),
                    CONFIGURATION_ARN_MEMBER.to_string(),
                    DEPLOYMENT_ID_MEMBER.to_string(),
                    DEPLOYMENT_NAME_MEMBER.to_string(),
                ],
                "case {case:?}: expected exactly the four published members, got {rendered:?}"
            );
            let expected_components = Value::Object(
                components
                    .iter()
                    .map(|(name, version)| {
                        (
                            (*name).to_string(),
                            ::serde_json::json!({ VERSION_MEMBER: version }),
                        )
                    })
                    .collect::<Map<String, Value>>(),
            );
            assert_eq!(
                (
                    document[DEPLOYMENT_ID_MEMBER].as_str(),
                    document[DEPLOYMENT_NAME_MEMBER].as_str(),
                    document[CONFIGURATION_ARN_MEMBER].as_str(),
                    &document[COMPONENTS_MEMBER],
                ),
                (
                    Some("d-1"),
                    Some(expected_name),
                    Some(arn.as_str()),
                    &expected_components,
                ),
                "case {case:?}: expected the deployment it delivers, got {rendered:?}"
            );
        }
    }

    /// RULE: the document a group's job carries is that deployment's fleet configuration, and
    /// only where it fits what a `JobDocument` may hold (`len 0..32768`) — so the jobs plane
    /// never holds a document its own create could not have stored.
    ///
    /// The rows differ along what the rule generalises over: how many components the
    /// deployment names, from none through one to a count whose rendered configuration passes
    /// the maximum.
    #[test]
    fn a_groups_job_carries_the_fleet_configuration_while_it_fits() {
        let maximum = ::service_com_amazonaws_iot_awsiotservice::state::MAX_JOB_DOCUMENT_BYTES;
        // One component entry is tens of bytes, so a count this far past the maximum renders
        // a document past it whatever the exact punctuation.
        let many: Vec<(String, String)> = (0..maximum)
            .map(|index| (format!("com.example.Component{index}"), "1.0.0".to_string()))
            .collect();
        let cases: [(&str, Vec<(&str, &str)>); 3] = [
            ("no components", Vec::new()),
            ("one component", vec![("com.example.App", "1.0.0")]),
            (
                "more components than the maximum can hold",
                many.iter()
                    .map(|(name, version)| (name.as_str(), version.as_str()))
                    .collect(),
            ),
        ];
        for (case, components) in cases {
            let entry = deployment(
                "d-1",
                Some("fleet-wide"),
                "arn:aws:iot:us-east-1:000000000000:thinggroup/Fleet",
                "1",
                &components,
            );
            let carried = job_document("us-east-1", "thinggroup/Fleet", &entry);
            match carried {
                Some(document) => {
                    assert!(
                        document.len() <= maximum,
                        "case {case:?}: a carried document is at most {maximum} bytes, got {}",
                        document.len()
                    );
                    assert_eq!(
                        document,
                        fleet_config(
                            &entry,
                            &configuration_arn("us-east-1", "thinggroup/Fleet", "1")
                        ),
                        "case {case:?}: expected the deployment's own fleet configuration"
                    );
                }
                None => assert!(
                    components.len() > 1,
                    "case {case:?}: expected the fleet configuration to be carried"
                ),
            }
        }
    }
}
