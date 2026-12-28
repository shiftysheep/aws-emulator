// SPDX-License-Identifier: CC0-1.0

//! TWO autoscalers over TWO targets on ONE cluster, read at the SAME INSTANT: the verdict
//! the controller reaches is per-object, so a target it can measure is scaled out while a
//! target it cannot is left alone and says why.
//!
//! The RULE under test: **the controller decides each autoscaler from the pods of ITS OWN
//! target — "the HPA … uses the pod's requests to compute the utilisation" — so, on one
//! cluster under one load, an autoscaler whose target's containers declare a request for the
//! metric's resource is scaled by the measured share of that request and reports
//! `ScalingActive` true with a reading of that resource, while an autoscaler whose target
//! declares no request for it reports `ScalingActive` FALSE with the reason the controller
//! words a metric it could not get, reports NO reading of that resource, keeps the observed
//! count its target runs (never zero), and leaves that target's pod set exactly as it was.
//! Neither verdict is reached for the other: both stand at the same instant on the same
//! cluster.**
//!
//! What this adds to the suites beside it — `kubernetes_autoscalers.rs`, which drives a
//! measurable target and an unmeasurable one in tests of their OWN, and
//! `data_plane_flows_reach_a_verdict_in_one_session.rs`, which drives them one after the
//! other — is the DIFFERENTIAL: both arms live together in one namespace of one cluster
//! whose metrics API the installed `metrics-server` add-on serves, under the same load, and
//! the blocked arm's verdict is read at the instant the measurable one is observed scaled
//! out. A cluster that answered the two arms correctly only when they were driven apart —
//! because one arm's measurement leaked into the other's reading, or because a target
//! nothing could be measured for was scaled by the load its neighbour was under — would pass
//! those suites and fail this one.
//!
//! The rows differ along what the rule generalises over: the CPU the measurable target
//! requests, the share of that request the autoscalers target, the bounds they state (so the
//! observed count the blocked arm keeps is not always one), and what the blocked target
//! declares instead of a CPU request (a memory request only, and no `resources` at all).
//!
//! Every settled state is reached by LOOKING AGAIN until it holds or a generous deadline
//! passes — through the crate's one data-plane poll ([`crate::kubernetes_api::dial_until`]),
//! so the cadence cannot drift from the suites beside it; nothing here waits a span out or
//! asserts on elapsed time.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_lifecycle::{create_addon, describe_addon};
use crate::kubernetes_api::{
    dial, dial_until, ApiAnswer, Kubeconfig, DIAL_DEADLINE, DIAL_POLL_INTERVAL,
};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// The namespace both arms of a row live in, which is what makes them neighbours.
const NAMESPACE: &str = "default";

/// The add-on that serves the cluster's metrics API, which is the surface the readings the
/// controller acts on are published at.
const METRICS_ADDON: &str = "metrics-server";

/// The image every pod of this suite runs: a reference no registry this emulator holds
/// answers for, so nothing is decided about the pull and what is measured is what the
/// container's own program and request say.
const IMAGE: &str = "registry.example.com/web:1";

/// The container both arms declare.
const CONTAINER: &str = "web";

/// The program both arms run: a loop with no end of its own, which is work the cluster
/// observes — the same load on both targets.
const LOADED_PROGRAM: [&str; 3] = ["sh", "-c", "while true; do : ; done"];

/// The memory one container of either arm asks for, which is a request neither autoscaler
/// measures: both state a CPU metric, so the blocked arm declaring memory alone declares
/// nothing the metric can be computed from.
const MEMORY_REQUEST: &str = "64Mi";

/// The condition that says whether the controller could compute a count, and the two
/// reasons it words that with: `HorizontalPodAutoscalerStatus$conditions` carries
/// `ScalingActive`, `FailedGetResourceMetric` for a resource metric it could not get and
/// `ValidMetricFound` for one it could.
const SCALING_ACTIVE: &str = "ScalingActive";
const FAILED_GET_RESOURCE_METRIC: &str = "FailedGetResourceMetric";
const VALID_METRIC_FOUND: &str = "ValidMetricFound";

