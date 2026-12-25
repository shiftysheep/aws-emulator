// SPDX-License-Identifier: CC0-1.0

//! The whole KEEP-ALIVE lifecycle of a launched cluster, end to end over the wire: coming up,
//! resting, running a step, and the shutdown a caller's `SetKeepJobFlowAliveWhenNoSteps`
//! leaves it owing.
//!
//! THE RULE: a cluster launched with `KeepJobFlowAliveWhenNoSteps` true comes up through the
//! phases the model names for it and then RESTS — "the cluster transitions to the `WAITING`
//! state rather than shutting down after the steps have completed" (`RunJobFlow` doc) — so a
//! client that polls `DescribeCluster` for the documented ready state reaches it. A step
//! submitted to such a cluster runs and ends, whatever the line it carries states about how
//! long it took, and once a caller has asked the cluster to stop staying up it shuts ITSELF
//! down as soon as that queue has run, reaching `TERMINATED` with the modelled
//! `ALL_STEPS_COMPLETED` reason (`ClusterStateChangeReasonCode`) and nothing else called.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/node_hadoop_filesystem.rs` owns, and the cluster
//! and its step are only ever read back through `DescribeCluster` and `DescribeStep`. Every
//! wait waits for the CONDITION a read reports, under a deadline far above every span this
//! service owes, so a loaded host delays a row rather than failing it; nothing here sleeps for
//! a span or asserts on a clock.
//!
//! The rows differ along what the rule generalises over: what the queued line states about its
//! own execution (nothing, a wait inside the service's ceiling, a wait far past it) — the one
//! thing that could hold the shutdown off for good.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::node_hadoop_filesystem::{
    emr_ok, emulator, shell, step_config, DEADLINE, POLL_INTERVAL, TERMINAL,
};

/// The modelled reason a cluster that ran its queue and stopped carries
/// (`smithy_query(query="shape", shape="ClusterStateChangeReasonCode")`).
const ALL_STEPS_COMPLETED: &str = "ALL_STEPS_COMPLETED";

/// The state a cluster asked to stay up rests in with nothing left to run
/// (`com.amazonaws.emr#ClusterState`).
const WAITING: &str = "WAITING";

/// The command line each row submits to the cluster it launched, once that cluster is up.
const QUEUED_LINES: [(&str, &str); 3] = [
    ("a line that states no wait at all", "true"),
    ("a line whose wait is inside the ceiling", "sleep 5"),
    ("a line that states a wait far past it", "sleep 90"),
];

/// A cluster launched to STAY UP with no steps at all: the bring-up a client polls for.
fn kept_alive_launch(case: &str) -> Value {
    json!({
        "Name": case,
        "ReleaseLabel": "emr-6.15.0",
        "JobFlowRole": "EMR_EC2_DefaultRole",
        "ServiceRole": "EMR_DefaultRole",
        "Applications": [{ "Name": "Hadoop" }],
        "Instances": {
            "InstanceCount": 1,
            "MasterInstanceType": "m5.xlarge",
            "KeepJobFlowAliveWhenNoSteps": true,
        },
    })
}

