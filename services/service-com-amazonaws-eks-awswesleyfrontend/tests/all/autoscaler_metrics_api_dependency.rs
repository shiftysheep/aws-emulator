// SPDX-License-Identifier: CC0-1.0

//! Where a cluster's HORIZONTAL POD AUTOSCALER controller reads the usage it decides on:
//! the METRICS API, which is an add-on's and not the API server's.
//!
//! The RULE under test: **a resource metric is read from the metrics API, and "the
//! Metrics API … is only available if the metrics-server add-on is deployed in the
//! cluster" — so on a cluster that serves no metrics API the autoscaler controller can
//! get NO resource metric at all, whatever that target's pods are doing: it reports
//! `ScalingActive` false with the reason it words a resource metric it could not get,
//! carries no reading for the resource in `status.currentMetrics`, reports the replica
//! count it OBSERVED on the target, and leaves that target's own `spec.replicas` exactly
//! where it stood. Install the add-on that serves the API, and the same autoscaler over
//! the same target measures those pods and moves the count inside its bounds.**
//!
//! That is what a client observes on a real cluster: `kubectl top` reports the API as
//! unavailable until the add-on is installed, and an autoscaler on such a cluster never
//! acts — the controller and that API answer off the ONE reading this cluster takes, so
//! neither can see a figure the other cannot. The suite asserts both halves together: the
//! metrics collection's own answer and the autoscaler's verdict, before and after the
//! install.
//!
//! The rows differ along what the rule generalises over: what the target's containers are
//! DOING (a loop with no end of its own, which is work the cluster observes, and a program
//! that ends, which is not), the shape of the metric target the autoscaler states (a share
//! of the request, and an absolute usage per pod), and the bounds it is held between.
//!
//! Nothing here waits a span out or asserts on elapsed time: every settled state is
//! reached by LOOKING AGAIN until it holds or a generous deadline passes.

use serde_json::{json, Value};

use crate::kubernetes_api::{dial, dial_until, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::kubernetes_metrics_api::serving_metrics_api;

/// The namespace the objects of this suite live in.
const NAMESPACE: &str = "default";

/// The image every pod here runs: a reference no registry this emulator holds answers
/// for, so nothing is decided about the pull and what is measured is what the container's
/// own program and request say.
const IMAGE: &str = "registry.example.com/web:1";

/// The container those pods declare.
const CONTAINER: &str = "web";

/// What one container of a measurable target asks for.
const CPU_REQUEST: &str = "100m";
const MEMORY_REQUEST: &str = "64Mi";

/// A loop with no end of its own — work the cluster goes on observing — and a program that
/// ends, which is none.
const LOADED_PROGRAM: [&str; 3] = ["sh", "-c", "while true; do : ; done"];
const IDLE_PROGRAM: [&str; 3] = ["sh", "-c", "echo served"];

/// The reason the controller words a resource metric it could not get with, as
/// `HorizontalPodAutoscalerStatus` carries it, and the condition that says whether it can
/// compute a count at all.
const FAILED_GET_RESOURCE_METRIC: &str = "FailedGetResourceMetric";
const SCALING_ACTIVE: &str = "ScalingActive";

/// The collection of the metrics API a client reads a pod's usage from, which is the same
/// reading the controller acts on.
fn pod_metrics_path() -> String {
    format!("/apis/metrics.k8s.io/v1beta1/namespaces/{NAMESPACE}/pods")
}

fn deployments_path() -> String {
    format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments")
}

fn autoscalers_path() -> String {
    format!("/apis/autoscaling/v2/namespaces/{NAMESPACE}/horizontalpodautoscalers")
}

/// One row of the table.
struct Row {
    case: &'static str,
    cluster: &'static str,
    /// Whether the target's container runs a program with no end of its own.
    loaded: bool,
    /// The metric target the autoscaler states, as the group declares one.
    metric: fn() -> Value,
    minimum: u64,
    maximum: u64,
    /// The count the autoscaler settles the target at once the API is served: the upper
    /// bound for a target doing work above the figure it targets, and the lower one for a
    /// target doing none.
    settles_at: u64,
}

/// A Deployment of one replica whose container runs `program` and asks for CPU and memory.
fn deployment(name: &str, program: [&str; 3]) -> Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": name },
        "spec": {
            "replicas": 1,
            "selector": { "matchLabels": { "app": name } },
            "template": {
                "metadata": { "labels": { "app": name } },
                "spec": {
                    "restartPolicy": "Always",
                    "containers": [{
                        "name": CONTAINER,
                        "image": IMAGE,
                        "command": program,
                        "resources": {
                            "requests": { "cpu": CPU_REQUEST, "memory": MEMORY_REQUEST },
                        },
                    }],
                },
            },
        },
    })
}

