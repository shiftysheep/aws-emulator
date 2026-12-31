// SPDX-License-Identifier: CC0-1.0

//! The `batch/v1` JOBS one cluster's API server holds, and the pods they run.
//!
//! "A Job creates one or more Pods and will continue to retry execution of the Pods
//! until a specified number of them successfully terminate": a Job is the object a
//! client — or an AWS service that runs work on the cluster — creates when the work
//! RUNS TO COMPLETION rather than being kept up, so the group is SERVED, with its
//! discovery documents and its collection, rather than answered as a path the server
//! does not have.
//!
//! A Job here is BACKED by the pods it runs, and they are the pods of the namespace
//! ([`super::kubernetes_objects::NamespaceObject::pods`]): creating a Job creates the
//! pods its `spec.template` describes, and what the Job REPORTS in its `status` is
//! counted off those pods rather than echoed back from the request. A client that
//! creates a Job and then lists the namespace's pods therefore finds them, each one
//! scheduled, pulled and started exactly as a pod a client created itself is
//! ([`super::kubernetes_objects`], [`super::kubernetes_image_pull`]).
//!
//! Each of those pods is the Job's: it carries the labels the Job's own controller
//! puts on the pods it runs ([`JOB_NAME_LABEL`] and the rest) and names the Job in its
//! `metadata.ownerReferences` ([`ClusterObjects::job_pod_owner_reference`]), which is
//! the chain a client walks from a pod back to the work it belongs to.
//!
//! # The Jobs an AWS service runs on the cluster
//!
//! A service of this account that submits work to a cluster submits it the way any
//! other client does — by creating a Job in a namespace of the cluster — so that is
//! what it does here too, through the engine-borne entry point [`create_cluster_job`]:
//! one Job, created in the namespace, whose pods the cluster then runs. Nothing about
//! the Job or its pods is held a second time by the service that submitted it.

use ::std::collections::{BTreeMap, BTreeSet};
use ::std::time::SystemTime;

use super::kubernetes_fargate::ClusterCapacity;
use super::kubernetes_lists::{listed, ListRequest};
use super::kubernetes_metadata::ObjectMetadata;
use super::kubernetes_objects::{
    generated_name_suffix, manifest_name, new_object_uid, rfc3339_seconds, ApiRefusal,
    ClusterObjects, CORE_API_VERSION, DEFAULT_SERVICE_ACCOUNT, POD_PHASE_FAILED,
    POD_PHASE_SUCCEEDED,
};
use super::kubernetes_pod_spec::admitted_pod_spec;

/// The API group a Job lives in.
pub const BATCH_API_GROUP: &str = "batch";

/// The version of that group this API server serves, which is the one every Job a
/// client sends carries in its `apiVersion`.
pub const BATCH_GROUP_VERSION: &str = "v1";

/// `<group>/<version>`, the `apiVersion` every object of the group carries.
pub const BATCH_API_VERSION: &str = "batch/v1";

/// The plural name the resource is addressed by, which is also the name an RBAC rule
/// names it with.
pub const JOBS_RESOURCE: &str = "jobs";

/// The `kind` a Job carries.
pub const JOB_KIND: &str = "Job";

/// The label the Job controller puts on every pod it runs, in the group-qualified
/// form current Kubernetes writes it in, and the unqualified one it has always
/// written beside it.
pub const JOB_NAME_LABEL: &str = "batch.kubernetes.io/job-name";
/// See [`JOB_NAME_LABEL`].
pub const LEGACY_JOB_NAME_LABEL: &str = "job-name";
/// The label carrying the uid of the Job a pod belongs to, which is what tells the
/// pods of one Job from the pods of another Job of the same name.
pub const CONTROLLER_UID_LABEL: &str = "batch.kubernetes.io/controller-uid";
/// See [`CONTROLLER_UID_LABEL`].
pub const LEGACY_CONTROLLER_UID_LABEL: &str = "controller-uid";

/// The number of pods a Job that states no `completions` runs: "if null, … the
/// default value is 1".
const DEFAULT_COMPLETIONS: u64 = 1;

