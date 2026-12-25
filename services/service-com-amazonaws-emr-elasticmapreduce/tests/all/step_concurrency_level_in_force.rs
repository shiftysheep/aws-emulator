// SPDX-License-Identifier: CC0-1.0

//! How many of a cluster's steps run AT ONCE, and what `ModifyCluster` does to that, end to end
//! over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns. Nothing reaches into the
//! service's state struct: every step is read back through `DescribeStep`, and the intervals
//! compared below are the ones the service SERVES on `Step$Status$Timeline`.
//!
//! THE RULE: "specifies the number of steps that can be executed concurrently"
//! (`RunJobFlow$StepConcurrencyLevel` doc) is the number of steps a cluster runs at once, and
//! "modifies the number of steps that can be executed concurrently for the cluster specified
//! using ClusterID" (`ModifyCluster` doc) replaces it for the steps submitted afterwards — so
//! the level in force when a step is submitted is what decides whether it runs beside the step
//! before it or behind it. Every submitted step runs either way: the level decides the SHAPE of
//! the queue's timeline (intervals that overlap, or intervals that are disjoint and in
//! submission order), never whether work is dropped.
//!
//! The rows differ along what the rule generalises over: the level in force (two, then one),
//! and how it came to be in force (the launch asked for it, `ModifyCluster` wrote it).
//!
//! Nothing here waits a fixed time and nothing asserts on elapsed time: each wait LOOKS AGAIN
//! until the steps have settled or a generous deadline passes, and the comparisons are made on
//! the served timeline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// The states a step never leaves (`com.amazonaws.emr#StepState`), written out here rather than
/// imported so a wrong set in `src/` cannot make this suite pass.
const TERMINAL: [&str; 4] = ["COMPLETED", "CANCELLED", "FAILED", "INTERRUPTED"];

/// How long a wait for the queue to settle may take before the case gives up: far above the
/// cluster's bring-up and every step's own span, so a loaded host delays it rather than failing
/// it.
const DEADLINE: Duration = Duration::from_secs(120);

/// How often a wait looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How close two served instants have to be to count as the same: Amazon EMR serializes a `Date`
/// to the millisecond.
const PRECISION: f64 = 0.05;

/// One arm: the level in force when its steps are submitted, and how it got there.
struct Arm {
    case: &'static str,
    level: i64,
    /// Whether `ModifyCluster` is what put that level in force (the launch did otherwise).
    written_by_modify_cluster: bool,
}

fn arms() -> [Arm; 2] {
    [
        Arm {
            case: "two slots, asked for by the launch",
            level: 2,
            written_by_modify_cluster: false,
        },
        Arm {
            case: "one slot, written by ModifyCluster",
            level: 1,
            written_by_modify_cluster: true,
        },
    ]
}

/// The `RunJobFlow` of the one cluster both arms run on: it stays up with no steps left, so it
/// is still there to take the second arm's steps.
fn launch(level: i64) -> Value {
    json!({
        "Name": "step concurrency follows the level in force",
        "ReleaseLabel": "emr-6.15.0",
        "Applications": [{ "Name": "Hadoop" }],
        "ServiceRole": SERVICE_ROLE,
        "JobFlowRole": INSTANCE_PROFILE,
        "VisibleToAllUsers": true,
        "StepConcurrencyLevel": level,
        "Instances": {
            "InstanceGroups": [{
                "Name": "primary",
                "InstanceRole": "MASTER",
                "InstanceType": "m5.xlarge",
                "InstanceCount": 1,
                "Market": "ON_DEMAND",
            }],
            "Ec2SubnetId": "subnet-0a1b2c3d4e5f60718",
            "KeepJobFlowAliveWhenNoSteps": true,
            "TerminationProtected": false,
        },
    })
}

/// The two steps one arm submits: a command line that runs through, so each step ends on its own
/// work rather than on a cancel.
fn steps_of(case: &str) -> Value {
    json!([
        {
            "Name": format!("{case} #0"),
            "ActionOnFailure": "CONTINUE",
            "HadoopJarStep": { "Jar": "command-runner.jar", "Args": ["bash", "-c", "true"] },
        },
        {
            "Name": format!("{case} #1"),
            "ActionOnFailure": "CONTINUE",
            "HadoopJarStep": { "Jar": "command-runner.jar", "Args": ["bash", "-c", "true"] },
        },
    ])
}

