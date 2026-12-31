// SPDX-License-Identifier: CC0-1.0

//! The IN-CLUSTER half of a job run: the Kubernetes Job Amazon EMR on EKS creates for
//! it, and the SUBMITTER POD that Job runs.
//!
//! A job run is "a unit of work … that you submit to Amazon EMR on EKS", and the work
//! is submitted INTO the Kubernetes namespace the run's virtual cluster maps onto: EMR
//! on EKS creates a Job there, named for the job run, and the Job runs one pod — the
//! job submitter — which is the pod that submits the application to the cluster. So a
//! run this service reports as accepted is a run whose Job and submitter pod a client
//! finds in the cluster, with the submitter OWNED by the Job and labelled with the job
//! run it belongs to; nothing about either object is held here, because the cluster is
//! Amazon EKS's and its objects are that service's own
//! ([`::service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_jobs`]).
//!
//! # What the submitter pod carries
//!
//! `emr-job-submitter` is the application configuration classification that CONFIGURES
//! that pod, and each of its properties is a `<prefix><key>` naming where the value
//! goes on the pod:
//!
//! * [`SUBMITTER_ANNOTATION_PREFIX`]`<key>` is an ANNOTATION `<key>` of the pod, and
//!   nothing else;
//! * [`SUBMITTER_LABEL_PREFIX`]`<key>` is a LABEL `<key>` of the pod, and nothing else;
//! * [`SUBMITTER_NODE_SELECTOR_PREFIX`]`<key>` is an entry of the pod's
//!   `spec.nodeSelector`, which is what places it.
//!
//! So a configuration that annotates the submitter is read back as an annotation on it
//! rather than as a label, and the other way round: the prefix is what decides which
//! member the value lands in, and a property under none of them configures none of them.
//!
//! Beside them the pod carries the labels EMR on EKS puts on the objects of a run —
//! [`JOB_ID_LABEL`] and [`VIRTUAL_CLUSTER_ID_LABEL`] — which is what anything watching
//! the namespace selects a run's pods by.

use crate::ops::types::{Configuration, ConfigurationOverrides};

/// The application configuration classification that configures the job submitter pod.
pub const JOB_SUBMITTER_CLASSIFICATION: &str = "emr-job-submitter";

/// The property prefix naming an ANNOTATION of the submitter pod.
pub const SUBMITTER_ANNOTATION_PREFIX: &str = "jobsubmitter.annotation.";

/// The property prefix naming a LABEL of the submitter pod.
pub const SUBMITTER_LABEL_PREFIX: &str = "jobsubmitter.label.";

/// The property prefix naming an entry of the submitter pod's `spec.nodeSelector`,
/// which is what places the pod.
pub const SUBMITTER_NODE_SELECTOR_PREFIX: &str = "jobsubmitter.node.selector.";

/// The label every in-cluster object of one job run carries, whose value is the run's
/// own id: what a client selects a run's pods by.
pub const JOB_ID_LABEL: &str = "emr-containers.amazonaws.com/job.id";

/// The label naming the virtual cluster the run was submitted to.
pub const VIRTUAL_CLUSTER_ID_LABEL: &str = "emr-containers.amazonaws.com/virtual-cluster-id";

/// The name of the submitter pod's one container.
///
/// This emulator's own naming: no modelled shape and no recorded response names the
/// containers of the submitter pod, and the Kubernetes API requires every container of
/// a pod to carry a name.
pub const SUBMITTER_CONTAINER: &str = "job-submitter";

/// The name of the container BESIDE it that forwards what the run writes: the
/// classification sizes it ([`SUBMITTER_LOGGING_REQUEST_CORES`],
/// [`SUBMITTER_LOGGING_REQUEST_MEMORY`]), so the submitter pod carries it. Named here
/// for the same reason the submitter's own container is.
pub const SUBMITTER_LOGGING_CONTAINER: &str = "logging";

