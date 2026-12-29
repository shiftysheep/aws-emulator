// SPDX-License-Identifier: CC0-1.0

//! Turning keep-alive OFF while a step is still executing: the step ends, the cluster ends
//! behind it, and the node it ran on is given back to the service that owns it — end to end
//! over the wire.
//!
//! THE RULE: "if you want a transient cluster that shuts down after the last of the current
//! executing steps are completed, you can configure `SetKeepJobFlowAliveWhenNoSteps` to false"
//! (`SetKeepJobFlowAliveWhenNoSteps` doc), so a cluster asked to stop staying up while a step
//! of it is still executing lets that step run to a terminal state, then terminates itself with
//! the modelled `ALL_STEPS_COMPLETED` reason (`ClusterStateChangeReasonCode`) — whatever the
//! command line of that step states about how long it took — and "all Amazon EC2 instances have
//! been terminated" is what the end of its collections means (`InstanceGroupState`), so every
//! instance it was launched with is terminated in Amazon EC2 itself. Nothing but the clock
//! carries that chain: no `TerminateJobFlows` and no `TerminateInstances` is called here.
//!
//! The rows differ along what the rule generalises over: what the still-executing line states
//! about its own execution — nothing at all, a wait inside the span this service holds a step's
//! execution to, and a wait far past it — which is the one thing that could hold the chain up
//! for good.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, with Amazon EC2 mounted beside Amazon EMR on ONE engine, through the harness
//! `tests/all/cluster_instances.rs` owns; the node is read back through Amazon EC2's own
//! `DescribeInstances` and nothing reaches into either service's state struct. Every wait waits
//! for the CONDITION a read reports, under a deadline far above every span this service owes, so
//! a loaded host delays a row rather than failing it; nothing here sleeps for a span or asserts
//! on a clock.

use std::time::Instant;

use serde_json::{json, Value};

use crate::cluster_instances::{
    described_in_ec2, ec2_ids, emr, emulator, launch_with, list_instances, Emulator, POLL_INTERVAL,
    WAIT_DEADLINE,
};

/// The state a cluster asked to stay up rests in with nothing left to run
/// (`com.amazonaws.emr#ClusterState`).
const WAITING: &str = "WAITING";

/// The modelled reason a cluster that ran its queue and stopped carries
/// (`smithy_query(query="shape", shape="ClusterStateChangeReasonCode")`).
const ALL_STEPS_COMPLETED: &str = "ALL_STEPS_COMPLETED";

/// The states a step of this suite never leaves (`com.amazonaws.emr#StepState`).
const TERMINAL_STEP_STATES: [&str; 4] = ["COMPLETED", "FAILED", "CANCELLED", "INTERRUPTED"];

/// The state a step is in while it is queued, before its execution has started
/// (`com.amazonaws.emr#StepState`).
const PENDING: &str = "PENDING";

/// The states Amazon EC2 reports for an instance that is UP, and the one it reports for an
/// instance that has been terminated (`InstanceState$Name`: `pending | running |
/// shutting-down | terminated | stopping | stopped`).
const EC2_UP: [&str; 2] = ["pending", "running"];
const EC2_TERMINATED: &str = "terminated";

/// One row: the command line the step submitted to the kept-alive cluster carries.
struct Row {
    case: &'static str,
    program: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a line that states no wait at all",
            program: "true",
        },
        Row {
            case: "a line whose wait is inside the service's ceiling",
            program: "sleep 7",
        },
        Row {
            case: "a line that states a wait far past it",
            program: "sleep 120",
        },
    ]
}

/// What one row is following, carried between the phases below so the rows' clock-owed spans
/// run together rather than one row at a time.
struct Followed {
    case: &'static str,
    cluster_id: String,
    /// The Amazon EC2 instances the launch gave the cluster, read off `ListInstances`.
    ec2_instance_ids: Vec<String>,
    /// The step submitted to the cluster once it was resting.
    step_id: String,
}

/// One `StepConfig` running `program` as the command line of a `command-runner.jar` step —
/// "command-runner.jar … lets you run commands on your cluster" (Amazon EMR documentation).
fn step_config(name: &str, program: &str) -> Value {
    json!({
        "Name": name,
        "ActionOnFailure": "CONTINUE",
        "HadoopJarStep": {
            "Jar": "command-runner.jar",
            "Args": ["bash", "-c", program],
        },
    })
}

/// The cluster `cluster_id` as `DescribeCluster` reports it.
async fn described(emulator: &Emulator, cluster_id: &str) -> Value {
    emr(
        &emulator.router,
        "DescribeCluster",
        json!({ "ClusterId": cluster_id }),
    )
    .await["Cluster"]
        .clone()
}