/// The ids `AddJobFlowSteps` answered, in submission order.
fn ids(answered: &Value) -> Vec<String> {
    answered["StepIds"]
        .as_array()
        .map(|ids| {
            ids.iter()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Poll `DescribeStep` until every step of `step_ids` has settled, answering each step's served
/// `[StartDateTime, EndDateTime]`.
async fn settled_intervals(
    emr: &Emr,
    case: &str,
    cluster_id: &str,
    step_ids: &[String],
) -> Vec<(f64, f64)> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut steps: Vec<Value> = Vec::new();
        for step_id in step_ids {
            let described = emr
                .ok(
                    "DescribeStep",
                    json!({ "ClusterId": cluster_id, "StepId": step_id }),
                )
                .await;
            steps.push(described["Step"].clone());
        }
        let states: Vec<String> = steps
            .iter()
            .map(|step| {
                at(step, &["Status", "State"])
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        if states.iter().all(|state| TERMINAL.contains(&state.as_str())) {
            for (step, state) in steps.iter().zip(&states) {
                assert_eq!(
                    state, "COMPLETED",
                    "case {case:?}: a step whose command ran through ends COMPLETED, got {step}"
                );
            }
            return steps
                .iter()
                .map(|step| {
                    let instant = |member: &str| {
                        at(step, &["Status", "Timeline", member])
                            .as_f64()
                            .unwrap_or_else(|| {
                                panic!("case {case:?}: an ended step reports {member}, got {step}")
                            })
                    };
                    (instant("StartDateTime"), instant("EndDateTime"))
                })
                .collect();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: every submitted step must settle, got {states:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// THE RULE over both arms, on one cluster: the level in force when the steps were submitted is
/// what shapes their intervals.
#[tokio::test]
async fn the_step_concurrency_level_in_force_decides_how_many_steps_run_at_once() {
    let emr = Emr::new();
    let arms = arms();
    let cluster_id = emr.run_job_flow(launch(arms[0].level)).await;

    for arm in &arms {
        let case = arm.case;
        if arm.written_by_modify_cluster {
            emr.ok(
                "ModifyCluster",
                json!({ "ClusterId": &cluster_id, "StepConcurrencyLevel": arm.level }),
            )
            .await;
        }
        // The level a read reports is the one in force, whichever call put it there.
        let described = emr.describe_cluster(&cluster_id).await;
        assert_eq!(
            described["StepConcurrencyLevel"].as_i64(),
            Some(arm.level),
            "case {case:?}: the cluster reports the level in force, got {described}"
        );

        let added = emr
            .ok(
                "AddJobFlowSteps",
                json!({ "JobFlowId": &cluster_id, "Steps": steps_of(case) }),
            )
            .await;
        let step_ids = ids(&added);
        assert_eq!(
            step_ids.len(),
            2,
            "case {case:?}: AddJobFlowSteps answers one id per submitted step, got {added}"
        );

        let intervals = settled_intervals(&emr, case, &cluster_id, &step_ids).await;
        let [(first_start, first_end), (second_start, second_end)] = intervals[..] else {
            panic!("case {case:?}: two intervals back, got {intervals:?}");
        };
        assert!(
            first_end > first_start && second_end > second_start,
            "case {case:?}: a step ends after it started, got {intervals:?}"
        );
        if arm.level >= 2 {
            // Two slots: the two steps are in hand at once, so their intervals OVERLAP.
            assert!(
                first_start < second_end && second_start < first_end,
                "case {case:?}: {} slots run both steps at once, got {intervals:?}",
                arm.level
            );
        } else {
            // One slot: "Amazon EMR executes each step in the order listed"
            // (`AddJobFlowSteps` doc), so the second step starts no earlier than the first
            // ended and the intervals are disjoint and in submission order.
            assert!(
                second_start + PRECISION >= first_end,
                "case {case:?}: one slot runs one step at a time, got {intervals:?}"
            );
            assert!(
                first_start < second_start,
                "case {case:?}: one slot runs them in submission order, got {intervals:?}"
            );
        }
    }
}
