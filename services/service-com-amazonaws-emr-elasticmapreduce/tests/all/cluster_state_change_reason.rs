// SPDX-License-Identifier: CC0-1.0

//! The reason a cluster reports for the state it is in.
//!
//! THE RULE under test: **`ClusterStatus$StateChangeReason` is "the reason for the cluster
//! status change", so a cluster records one on every transition it makes — the two states
//! BEING UP included.** A cluster that has finished coming up and holds no step left to run
//! is resting and says it is ready to run steps; one with a step in hand says it is running
//! one; and a cluster that has been shut down says what shut it down, with the modelled
//! `ClusterStateChangeReasonCode` for that class beside the message
//! (`smithy_query(query="shape", shape="ClusterStateChangeReasonCode")`, which names no class
//! for a cluster that is simply up — so the reason of a cluster that is up carries no `Code`).
//!
//! Every case drives the wire path `DescribeCluster` and `ListClusters` reach, so nothing here
//! is evidence of anything but the persisted state, and the reason is checked AGAINST the
//! state the same read reported: whichever of the states a row's cluster is observed in, the
//! reason beside it has to be that state's.
//!
//! The rows differ along what the rule generalises over: whether the launch asks the cluster
//! to stay up, how many steps its queue holds, how it came to end (its queue having run, or a
//! caller's shutdown) and the release it runs.
//!
//! Nothing here waits a fixed time: every phase is a stored due instant, so each wait LOOKS
//! AGAIN until the condition holds or a generous deadline passes.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// How long a wait keeps looking before it gives up, and how often it looks. Generous, and
/// only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(180);
const POLL: Duration = Duration::from_millis(50);

/// The sentence Amazon EMR words for a cluster that has come up and holds no step to run,
/// spelled out here rather than imported, so the suite asserts the TEXT and not whatever the
/// service happens to hold.
const READY_TO_RUN_STEPS: &str = "Cluster ready to run steps.";

/// The sentence it words for a cluster that is up with a step in hand.
const RUNNING_STEP: &str = "Running step";

/// The sentence and the modelled reason code of a shutdown a CALLER asked for.
const USER_REQUEST_MESSAGE: &str = "Terminated by user request";
const USER_REQUEST_CODE: &str = "USER_REQUEST";

/// The modelled reason code of the shutdown a cluster that does not stay up takes once its
/// queue has run.
const ALL_STEPS_COMPLETED_CODE: &str = "ALL_STEPS_COMPLETED";

/// One row: how the cluster is launched and how it comes to an end.
struct Row {
    case: &'static str,
    release: &'static str,
    /// Whether the launch asks the cluster to stay up once it has no step left.
    kept_alive: bool,
    /// How many steps the launch carries.
    steps: usize,
    /// Whether a caller shuts this cluster down, rather than its own queue doing it.
    shut_down_by_caller: bool,
    /// Whether this row's queue is long enough that an observation of the cluster RUNNING it
    /// is required rather than merely allowed.
    requires_a_running_observation: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "kept alive with no steps",
            release: "emr-6.15.0",
            kept_alive: true,
            steps: 0,
            shut_down_by_caller: true,
            requires_a_running_observation: false,
        },
        Row {
            case: "kept alive with a queue of six steps one at a time",
            release: "emr-7.5.0",
            kept_alive: true,
            steps: 6,
            shut_down_by_caller: true,
            requires_a_running_observation: true,
        },
        Row {
            case: "kept alive, shut down by its caller while it rests",
            release: "emr-5.36.1",
            kept_alive: true,
            steps: 1,
            shut_down_by_caller: true,
            requires_a_running_observation: false,
        },
        Row {
            case: "a cluster that does not stay up, with two steps",
            release: "emr-6.15.0",
            kept_alive: false,
            steps: 2,
            shut_down_by_caller: false,
            requires_a_running_observation: false,
        },
    ]
}

