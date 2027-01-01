// SPDX-License-Identifier: CC0-1.0

//! The scale-in window an autoscaler's manifest states NONE of, as a client that drives a
//! workload's load up and then stops it observes it.
//!
//! The RULE under test: **a recommendation to take replicas OFF a target is applied once
//! every recommendation inside the autoscaler's scale-in stabilization window agrees with
//! it; the window a manifest STATES is a wait that client asked for and is held to exactly
//! what it states, while the window a manifest states none of is the CONTROLLER's own and
//! is counted in the controller's own syncs — so a client that drives a target's load up
//! and then stops it, stating no `behavior` at all, reads the count come back to
//! `minReplicas` inside the session it is driving, exactly as one that asked for no window
//! does, and only a client that asked for a LONG window is held past it.**
//!
//! Why it matters here: `behavior` is optional, and a client that ships a workload with an
//! autoscaler and no `behavior` is the ordinary case — it polls the replica count out and
//! back in. A cluster whose controller holds that move for longer than any client session
//! lasts leaves every such client waiting rather than told, however correctly it would
//! have decided.
//!
//! What this adds to the suite beside it: `autoscaler_scale_in_stabilization.rs` pins that
//! a move back is HELD while the window runs and that a window outside the declared range
//! is refused, over IDLE targets; this one drives the load up first and then stops it,
//! which is the client flow the window exists for, and contrasts the window the controller
//! holds a move for with one the manifest asked for. Its cluster, its paths, its reads and
//! its autoscaler manifest are that suite's, and its target is the one
//! `kubernetes_autoscalers.rs` builds for a container under load, so none of the three can
//! drift.
//!
//! The rows differ along what the rule generalises over: the window the manifest states
//! (none at all, none asked for, and the longest one it may ask for), the bounds the
//! autoscaler states and the share of the request it targets.
//!
//! Nothing here waits a span out or asserts on elapsed time: every settled state is
//! reached by LOOKING AGAIN until it holds or a generous deadline passes, and the row that
//! asserts a move is NOT taken looks again across several of the controller's own syncs,
//! stopping when the window it asked for passes.

use std::time::Instant;

use serde_json::{json, Value};

use crate::autoscaler_scale_in_stabilization::{
    autoscaler, autoscaler_until, autoscalers_path, cluster_with_nodes, deployment_replicas,
    deployments_path, held_for, read_autoscaler, MAX_WINDOW_SECONDS, POLL_INTERVAL,
    SYNCS_LOOKED_AT,
};
use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_autoscalers::{deployment, LOADED_PROGRAM};

/// Apply `manifest` to `path` with `method`, and answer nothing but the assertion that the
/// server took it.
async fn applied(
    config: &Kubeconfig,
    case: &str,
    what: &str,
    method: &str,
    path: &str,
    manifest: &Value,
    expected: u16,
) {
    let answered = dial(config, case, method, path, Some(manifest)).await;
    assert_eq!(
        answered.status, expected,
        "case {case:?}: {what} must be served, got {answered:?}"
    );
}

/// One row: the window the manifest states, the bounds and the share the autoscaler
/// states, and whether the count comes back to the lower bound once the load stops.
struct Row {
    case: &'static str,
    /// The `behavior` the manifest states, and `None` for one that states none at all.
    behavior: Option<Value>,
    minimum: u64,
    maximum: u64,
    targeted_share: i64,
    /// Whether the move back is one this client observes, or one the window it asked for
    /// holds past every read it makes.
    comes_back: bool,
}

