// SPDX-License-Identifier: CC0-1.0

//! What an autoscaler's controller ACTS ON, as against what one measurement
//! recommends.
//!
//! The RULE under test: **a recommendation to take replicas OFF a target is applied
//! only once every recommendation inside the autoscaler's scale-in stabilization
//! window agrees with it — "the algorithm looks into previously computed desired
//! states, and uses the highest value from the specified interval", the interval being
//! `behavior.scaleDown.stabilizationWindowSeconds` — and the count the controller first
//! saw the target running is one of those states, so a client that creates an
//! autoscaler over a workload reads that workload's own replica count back however idle
//! its pods measure. A recommendation to ADD replicas is applied at once, because the
//! same member of `behavior.scaleUp` defaults to 0. A window the object states itself is
//! what it is held to, a rule that states none is held to the one the CONTROLLER holds
//! such a move for ([`CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW`], the published window
//! counted in this controller's own syncs), and a window outside the range that member
//! is declared with — zero to 3600 seconds — is refused by admission with nothing
//! stored.**
//!
//! Why it matters here: the count an autoscaler reports as the target's observed one is
//! what a client compares with the workload it applied. An autoscaler that acted on the
//! first idle measurement would shrink every freshly created target to its lower bound
//! inside a client's own session, which no cluster does.
//!
//! The rows differ along what the rule generalises over: the window the object states
//! (none — so the controller's own — zero, and the published maximum), the DIRECTION
//! of the move the measurement recommends (in and out), and how far the target's count
//! sits from the bounds the object states.
//!
//! Nothing here waits a span out or asserts on elapsed time: every settled state is
//! reached by LOOKING AGAIN, and the rows that assert a move is NOT taken look again
//! across several of the controller's own sync periods — the first look always taken,
//! and the rest only while the window that holds the move still runs.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_autoscaling::CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW;

use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// How long a polled condition is given before the case fails. Generous: what is waited
/// for is the controller's own sync period, and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How many times a target that must NOT move is looked at again: enough reads, at
/// [`POLL_INTERVAL`] apart, to carry several of the controller's own syncs, whose period
/// is this service's own completion span. A count a WINDOW holds is only held while that
/// window runs, so the looks also stop when it passes ([`held_for`]): the row asserts the
/// count did not move while the window held it, and nothing here turns on how fast the
/// host ran the loop.
pub(crate) const SYNCS_LOOKED_AT: usize = 60;

/// The namespace every object of this suite lives in.
const NAMESPACE: &str = "default";

/// The image every pod of this suite runs: a reference no registry this emulator holds
/// answers for, so nothing is decided about the pull and what is measured is what the
/// container's own request says.
const IMAGE: &str = "registry.example.com/web:1";

/// The CPU one container of the target asks for, which is what a utilisation is computed
/// as a share of.
const CPU_REQUEST: &str = "100m";

/// The share of that request the autoscalers of this suite target.
const TARGETED_SHARE: i64 = 50;

/// The longest window the member is declared with: "greater than or equal to zero and
/// less than or equal to 3600 (one hour)".
pub(crate) const MAX_WINDOW_SECONDS: i64 = 3600;

pub(crate) fn autoscalers_path() -> String {
    format!("/apis/autoscaling/v2/namespaces/{NAMESPACE}/horizontalpodautoscalers")
}

pub(crate) fn deployments_path() -> String {
    format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments")
}

/// A Deployment of `replicas` whose container asks for CPU and does nothing, so the
/// cluster measures no work at all for it: every recommendation the algorithm computes
/// for such a target is for FEWER replicas than it runs.
fn deployment(name: &str, replicas: u64) -> Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": name, "namespace": NAMESPACE },
        "spec": {
            "replicas": replicas,
            "selector": { "matchLabels": { "app": name } },
            "template": {
                "metadata": { "labels": { "app": name } },
                "spec": {
                    "containers": [{
                        "name": "web",
                        "image": IMAGE,
                        "resources": { "requests": { "cpu": CPU_REQUEST } },
                    }],
                },
            },
        },
    })
}