/// One submitted step, under `CONTINUE` so a step that fails neither cancels the queue behind
/// it nor takes its cluster down.
fn step(ordinal: usize) -> Value {
    json!({
        "Name": format!("reason-{ordinal}"),
        "ActionOnFailure": "CONTINUE",
        "HadoopJarStep": {
            "Jar": "command-runner.jar",
            "Args": ["bash", "-c", format!("echo reason-{ordinal}")],
        },
    })
}

/// The `RunJobFlow` request one row launches with.
fn launch_request(row: &Row) -> Value {
    let mut request = json!({
        "Name": row.case,
        "ReleaseLabel": row.release,
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": {
            "InstanceCount": 1,
            "MasterInstanceType": "m5.xlarge",
            "KeepJobFlowAliveWhenNoSteps": row.kept_alive,
        },
        "StepConcurrencyLevel": 1,
    });
    if row.steps > 0 {
        request["Steps"] = Value::Array((0..row.steps).map(step).collect());
    }
    request
}

/// `(state, reason code, reason message)` as one read of the cluster reports them.
fn status_of(cluster: &Value) -> (String, Option<String>, Option<String>) {
    (
        at(cluster, &["Status", "State"])
            .as_str()
            .unwrap_or_default()
            .to_string(),
        at(cluster, &["Status", "StateChangeReason", "Code"])
            .as_str()
            .map(str::to_string),
        at(cluster, &["Status", "StateChangeReason", "Message"])
            .as_str()
            .map(str::to_string),
    )
}

/// Hold the rule on ONE read: the reason reported beside a state is that state's.
fn assert_reason_matches_state(case: &str, cluster: &Value) {
    let (state, code, message) = status_of(cluster);
    match state.as_str() {
        "WAITING" => {
            assert_eq!(
                message.as_deref(),
                Some(READY_TO_RUN_STEPS),
                "case {case:?}: a cluster resting with no step to run says it is ready to run \
                 steps, got {cluster}"
            );
            assert_eq!(
                code, None,
                "case {case:?}: no ClusterStateChangeReasonCode names a cluster that is up, \
                 got {cluster}"
            );
        }
        "RUNNING" => {
            assert_eq!(
                message.as_deref(),
                Some(RUNNING_STEP),
                "case {case:?}: a cluster that is up with a step in hand says it is running \
                 one, got {cluster}"
            );
            assert_eq!(
                code, None,
                "case {case:?}: no ClusterStateChangeReasonCode names a cluster that is up, \
                 got {cluster}"
            );
        }
        // A cluster still being provisioned has made no transition anybody asked about yet,
        // and a shutdown is asserted by the row that caused it.
        _ => {}
    }
}

/// The cluster `DescribeCluster` reports, with the rule held on the read.
async fn described(emr: &Emr, case: &str, cluster_id: &str) -> Value {
    let cluster = emr.describe_cluster(cluster_id).await;
    assert_reason_matches_state(case, &cluster);
    cluster
}