/// The cluster `cluster_id` once a read reports it in one of `states`.
async fn cluster_in(
    case: &str,
    router: &MultiServiceRouter,
    cluster_id: &str,
    states: &[&str],
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described =
            emr_ok(router, "DescribeCluster", json!({ "ClusterId": cluster_id })).await;
        let cluster = described["Cluster"].clone();
        let state = cluster["Status"]["State"].as_str().unwrap_or_default();
        if states.contains(&state) {
            return cluster;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the cluster must reach one of {states:?}, got {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The step `step_id` of `cluster_id` once a read reports it in a terminal state.
async fn settled_step(
    case: &str,
    router: &MultiServiceRouter,
    cluster_id: &str,
    step_id: &str,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = emr_ok(
            router,
            "DescribeStep",
            json!({ "ClusterId": cluster_id, "StepId": step_id }),
        )
        .await;
        let step = described["Step"].clone();
        let state = step["Status"]["State"].as_str().unwrap_or_default();
        if TERMINAL.contains(&state) {
            return step;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the step must reach a terminal state, got {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE over the whole table.
#[tokio::test]
async fn a_kept_alive_cluster_rests_and_then_ends_once_it_is_asked_to_stop() {
    let router = emulator();

    // Every row's cluster is launched before any is polled, so the phases the clock owes them
    // run together rather than one row at a time.
    let mut launched: Vec<String> = Vec::new();
    for (case, _) in QUEUED_LINES {
        let launch = emr_ok(&router, "RunJobFlow", kept_alive_launch(case)).await;
        launched.push(
            launch["JobFlowId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: RunJobFlow answers a JobFlowId, got {launch}"))
                .to_string(),
        );
    }

    for ((case, program), cluster_id) in QUEUED_LINES.iter().zip(&launched) {
        // A cluster asked to stay up comes to REST, which is the state a client waiting on the
        // documented ready state reaches.
        let resting = cluster_in(case, &router, cluster_id, &[WAITING]).await;
        assert_eq!(
            resting["AutoTerminate"].as_bool(),
            Some(false),
            "case {case:?}: a cluster launched to stay up does not terminate itself, got \
             {resting}"
        );
        assert!(
            !resting["Status"]["Timeline"]["ReadyDateTime"].is_null(),
            "case {case:?}: a cluster that came up records ReadyDateTime, got {resting}"
        );

        // One step, submitted to the cluster that is already up.
        let added = emr_ok(
            &router,
            "AddJobFlowSteps",
            json!({
                "JobFlowId": cluster_id,
                "Steps": [step_config(case, shell(program))],
            }),
        )
        .await;
        let step_id = added["StepIds"][0]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: AddJobFlowSteps answers a StepId, got {added}"))
            .to_string();

        // The caller stops the cluster staying up while that step is still in hand.
        emr_ok(
            &router,
            "SetKeepJobFlowAliveWhenNoSteps",
            json!({ "JobFlowIds": [cluster_id], "KeepJobFlowAliveWhenNoSteps": false }),
        )
        .await;
        let asked = emr_ok(
            &router,
            "DescribeCluster",
            json!({ "ClusterId": cluster_id }),
        )
        .await["Cluster"]
            .clone();
        assert_eq!(
            asked["AutoTerminate"].as_bool(),
            Some(true),
            "case {case:?}: the write must be reported back, got {asked}"
        );

        // The step ENDS, whatever its line stated about how long it took.
        let step = settled_step(case, &router, cluster_id, &step_id).await;
        assert_eq!(
            step["Status"]["State"].as_str(),
            Some("COMPLETED"),
            "case {case:?}: a line that ran through ends COMPLETED, got {step}"
        );

        // And nothing but the clock takes the cluster down behind it: no TerminateJobFlows.
        let ended = cluster_in(
            case,
            &router,
            cluster_id,
            &["TERMINATED", "TERMINATED_WITH_ERRORS"],
        )
        .await;
        assert_eq!(
            ended["Status"]["State"].as_str(),
            Some("TERMINATED"),
            "case {case:?}: the cluster ran its queue and stopped, got {ended}"
        );
        assert_eq!(
            ended["Status"]["StateChangeReason"]["Code"].as_str(),
            Some(ALL_STEPS_COMPLETED),
            "case {case:?}: the self-shutdown names the modelled reason, got {ended}"
        );
        let step_end = step["Status"]["Timeline"]["EndDateTime"].as_f64();
        let cluster_end = ended["Status"]["Timeline"]["EndDateTime"].as_f64();
        assert!(
            cluster_end.is_some() && cluster_end >= step_end,
            "case {case:?}: the shutdown must not fall before the step it waited for, got \
             {ended} and {step}"
        );
    }
}