/// An autoscaler over the Deployment `target` with the bounds and metric source stated.
///
/// It states a scale-down stabilization window of zero, so a recommendation to take the
/// count back in is acted on rather than held against the previous five minutes of them.
fn autoscaler(name: &str, target: &str, minimum: u64, maximum: u64, metric: Value) -> Value {
    json!({
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": name },
        "spec": {
            "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": target },
            "minReplicas": minimum,
            "maxReplicas": maximum,
            "behavior": { "scaleDown": { "stabilizationWindowSeconds": 0 } },
            "metrics": [metric],
        },
    })
}

/// A metric source over the CPU the target's pods use, as a SHARE of what they requested.
fn cpu_utilization_metric() -> Value {
    json!({
        "type": "Resource",
        "resource": { "name": "cpu", "target": { "type": "Utilization", "averageUtilization": 60 } },
    })
}

/// The same resource, as an absolute usage one pod averages.
fn cpu_average_value_metric() -> Value {
    json!({
        "type": "Resource",
        "resource": { "name": "cpu", "target": { "type": "AverageValue", "averageValue": "50m" } },
    })
}

/// The condition `condition` of the autoscaler `read` reports, and `None` for one it does
/// not report at all.
fn condition(read: &ApiAnswer, condition: &str) -> Option<Value> {
    read.body["status"]["conditions"]
        .as_array()?
        .iter()
        .find(|held| held["type"] == json!(condition))
        .cloned()
}

/// The autoscaler `name` read until `holds` is true of it.
async fn autoscaler_until<Holds>(
    config: &Kubeconfig,
    case: &str,
    what: &str,
    name: &str,
    holds: Holds,
) -> ApiAnswer
where
    Holds: Fn(&ApiAnswer) -> bool,
{
    dial_until(
        config,
        case,
        what,
        &format!("{}/{name}", autoscalers_path()),
        holds,
    )
    .await
}