/// One row: the two arms and the bounds and share both autoscalers state.
struct Row {
    case: &'static str,
    /// The names the row's objects carry, which keep the rows apart on one cluster.
    measurable: &'static str,
    blocked: &'static str,
    /// `resources.requests.cpu` of the measurable arm's container.
    cpu_request: &'static str,
    /// The share of that request both autoscalers target.
    targeted_share: i64,
    /// The bounds both autoscalers state, which is also the count each target starts at.
    minimum: u64,
    maximum: u64,
    /// Whether the blocked arm's container declares a memory request; the other row
    /// declares no `resources` member at all.
    blocked_requests_memory: bool,
}

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a tenth of a core requested, targeted at 60% of it, between one and four",
        measurable: "measurable-tenth",
        blocked: "blocked-memory",
        cpu_request: "100m",
        targeted_share: 60,
        minimum: 1,
        maximum: 4,
        blocked_requests_memory: true,
    },
    Row {
        case: "half a core requested, targeted at 80% of it, between two and five",
        measurable: "measurable-half",
        blocked: "blocked-bare",
        cpu_request: "500m",
        targeted_share: 80,
        minimum: 2,
        maximum: 5,
        blocked_requests_memory: false,
    },
];

fn autoscalers_path() -> String {
    format!("/apis/autoscaling/v2/namespaces/{NAMESPACE}/horizontalpodautoscalers")
}

fn deployments_path() -> String {
    format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments")
}

/// A Deployment of `replicas` replicas running the loaded program, declaring the resource
/// requests `requests` names.
fn deployment(name: &str, replicas: u64, requests: Option<Value>) -> Value {
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "command": LOADED_PROGRAM,
    });
    if let Some(requests) = requests {
        container["resources"] = json!({ "requests": requests });
    }
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": name },
        "spec": {
            "replicas": replicas,
            "selector": { "matchLabels": { "app": name } },
            "template": {
                "metadata": { "labels": { "app": name } },
                "spec": {
                    "restartPolicy": "Always",
                    "containers": [container],
                },
            },
        },
    })
}

/// An autoscaler over the Deployment `target`, stating `minimum`..`maximum` and a CPU
/// utilisation target of `share`.
fn autoscaler(name: &str, target: &str, minimum: u64, maximum: u64, share: i64) -> Value {
    json!({
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": name },
        "spec": {
            "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": target },
            "minReplicas": minimum,
            "maxReplicas": maximum,
            "metrics": [{
                "type": "Resource",
                "resource": {
                    "name": "cpu",
                    "target": { "type": "Utilization", "averageUtilization": share },
                },
            }],
        },
    })
}

/// The condition `named` of the autoscaler `read` reports, and `None` for one it does not
/// report at all.
fn condition(read: &ApiAnswer, named: &str) -> Option<Value> {
    read.body["status"]["conditions"]
        .as_array()?
        .iter()
        .find(|held| held["type"] == json!(named))
        .cloned()
}

/// The share of its request the autoscaler `read` reports as measured for `cpu`, and `None`
/// where it reports no reading of that resource at all.
fn measured_share(read: &ApiAnswer) -> Option<i64> {
    read.body["status"]["currentMetrics"]
        .as_array()?
        .iter()
        .find(|metric| metric["resource"]["name"] == json!("cpu"))?["resource"]["current"]
        ["averageUtilization"]
        .as_i64()
}

/// The names of the pods the workload `workload` runs, as a client reads them: the pods
/// carrying its own label.
async fn pod_names(config: &Kubeconfig, case: &str, workload: &str) -> Vec<String> {
    let listed = dial(
        config,
        case,
        "GET",
        &format!("/api/v1/namespaces/{NAMESPACE}/pods?labelSelector=app%3D{workload}"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the pods of {workload:?} must be listed, got {listed:?}"
    );
    let mut names: Vec<String> = listed.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|pod| pod["metadata"]["name"].as_str().map(str::to_string))
        .collect();
    names.sort();
    names
}

