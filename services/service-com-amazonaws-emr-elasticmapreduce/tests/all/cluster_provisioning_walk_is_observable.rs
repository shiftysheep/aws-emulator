// SPDX-License-Identifier: CC0-1.0

//! The WALK a launched cluster comes up over, as the client watching it reads it, end to end
//! over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the same
//! bytes an SDK client sends. Nothing reaches into the service's state struct: the walk is read
//! back through `DescribeCluster` and `DescribeStep` alone.
//!
//! THE RULE: coming up is a WALK through the states the model names for it
//! (`com.amazonaws.emr#ClusterState`: `STARTING` while the cluster's capacity is provisioned,
//! then `BOOTSTRAPPING` while the actions that prepare that capacity run, then the ready state
//! its queue and its keep-alive intent settle it in), and each of those states is REPORTED for
//! longer than the cadence a client watching the walk polls at — so such a client reads every
//! one of them at least once, in order, and reads the cluster coming up several times over
//! before it is ready. A step submitted into that window waits: it is `PENDING` with
//! `Timeline.CreationDateTime` and no `StartDateTime` for as long as the cluster is not ready,
//! because "a list of bootstrap actions to run before Hadoop starts on the cluster nodes"
//! (`RunJobFlow$BootstrapActions` doc) is what still has to happen. And `ListClusters` agrees
//! with `DescribeCluster` throughout: the cluster is named under the state it is reported in
//! while it is coming up, as much as once it is up.
//!
//! Why a sibling suite does not already pin it: `crate::cluster_bring_up_span` pins how LONG the
//! bring-up takes and that both phases are observable at all; this one pins that the walk is
//! observable to a client on its own CADENCE — that no phase is so short that such a client
//! steps over it — and that a step queued inside the window has not started.
//!
//! The rows span what the rule generalises over: how the launch asked for its capacity (an
//! explicit `InstanceGroups` list, a uniform instance count, an `InstanceFleets` list), the
//! release it names, whether it carries a step to run, and whether the cluster stays up with no
//! steps left.
//!
//! Nothing here waits a fixed time and nothing asserts on elapsed time: the walk is collected by
//! LOOKING AGAIN until every row is past provisioning or a generous deadline passes, and the
//! spans asserted on are read off the cluster's own served timeline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::{
    CLUSTER_BRING_UP_SPAN, CLUSTER_PHASE_SPAN, CLUSTER_PROVISIONING_POLL_CADENCE,
};

use crate::job_flow_lifecycle::{at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// The two phases of coming up, in the order a cluster passes through them
/// (`com.amazonaws.emr#ClusterState`).
const COMING_UP: [&str; 2] = ["STARTING", "BOOTSTRAPPING"];

/// The states a cluster that is no longer coming up reports (the same enum, less those two).
const SETTLED: [&str; 5] = [
    "RUNNING",
    "WAITING",
    "TERMINATING",
    "TERMINATED",
    "TERMINATED_WITH_ERRORS",
];

/// How many reads a client polling at its own cadence
/// ([`CLUSTER_PROVISIONING_POLL_CADENCE`]) from the instant its launch answered must get of a
/// cluster that is still coming up.
///
/// CHOSEN as the least a client can tell a walk from a jump with: one read of each phase and
/// one more, so the window is not a single sample that a read landing a moment later would
/// have missed.
const MIN_PRE_READY_READS: u32 = 3;

/// How close two served instants have to be to count as the same span: Amazon EMR serializes a
/// `Date` to the millisecond, so a span read off two of them is exact to that.
const TIMESTAMP_PRECISION: Duration = Duration::from_millis(50);

/// How long the collection below may take before a row gives up: far above the whole walk, so a
/// loaded host delays it rather than failing it.
const DEADLINE: Duration = Duration::from_secs(120);

/// How often the collection looks again. Far finer than either phase, so every phase a cluster
/// reports is collected whatever the host is doing.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How the launch asks for its capacity.
#[derive(Debug, Clone, Copy)]
enum Capacity {
    Groups,
    Uniform,
    Fleets,
}

/// One row: the shape of the launch, and what it carries into the window.
struct Row {
    case: &'static str,
    release_label: &'static str,
    capacity: Capacity,
    /// Whether the launch carries a step, which is what must be read `PENDING` throughout.
    carries_a_step: bool,
    /// Whether the launch asked for a cluster that stays up with no steps left.
    keeps_alive: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "instance groups, no steps, staying up",
            release_label: "emr-7.10.0",
            capacity: Capacity::Groups,
            carries_a_step: false,
            keeps_alive: true,
        },
        Row {
            case: "a uniform instance count with a queued step, staying up",
            release_label: "emr-6.15.0",
            capacity: Capacity::Uniform,
            carries_a_step: true,
            keeps_alive: true,
        },
        Row {
            case: "instance fleets with a queued step, not staying up",
            release_label: "emr-7.10.0",
            capacity: Capacity::Fleets,
            carries_a_step: true,
            keeps_alive: false,
        },
    ]
}