/// RULE: see the module docs — the count comes back to the lower bound once the load stops
/// for an autoscaler that states no window, exactly as for one that asked for none, and
/// only a window the manifest asked for holds it past that.
#[tokio::test]
async fn a_scale_in_follows_the_load_unless_the_manifest_asked_for_a_longer_window() {
    let rows = [
        Row {
            case: "a manifest that states no behavior at all, bounds 1..3",
            behavior: None,
            minimum: 1,
            maximum: 3,
            targeted_share: 60,
            comes_back: true,
        },
        Row {
            case: "a manifest that asked for no window, bounds 2..4",
            behavior: Some(json!({ "scaleDown": { "stabilizationWindowSeconds": 0 } })),
            minimum: 2,
            maximum: 4,
            targeted_share: 50,
            comes_back: true,
        },
        Row {
            case: "a manifest that asked for the longest window, bounds 1..2",
            behavior: Some(
                json!({ "scaleDown": { "stabilizationWindowSeconds": MAX_WINDOW_SECONDS } }),
            ),
            minimum: 1,
            maximum: 2,
            targeted_share: 60,
            comes_back: false,
        },
    ];

    // The cluster, its nodes and the add-on that serves the metrics API are the sibling
    // suite's: a controller that can get no resource metric scales nothing at all.
    let (_router, config) = cluster_with_nodes("hpa-load-window").await;

    for (index, row) in rows.iter().enumerate() {
        let Row {
            case,
            behavior,
            minimum,
            maximum,
            targeted_share,
            comes_back,
        } = row;
        let (case, minimum, maximum) = (*case, *minimum, *maximum);
        let target = format!("loaded-{index}");
        let scaler = format!("loaded-{index}-hpa");

        applied(
            &config,
            case,
            "the loaded target",
            "POST",
            &deployments_path(),
            &deployment(&target, minimum, true, LOADED_PROGRAM),
            201,
        )
        .await;
        applied(
            &config,
            case,
            "the autoscaler",
            "POST",
            &autoscalers_path(),
            &autoscaler(
                &scaler,
                &target,
                minimum,
                maximum,
                *targeted_share,
                behavior.clone(),
            ),
            201,
        )
        .await;

        // UNDER LOAD: the work the cluster observes the target's containers doing measures
        // above the share the autoscaler targets, so it is scaled out to its upper bound.
        let out = autoscaler_until(
            &config,
            case,
            &scaler,
            &format!("the working target to be scaled out to {maximum} replicas"),
            |read| read.body["status"]["currentReplicas"] == json!(maximum),
        )
        .await;
        let measured = out.body["status"]["currentMetrics"][0]["resource"]["current"]
            ["averageUtilization"]
            .as_i64()
            .unwrap_or_default();
        assert!(
            measured > *targeted_share,
            "case {case:?}: the measurement that scaled the target out must sit above the \
             share it targets ({targeted_share}), got {measured} ({out:?})"
        );

        // THE LOAD STOPS: the target's containers end rather than going on working, so the
        // cluster observes no work for them at all.
        applied(
            &config,
            case,
            "the replacement that stops the load",
            "PUT",
            &format!("{}/{target}", deployments_path()),
            &deployment(&target, maximum, false, LOADED_PROGRAM),
            200,
        )
        .await;
        let idle = autoscaler_until(
            &config,
            case,
            &scaler,
            "the controller to measure the stopped target using none of its request",
            |read| {
                read.body["status"]["currentMetrics"][0]["resource"]["current"]
                    ["averageUtilization"]
                    == json!(0)
            },
        )
        .await;
        assert_eq!(
            idle.body["status"]["currentMetrics"][0]["resource"]["current"]["averageValue"],
            json!("0"),
            "case {case:?}: a stopped target consumes no CPU at all, got {idle:?}"
        );

        if *comes_back {
            // AND THE COUNT COMES BACK, on the object and on the target itself.
            let back = autoscaler_until(
                &config,
                case,
                &scaler,
                &format!("the count to come back to the lower bound of {minimum}"),
                |read| read.body["status"]["desiredReplicas"] == json!(minimum),
            )
            .await;
            assert_eq!(
                (
                    back.body["status"]["desiredReplicas"].clone(),
                    deployment_replicas(&config, case, &target).await,
                ),
                (json!(minimum), json!(minimum)),
                "case {case:?}: the count the controller came back to is the target's own, got \
                 {back:?}"
            );
        } else {
            // OR IT IS HELD: the window this client asked for covers every read it makes,
            // across several of the controller's own syncs — the first look always taken,
            // and the rest only while that window still runs, so nothing here turns on how
            // fast the host ran the loop.
            let window = held_for(behavior.as_ref());
            let holds_until = Instant::now() + window;
            for looked in 0..SYNCS_LOOKED_AT {
                if looked > 0 && Instant::now() >= holds_until {
                    break;
                }
                tokio::time::sleep(POLL_INTERVAL).await;
                let read = read_autoscaler(&config, case, &scaler).await;
                assert_eq!(
                    (
                        read.body["status"]["desiredReplicas"].clone(),
                        deployment_replicas(&config, case, &target).await,
                    ),
                    (json!(maximum), json!(maximum)),
                    "case {case:?}: a window the manifest asked for holds the move back, got \
                     {read:?}"
                );
            }
        }
    }
}