/// RULE: see the module docs — an autoscaler decides on the metrics API its cluster
/// serves, and a cluster serving none is one it can decide nothing on.
#[tokio::test]
async fn an_autoscaler_decides_on_the_metrics_api_its_cluster_serves() {
    let rows: &[Row] = &[
        Row {
            case: "a working target, a share of its request, bounds 1..4",
            cluster: "hpa-metrics-utilization",
            loaded: true,
            metric: cpu_utilization_metric,
            minimum: 1,
            maximum: 4,
            settles_at: 4,
        },
        Row {
            case: "a working target, an absolute usage per pod, bounds 2..3",
            cluster: "hpa-metrics-average-value",
            loaded: true,
            metric: cpu_average_value_metric,
            minimum: 2,
            maximum: 3,
            settles_at: 3,
        },
        Row {
            case: "an idle target, a share of its request, bounds 1..3",
            cluster: "hpa-metrics-idle",
            loaded: false,
            metric: cpu_utilization_metric,
            minimum: 1,
            maximum: 3,
            settles_at: 1,
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, engine, config) = published_cluster(row.cluster).await;
        active_nodegroup(&router, row.cluster, "workers").await;
        register_nodes(
            &engine,
            row.cluster,
            "workers",
            &[
                instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
                instance("i-0bbb2222bbb2222bb", "us-west-2b", "m5.large", "10.0.2.22"),
            ],
        );

        let program = match row.loaded {
            true => LOADED_PROGRAM,
            false => IDLE_PROGRAM,
        };
        let created = dial(
            &config,
            case,
            "POST",
            &deployments_path(),
            Some(&deployment("target", program)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the target Deployment must be created, got {created:?}"
        );
        let created = dial(
            &config,
            case,
            "POST",
            &autoscalers_path(),
            Some(&autoscaler(
                "target-hpa",
                "target",
                row.minimum,
                row.maximum,
                (row.metric)(),
            )),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the autoscaler must be created, got {created:?}"
        );

        // WITHOUT the add-on: the metrics collection holds nothing to read, and the
        // controller reports the metric it could not get rather than a decision taken on
        // one.
        let unserved = dial(&config, case, "GET", &pod_metrics_path(), None).await;
        assert_eq!(
            unserved.status, 404,
            "case {case:?}: a cluster running no metrics server serves no pod metrics, got \
             {unserved:?}"
        );
        let blocked = autoscaler_until(
            &config,
            case,
            "the controller to report the resource metric it could not get",
            "target-hpa",
            |read| {
                read.status == 200
                    && condition(read, SCALING_ACTIVE)
                        .is_some_and(|held| held["reason"] == json!(FAILED_GET_RESOURCE_METRIC))
            },
        )
        .await;
        assert_eq!(
            condition(&blocked, SCALING_ACTIVE).map(|held| held["status"].clone()),
            Some(json!("False")),
            "case {case:?}: the controller reports it cannot compute a count, got {blocked:?}"
        );
        assert_eq!(
            blocked.body["status"]["currentMetrics"],
            Value::Null,
            "case {case:?}: no reading is carried for a metric nothing could be got for, got \
             {blocked:?}"
        );
        assert_eq!(
            blocked.body["status"]["currentReplicas"],
            json!(1),
            "case {case:?}: the count the controller observed on the target is reported, got \
             {blocked:?}"
        );
        let held = dial(
            &config,
            case,
            "GET",
            &format!("{}/target", deployments_path()),
            None,
        )
        .await;
        assert_eq!(
            held.body["spec"]["replicas"],
            json!(1),
            "case {case:?}: the target's own count is left exactly where it stood, got {held:?}"
        );

        // WITH the add-on: the same API answers, and the same autoscaler over the same
        // target decides on what it reports.
        serving_metrics_api(&router, row.cluster).await;
        let served = dial_until(
            &config,
            case,
            "the metrics collection to be served once the add-on runs",
            &pod_metrics_path(),
            |read| read.status == 200,
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: a cluster running the add-on serves pod metrics, got {served:?}"
        );
        let decided = autoscaler_until(
            &config,
            case,
            "the controller to decide the count on the metrics it can now get",
            "target-hpa",
            |read| {
                read.status == 200
                    && read.body["status"]["desiredReplicas"] == json!(row.settles_at)
                    && read.body["status"]["currentReplicas"] == json!(row.settles_at)
                    // The decision under test is one taken ON a reading, so the wait is
                    // for a sync that carries one: the counts above are what an idle
                    // target already reports while nothing could be got for it.
                    && read.body["status"]["currentMetrics"][0]["resource"]["name"]
                        == json!("cpu")
            },
        )
        .await;
        assert_eq!(
            decided.body["status"]["currentReplicas"],
            json!(row.settles_at),
            "case {case:?}: the count the decision chose is the one the target runs, got \
             {decided:?}"
        );
        assert_eq!(
            decided.body["status"]["currentMetrics"][0]["resource"]["name"],
            json!("cpu"),
            "case {case:?}: the reading the decision was taken on is reported, got {decided:?}"
        );
        let moved = dial(
            &config,
            case,
            "GET",
            &format!("{}/target", deployments_path()),
            None,
        )
        .await;
        assert_eq!(
            moved.body["spec"]["replicas"],
            json!(row.settles_at),
            "case {case:?}: the chosen count is written to the target itself, got {moved:?}"
        );
    }
}