/// The `RunJobFlow` request one row launches with.
fn launch_request(row: &Row) -> Value {
    let mut instances = json!({
        "Ec2SubnetId": "subnet-0a1b2c3d4e5f60718",
        "KeepJobFlowAliveWhenNoSteps": row.keeps_alive,
        "TerminationProtected": false,
    });
    match row.capacity {
        Capacity::Groups => {
            instances["InstanceGroups"] = json!([{
                "Name": "primary",
                "InstanceRole": "MASTER",
                "InstanceType": "m5.xlarge",
                "InstanceCount": 1,
                "Market": "ON_DEMAND",
            }]);
        }
        Capacity::Uniform => {
            instances["InstanceCount"] = json!(1);
            instances["MasterInstanceType"] = json!("m5.xlarge");
        }
        Capacity::Fleets => {
            instances["InstanceFleets"] = json!([{
                "Name": "primary",
                "InstanceFleetType": "MASTER",
                "TargetOnDemandCapacity": 1,
                "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge" }],
            }]);
        }
    }
    let mut request = json!({
        "Name": row.case,
        "ReleaseLabel": row.release_label,
        "Applications": [{ "Name": "Hadoop" }],
        "ServiceRole": SERVICE_ROLE,
        "JobFlowRole": INSTANCE_PROFILE,
        "VisibleToAllUsers": true,
        "Instances": instances,
    });
    if row.carries_a_step {
        request["Steps"] = json!([{
            "Name": "queued",
            "ActionOnFailure": "CONTINUE",
            "HadoopJarStep": { "Jar": "command-runner.jar", "Args": ["bash", "-c", "true"] },
        }]);
    }
    request
}

/// What one row's cluster was read as, in order.
struct Walk {
    cluster_id: String,
    /// The states read, with a repeat of the state already standing collapsed into it.
    states: Vec<String>,
    /// How many reads found the cluster still coming up.
    pre_ready_reads: u32,
    /// The cluster as it was read once it had settled.
    settled: Value,
}

impl Walk {
    fn record(&mut self, state: &str) {
        if self.states.last().map(String::as_str) != Some(state) {
            self.states.push(state.to_string());
        }
    }
}