/// How many pods ONE Job of this server runs.
///
/// CHOSEN, not published: Kubernetes bounds `Job$spec.completions` only by the
/// capacity of the cluster, and every pod of a Job here is an object in this store —
/// so a create asking for a million completions would otherwise ask this service to
/// hold a million pods. A create past it is refused rather than served with fewer pods
/// than it asked for. It is far above the handful a cluster of this emulator is driven
/// with, and well under
/// [`super::kubernetes_objects::MAX_PODS_PER_NAMESPACE`].
pub const MAX_COMPLETIONS_PER_JOB: u64 = 32;

/// The same bound as a COUNT OF OBJECTS, for the convergence that creates one pod per
/// completion.
const MAX_COMPLETIONS_PER_JOB_COUNT: usize = MAX_COMPLETIONS_PER_JOB as usize;

/// How many Jobs one namespace holds.
///
/// CHOSEN, not published, for the same reason the workload bound beside it is
/// ([`super::kubernetes_workloads::MAX_WORKLOADS_PER_NAMESPACE`]): Kubernetes puts no
/// limit on how many Jobs a namespace carries.
pub const MAX_JOBS_PER_NAMESPACE: usize = 64;

/// The generation the first write of a Job's spec is stamped with: Kubernetes counts
/// an object's generations from one.
const FIRST_GENERATION: u64 = 1;

/// The condition a Job that has run to completion reports, and the reason its
/// controller words it with.
const COMPLETE_CONDITION: &str = "Complete";
/// See [`COMPLETE_CONDITION`].
const COMPLETE_REASON: &str = "CompletionsReached";
/// The condition a Job whose pods have failed past its retry budget reports.
const FAILED_CONDITION: &str = "Failed";
/// See [`FAILED_CONDITION`].
const FAILED_REASON: &str = "BackoffLimitExceeded";

/// One Job this cluster holds.
#[derive(Debug)]
pub struct JobObject {
    pub uid: String,
    pub created_at: SystemTime,
    /// The revision the write that last stored this Job was stamped with, which a
    /// client hands back to write it ([`super::kubernetes_resource_versions`]).
    pub resource_version: u64,
    /// The GENERATION of this Job's spec, which the server owns.
    pub generation: u64,
    /// The labels and annotations the manifest carried.
    pub metadata: ObjectMetadata,
    /// The `spec` as the API server admitted it: the one the manifest carried, with
    /// its pod template validated the way a pod's own create validates one and its
    /// completion count resolved and bounded ([`admitted_job_spec`]).
    pub spec: ::serde_json::Value,
    /// The pods this Job runs, by name — the pods of the namespace it created.
    pub pods: BTreeSet<String>,
}

impl JobObject {
    /// The pod template this Job runs its pods from.
    #[must_use]
    pub fn template(&self) -> &::serde_json::Value {
        self.spec.get("template").unwrap_or(&self.spec)
    }

    /// How many pods this Job runs to completion: its admitted `spec.completions`.
    #[must_use]
    fn completions(&self) -> u64 {
        self.spec
            .get("completions")
            .and_then(::serde_json::Value::as_u64)
            .unwrap_or(DEFAULT_COMPLETIONS)
    }
}

impl ClusterObjects {
    /// `POST /apis/batch/v1/namespaces/{namespace}/jobs`: create the Job the manifest
    /// names, and the pods it runs.
    ///
    /// The pods are created through the same admission every other pod of this cluster
    /// goes through, so they are scheduled onto the cluster's nodes, pull their images
    /// and reach their phases exactly as a client's own pod does.
    pub fn create_job(
        &mut self,
        namespace: &str,
        manifest: &::serde_json::Value,
        now: SystemTime,
        capacity: &ClusterCapacity,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let name = manifest_name(manifest, JOB_KIND)?;
        self.namespace(namespace)?;
        let spec = admitted_job_spec(&name, manifest)?;
        let metadata = ObjectMetadata::from_manifest(JOB_KIND, &name, manifest)?;
        self.admit_into_quotas(
            namespace,
            JOBS_RESOURCE,
            Some(BATCH_API_GROUP),
            &name,
            &super::kubernetes_resource_quotas::object_usage(JOBS_RESOURCE, BATCH_API_GROUP),
        )?;
        let resource_version = self.versions.next();
        let held = self.namespace_for_create(namespace, JOBS_RESOURCE, &name)?;
        if held.jobs.contains_key(&name) {
            return Err(ApiRefusal::already_exists(JOBS_RESOURCE, &name));
        }
        if held.jobs.len() >= MAX_JOBS_PER_NAMESPACE {
            return Err(ApiRefusal::too_many(JOBS_RESOURCE, MAX_JOBS_PER_NAMESPACE));
        }
        held.jobs.insert(
            name.clone(),
            JobObject {
                uid: new_object_uid(),
                created_at: now,
                resource_version,
                generation: FIRST_GENERATION,
                metadata,
                spec,
                pods: BTreeSet::new(),
            },
        );
        self.run_job_pods(namespace, &name, now, capacity);
        self.job_json(namespace, &name)
    }

