// SPDX-License-Identifier: CC0-1.0

//! The `batch/v1` JOBS a cluster's API server serves, and the pods one runs.
//!
//! The RULE under test: a Job created in a namespace of a cluster is an object that
//! cluster HOLDS — discoverable in its group, readable back as the server stored it —
//! and it is BACKED by the pods it runs: it creates one pod per completion from its own
//! `spec.template`, each of them a pod of the namespace, each carrying the template's
//! own labels and annotations plus the labels the Job controller puts on the pods it
//! runs, and each naming the Job in `metadata.ownerReferences` as its CONTROLLER.
//! Deleting the Job takes those pods with it.
//!
//! The suite drives that over a TABLE whose rows differ along what the rule generalises
//! over: how many pods the Job runs (its `completions`, stated and left out), and
//! whether its pod template carries labels, annotations, both or neither — so a Job
//! whose template says nothing about metadata is as much under test as one that says
//! everything.
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with, and the
//! cluster comes from `kubernetes_cluster_resources.rs`: every assertion is read off
//! what the SERVED address answered.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::published_cluster;

/// How long a polled condition is given before the case fails. Generous: the spans
/// these cases wait out are the service's own, and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often the condition is looked at again while waiting for it.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace Kubernetes creates with a cluster, which every case runs in.
const NAMESPACE: &str = "default";

/// The labels the Job controller puts on every pod it runs, whatever the template said:
/// the Job's name and the Job's uid, each in the group-qualified form current
/// Kubernetes writes and the unqualified one it writes beside it.
const CONTROLLER_LABELS: [&str; 2] = ["batch.kubernetes.io/job-name", "job-name"];
/// See [`CONTROLLER_LABELS`].
const CONTROLLER_UID_LABELS: [&str; 2] = [
    "batch.kubernetes.io/controller-uid",
    "controller-uid",
];

/// One Job manifest: `completions` pods of a template carrying `labels` and
/// `annotations`.
fn job(name: &str, completions: Option<u64>, labels: &Value, annotations: &Value) -> Value {
    let mut metadata = json!({});
    if !labels.is_null() {
        metadata["labels"] = labels.clone();
    }
    if !annotations.is_null() {
        metadata["annotations"] = annotations.clone();
    }
    let mut spec = json!({
        "template": {
            "metadata": metadata,
            "spec": {
                "restartPolicy": "Never",
                "containers": [{
                    "name": "work",
                    "image": "public.ecr.aws/docker/library/busybox:1.36",
                }],
            },
        },
    });
    if let Some(completions) = completions {
        spec["completions"] = json!(completions);
    }
    json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": { "name": name },
        "spec": spec,
    })
}

/// The pods of the namespace whose name begins with `prefix`.
async fn pods_named(config: &Kubeconfig, case: &str, prefix: &str) -> Vec<Value> {
    let listed = dial(
        config,
        case,
        "GET",
        &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the namespace's pods must be served, got {listed:?}"
    );
    listed.body["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|pod| {
            pod["metadata"]["name"]
                .as_str()
                .is_some_and(|name| name.starts_with(prefix))
        })
        .cloned()
        .collect()
}