/// An autoscaler manifest over the Deployment `target`, stating `behavior` where the row
/// asks for one.
/// An autoscaler manifest over the Deployment `target`, targeting `targeted_share` of its
/// request and stating `behavior` where the row asks for one.
pub(crate) fn autoscaler(
    name: &str,
    target: &str,
    minimum: u64,
    maximum: u64,
    targeted_share: i64,
    behavior: Option<Value>,
) -> Value {
    let mut spec = json!({
        "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": target },
        "minReplicas": minimum,
        "maxReplicas": maximum,
        "metrics": [{
            "type": "Resource",
            "resource": {
                "name": "cpu",
                "target": { "type": "Utilization", "averageUtilization": targeted_share },
            },
        }],
    });
    if let Some(behavior) = behavior {
        spec["behavior"] = behavior;
    }
    json!({
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": name, "namespace": NAMESPACE },
        "spec": spec,
    })
}

/// Read one autoscaler back.
pub(crate) async fn read_autoscaler(config: &Kubeconfig, case: &str, name: &str) -> ApiAnswer {
    dial(
        config,
        case,
        "GET",
        &format!("{}/{name}", autoscalers_path()),
        None,
    )
    .await
}

/// Poll the autoscaler `name` until `holds` answers true of it, and answer the last read.
pub(crate) async fn autoscaler_until<Holds>(
    config: &Kubeconfig,
    case: &str,
    name: &str,
    what: &str,
    holds: Holds,
) -> ApiAnswer
where
    Holds: Fn(&ApiAnswer) -> bool,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = read_autoscaler(config, case, name).await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}; the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The replica count the Deployment `name` stands at, as a client reads it.