    /// `GET /apis/batch/v1/namespaces/{namespace}/jobs/{name}`.
    pub fn job_json(
        &self,
        namespace: &str,
        name: &str,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let held = self.namespace(namespace)?;
        let job = held
            .jobs
            .get(name)
            .ok_or_else(|| ApiRefusal::not_found_in(JOBS_RESOURCE, Some(BATCH_API_GROUP), name))?;
        let mut metadata = job.metadata.render(
            name,
            Some(namespace),
            &job.uid,
            job.created_at,
            job.resource_version,
        );
        if let Some(rendered) = metadata.as_object_mut() {
            rendered.insert("generation".to_string(), ::serde_json::json!(job.generation));
        }
        Ok(::serde_json::json!({
            "kind": JOB_KIND,
            "apiVersion": BATCH_API_VERSION,
            "metadata": metadata,
            // The spec this create was admitted with, read back unchanged.
            "spec": job.spec,
            "status": self.job_status_json(namespace, job),
        }))
    }

    /// `GET /apis/batch/v1/namespaces/{namespace}/jobs`: the namespace's Jobs, as the
    /// `JobList` a client reads — one chunk of it ([`super::kubernetes_lists`]).
    pub fn job_list_json(
        &self,
        namespace: &str,
        request: &ListRequest,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let names: Vec<String> = self.namespace(namespace)?.jobs.keys().cloned().collect();
        Ok(listed("JobList", &names, request, |name| {
            self.job_json(namespace, name).ok()
        }))
    }

    /// `DELETE /apis/batch/v1/namespaces/{namespace}/jobs/{name}`: remove the Job and
    /// the pods it runs, which is what deleting a Job does to them.
    pub fn delete_job(
        &mut self,
        namespace: &str,
        name: &str,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let deleted = self.job_json(namespace, name)?;
        let pods: Vec<String> = self
            .namespaces
            .get(namespace)
            .and_then(|held| held.jobs.get(name))
            .map(|job| job.pods.iter().cloned().collect())
            .unwrap_or_default();
        let mut released = Vec::new();
        if let Some(held) = self.namespaces.get_mut(namespace) {
            for pod in pods {
                released.extend(held.pods.remove(&pod).and_then(|removed| removed.address));
            }
            held.jobs.remove(name);
        }
        // The ADDRESSES those pods held go on this cluster's release list: a pod that
        // is gone holds no address, so the next pass gives it back to the subnet it
        // came out of ([`super::kubernetes_pod_addressing`]).
        self.released_addresses.extend(released);
        Ok(deleted)
    }

    /// The `metadata.ownerReferences` entry the pod `pod` of `namespace` carries when
    /// a JOB of that namespace runs it, and `None` for a pod no Job does.
    ///
    /// It is the CONTROLLER reference: exactly one owner manages the pod, and the
    /// owner's own deletion is blocked until its dependents are gone.
    #[must_use]
    pub(super) fn job_pod_owner_reference(
        &self,
        namespace: &str,
        pod: &str,
    ) -> Option<::serde_json::Value> {
        let held = self.namespaces.get(namespace)?;
        let (name, job) = held.jobs.iter().find(|(_, job)| job.pods.contains(pod))?;
        Some(::serde_json::json!({
            "apiVersion": BATCH_API_VERSION,
            "kind": JOB_KIND,
            "name": name,
            "uid": job.uid,
            "controller": true,
            "blockOwnerDeletion": true,
        }))
    }

