// SPDX-License-Identifier: CC0-1.0

//! How long a step's EXECUTION lasts when the line it submitted states a long wait, end to
//! end over the wire.
//!
//! THE RULE: a step is `RUNNING` for as long as the work it submitted takes — "Amazon EMR
//! executes each step in the order listed" (`AddJobFlowSteps` doc), and `DescribeStep` is how
//! a client watches that execution — but the time a wait STATES is not time anything spent:
//! the session that performs the line has no clock of its own to spend, so the span the step
//! occupies is held to the ceiling this service gives one step's execution. So every step of
//! a queue ENDS, however long the line it carries states it took, and the cluster waiting
//! behind that queue reaches the end its launch asked for: "RunJobFlow creates and starts
//! running a new cluster. The cluster runs the steps specified. After the steps complete, the
//! cluster stops" (`RunJobFlow` doc), with the modelled `ALL_STEPS_COMPLETED` reason
//! (`ClusterStateChangeReasonCode`).
//!
//! What a step's execution LASTED is read off the timeline the service serves —
//! `Step$Status$Timeline` `StartDateTime` and `EndDateTime`, both computed from persisted
//! state — and never off this test's own clock, so nothing here depends on how fast the host
//! runs. Every wait below waits for a CONDITION under a generous deadline.
//!
//! The rows differ along what the rule generalises over: how long the line states it took
//! (nothing at all, a wait inside the ceiling, waits far past it, and one past the ceiling the
//! session itself puts on a program's waits) and where the wait sits in the line.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::node_hadoop_filesystem::{
    emr_ok, emulator, shell, step_config, DEADLINE, POLL_INTERVAL, TERMINAL,
};

/// The LEAST a step occupies one of its cluster's concurrency slots for, and the MOST, in
/// seconds: the service's own two spans, spelled out here rather than imported so a wrong
/// constant in the implementation cannot make this suite pass.
const MIN_RUN_SECONDS: f64 = 2.0;
const MAX_RUN_SECONDS: f64 = 10.0;

/// How close two served instants have to be to count as the same span: Amazon EMR serializes
/// a `Date` to the millisecond, so a span read off two of them is exact to that.
const TIMESTAMP_PRECISION_SECONDS: f64 = 0.01;

/// The modelled reason a cluster that ran its queue and stopped carries
/// (`smithy_query(query="shape", shape="ClusterStateChangeReasonCode")`).
const ALL_STEPS_COMPLETED: &str = "ALL_STEPS_COMPLETED";

/// One row: the command line its step submits, and whether that line states a wait LONGER
/// than the ceiling — in which case the step's execution lasts exactly the ceiling.
struct Row {
    case: &'static str,
    program: &'static str,
    states_more_than_the_ceiling: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a line that states no wait at all",
            program: "true",
            states_more_than_the_ceiling: false,
        },
        Row {
            case: "a line whose wait is inside the ceiling",
            program: "sleep 5",
            states_more_than_the_ceiling: false,
        },
        Row {
            case: "a line that is one long wait",
            program: "sleep 90",
            states_more_than_the_ceiling: true,
        },
        Row {
            case: "two waits that add up past the ceiling",
            program: "sleep 30; sleep 45",
            states_more_than_the_ceiling: true,
        },
        Row {
            case: "a wait past what the session itself allows",
            program: "sleep 1500",
            states_more_than_the_ceiling: true,
        },
        Row {
            case: "a long wait before the rest of the line",
            program: "sleep 120; printf done",
            states_more_than_the_ceiling: true,
        },
    ]
}

/// A TRANSIENT cluster carrying one step: it does not stay up, so what it does once the queue
/// has run is its own ("specifies whether the cluster should remain available after completing
/// all steps", `JobFlowInstancesConfig$KeepJobFlowAliveWhenNoSteps` doc).
fn transient_launch(case: &str, program: &str) -> Value {
    json!({
        "Name": case,
        "ReleaseLabel": "emr-6.15.0",
        "JobFlowRole": "EMR_EC2_DefaultRole",
        "ServiceRole": "EMR_DefaultRole",
        "Applications": [{ "Name": "Hadoop" }],
        "Steps": [step_config(case, shell(program))],
        "Instances": {
            "InstanceCount": 1,
            "MasterInstanceType": "m5.xlarge",
            "KeepJobFlowAliveWhenNoSteps": false,
        },
    })
}