/// The `Status.State` of a described cluster.
fn state_of(cluster: &Value) -> String {
    at(cluster, &["Status", "State"])
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The instant `member` of a cluster's timeline, in the epoch seconds the service serves a
/// `Date` in.
fn instant(case: &str, cluster: &Value, member: &str) -> f64 {
    at(cluster, &["Status", "Timeline", member])
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: the cluster reports {member}, got {cluster}"))
}

/// The one step of `cluster_id`, as `ListSteps` reports it, or `None` while it holds none.
async fn step_of(emr: &Emr, cluster_id: &str) -> Option<Value> {
    let listed = emr.list_steps(json!({ "ClusterId": cluster_id })).await;
    listed["Steps"].as_array()?.first().cloned()
}

/// Whether `ListClusters` names `cluster_id` among the clusters in `states`.
async fn listed_under(emr: &Emr, states: &[&str], cluster_id: &str) -> bool {
    let listed = emr
        .ok("ListClusters", json!({ "ClusterStates": states }))
        .await;
    listed["Clusters"].as_array().is_some_and(|clusters| {
        clusters
            .iter()
            .any(|cluster| cluster["Id"].as_str() == Some(cluster_id))
    })
}

/// THE RULE over the whole table.
#[tokio::test]
async fn a_client_on_its_own_cadence_reads_every_state_of_the_walk_up() {
    let emr = Emr::new();
    let rows = rows();

    // Every row is launched first and read ONCE straight after its own launch — the state a
    // client acting immediately sees, which is the first phase: it is never skipped.
    let mut walks: Vec<Walk> = Vec::new();
    for row in &rows {
        let cluster_id = emr.run_job_flow(launch_request(row)).await;
        let first = emr.describe_cluster(&cluster_id).await;
        assert_eq!(
            state_of(&first),
            COMING_UP[0],
            "case {:?}: a cluster a launch accepted is first reported {}, got {first}",
            row.case,
            COMING_UP[0]
        );
        walks.push(Walk {
            cluster_id,
            states: vec![COMING_UP[0].to_string()],
            pre_ready_reads: 1,
            settled: Value::Null,
        });
    }

    // One collection over every row at once, so the spans the clock owes them run together
    // rather than one row's walk standing in front of the next row's launch.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut all_settled = true;
        for (row, walk) in rows.iter().zip(&mut walks) {
            if !walk.settled.is_null() {
                continue;
            }
            // The step and the listing are read BEFORE the cluster, so a cluster still coming
            // up at the later instant was also coming up at theirs: a state only ever moves
            // forward, so this cannot read a step of an already-ready cluster as if it were
            // queued, nor fail a listing of a cluster that has since come up.
            let step = if row.carries_a_step {
                step_of(&emr, &walk.cluster_id).await
            } else {
                None
            };
            let named_coming_up = listed_under(&emr, &COMING_UP, &walk.cluster_id).await;
            let cluster = emr.describe_cluster(&walk.cluster_id).await;
            let state = state_of(&cluster);
            walk.record(&state);
            if SETTLED.contains(&state.as_str()) {
                walk.settled = cluster;
                continue;
            }
            all_settled = false;
            walk.pre_ready_reads = walk.pre_ready_reads.saturating_add(1);
            // `ListClusters` places the cluster under the state `DescribeCluster` reports.
            assert!(
                named_coming_up,
                "case {:?}: a cluster reading {state} is named by \
                 ListClusters(ClusterStates={COMING_UP:?}), got {cluster}",
                row.case
            );
            // A step queued into the window has not started: it is PENDING, it reports the
            // instant it was created, and it reports no start at all.
            if let Some(step) = step {
                let case = row.case;
                assert_eq!(
                    step["Status"]["State"].as_str(),
                    Some("PENDING"),
                    "case {case:?}: a step queued while the cluster reads {state} is PENDING, \
                     got {step}"
                );
                assert!(
                    step["Status"]["Timeline"]["CreationDateTime"].is_number(),
                    "case {case:?}: a queued step reports when it was created, got {step}"
                );
                assert!(
                    step["Status"]["Timeline"]["StartDateTime"].is_null(),
                    "case {case:?}: a step queued while the cluster reads {state} has not \
                     started, got {step}"
                );
            }
        }
        if all_settled {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "every row must leave provisioning, got {:?}",
            walks.iter().map(|walk| &walk.states).collect::<Vec<_>>()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }

    for (row, walk) in rows.iter().zip(&walks) {
        let case = row.case;
        let read = &walk.states;

        // (1) The walk itself: both states the model names for coming up, in that order, and
        // then the ready state — never a jump from the first phase to being up.
        assert!(
            read.len() >= 3,
            "case {case:?}: coming up is a walk through {COMING_UP:?} and then a ready state, \
             got {read:?}"
        );
        assert_eq!(
            read[..2],
            COMING_UP[..],
            "case {case:?}: the walk starts {COMING_UP:?}, got {read:?}"
        );
        assert!(
            SETTLED.contains(&read[2].as_str()),
            "case {case:?}: the walk leaves provisioning for a ready state, got {read:?}"
        );
        assert!(
            matches!(read[2].as_str(), "RUNNING" | "WAITING"),
            "case {case:?}: a launch whose references nothing refused comes UP, got {read:?}"
        );

        // (2) How long it took, read off the cluster's OWN timeline: the two phases in turn.
        let created = instant(case, &walk.settled, "CreationDateTime");
        let ready = instant(case, &walk.settled, "ReadyDateTime");
        let took = Duration::from_secs_f64((ready - created).max(0.0));
        let expected = CLUSTER_PHASE_SPAN.saturating_mul(2);
        assert_eq!(
            expected, CLUSTER_BRING_UP_SPAN,
            "case {case:?}: the bring-up is the two phases in turn, got {CLUSTER_BRING_UP_SPAN:?} \
             against {expected:?}"
        );
        assert!(
            took.abs_diff(expected) <= TIMESTAMP_PRECISION,
            "case {case:?}: a cluster is ready {expected:?} after it was created, got {took:?} \
             between {created} and {ready}"
        );

        // (3) …which is what a client reading on its own cadence gets several reads inside: the
        // count is derived from the SERVED timeline, not from this case's clock.
        let cadence = CLUSTER_PROVISIONING_POLL_CADENCE.as_secs_f64();
        let on_cadence = (took.as_secs_f64() / cadence).ceil() as u32;
        assert!(
            on_cadence >= MIN_PRE_READY_READS,
            "case {case:?}: a client polling every {cadence}s reads a cluster that is coming up \
             at least {MIN_PRE_READY_READS} times, got {on_cadence} over {took:?}"
        );
        // And neither phase is shorter than one of those intervals, so neither is stepped over.
        assert!(
            CLUSTER_PHASE_SPAN >= CLUSTER_PROVISIONING_POLL_CADENCE,
            "case {case:?}: each phase lasts at least one {cadence}s interval, got \
             {CLUSTER_PHASE_SPAN:?}"
        );

        // (4) The reads this case took of the walk, which is the same window from the other
        // side: it saw the cluster coming up more than once.
        assert!(
            walk.pre_ready_reads >= MIN_PRE_READY_READS,
            "case {case:?}: the walk is read while it is still coming up at least \
             {MIN_PRE_READY_READS} times, got {}",
            walk.pre_ready_reads
        );
    }
}