    /// The `status` a Job reports: when it started, how many of its pods are still
    /// running, how many have succeeded and how many have failed, and the condition
    /// its controller maintains once it has finished one way or the other.
    ///
    /// Every number is COUNTED off the pods the Job runs, so a Job reports what the
    /// cluster holds for it rather than what its create asked for.
    fn job_status_json(
        &self,
        namespace: &str,
        job: &JobObject,
    ) -> ::serde_json::Value {
        let pods: Vec<&super::kubernetes_objects::PodObject> = self
            .namespaces
            .get(namespace)
            .map(|held| job.pods.iter().filter_map(|pod| held.pods.get(pod)).collect())
            .unwrap_or_default();
        let succeeded = pods
            .iter()
            .filter(|pod| pod.phase == POD_PHASE_SUCCEEDED)
            .count();
        let failed = pods
            .iter()
            .filter(|pod| pod.phase == POD_PHASE_FAILED)
            .count();
        let active = pods.len().saturating_sub(succeeded + failed);
        let ready = pods.iter().filter(|pod| pod.is_ready()).count();
        let mut status = ::serde_json::Map::new();
        // "Represents time when the job controller started processing a job": the
        // instant the Job was created, which is when its pods were created too.
        status.insert(
            "startTime".to_string(),
            ::serde_json::json!(rfc3339_seconds(job.created_at)),
        );
        for (member, count) in [
            ("active", active),
            ("succeeded", succeeded),
            ("failed", failed),
            ("ready", ready),
        ] {
            // An optional count of the status is left out while it is zero, which is
            // how the API server renders one; `ready` is reported whatever it stands
            // at, as the controller always reports it.
            if count > 0 || member == "ready" {
                status.insert(member.to_string(), ::serde_json::json!(count));
            }
        }
        // The condition the controller maintains once the Job has finished: COMPLETE
        // when as many pods have succeeded as the Job runs to completion, FAILED when
        // every pod of it has failed instead. A Job still running reports neither, and
        // the instant a completed one finished is the instant its last pod did.
        let finished_at = pods
            .iter()
            .filter_map(|pod| pod.ended_at)
            .max()
            .unwrap_or(job.created_at);
        let completions = usize::try_from(job.completions()).unwrap_or(usize::MAX);
        if succeeded >= completions && completions > 0 {
            status.insert(
                "completionTime".to_string(),
                ::serde_json::json!(rfc3339_seconds(finished_at)),
            );
            status.insert(
                "conditions".to_string(),
                ::serde_json::json!([condition(COMPLETE_CONDITION, COMPLETE_REASON, finished_at)]),
            );
        } else if failed > 0 && active == 0 && succeeded == 0 {
            status.insert(
                "conditions".to_string(),
                ::serde_json::json!([condition(FAILED_CONDITION, FAILED_REASON, finished_at)]),
            );
        }
        ::serde_json::Value::Object(status)
    }

    /// Create the pods one Job is short of: one per completion it runs, each from the
    /// Job's own pod template.
    ///
    /// A pod the namespace cannot take — its service account is gone, the namespace is
    /// full — is not created, and the Job reports the pods it does run rather than a
    /// count nothing backs.
    fn run_job_pods(
        &mut self,
        namespace: &str,
        name: &str,
        now: SystemTime,
        capacity: &ClusterCapacity,
    ) {
        let Some(job) = self
            .namespaces
            .get(namespace)
            .and_then(|held| held.jobs.get(name))
        else {
            return;
        };
        let template = job.template().clone();
        let uid = job.uid.clone();
        let running = job.pods.len();
        let desired = usize::try_from(job.completions())
            .unwrap_or(MAX_COMPLETIONS_PER_JOB_COUNT)
            .min(MAX_COMPLETIONS_PER_JOB_COUNT);
        let create: Vec<String> = (running..desired)
            .map(|_| format!("{name}-{}", generated_name_suffix()))
            .collect();
        for pod in create {
            let manifest = job_pod_manifest(name, &uid, &pod, &template);
            if self.create_pod(namespace, &manifest, now, capacity).is_err() {
                continue;
            }
            if let Some(job) = self
                .namespaces
                .get_mut(namespace)
                .and_then(|held| held.jobs.get_mut(name))
            {
                job.pods.insert(pod);
            }
        }
    }
}

/// One condition of a finished Job, as its controller records it.
fn condition(condition: &str, reason: &str, at: SystemTime) -> ::serde_json::Value {
    ::serde_json::json!({
        "type": condition,
        "status": "True",
        "reason": reason,
        "lastProbeTime": rfc3339_seconds(at),
        "lastTransitionTime": rfc3339_seconds(at),
    })
}