/// The one step of `cluster_id`, once it has reached a terminal state.
async fn settled_step(case: &str, router: &MultiServiceRouter, cluster_id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = emr_ok(router, "ListSteps", json!({ "ClusterId": cluster_id })).await;
        let steps = listed["Steps"].as_array().cloned().unwrap_or_default();
        if let Some(step) = steps.first() {
            let state = step["Status"]["State"].as_str().unwrap_or_default();
            if TERMINAL.contains(&state) {
                return step.clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the step must reach a terminal state, got {listed}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The cluster `cluster_id` once it has stopped.
async fn stopped_cluster(case: &str, router: &MultiServiceRouter, cluster_id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described =
            emr_ok(router, "DescribeCluster", json!({ "ClusterId": cluster_id })).await;
        let cluster = described["Cluster"].clone();
        let state = cluster["Status"]["State"].as_str().unwrap_or_default();
        if state == "TERMINATED" || state == "TERMINATED_WITH_ERRORS" {
            return cluster;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the cluster must stop once its queue has run, got {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE over the whole table.
#[tokio::test]
async fn a_steps_execution_is_held_to_the_services_own_ceiling() {
    let router = emulator();
    let rows = rows();

    // Every row's cluster is launched before any is polled, so the phases the clock owes them
    // run together rather than one row at a time.
    let mut launched: Vec<String> = Vec::new();
    for row in &rows {
        let launch = emr_ok(
            &router,
            "RunJobFlow",
            transient_launch(row.case, row.program),
        )
        .await;
        launched.push(
            launch["JobFlowId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {:?}: RunJobFlow answers a JobFlowId, got {launch}", row.case)
                })
                .to_string(),
        );
    }

    for (row, cluster_id) in rows.iter().zip(&launched) {
        let case = row.case;
        let step = settled_step(case, &router, cluster_id).await;
        assert_eq!(
            step["Status"]["State"].as_str(),
            Some("COMPLETED"),
            "case {case:?}: a line that ran through ends COMPLETED, got {step}"
        );

        // What the EXECUTION lasted, as the served timeline states it.
        let started = step["Status"]["Timeline"]["StartDateTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: a started step records StartDateTime, got {step}"));
        let ended = step["Status"]["Timeline"]["EndDateTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: an ended step records EndDateTime, got {step}"));
        let lasted = ended - started;
        assert!(
            (MIN_RUN_SECONDS..=MAX_RUN_SECONDS).contains(&lasted),
            "case {case:?}: the execution lasts between {MIN_RUN_SECONDS}s and \
             {MAX_RUN_SECONDS}s, got {lasted}s in {step}"
        );
        if row.states_more_than_the_ceiling {
            assert!(
                (lasted - MAX_RUN_SECONDS).abs() < TIMESTAMP_PRECISION_SECONDS,
                "case {case:?}: a line stating more than the ceiling lasts exactly \
                 {MAX_RUN_SECONDS}s, got {lasted}s in {step}"
            );
        }

        // And the cluster behind that queue reached the end its launch asked for.
        let stopped = stopped_cluster(case, &router, cluster_id).await;
        assert_eq!(
            stopped["Status"]["State"].as_str(),
            Some("TERMINATED"),
            "case {case:?}: a transient cluster whose queue ran stops, got {stopped}"
        );
        assert_eq!(
            stopped["Status"]["StateChangeReason"]["Code"].as_str(),
            Some(ALL_STEPS_COMPLETED),
            "case {case:?}: the self-shutdown names the modelled reason, got {stopped}"
        );
    }
}