/// The cluster `cluster_id` once a read reports it in one of `states`.
async fn cluster_in(
    emulator: &Emulator,
    case: &str,
    cluster_id: &str,
    states: &[&str],
) -> Value {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let cluster = described(emulator, cluster_id).await;
        let state = cluster["Status"]["State"].as_str().unwrap_or_default();
        if states.contains(&state) {
            return cluster;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the cluster must reach one of {states:?}, got {cluster}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The step `step_id` as `DescribeStep` reports it.
async fn step_read(emulator: &Emulator, cluster_id: &str, step_id: &str) -> Value {
    emr(
        &emulator.router,
        "DescribeStep",
        json!({ "ClusterId": cluster_id, "StepId": step_id }),
    )
    .await["Step"]
        .clone()
}

/// The step `step_id` once a read reports its execution as STARTED: it has left the queue, so
/// it is one of the "current executing steps" the shutdown then waits behind.
async fn started_step(emulator: &Emulator, case: &str, cluster_id: &str, step_id: &str) -> Value {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let step = step_read(emulator, cluster_id, step_id).await;
        if step["Status"]["State"].as_str() != Some(PENDING) {
            return step;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the step's execution must start, got {step}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The step `step_id` once a read reports it in a state it never leaves.
async fn settled_step(emulator: &Emulator, case: &str, cluster_id: &str, step_id: &str) -> Value {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let step = step_read(emulator, cluster_id, step_id).await;
        let state = step["Status"]["State"].as_str().unwrap_or_default();
        if TERMINAL_STEP_STATES.contains(&state) {
            return step;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the step must reach a terminal state, got {step}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look until Amazon EC2 reports every instance of `ec2_instance_ids` as terminated.
///
/// Reporting the cluster is what carries the release the clock owes through to the service that
/// owns instances, so the look that waits for it also drives it.
async fn released_in_ec2(
    emulator: &Emulator,
    case: &str,
    cluster_id: &str,
    ec2_instance_ids: &[String],
) {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let held = described_in_ec2(emulator, ec2_instance_ids).await;
        let released = ec2_instance_ids.iter().all(|ec2_instance_id| {
            held.get(ec2_instance_id)
                .is_some_and(|instance| instance.state == EC2_TERMINATED)
        });
        if released {
            return;
        }
        let states: Vec<String> = ec2_instance_ids
            .iter()
            .map(|id| {
                let state = held.get(id).map_or("<absent>", |instance| &instance.state);
                format!("{id}={state}")
            })
            .collect();
        assert!(
            Instant::now() < deadline,
            "case {case:?}: Amazon EC2 must report every node of the cluster that stopped as \
             {EC2_TERMINATED:?}, got {states:?}"
        );
        let _ = list_instances(emulator, case, cluster_id, json!({})).await;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE over the whole table.
#[tokio::test]
async fn keep_alive_turned_off_while_a_step_runs_ends_the_cluster_and_releases_its_node() {
    let emulator = emulator();
    let subnet_id = crate::cluster_instances::subnet(&emulator).await;
    let rows = rows();

    // Every row's cluster is launched before any is polled, so the bring-up the clock owes them
    // runs together rather than one row at a time.
    let mut followed: Vec<Followed> = Vec::new();
    for row in &rows {
        let cluster_id = launch_with(
            &emulator,
            row.case,
            &subnet_id,
            json!({ "InstanceCount": 1, "MasterInstanceType": "m5.xlarge" }),
            json!({}),
        )
        .await;
        followed.push(Followed {
            case: row.case,
            cluster_id,
            ec2_instance_ids: Vec::new(),
            step_id: String::new(),
        });
    }

    // A cluster asked to stay up comes to REST with its node up, and submits the step there.
    for (row, following) in rows.iter().zip(&mut followed) {
        let case = row.case;
        let cluster_id = following.cluster_id.clone();
        let resting = cluster_in(&emulator, case, &cluster_id, &[WAITING]).await;
        assert_eq!(
            resting["AutoTerminate"].as_bool(),
            Some(false),
            "case {case:?}: a cluster launched to stay up does not terminate itself, got \
             {resting}"
        );

        let listed = list_instances(&emulator, case, &cluster_id, json!({})).await;
        following.ec2_instance_ids = ec2_ids(&listed);
        assert!(
            !following.ec2_instance_ids.is_empty(),
            "case {case:?}: the cluster must report the instances it was launched with, got \
             {listed:?}"
        );
        let up = described_in_ec2(&emulator, &following.ec2_instance_ids).await;
        for ec2_instance_id in &following.ec2_instance_ids {
            let state = up
                .get(ec2_instance_id)
                .map(|instance| instance.state.clone())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: Amazon EC2 must hold {ec2_instance_id}")
                });
            assert!(
                EC2_UP.contains(&state.as_str()),
                "case {case:?}: the node of a resting cluster is up, got {ec2_instance_id} in \
                 {state:?}"
            );
        }

        let added = emr(
            &emulator.router,
            "AddJobFlowSteps",
            json!({
                "JobFlowId": &cluster_id,
                "Steps": [step_config(case, row.program)],
            }),
        )
        .await;
        following.step_id = added["StepIds"][0]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: AddJobFlowSteps answers a StepId, got {added}")
            })
            .to_string();
    }

    // Each row's step leaves the queue, and only THEN is keep-alive turned off, so the shutdown
    // the call leaves owed is one waiting behind a step that is already executing.
    for following in &followed {
        let case = following.case;
        let step = started_step(&emulator, case, &following.cluster_id, &following.step_id).await;
        assert!(
            !step["Status"]["Timeline"]["StartDateTime"].is_null(),
            "case {case:?}: a started step records StartDateTime, got {step}"
        );

        emr(
            &emulator.router,
            "SetKeepJobFlowAliveWhenNoSteps",
            json!({
                "JobFlowIds": [&following.cluster_id],
                "KeepJobFlowAliveWhenNoSteps": false,
            }),
        )
        .await;
        let asked = described(&emulator, &following.cluster_id).await;
        assert_eq!(
            asked["AutoTerminate"].as_bool(),
            Some(true),
            "case {case:?}: the write must be reported back, got {asked}"
        );
    }

    // The step ENDS, the cluster ends behind it, and the node it ran on is given back.
    for following in &followed {
        let case = following.case;
        let step = settled_step(&emulator, case, &following.cluster_id, &following.step_id).await;
        assert_eq!(
            step["Status"]["State"].as_str(),
            Some("COMPLETED"),
            "case {case:?}: a line that ran through ends COMPLETED, got {step}"
        );

        let ended = cluster_in(
            &emulator,
            case,
            &following.cluster_id,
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

        released_in_ec2(
            &emulator,
            case,
            &following.cluster_id,
            &following.ec2_instance_ids,
        )
        .await;
    }
}