/// The manifest one pod of a Job is created from: the Job's own pod template, named
/// as a pod of that Job and labelled the way the Job controller labels the pods it
/// runs.
///
/// Every member is built out of the MAP the template holds there, so a template whose
/// `metadata` or `spec` is not an object — which no stored template is, since the
/// create admitted both — yields a manifest with that member empty rather than an
/// index into a value that is not a map.
fn job_pod_manifest(
    job: &str,
    uid: &str,
    pod: &str,
    template: &::serde_json::Value,
) -> ::serde_json::Value {
    let member = |name: &str| -> ::serde_json::Map<String, ::serde_json::Value> {
        template
            .get(name)
            .and_then(::serde_json::Value::as_object)
            .cloned()
            .unwrap_or_default()
    };
    let mut metadata = member("metadata");
    metadata.insert("name".to_string(), ::serde_json::json!(pod));
    let mut labels = metadata
        .get("labels")
        .and_then(::serde_json::Value::as_object)
        .cloned()
        .unwrap_or_default();
    // The labels are the CONTROLLER's, so they are written over whatever the template
    // carried under those keys: the pods of a Job are selected by them.
    for (label, value) in [
        (JOB_NAME_LABEL, job),
        (LEGACY_JOB_NAME_LABEL, job),
        (CONTROLLER_UID_LABEL, uid),
        (LEGACY_CONTROLLER_UID_LABEL, uid),
    ] {
        labels.insert(label.to_string(), ::serde_json::json!(value));
    }
    metadata.insert("labels".to_string(), ::serde_json::Value::Object(labels));
    ::serde_json::json!({ "metadata": metadata, "spec": member("spec") })
}

/// The `spec` of a Job AS THE API SERVER ADMITS IT: the one the manifest carried, with
/// its pod template validated the way a pod's own create validates one and its
/// completion count resolved and bounded.
///
/// A Job with no pod template is a Job with no work, and a template whose pod spec the
/// API server would refuse is refused here too — the template is validated by the pod
/// admission this server already has ([`admitted_pod_spec`]), so a template that is
/// admitted is one whose pods can be created.
///
/// Everything ELSE the manifest stated is kept as it was sent: the API server answers
/// a create with the object it stored, so the selector, the backoff limit and the
/// deadline a client submitted read back on it.
fn admitted_job_spec(
    name: &str,
    manifest: &::serde_json::Value,
) -> Result<::serde_json::Value, ApiRefusal> {
    let invalid = |detail: &str| {
        ApiRefusal::invalid(format!("{JOB_KIND} \"{name}\" is invalid: spec.{detail}"))
    };
    let spec = manifest
        .get("spec")
        .and_then(::serde_json::Value::as_object)
        .ok_or_else(|| invalid("template: Required value"))?;
    let mut admitted = spec.clone();
    let template = spec
        .get("template")
        .filter(|template| template.is_object())
        .ok_or_else(|| invalid("template: Required value"))?;
    let mut template = template.clone();
    if template
        .get("metadata")
        .is_some_and(|metadata| !metadata.is_null() && !metadata.is_object())
    {
        return Err(invalid("template.metadata: Invalid value: must be a map"));
    }
    let service_account = template
        .get("spec")
        .and_then(|pod| pod.get("serviceAccountName"))
        .and_then(::serde_json::Value::as_str)
        .filter(|account| !account.is_empty())
        .unwrap_or(DEFAULT_SERVICE_ACCOUNT)
        .to_string();
    template["spec"] = admitted_pod_spec(name, &template, &service_account)?;
    let completions = match spec.get("completions") {
        None | Some(::serde_json::Value::Null) => DEFAULT_COMPLETIONS,
        Some(asked) => asked
            .as_u64()
            .filter(|asked| *asked <= MAX_COMPLETIONS_PER_JOB)
            .ok_or_else(|| {
                invalid(&format!(
                    "completions: Invalid value: must be a count of at most \
                     {MAX_COMPLETIONS_PER_JOB}"
                ))
            })?,
    };
    admitted.insert("completions".to_string(), ::serde_json::json!(completions));
    admitted.insert("template".to_string(), template);
    Ok(::serde_json::Value::Object(admitted))
}