/// The containers the cluster's metrics API reports a CPU reading for among the pods `pods`
/// names — the pods of one workload, taken from its own label rather than from a name prefix,
/// so two workloads cannot be read for one another.
async fn measured_containers(config: &Kubeconfig, case: &str, pods: &[String]) -> usize {
    let read = dial(
        config,
        case,
        "GET",
        &format!("/apis/metrics.k8s.io/v1beta1/namespaces/{NAMESPACE}/pods"),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the metrics API must answer, got {read:?}"
    );
    read.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|metrics| {
            metrics["metadata"]["name"]
                .as_str()
                .is_some_and(|name| pods.iter().any(|pod| pod == name))
        })
        .filter_map(|metrics| metrics["containers"].as_array().cloned())
        .flatten()
        .filter(|container| container["usage"]["cpu"].is_string())
        .count()
}

/// Install the add-on that serves the cluster's metrics API and wait for the control plane
/// to report it running, which is the fixture both arms are observed on.
async fn with_metrics_server(router: &MultiServiceRouter, cluster: &str) {
    let created = create_addon(router, cluster, &json!({ "addonName": METRICS_ADDON })).await;
    assert_eq!(
        created.status, 200,
        "setup: the {METRICS_ADDON} add-on must install, got {created:?}"
    );
    let deadline = Instant::now() + DIAL_DEADLINE;
    loop {
        let described = describe_addon(router, cluster, METRICS_ADDON).await;
        if described.body["addon"]["status"] == json!("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the {METRICS_ADDON} add-on never reported ACTIVE, got {described:?}"
        );
        tokio::time::sleep(DIAL_POLL_INTERVAL).await;
    }
}

