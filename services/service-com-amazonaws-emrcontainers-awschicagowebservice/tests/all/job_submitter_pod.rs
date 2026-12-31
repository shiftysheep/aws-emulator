// SPDX-License-Identifier: CC0-1.0

//! The IN-CLUSTER half of `StartJobRun`: the Kubernetes Job the run is, and the JOB
//! SUBMITTER POD that Job runs in the virtual cluster's namespace.
//!
//! Every call goes through the production path: this service is mounted in the real
//! `MultiServiceRouter` by the harness [`crate::virtual_cluster_job_run_loop::Emr`], with
//! Amazon EKS and Amazon EC2 mounted BESIDE it on the one shared engine
//! ([`Emr::with_container_clusters`]) exactly as the assembled emulator mounts them. The
//! container cluster was created through Amazon EKS's OWN API, and the Job and the pod a
//! case asserts are read back through that service's own readers — the very ones its
//! cluster API server answers `GET /apis/batch/v1/namespaces/{ns}/jobs/{name}` and
//! `GET /api/v1/namespaces/{ns}/pods` out of — so nothing asserted here is held by this
//! service.
//!
//! The rules under test, each asserted over a TABLE of submissions rather than one
//! request:
//!
//! 1. A job run is submitted INTO the Kubernetes namespace its virtual cluster maps onto:
//!    the run's Job is created there, named for the job run, and it runs one pod — the
//!    job submitter — which is OWNED by that Job as its controller and labelled with the
//!    job run it belongs to.
//! 2. The `emr-job-submitter` application configuration classification CONFIGURES that
//!    pod, and each of its properties is a `<prefix><key>` naming the member the value
//!    lands in: a `jobsubmitter.annotation.<key>` property is an annotation `<key>` of
//!    the pod and NOT a label, a `jobsubmitter.label.<key>` property is a label and not an
//!    annotation, and a `jobsubmitter.node.selector.<key>` property is an entry of the
//!    pod's `spec.nodeSelector`, which is what places it.
//!
//! The rows differ along what the rules generalise over: which prefixes the submission
//! uses, how many properties each carries, whether the classification is stated at the
//! top of `applicationConfiguration` or nested inside another, and whether the submission
//! names the classification at all.

use serde_json::{json, Value};

use crate::managed_endpoint_connection::create_container_cluster;
use crate::virtual_cluster_job_run_loop::{
    field, runnable_body, spark_submit_driver, text, Emr, REGION,
};

/// The label every in-cluster object of one job run carries, whose value is the run's own
/// id ([`service_com_amazonaws_emrcontainers_awschicagowebservice::state::JOB_ID_LABEL`]).
const JOB_ID_LABEL: &str = "emr-containers.amazonaws.com/job.id";

/// The label naming the virtual cluster the run was submitted to.
const VIRTUAL_CLUSTER_ID_LABEL: &str = "emr-containers.amazonaws.com/virtual-cluster-id";

/// The namespace the virtual cluster of this suite maps onto: one Kubernetes creates with
/// every cluster, so the registration is admitted on a namespace the cluster really holds.
const NAMESPACE: &str = "default";

/// The Job the namespace holds under `name`, as the service that owns the cluster reports
/// it, and `None` for a name it holds no Job under.
fn cluster_job(emr: &Emr, container_cluster: &str, name: &str) -> Option<Value> {
    let store = emr.container_cluster_store();
    let guard = store.lock();
    guard
        .kubernetes_api
        .get(&(REGION.to_string(), container_cluster.to_string()))?
        .objects
        .job_json(NAMESPACE, name)
        .ok()
}

/// The pods of the namespace, as that same service reports them.
fn cluster_pods(emr: &Emr, container_cluster: &str) -> Vec<Value> {
    let store = emr.container_cluster_store();
    let guard = store.lock();
    let Some(plane) = guard
        .kubernetes_api
        .get(&(REGION.to_string(), container_cluster.to_string()))
    else {
        return Vec::new();
    };
    let names: Vec<String> = plane
        .objects
        .namespaces
        .get(NAMESPACE)
        .map(|held| held.pods.keys().cloned().collect())
        .unwrap_or_default();
    names
        .iter()
        .filter_map(|name| plane.objects.pod_json(NAMESPACE, name).ok())
        .collect()
}