/// The `groupVersion`/`version` pair this group's discovery documents name its one
/// served version by.
fn batch_group_version() -> ::serde_json::Value {
    ::serde_json::json!({
        "groupVersion": BATCH_API_VERSION,
        "version": BATCH_GROUP_VERSION,
    })
}

/// The `APIGroup` entry of the group in the `APIGroupList` served at `/apis`.
#[must_use]
pub fn api_group_entry() -> ::serde_json::Value {
    ::serde_json::json!({
        "name": BATCH_API_GROUP,
        "versions": [batch_group_version()],
        "preferredVersion": batch_group_version(),
    })
}

/// The `APIGroup` discovery document of the group, which a client reads before it
/// addresses it.
#[must_use]
pub fn api_group_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIGroup",
        "apiVersion": CORE_API_VERSION,
        "name": BATCH_API_GROUP,
        "versions": [batch_group_version()],
        "preferredVersion": batch_group_version(),
    })
}

/// The `APIResourceList` of `batch/v1`: the resource this server serves in the group
/// and the verbs it serves on it.
///
/// A Kubernetes client resolves the kind it was asked for against THIS document before
/// it addresses anything — a resource the list does not name is one the client reports
/// the server as not having at all — so the list names exactly the resource the
/// routing serves.
#[must_use]
pub fn api_resource_list_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIResourceList",
        "apiVersion": CORE_API_VERSION,
        "groupVersion": BATCH_API_VERSION,
        "resources": [{
            "name": JOBS_RESOURCE,
            "singularName": "job",
            "namespaced": true,
            "kind": JOB_KIND,
            "verbs": ["create", "delete", "get", "list"],
        }],
    })
}

/// What a request to run a Job on a cluster of this account could not be served with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClusterJobRefusal {
    /// This emulator holds no Amazon EKS store at all, or the cluster the request
    /// named is not one it serves a Kubernetes API for: nothing was learned about the
    /// namespace or the Job, so nothing happened.
    NoSuchCluster,
    /// The cluster's own API server refused the Job, in the `Status` it refuses one
    /// with — a namespace it does not hold, a Job of that name already there, a
    /// template it cannot admit.
    Refused(ApiRefusal),
}

/// Run one Job on the cluster `cluster_name` of `region`, as the service that submits
/// the work to that cluster: create it in `namespace`, which creates the pods its
/// template describes.
///
/// The ONE entry point another service of this emulator reaches a cluster's batch work
/// through — it is the same create the cluster's own API server serves, taken on the
/// same store — so a Job an AWS service reports as submitted is a Job a client finds
/// in the cluster, with the pods it runs beside it.
pub fn create_cluster_job<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    cluster_name: &str,
    namespace: &str,
    manifest: &::serde_json::Value,
    now: SystemTime,
) -> Result<::serde_json::Value, ClusterJobRefusal> {
    let state = super::service_state(engine).ok_or(ClusterJobRefusal::NoSuchCluster)?;
    let key = (region.to_string(), cluster_name.to_string());
    let mut store = state.lock();
    let capacity = store.cluster_capacity(&key.0, &key.1);
    let plane = store
        .kubernetes_api
        .get_mut(&key)
        .ok_or(ClusterJobRefusal::NoSuchCluster)?;
    plane
        .objects
        .create_job(namespace, manifest, now, &capacity)
        .map_err(ClusterJobRefusal::Refused)
}

/// Whether the cluster `cluster_name` of `region` HOLDS the Kubernetes namespace
/// `namespace`, as that cluster's own API server answers for it, and `None` when this
/// emulator holds no such cluster to ask at all — which says nothing about the
/// namespace either way.
///
/// The namespaces are the cluster's own objects
/// ([`ClusterObjects::namespaces`]), so this reads them where they live rather than
/// keeping a second answer to which namespaces a cluster has.
#[must_use]
pub fn cluster_holds_namespace<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    cluster_name: &str,
    namespace: &str,
) -> Option<bool> {
    let state = super::service_state(engine)?;
    let key = (region.to_string(), cluster_name.to_string());
    let store = state.lock();
    let plane = store.kubernetes_api.get(&key)?;
    Some(plane.objects.namespaces.contains_key(namespace))
}

/// The Jobs of one namespace, by name.
pub type JobScope = BTreeMap<String, JobObject>;