/// The properties sizing that container: how much processor and how much memory it
/// REQUESTS, in the units a Kubernetes resource quantity is written in.
pub const SUBMITTER_LOGGING_REQUEST_CORES: &str = "jobsubmitter.logging.request.cores";
/// See [`SUBMITTER_LOGGING_REQUEST_CORES`].
pub const SUBMITTER_LOGGING_REQUEST_MEMORY: &str = "jobsubmitter.logging.request.memory";

/// How much property value one submission is read for.
///
/// CHOSEN as a process-safety backstop, not a published AWS quota: the properties of a
/// `Configuration` are a caller-supplied map, and each entry read here becomes an entry
/// of the object this service creates in ANOTHER service's store, so the size of that
/// object would otherwise be decided by one request. Sized far above the handful a
/// submitter pod is configured with.
const MAX_SUBMITTER_PROPERTIES: usize = 64;

/// How deep into nested classifications the walk that collects them descends.
///
/// CHOSEN for the same reason, and for the same reason the substitution walk of
/// `StartJobRun` carries one: `Configuration$configurations` nests, so the depth of the
/// tree this descends is the request's to choose. Above anything a configuration a client
/// writes reaches, and below what a body the request codec admits can nest to.
const MAX_CONFIGURATION_DEPTH: usize = 64;

/// What one job run's Job and submitter pod are built from: the run, the virtual
/// cluster it runs in, and what the submission configured the submitter with.
#[derive(Debug, Clone)]
pub struct JobSubmission {
    /// The Region the run was submitted in, which is the Region the container cluster
    /// is in.
    pub region: String,
    /// `ContainerProvider$id`: the container cluster the virtual cluster is backed by.
    pub container_cluster_id: String,
    /// `EksInfo$namespace`: the namespace the virtual cluster maps onto, which is where
    /// the run's objects are created.
    pub namespace: String,
    /// The job run's own id, which names its Job and labels its pods.
    pub job_run_id: String,
    /// The virtual cluster the run was submitted to.
    pub virtual_cluster_id: String,
    /// `JobRun$releaseLabel`: the Amazon EMR release the run runs, which is the image
    /// the submitter runs ([`Self::submitter_image`]).
    pub release_label: Option<String>,
    /// The `emr-job-submitter` properties the submission carried, as `(property, value)`
    /// pairs in the order the walk read them.
    pub submitter_properties: Vec<(String, String)>,
}

impl JobSubmission {
    /// The image the submitter pod's containers run: the Amazon EMR on EKS release
    /// image of the run's `releaseLabel`, named by the repository and tag AWS
    /// publishes that image under (`spark/<release label>:latest`).
    ///
    /// It names NO registry: the release image is published in AWS's own per-Region
    /// Amazon EMR registry rather than in this account's, and this emulator holds no
    /// records of AWS's registries — so the reference addresses no registry this
    /// emulator serves, exactly as the reference of an Amazon EKS add-on's image does
    /// (`…eks…::state::kubernetes_image_pull`), and nothing here decides that pull.
    #[must_use]
    pub fn submitter_image(&self) -> String {
        let release = self.release_label.as_deref().unwrap_or_default();
        format!("spark/{release}:latest")
    }

    /// The entries of one `<prefix><key>` family of the classification's properties, as
    /// the `<key>`/value pairs they name on the pod.
    ///
    /// A property whose key is the bare prefix names no key at all, so it configures
    /// nothing; the rest are taken in order, up to [`MAX_SUBMITTER_PROPERTIES`].
    #[must_use]
    fn properties_under(&self, prefix: &str) -> ::serde_json::Map<String, ::serde_json::Value> {
        self.submitter_properties
            .iter()
            .filter_map(|(property, value)| {
                let key = property.strip_prefix(prefix)?;
                (!key.is_empty()).then(|| (key.to_string(), ::serde_json::json!(value)))
            })
            .take(MAX_SUBMITTER_PROPERTIES)
            .collect()
    }