/// RULE: on one cluster under one load, the arm whose target requests the measured resource
/// is scaled out while the arm whose target requests none of it reports that it could not
/// get the metric, keeps its target's observed count and leaves its pods alone.
#[tokio::test]
async fn one_cluster_scales_the_target_it_can_measure_and_leaves_the_one_it_cannot() {
    let cluster = "autoscaler-verdict-differential";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, "workers").await;
    register_nodes(
        &engine,
        cluster,
        "workers",
        &[
            instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
            instance("i-0bbb2222bbb2222bb", "us-west-2b", "t3.medium", "10.0.2.12"),
        ],
    );
    with_metrics_server(&router, cluster).await;

    for row in ROWS {
        let case = row.case;
        // The two targets: the same image, the same program and the same count, differing
        // only in what they ask the node for.
        let requests = json!({ "cpu": row.cpu_request, "memory": MEMORY_REQUEST });
        for (name, requests) in [
            (row.measurable, Some(requests)),
            (
                row.blocked,
                row.blocked_requests_memory
                    .then(|| json!({ "memory": MEMORY_REQUEST })),
            ),
        ] {
            let created = dial(
                &config,
                case,
                "POST",
                &deployments_path(),
                Some(&deployment(name, row.minimum, requests)),
            )
            .await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: the target {name:?} must be created, got {created:?}"
            );
        }
        // Both targets are RUNNING the load before either autoscaler is created, so what
        // the controller decides is decided over pods that are doing the same work.
        for name in [row.measurable, row.blocked] {
            dial_until(
                &config,
                case,
                &format!("the target {name:?} to run its replicas"),
                &format!("{}/{name}", deployments_path()),
                |read| read.body["status"]["readyReplicas"] == json!(row.minimum),
            )
            .await;
        }
        let pods_before = pod_names(&config, case, row.blocked).await;
        assert_eq!(
            pods_before.len() as u64,
            row.minimum,
            "case {case:?}: the blocked target starts at its lower bound, got {pods_before:?}"
        );

        for name in [row.measurable, row.blocked] {
            let created = dial(
                &config,
                case,
                "POST",
                &autoscalers_path(),
                Some(&autoscaler(
                    name,
                    name,
                    row.minimum,
                    row.maximum,
                    row.targeted_share,
                )),
            )
            .await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: the autoscaler over {name:?} must be created, got {created:?}"
            );
        }

        // THE INSTANT the measurable arm is observed scaled out past the count it started
        // at, which is what the load its pods are under asks for.
        let scaled = dial_until(
            &config,
            case,
            "the measurable arm to be scaled out",
            &format!("{}/{}", autoscalers_path(), row.measurable),
            |read| {
                read.body["status"]["currentReplicas"]
                    .as_u64()
                    .is_some_and(|count| count > row.minimum)
            },
        )
        .await;
        let active = condition(&scaled, SCALING_ACTIVE)
            .unwrap_or_else(|| panic!("case {case:?}: expected conditions, got {scaled:?}"));
        assert_eq!(
            (active["status"].clone(), active["reason"].clone()),
            (json!("True"), json!(VALID_METRIC_FOUND)),
            "case {case:?}: the measurable arm computed a count, got {active:?}"
        );
        let measured = measured_share(&scaled).unwrap_or_else(|| {
            panic!("case {case:?}: the measurable arm reports a cpu reading, got {scaled:?}")
        });
        assert!(
            measured > row.targeted_share,
            "case {case:?}: expected a measurement above the targeted {}%, got {measured}%",
            row.targeted_share
        );
        let count = scaled.body["status"]["currentReplicas"]
            .as_u64()
            .unwrap_or_default();
        assert!(
            count <= row.maximum,
            "case {case:?}: expected a count inside the bounds, got {count}"
        );

        // AT THE SAME INSTANT, the arm over the target that asked for none of the measured
        // resource: no count computed, no reading of that resource, the observed count kept
        // — and the pods of its target exactly the ones that were there before.
        let blocked = dial(
            &config,
            case,
            "GET",
            &format!("{}/{}", autoscalers_path(), row.blocked),
            None,
        )
        .await;
        let active = condition(&blocked, SCALING_ACTIVE)
            .unwrap_or_else(|| panic!("case {case:?}: expected conditions, got {blocked:?}"));
        assert_eq!(
            (active["status"].clone(), active["reason"].clone()),
            (json!("False"), json!(FAILED_GET_RESOURCE_METRIC)),
            "case {case:?}: the blocked arm reports the metric it could not get, got {active:?}"
        );
        assert_eq!(
            measured_share(&blocked),
            None,
            "case {case:?}: nothing was measured for the blocked arm, so nothing is reported \
             as measured, got {blocked:?}"
        );
        assert_eq!(
            blocked.body["status"]["currentReplicas"],
            json!(row.minimum),
            "case {case:?}: the blocked arm reports the count its target runs, got {blocked:?}"
        );
        let stated = dial(
            &config,
            case,
            "GET",
            &format!("{}/{}", deployments_path(), row.blocked),
            None,
        )
        .await;
        assert_eq!(
            stated.body["spec"]["replicas"],
            json!(row.minimum),
            "case {case:?}: the blocked target keeps the count it was created with, got \
             {stated:?}"
        );
        assert_eq!(
            pod_names(&config, case, row.blocked).await,
            pods_before,
            "case {case:?}: the blocked target's pod set is unchanged"
        );

        // The reading the controller acted on is the one the cluster's metrics API
        // publishes: the containers of the scaled arm's pods are measured there too.
        let measured_pods = pod_names(&config, case, row.measurable).await;
        let reported = measured_containers(&config, case, &measured_pods).await;
        assert_eq!(
            reported,
            measured_pods.len(),
            "case {case:?}: expected the metrics API to report a cpu reading for every \
             container of the measurable arm's {} pods, got {reported}",
            measured_pods.len()
        );
    }
}