/// Poll until the namespace holds exactly `count` pods of `prefix`, and answer them.
async fn pods_of(config: &Kubeconfig, case: &str, prefix: &str, count: usize) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = pods_named(config, case, prefix).await;
        if held.len() == count {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {count} pods of {prefix:?}, got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the group is DISCOVERABLE — a client resolves the kind it was asked for
/// against the group's own documents before it addresses anything, so a server that
/// serves Jobs names them there.
#[tokio::test]
async fn the_batch_group_is_discoverable() {
    let (_router, _engine, config) = published_cluster("batch-discovery").await;
    // (the case, the path, the pointer into the answer, what it must carry)
    let rows: [(&str, &str, &str, Value); 3] = [
        (
            "the group itself",
            "/apis/batch",
            "preferredVersion",
            json!({ "groupVersion": "batch/v1", "version": "v1" }),
        ),
        (
            "the group's one served version",
            "/apis/batch/v1",
            "groupVersion",
            json!("batch/v1"),
        ),
        (
            "the groups the server serves beside the core API",
            "/apis",
            "kind",
            json!("APIGroupList"),
        ),
    ];
    for (case, path, pointer, expected) in rows {
        let read = dial(&config, case, "GET", path, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: {path} must be served, got {read:?}"
        );
        assert_eq!(
            read.body[pointer], expected,
            "case {case:?}: expected {pointer} to be {expected}, got {read:?}"
        );
    }
    // The resource itself, in the version document a client resolves `Job` against.
    let resources = dial(&config, "the group's resources", "GET", "/apis/batch/v1", None).await;
    let jobs = resources.body["resources"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|resource| resource["name"] == json!("jobs"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        (jobs["kind"].clone(), jobs["namespaced"].clone()),
        (json!("Job"), json!(true)),
        "the group must name the namespaced `jobs` resource, got {resources:?}"
    );
    // And the group is listed among the ones the server serves at all.
    let groups = dial(&config, "the group list", "GET", "/apis", None).await;
    assert!(
        groups.body["groups"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .any(|group| group["name"] == json!("batch")),
        "the batch group must be listed at /apis, got {groups:?}"
    );
}

/// RULE: a Job runs one pod per completion, each from its own template, each owned by
/// the Job and labelled by its controller — and deleting the Job takes them away.
#[tokio::test]
async fn a_job_runs_the_pods_its_template_describes() {
    let (_router, _engine, config) = published_cluster("batch-jobs").await;

    // (the case, the completions the manifest states, the template's labels, the
    // template's annotations, how many pods the Job runs)
    let rows: [(&str, Option<u64>, Value, Value, usize); 4] = [
        (
            "a Job stating no completions, whose template says nothing about metadata",
            None,
            Value::Null,
            Value::Null,
            1,
        ),
        (
            "one completion, a labelled template",
            Some(1),
            json!({ "app": "one" }),
            Value::Null,
            1,
        ),
        (
            "two completions, an annotated template",
            Some(2),
            Value::Null,
            json!({ "note": "two" }),
            2,
        ),
        (
            "three completions, a template carrying labels and annotations",
            Some(3),
            json!({ "app": "three", "tier": "batch" }),
            json!({ "note": "three", "owner": "suite" }),
            3,
        ),
    ];
    for (index, (case, completions, labels, annotations, expected)) in rows.into_iter().enumerate() {
        let name = format!("work-{index}");
        let created = dial(
            &config,
            case,
            "POST",
            &format!("/apis/batch/v1/namespaces/{NAMESPACE}/jobs"),
            Some(&job(&name, completions, &labels, &annotations)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected 201 from the create, got {created:?}"
        );
        // THE JOB IS AN OBJECT THE CLUSTER HOLDS, read back as the server stored it.
        let read = dial(
            &config,
            case,
            "GET",
            &format!("/apis/batch/v1/namespaces/{NAMESPACE}/jobs/{name}"),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the Job must be readable back, got {read:?}"
        );
        assert_eq!(
            (
                read.body["kind"].clone(),
                read.body["apiVersion"].clone(),
                read.body["metadata"]["namespace"].clone(),
                read.body["spec"]["completions"].clone(),
            ),
            (
                json!("Job"),
                json!("batch/v1"),
                json!(NAMESPACE),
                json!(expected),
            ),
            "case {case:?}: the Job reads back as the server stored it, got {read:?}"
        );
        let uid = read.body["metadata"]["uid"].clone();
        // AND IT IS BACKED BY ITS PODS: one per completion, in the namespace.
        let pods = pods_of(&config, case, &format!("{name}-"), expected).await;
        for pod in &pods {
            let owners = pod["metadata"]["ownerReferences"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                owners.len(),
                1,
                "case {case:?}: a pod a Job runs has exactly one owner, got {pod}"
            );
            assert_eq!(
                (
                    owners[0]["kind"].clone(),
                    owners[0]["apiVersion"].clone(),
                    owners[0]["name"].clone(),
                    owners[0]["uid"].clone(),
                    owners[0]["controller"].clone(),
                ),
                (
                    json!("Job"),
                    json!("batch/v1"),
                    json!(name),
                    uid.clone(),
                    json!(true),
                ),
                "case {case:?}: the owner is the Job that runs the pod, got {pod}"
            );
            // The controller's own labels, whatever the template said.
            for label in CONTROLLER_LABELS {
                assert_eq!(
                    pod["metadata"]["labels"][label],
                    json!(name),
                    "case {case:?}: the pod carries {label} of its Job, got {pod}"
                );
            }
            for label in CONTROLLER_UID_LABELS {
                assert_eq!(
                    pod["metadata"]["labels"][label], uid,
                    "case {case:?}: the pod carries {label} of its Job, got {pod}"
                );
            }
            // The template's own labels and annotations, each in the member the
            // template put it in and in no other.
            for (key, value) in labels.as_object().into_iter().flatten() {
                assert_eq!(
                    pod["metadata"]["labels"][key],
                    *value,
                    "case {case:?}: the template's label {key:?} is a label of the pod, got {pod}"
                );
                assert!(
                    pod["metadata"]["annotations"][key].is_null(),
                    "case {case:?}: the template's label {key:?} is NOT an annotation, got {pod}"
                );
            }
            for (key, value) in annotations.as_object().into_iter().flatten() {
                assert_eq!(
                    pod["metadata"]["annotations"][key],
                    *value,
                    "case {case:?}: the template's annotation {key:?} is an annotation of the \
                     pod, got {pod}"
                );
                assert!(
                    pod["metadata"]["labels"][key].is_null(),
                    "case {case:?}: the template's annotation {key:?} is NOT a label, got {pod}"
                );
            }
        }
        // The Job's STATUS is counted off those pods rather than echoed back.
        let counted = dial(
            &config,
            case,
            "GET",
            &format!("/apis/batch/v1/namespaces/{NAMESPACE}/jobs/{name}"),
            None,
        )
        .await;
        let reported = ["active", "succeeded", "failed"]
            .into_iter()
            .filter_map(|member| counted.body["status"][member].as_u64())
            .sum::<u64>();
        assert_eq!(
            usize::try_from(reported).unwrap_or_default(),
            pods.len(),
            "case {case:?}: the Job accounts for every pod it runs, got {counted:?}"
        );
        // AND DELETING THE JOB TAKES ITS PODS WITH IT.
        let deleted = dial(
            &config,
            case,
            "DELETE",
            &format!("/apis/batch/v1/namespaces/{NAMESPACE}/jobs/{name}"),
            None,
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: the Job must be deletable, got {deleted:?}"
        );
        let left = pods_named(&config, case, &format!("{name}-")).await;
        assert!(
            left.is_empty(),
            "case {case:?}: deleting the Job takes its pods away, got {left:?}"
        );
        let gone = dial(
            &config,
            case,
            "GET",
            &format!("/apis/batch/v1/namespaces/{NAMESPACE}/jobs/{name}"),
            None,
        )
        .await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: a deleted Job is no object of the cluster, got {gone:?}"
        );
    }
}

/// RULE: a Job the API server cannot admit creates nothing — a namespace the cluster
/// does not hold, a Job whose template describes no workload, and a second Job of a
/// name the namespace already carries.
#[tokio::test]
async fn a_job_the_server_cannot_admit_creates_nothing() {
    let (_router, _engine, config) = published_cluster("batch-refusals").await;
    let admitted = dial(
        &config,
        "the Job the refusals are judged beside",
        "POST",
        &format!("/apis/batch/v1/namespaces/{NAMESPACE}/jobs"),
        Some(&job("taken", Some(1), &Value::Null, &Value::Null)),
    )
    .await;
    assert_eq!(
        admitted.status, 201,
        "the first Job must be created, got {admitted:?}"
    );

    // (the case, the namespace, the manifest, the status the server refuses it with,
    // how many pods of that name the namespace holds afterwards — none, except where
    // the name is the one the admitted Job above already runs a pod under)
    let rows: [(&str, &str, Value, u16, usize); 3] = [
        (
            "a namespace the cluster does not hold",
            "no-such-namespace",
            job("elsewhere", Some(1), &Value::Null, &Value::Null),
            404,
            0,
        ),
        (
            "a template that describes no workload",
            NAMESPACE,
            json!({
                "apiVersion": "batch/v1",
                "kind": "Job",
                "metadata": { "name": "empty" },
                "spec": {},
            }),
            422,
            0,
        ),
        (
            "a Job of a name the namespace already carries",
            NAMESPACE,
            job("taken", Some(1), &Value::Null, &Value::Null),
            409,
            1,
        ),
    ];
    for (case, namespace, manifest, status, left_over) in rows {
        let refused = dial(
            &config,
            case,
            "POST",
            &format!("/apis/batch/v1/namespaces/{namespace}/jobs"),
            Some(&manifest),
        )
        .await;
        assert_eq!(
            refused.status, status,
            "case {case:?}: expected HTTP {status} from the create, got {refused:?}"
        );
        let name = manifest["metadata"]["name"].as_str().unwrap_or_default();
        let left = pods_named(&config, case, &format!("{name}-")).await;
        assert_eq!(
            left.len(),
            left_over,
            "case {case:?}: a refused create runs no pod of its own, expected {left_over} pods \
             of {name:?}, got {left:?}"
        );
    }
}