    /// The value the property `property` carries, for a property the classification
    /// names on its own rather than under a `<prefix><key>` family.
    #[must_use]
    fn property(&self, property: &str) -> Option<&str> {
        self.submitter_properties
            .iter()
            .find(|(named, _)| named == property)
            .map(|(_, value)| value.as_str())
    }

    /// The containers the submitter pod runs: the SUBMITTER itself, and the container
    /// beside it that forwards what the run writes — sized by the classification's
    /// logging properties, which is what those properties are for.
    #[must_use]
    fn containers(&self) -> ::serde_json::Value {
        let mut requests = ::serde_json::Map::new();
        // The Kubernetes member each resource is requested under: `cpu` for the
        // processor and `memory` for the memory, in the quantity the property states.
        for (property, resource) in [
            (SUBMITTER_LOGGING_REQUEST_CORES, "cpu"),
            (SUBMITTER_LOGGING_REQUEST_MEMORY, "memory"),
        ] {
            if let Some(quantity) = self.property(property) {
                requests.insert(resource.to_string(), ::serde_json::json!(quantity));
            }
        }
        let mut logging = ::serde_json::Map::new();
        logging.insert(
            "name".to_string(),
            ::serde_json::json!(SUBMITTER_LOGGING_CONTAINER),
        );
        logging.insert("image".to_string(), ::serde_json::json!(self.submitter_image()));
        if !requests.is_empty() {
            logging.insert(
                "resources".to_string(),
                ::serde_json::json!({ "requests": ::serde_json::Value::Object(requests) }),
            );
        }
        ::serde_json::json!([
            {
                "name": SUBMITTER_CONTAINER,
                "image": self.submitter_image(),
            },
            ::serde_json::Value::Object(logging),
        ])
    }

    /// The `batch/v1` Job this run is, as the manifest the cluster's API server creates
    /// it from: one pod — the submitter — in the virtual cluster's namespace, labelled
    /// with the run and carrying exactly what the `emr-job-submitter` classification
    /// configured.
    #[must_use]
    pub fn job_manifest(&self) -> ::serde_json::Value {
        let mut labels = ::serde_json::Map::new();
        labels.insert(JOB_ID_LABEL.to_string(), ::serde_json::json!(self.job_run_id));
        labels.insert(
            VIRTUAL_CLUSTER_ID_LABEL.to_string(),
            ::serde_json::json!(self.virtual_cluster_id),
        );
        // The configured labels are written BESIDE the run's own: the two labels above
        // are what a client selects the run's pods by, so a configured label cannot take
        // either key over.
        let mut pod_labels = self.properties_under(SUBMITTER_LABEL_PREFIX);
        pod_labels.extend(labels.clone());
        let annotations = self.properties_under(SUBMITTER_ANNOTATION_PREFIX);
        let node_selector = self.properties_under(SUBMITTER_NODE_SELECTOR_PREFIX);
        let mut pod_spec = ::serde_json::Map::new();
        // The submitter submits the application and exits, so its containers are not
        // started again once they terminate.
        pod_spec.insert("restartPolicy".to_string(), ::serde_json::json!("Never"));
        if !node_selector.is_empty() {
            pod_spec.insert(
                "nodeSelector".to_string(),
                ::serde_json::Value::Object(node_selector),
            );
        }
        pod_spec.insert("containers".to_string(), self.containers());
        let mut pod_metadata = ::serde_json::Map::new();
        pod_metadata.insert("labels".to_string(), ::serde_json::Value::Object(pod_labels));
        if !annotations.is_empty() {
            pod_metadata.insert(
                "annotations".to_string(),
                ::serde_json::Value::Object(annotations),
            );
        }
        ::serde_json::json!({
            "apiVersion": "batch/v1",
            "kind": "Job",
            "metadata": {
                "name": self.job_run_id,
                "labels": ::serde_json::Value::Object(labels),
            },
            "spec": {
                // One submitter per run, and a submission that failed is not retried by
                // the Job: the run's own retry policy is what decides that.
                "completions": 1,
                "parallelism": 1,
                "backoffLimit": 0,
                "template": {
                    "metadata": ::serde_json::Value::Object(pod_metadata),
                    "spec": ::serde_json::Value::Object(pod_spec),
                },
            },
        })
    }
}