/// THE RULE over the table: every read of a cluster that is up carries the reason for the
/// state it reports, and the shutdown it finally takes replaces that reason with its own.
#[tokio::test]
async fn a_cluster_reports_the_reason_for_the_state_it_is_in() {
    let emr = Emr::new();
    let rows = rows();

    // Every row's cluster is launched FIRST, so the phases the clock owes them all run
    // together rather than one row's waiting standing in front of the next row's launch.
    let mut launched: Vec<String> = Vec::new();
    for row in &rows {
        launched.push(emr.run_job_flow(launch_request(row)).await);
    }

    // Watch each cluster until it has come up, holding the rule on every look. The states a
    // row's cluster was SEEN in are collected, so the assertions below are not vacuous.
    let mut seen_states: Vec<BTreeSet<String>> = Vec::new();
    for (row, cluster_id) in rows.iter().zip(&launched) {
        let case = row.case;
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let deadline = Instant::now() + DEADLINE;
        loop {
            let cluster = described(&emr, case, cluster_id).await;
            let (state, _, _) = status_of(&cluster);
            seen.insert(state.clone());
            // A cluster kept alive rests once its queue has run; one that does not stay up
            // shuts itself down instead, and its own shutdown is the end of its walk.
            let settled = match row.kept_alive {
                true => state == "WAITING",
                false => state.starts_with("TERMINATED"),
            };
            if settled {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the cluster to settle, got {state:?} after {seen:?}"
            );
            tokio::time::sleep(POLL).await;
        }
        // The states a row's cluster really reached, so the assertions above were asserted
        // against something: a cluster kept alive is seen resting, and one whose queue holds
        // several steps to run one at a time is seen running them.
        if row.kept_alive {
            assert!(
                seen.iter().any(|state| state == "WAITING"),
                "case {case:?}: the cluster must have rested, got {seen:?}"
            );
        }
        assert!(
            !row.requires_a_running_observation || seen.iter().any(|state| state == "RUNNING"),
            "case {case:?}: a cluster running a queue of {} steps one at a time must be seen \
             RUNNING, got {seen:?}",
            row.steps
        );
        seen_states.push(seen);
    }

    // A read changes nothing a later caller sees: the reason a settled cluster reports is the
    // same one on every further read, and the listing reports it beside the detail.
    for (row, cluster_id) in rows.iter().zip(&launched) {
        let case = row.case;
        let first = described(&emr, case, cluster_id).await;
        let again = described(&emr, case, cluster_id).await;
        assert_eq!(
            status_of(&first),
            status_of(&again),
            "case {case:?}: every read must report the same reason, got {again}"
        );
        let listed = emr.ok("ListClusters", json!({})).await;
        let summary = listed["Clusters"]
            .as_array()
            .and_then(|clusters| {
                clusters
                    .iter()
                    .find(|cluster| cluster["Id"].as_str() == Some(cluster_id.as_str()))
                    .cloned()
            })
            .unwrap_or_else(|| panic!("case {case:?}: ListClusters must report {cluster_id}"));
        assert_eq!(
            status_of(&summary),
            status_of(&first),
            "case {case:?}: the listing reports the same status as the detail, got {summary}"
        );
    }

    // The shutdown a cluster takes replaces the reason it carried while it was up: a caller's
    // request on the clusters that stay up, and its own queue having run on the one that does
    // not.
    for (row, cluster_id) in rows.iter().zip(&launched) {
        let case = row.case;
        if row.shut_down_by_caller {
            emr.ok(
                "TerminateJobFlows",
                json!({ "JobFlowIds": [cluster_id.clone()] }),
            )
            .await;
        }
        let deadline = Instant::now() + DEADLINE;
        let (state, code, message) = loop {
            let cluster = emr.describe_cluster(cluster_id).await;
            let status = status_of(&cluster);
            if status.0.starts_with("TERMINATED") {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the cluster to shut down, got {cluster}"
            );
            tokio::time::sleep(POLL).await;
        };
        assert_eq!(
            state, "TERMINATED",
            "case {case:?}: nothing failed, so the cluster ends TERMINATED"
        );
        let (expected_code, expected_message) = match row.shut_down_by_caller {
            true => (USER_REQUEST_CODE, Some(USER_REQUEST_MESSAGE)),
            false => (ALL_STEPS_COMPLETED_CODE, None),
        };
        assert_eq!(
            code.as_deref(),
            Some(expected_code),
            "case {case:?}: the shutdown records its own modelled reason code"
        );
        if let Some(expected_message) = expected_message {
            assert_eq!(
                message.as_deref(),
                Some(expected_message),
                "case {case:?}: the shutdown records the sentence Amazon EMR words for it"
            );
        }
        assert_ne!(
            message.as_deref(),
            Some(READY_TO_RUN_STEPS),
            "case {case:?}: a cluster that is gone no longer says it is ready to run steps"
        );
    }
}