pub(crate) async fn deployment_replicas(config: &Kubeconfig, case: &str, name: &str) -> Value {
    let read = dial(
        config,
        case,
        "GET",
        &format!("{}/{name}", deployments_path()),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the target must be readable, got {read:?}"
    );
    read.body["spec"]["replicas"].clone()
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

/// How long a scale IN is held for an object stating `behavior`: the window that half
/// states, and the one the CONTROLLER holds it for where it states none
/// ([`CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW`]).
pub(crate) fn held_for(behavior: Option<&Value>) -> Duration {
    behavior
        .and_then(|behavior| behavior["scaleDown"]["stabilizationWindowSeconds"].as_u64())
        .map_or(CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW, Duration::from_secs)
}

/// A cluster with a node group whose nodes have joined, which is where the pods of this
/// suite run — running the add-on that serves the metrics API the autoscaler's controller
/// reads its target's usage from ([`crate::kubernetes_metrics_api::serving_metrics_api`]).
pub(crate) async fn cluster_with_nodes(
    name: &str,
) -> (smithy_server_runtime::MultiServiceRouter, Kubeconfig) {
    let (router, engine, config) = published_cluster(name).await;
    active_nodegroup(&router, name, "workers").await;
    register_nodes(
        &engine,
        name,
        "workers",
        &[
            instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
            instance("i-0bbb2222bbb2222bb", "us-west-2b", "m5.large", "10.0.2.22"),
        ],
    );
    crate::kubernetes_metrics_api::serving_metrics_api(&router, name).await;
    (router, config)
}

/// Create the Deployment `name` with `replicas` replicas and the autoscaler over it.
async fn target_and_autoscaler(
    config: &Kubeconfig,
    case: &str,
    name: &str,
    replicas: u64,
    minimum: u64,
    maximum: u64,
    behavior: Option<Value>,
) {
    let created = dial(
        config,
        case,
        "POST",
        &deployments_path(),
        Some(&deployment(name, replicas)),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the target Deployment must be created, got {created:?}"
    );
    let created = dial(
        config,
        case,
        "POST",
        &autoscalers_path(),
        Some(&autoscaler(name, name, minimum, maximum, TARGETED_SHARE, behavior)),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the autoscaler must be created, got {created:?}"
    );
}

/// One row: what the target is applied with, the bounds and the window the autoscaler
/// states, and the count the controller must leave the target at.
struct Held {
    case: &'static str,
    /// The replicas the client applied the target with.
    applied: u64,
    minimum: u64,
    maximum: u64,
    /// The `behavior` the object states, and `None` for one that states none — which is
    /// held to the published defaults.
    behavior: Option<Value>,
    acted_on: u64,
}

/// RULE: see the module docs — the count acted on is the one the recommendations inside
/// the scale-in window agree on, a scale out is taken at once, and the count a client
/// applied is what it reads back while that window holds.
#[tokio::test]
async fn a_scale_in_is_held_for_the_window_while_a_scale_out_is_taken_at_once() {
    let rows = [
        Held {
            case: "a target above its lower bound, with the window the object does not state",
            applied: 3,
            minimum: 1,
            maximum: 4,
            behavior: None,
            acted_on: 3,
        },
        Held {
            case: "the same target, asking for no window at all",
            applied: 3,
            minimum: 1,
            maximum: 4,
            behavior: Some(json!({ "scaleDown": { "stabilizationWindowSeconds": 0 } })),
            acted_on: 1,
        },
        Held {
            case: "a target above its lower bound, holding a scale in for the longest window",
            applied: 2,
            minimum: 1,
            maximum: 4,
            behavior: Some(
                json!({ "scaleDown": { "stabilizationWindowSeconds": MAX_WINDOW_SECONDS } }),
            ),
            acted_on: 2,
        },
        Held {
            case: "a target below its lower bound, which is a move OUT and is not held",
            applied: 1,
            minimum: 3,
            maximum: 4,
            behavior: None,
            acted_on: 3,
        },
        Held {
            case: "a target below its lower bound whose object states both windows",
            applied: 1,
            minimum: 2,
            maximum: 4,
            behavior: Some(json!({
                "scaleUp": { "stabilizationWindowSeconds": 0 },
                "scaleDown": { "stabilizationWindowSeconds": MAX_WINDOW_SECONDS },
            })),
            acted_on: 2,
        },
    ];

    let (_router, config) = cluster_with_nodes("hpa-stabilization").await;
    for (index, row) in rows.iter().enumerate() {
        let Held {
            case,
            applied,
            minimum,
            maximum,
            behavior,
            acted_on,
        } = row;
        let case = *case;
        let name = format!("web-{index}");
        target_and_autoscaler(
            &config,
            case,
            &name,
            *applied,
            *minimum,
            *maximum,
            behavior.clone(),
        )
        .await;

        // The controller has DECIDED: an autoscaler no sync has reached yet reports no
        // condition at all, so a read carrying them is one a decision has been taken on.
        let decided = autoscaler_until(
            &config,
            case,
            &name,
            "the controller to decide the autoscaler",
            |read| condition(read, "AbleToScale").is_some(),
        )
        .await;
        assert_eq!(
            decided.body["status"]["currentMetrics"][0]["resource"]["current"]
                ["averageUtilization"],
            json!(0),
            "case {case:?}: a target doing no work measures nothing of its request, got \
             {decided:?}"
        );

        // And the count it acted on is the row's: reached, and then STILL the same across
        // several further syncs — a window that held a move back holds it for longer than
        // the sync that noticed it.
        let settled = autoscaler_until(
            &config,
            case,
            &name,
            &format!("the controller to leave the target at {acted_on} replicas"),
            |read| read.body["status"]["desiredReplicas"] == json!(acted_on),
        )
        .await;
        assert_eq!(
            (
                settled.body["status"]["desiredReplicas"].clone(),
                deployment_replicas(&config, case, &name).await,
            ),
            (json!(acted_on), json!(acted_on)),
            "case {case:?}: the count the controller acted on is the target's own, got \
             {settled:?}"
        );
        // The instant the window this row is held to passes, for a row that is held by one
        // at all: the looks below stop there, so a host slow enough to spend the whole
        // window inside the loop still reads only what the window covers
        // ([`SYNCS_LOOKED_AT`]).
        let window = held_for(behavior.as_ref());
        let holds_until = (!window.is_zero()).then(|| Instant::now() + window);
        for looked in 0..SYNCS_LOOKED_AT {
            // The first look is always taken, so a host that spent the whole window
            // getting here still reads the count once rather than asserting nothing.
            if looked > 0 && holds_until.is_some_and(|until| Instant::now() >= until) {
                break;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
            let read = read_autoscaler(&config, case, &name).await;
            assert_eq!(
                (
                    read.body["status"]["desiredReplicas"].clone(),
                    deployment_replicas(&config, case, &name).await,
                ),
                (json!(acted_on), json!(acted_on)),
                "case {case:?}: the count must stay the one the window agrees on, got {read:?}"
            );
        }
    }
}

/// RULE: a window outside the range `stabilizationWindowSeconds` is declared with is
/// refused by admission — the apimachinery wording for an invalid member, naming the half
/// of `behavior` it was stated on — and nothing is stored, so a read of the name answers
/// the not-found a Kubernetes client reads a missing object as.
#[tokio::test]
async fn a_window_outside_the_range_it_is_declared_with_is_refused() {
    let (_router, config) = cluster_with_nodes("hpa-window-range").await;
    let created = dial(
        &config,
        "setup",
        "POST",
        &deployments_path(),
        Some(&deployment("web", 1)),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: the target Deployment must be created, got {created:?}"
    );

    // (the case, the name, the behavior the manifest states, the sentence it is refused
    // with) — one row per bound of the range, on each half of `behavior`, and one past
    // each of them.
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "a scale-in window one second past the longest one",
            "hpa-too-long",
            json!({ "scaleDown": { "stabilizationWindowSeconds": MAX_WINDOW_SECONDS + 1 } }),
            "HorizontalPodAutoscaler.autoscaling \"hpa-too-long\" is invalid: \
             spec.behavior.scaleDown.stabilizationWindowSeconds: Invalid value: 3601: must be \
             less than or equal to 3600",
        ),
        (
            "a scale-out window one second past the longest one",
            "hpa-up-too-long",
            json!({ "scaleUp": { "stabilizationWindowSeconds": MAX_WINDOW_SECONDS + 1 } }),
            "HorizontalPodAutoscaler.autoscaling \"hpa-up-too-long\" is invalid: \
             spec.behavior.scaleUp.stabilizationWindowSeconds: Invalid value: 3601: must be \
             less than or equal to 3600",
        ),
        (
            "a window below none",
            "hpa-negative",
            json!({ "scaleDown": { "stabilizationWindowSeconds": -1 } }),
            "HorizontalPodAutoscaler.autoscaling \"hpa-negative\" is invalid: \
             spec.behavior.scaleDown.stabilizationWindowSeconds: Invalid value: -1: must be \
             greater than or equal to zero",
        ),
        (
            "a window that is no count of seconds at all",
            "hpa-unreadable",
            json!({ "scaleDown": { "stabilizationWindowSeconds": "300" } }),
            "HorizontalPodAutoscaler.autoscaling \"hpa-unreadable\" is invalid: \
             spec.behavior.scaleDown.stabilizationWindowSeconds: Invalid value: must be a whole \
             number",
        ),
    ];

    for (case, name, behavior, sentence) in rows {
        let (case, name) = (*case, *name);
        let refused = dial(
            &config,
            case,
            "POST",
            &autoscalers_path(),
            Some(&autoscaler(name, "web", 1, 4, TARGETED_SHARE, Some(behavior.clone()))),
        )
        .await;
        assert_eq!(
            (refused.status, refused.body["message"].as_str()),
            (422, Some(*sentence)),
            "case {case:?}: expected the refusal of an invalid window, got {refused:?}"
        );
        let absent = read_autoscaler(&config, case, name).await;
        assert_eq!(
            (absent.status, absent.body["reason"].clone()),
            (404, json!("NotFound")),
            "case {case:?}: a refused manifest stores nothing, got {absent:?}"
        );
    }

    // And the bounds themselves are ADMITTED: a window of none and the longest one are
    // both inside the range.
    for (case, name, seconds) in [
        ("a window of no seconds", "hpa-zero", 0),
        ("the longest window", "hpa-longest", MAX_WINDOW_SECONDS),
    ] {
        let created = dial(
            &config,
            case,
            "POST",
            &autoscalers_path(),
            Some(&autoscaler(
                name,
                "web",
                1,
                4,
                TARGETED_SHARE,
                Some(json!({
                    "scaleUp": { "stabilizationWindowSeconds": seconds },
                    "scaleDown": { "stabilizationWindowSeconds": seconds },
                })),
            )),
        )
        .await;
        assert_eq!(
            (created.status, created.body["spec"]["behavior"].clone()),
            (
                201,
                json!({
                    "scaleUp": { "stabilizationWindowSeconds": seconds },
                    "scaleDown": { "stabilizationWindowSeconds": seconds },
                })
            ),
            "case {case:?}: a window inside the range is admitted and read back, got {created:?}"
        );
    }
}