/// The `emr-job-submitter` properties `overrides` carries, as `(property, value)` pairs
/// in the order the walk read them.
///
/// `configurationOverrides.applicationConfiguration` is a list of classifications, each
/// of which may carry nested ones, so the walk descends into `configurations` as well:
/// the classification configures the submitter wherever in that tree it was stated. The
/// walk is BOUNDED by the properties it collects, so what it reads off a caller-supplied
/// tree cannot grow without end.
#[must_use]
pub fn submitter_properties(overrides: Option<&ConfigurationOverrides>) -> Vec<(String, String)> {
    let mut collected = Vec::new();
    let roots = overrides
        .and_then(|overrides| overrides.application_configuration.as_deref())
        .unwrap_or_default();
    collect_submitter_properties(roots, MAX_CONFIGURATION_DEPTH, &mut collected);
    collected
}

/// Walk one level of the classification tree, collecting the properties of every
/// `emr-job-submitter` entry in it.
///
/// The walk is bounded twice: by the properties already collected — once the cap is
/// reached nothing more is read, whatever the tree still holds — and by `depth`, the
/// levels of nesting it still descends, so a tree a request nested without end is read to
/// a fixed depth rather than to its own.
fn collect_submitter_properties(
    configurations: &[Configuration],
    depth: usize,
    collected: &mut Vec<(String, String)>,
) {
    let Some(deeper) = depth.checked_sub(1) else {
        return;
    };
    for configuration in configurations {
        if collected.len() >= MAX_SUBMITTER_PROPERTIES {
            return;
        }
        if configuration.classification == JOB_SUBMITTER_CLASSIFICATION {
            let properties = configuration.properties.iter().flatten();
            // The properties of one classification are a map, whose iteration order is
            // its own; the pairs are sorted so one submission always builds the same
            // pod.
            let mut pairs: Vec<(String, String)> = properties
                .map(|(property, value)| (property.clone(), value.clone()))
                .collect();
            pairs.sort();
            for pair in pairs {
                if collected.len() >= MAX_SUBMITTER_PROPERTIES {
                    return;
                }
                collected.push(pair);
            }
        }
        if let Some(nested) = configuration.configurations.as_deref() {
            collect_submitter_properties(nested, deeper, collected);
        }
    }
}

/// Create the run's Job — and with it its submitter pod — in the virtual cluster's
/// namespace, through the entry point the service that owns the cluster serves it
/// through.
///
/// Answers whether the Job was created. A cluster this emulator does not serve, and a
/// namespace or a Job name the cluster's own API server refuses, leave the cluster
/// exactly as it was: the control plane has accepted the run either way, so the refusal
/// is RECORDED rather than turned into a refusal of the submission — the run's own
/// state is what a caller reads the work's fate off.
pub fn create_submitter_job<Eng: Send + Sync + 'static>(
    engine: &Eng,
    submission: &JobSubmission,
) -> bool {
    let manifest = submission.job_manifest();
    let created = ::service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_jobs::create_cluster_job(
        engine,
        &submission.region,
        &submission.container_cluster_id,
        &submission.namespace,
        &manifest,
        ::std::time::SystemTime::now(),
    );
    match created {
        Ok(_) => true,
        Err(refusal) => {
            ::tracing::warn!(
                job_run = %submission.job_run_id,
                namespace = %submission.namespace,
                ?refusal,
                "the job run's Job could not be created on the container cluster"
            );
            false
        }
    }
}