/// The pods of the namespace owned by the Job `job`, read off the `ownerReferences` each
/// pod carries.
fn pods_owned_by(emr: &Emr, container_cluster: &str, job: &str) -> Vec<Value> {
    cluster_pods(emr, container_cluster)
        .into_iter()
        .filter(|pod| {
            pod["metadata"]["ownerReferences"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .any(|owner| owner["kind"] == json!("Job") && owner["name"] == json!(job))
        })
        .collect()
}

/// One `StartJobRun` body carrying `configuration` as its
/// `configurationOverrides.applicationConfiguration`.
fn submission(token: &str, configuration: Option<Value>) -> Value {
    let mut body = runnable_body(token, spark_submit_driver());
    if let Some(configuration) = configuration {
        body["configurationOverrides"] = json!({"applicationConfiguration": configuration});
    }
    body
}

/// One `emr-job-submitter` classification carrying `properties`.
fn submitter_classification(properties: Value) -> Value {
    json!({"classification": "emr-job-submitter", "properties": properties})
}

/// RULE 1 and RULE 2 together: a submission creates the run's Job and its submitter pod,
/// and the classification's properties land in the member each prefix names.
#[tokio::test]
async fn a_job_run_creates_its_job_and_the_submitter_pod_it_configures() {
    let emr = Emr::with_container_clusters();
    let container_cluster = "eks-submitters";
    create_container_cluster(&emr, container_cluster, 2).await;
    let created = emr
        .send(
            "POST",
            "/virtualclusters",
            Some(json!({
                "name": "submitters",
                "clientToken": "tok-submitters",
                "containerProvider": {
                    "id": container_cluster,
                    "type": "EKS",
                    "info": {"eksInfo": {"namespace": NAMESPACE}},
                },
            })),
        )
        .await;
    let virtual_cluster = text(created.ok("the suite's virtual cluster"), "/id", "setup");

    // One row: the submission's application configuration, and what the submitter pod
    // must carry because of it.
    type Row = (&'static str, Option<Value>, Value, Value, Value, Value);
    // (the case, the applicationConfiguration the submission carries, the annotations the
    // pod must carry, the labels it must carry, the node selector it must carry, the
    // resource requests its logging container must carry)
    let rows: [Row; 7] = [
        (
            "a submission that names no application configuration at all",
            None,
            json!({}),
            json!({}),
            json!({}),
            json!({}),
        ),
        (
            "a classification that configures nothing",
            Some(json!([submitter_classification(json!({}))])),
            json!({}),
            json!({}),
            json!({}),
            json!({}),
        ),
        (
            "one annotation",
            Some(json!([submitter_classification(json!({
                "jobsubmitter.annotation.sidecar.istio.io/inject": "false",
            }))])),
            json!({"sidecar.istio.io/inject": "false"}),
            json!({}),
            json!({}),
            json!({}),
        ),
        (
            "one label",
            Some(json!([submitter_classification(json!({
                "jobsubmitter.label.team": "analytics",
            }))])),
            json!({}),
            json!({"team": "analytics"}),
            json!({}),
            json!({}),
        ),
        (
            "an annotation, a label and a node selector together",
            Some(json!([submitter_classification(json!({
                "jobsubmitter.annotation.owner": "data-platform",
                "jobsubmitter.label.tier": "submit",
                "jobsubmitter.node.selector.topology.kubernetes.io/zone": "us-west-2a",
            }))])),
            json!({"owner": "data-platform"}),
            json!({"tier": "submit"}),
            json!({"topology.kubernetes.io/zone": "us-west-2a"}),
            json!({}),
        ),
        (
            "the logging container's processor and memory requests",
            Some(json!([submitter_classification(json!({
                "jobsubmitter.logging.request.cores": "0.5",
                "jobsubmitter.logging.request.memory": "300Mi",
            }))])),
            json!({}),
            json!({}),
            json!({}),
            json!({"cpu": "0.5", "memory": "300Mi"}),
        ),
        (
            "the classification nested inside another one",
            Some(json!([{
                "classification": "spark-defaults",
                "properties": {"spark.executor.instances": "2"},
                "configurations": [submitter_classification(json!({
                    "jobsubmitter.annotation.nested-annotation": "yes",
                    "jobsubmitter.label.nested-label": "also",
                }))],
            }])),
            json!({"nested-annotation": "yes"}),
            json!({"nested-label": "also"}),
            json!({}),
            json!({}),
        ),
    ];
    for (index, (case, configuration, annotations, labels, node_selector, requests)) in
        rows.into_iter().enumerate()
    {
        let started = emr
            .start_job(
                &virtual_cluster,
                submission(&format!("tok-run-{index}"), configuration),
            )
            .await;
        let run = text(started.ok(case), "/id", case);

        // THE RUN'S JOB EXISTS IN THE NAMESPACE, as the cluster's owner reports it.
        let job = cluster_job(&emr, container_cluster, &run).unwrap_or_else(|| {
            panic!("case {case:?}: the namespace must hold a Job named for the job run {run:?}")
        });
        assert_eq!(
            (
                job["kind"].clone(),
                job["apiVersion"].clone(),
                job["metadata"]["namespace"].clone(),
                job["metadata"]["labels"][JOB_ID_LABEL].clone(),
            ),
            (
                json!("Job"),
                json!("batch/v1"),
                json!(NAMESPACE),
                json!(run),
            ),
            "case {case:?}: the run's Job is the cluster's own object, got {job}"
        );

        // AND IT RUNS ONE SUBMITTER POD, owned by that Job.
        let pods = pods_owned_by(&emr, container_cluster, &run);
        assert_eq!(
            pods.len(),
            1,
            "case {case:?}: the run's Job runs exactly one submitter pod, got {pods:?}"
        );
        let pod = pods[0].clone();
        let owner = pod["metadata"]["ownerReferences"][0].clone();
        assert_eq!(
            (
                owner["kind"].clone(),
                owner["name"].clone(),
                owner["uid"].clone(),
                owner["controller"].clone(),
            ),
            (
                json!("Job"),
                json!(run),
                job["metadata"]["uid"].clone(),
                json!(true),
            ),
            "case {case:?}: the submitter pod is owned by the run's own Job, got {pod}"
        );
        assert_eq!(
            (
                pod["metadata"]["labels"][JOB_ID_LABEL].clone(),
                pod["metadata"]["labels"][VIRTUAL_CLUSTER_ID_LABEL].clone(),
                pod["metadata"]["namespace"].clone(),
            ),
            (
                json!(run),
                json!(virtual_cluster),
                json!(NAMESPACE),
            ),
            "case {case:?}: the submitter pod names the run and its virtual cluster, got {pod}"
        );

        // EACH CONFIGURED PROPERTY IN ITS OWN MEMBER, and in no other.
        for (key, value) in annotations.as_object().into_iter().flatten() {
            assert_eq!(
                pod["metadata"]["annotations"][key],
                *value,
                "case {case:?}: {key:?} must be an annotation of the submitter pod, got {pod}"
            );
            assert!(
                pod["metadata"]["labels"][key].is_null(),
                "case {case:?}: {key:?} must NOT be a label of the submitter pod, got {pod}"
            );
        }
        for (key, value) in labels.as_object().into_iter().flatten() {
            assert_eq!(
                pod["metadata"]["labels"][key],
                *value,
                "case {case:?}: {key:?} must be a label of the submitter pod, got {pod}"
            );
            assert!(
                pod["metadata"]["annotations"][key].is_null(),
                "case {case:?}: {key:?} must NOT be an annotation of the submitter pod, got {pod}"
            );
        }
        for (key, value) in node_selector.as_object().into_iter().flatten() {
            assert_eq!(
                pod["spec"]["nodeSelector"][key],
                *value,
                "case {case:?}: {key:?} must place the submitter pod, got {pod}"
            );
        }
        // The CONTAINERS of the submitter pod: the submitter itself and the container
        // beside it that forwards what the run writes, which the logging properties size.
        let containers = pod["spec"]["containers"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let named: Vec<String> = containers
            .iter()
            .filter_map(|container| container["name"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            named,
            vec!["job-submitter".to_string(), "logging".to_string()],
            "case {case:?}: the submitter pod runs the submitter and its log forwarder, got {pod}"
        );
        let logging = containers
            .iter()
            .find(|container| container["name"] == json!("logging"))
            .cloned()
            .unwrap_or(Value::Null);
        for (key, value) in requests.as_object().into_iter().flatten() {
            assert_eq!(
                logging["resources"]["requests"][key],
                *value,
                "case {case:?}: the logging container must request {key:?}, got {pod}"
            );
        }
        if requests.as_object().is_none_or(::serde_json::Map::is_empty) {
            assert!(
                logging["resources"].is_null(),
                "case {case:?}: a submission that sizes nothing leaves the logging container \
                 unsized, got {pod}"
            );
        }
        // Every container runs the release image of the run, named by the repository and
        // tag AWS publishes it under.
        for container in &containers {
            assert_eq!(
                container["image"],
                json!("spark/emr-6.10.0-latest:latest"),
                "case {case:?}: the submitter pod runs the run's release image, got {pod}"
            );
        }
        // A property the submission did NOT carry is on nothing: a pod configured with
        // one annotation carries no other.
        let carried = pod["metadata"]["annotations"]
            .as_object()
            .map(::serde_json::Map::len)
            .unwrap_or_default();
        assert_eq!(
            carried,
            annotations.as_object().map(::serde_json::Map::len).unwrap_or_default(),
            "case {case:?}: the submitter pod carries exactly the configured annotations, got \
             {pod}"
        );

        // AND THE CONTROL PLANE STILL REPORTS THE RUN, with the overrides it stored.
        let described = emr.describe_job(&virtual_cluster, &run).await;
        let body = described.ok(case).clone();
        assert_eq!(
            field(&body, "/jobRun/id", case).clone(),
            json!(run),
            "case {case:?}: the run reads back under its own id, got {body}"
        );
    }
}

/// RULE 1, the other way round: a virtual cluster whose container provider names NO
/// namespace has nowhere in the cluster to run a submitter, so a run on it creates no
/// object in the cluster at all — and the control plane still accepts the run.
#[tokio::test]
async fn a_run_on_a_cluster_that_maps_onto_no_namespace_creates_nothing_in_the_cluster() {
    let emr = Emr::with_container_clusters();
    let container_cluster = "eks-no-namespace";
    create_container_cluster(&emr, container_cluster, 2).await;
    let created = emr
        .send(
            "POST",
            "/virtualclusters",
            Some(json!({
                "name": "no-namespace",
                "clientToken": "tok-no-namespace",
                "containerProvider": {"id": container_cluster, "type": "EKS"},
            })),
        )
        .await;
    let virtual_cluster = text(created.ok("a provider naming no namespace"), "/id", "setup");
    let before = cluster_pods(&emr, container_cluster).len();
    let started = emr
        .start_job(
            &virtual_cluster,
            submission("tok-no-namespace-run", None),
        )
        .await;
    let run = text(started.ok("a run on a cluster mapping onto no namespace"), "/id", "run");
    assert_eq!(
        cluster_pods(&emr, container_cluster).len(),
        before,
        "a run with no namespace to run in creates no pod in the cluster"
    );
    assert!(
        cluster_job(&emr, container_cluster, &run).is_none(),
        "a run with no namespace to run in creates no Job in the cluster"
    );
    let described = emr.describe_job(&virtual_cluster, &run).await;
    assert_eq!(
        field(
            described.ok("the accepted run"),
            "/jobRun/id",
            "the accepted run"
        )
        .clone(),
        json!(run),
        "the control plane accepts the run either way"
    );
}
