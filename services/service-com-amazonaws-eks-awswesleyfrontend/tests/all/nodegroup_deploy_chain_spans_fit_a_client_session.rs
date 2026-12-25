// SPDX-License-Identifier: CC0-1.0

//! How LONG the chain a deploy drives on a managed node group is owed for — the part of it
//! that decides whether a client waiting on that chain ever reaches a verdict.
//!
//! The RULE under test: **every move the clock owes on the path from the control-plane
//! create to a workload running on the node group's capacity falls due within a span a
//! client's own session waits out, and each level of that path is owed ONE such span after
//! the level it depends on — the cluster's move out of the transient status `CreateCluster`
//! answers with, the node group's move out of the transient status `CreateNodegroup`
//! answers with, the registration of that group's instances as nodes of the cluster
//! carrying `{type: Ready, status: "True"}`, and the pod's start and run on them.** No move
//! on that path is owed at an instant the caller that started it is no longer around for,
//! and none of them is owed at the instant of the call either: the transient status is
//! observable, and then it is gone within the span.
//!
//! What that is read off: the instant the service RECORDED the move as due, beside the
//! instant it recorded the record as created — their difference is the span the SERVICE
//! chose, so it says the same thing however fast or loaded the host running the test is —
//! and, for the workload, the instants the cluster's own API reports for the pod
//! (`metadata.creationTimestamp`, `status.startTime` and the container's
//! `state.terminated.finishedAt`). Nothing here measures elapsed time, sleeps a span out or
//! asserts on the wall clock; every settled state is reached by LOOKING AGAIN.
//!
//! Why it is worth pinning on its own: the suites beside this one
//! (`nodegroup_data_plane_settlement.rs`, `nodegroup_deploy_and_pull_reaches_a_verdict.rs`)
//! assert that the chain settles AT ALL, waiting for each condition under a deliberately
//! generous deadline — they would stay green if a move were owed minutes after the call
//! that started it, which is exactly the shape of estate a client-sized session never sees
//! settle. This suite asserts the SPANS instead, so a move that grew to a real-provisioning
//! timescale is a failure here rather than a flow nobody can drive to an answer. It is the
//! OTHER half of what `owed_move_settlement.rs` and `addon_owed_move_spans.rs` hold: those
//! two pin that a move is not made inside the call that accepted it, so the transient
//! status is readable at all; this one pins that it is not owed beyond the session either,
//! and does it over the levels a data-plane deploy depends on rather than over one record.
//!
//! The rows differ along what the rule generalises over: how many instances the node
//! group's capacity holds, in how many Availability Zones (hence how many nodes the cluster
//! serves), and the FORM of the create they were asked for with — the smallest request the
//! operation accepts, and one naming the scaling triple, the instance type, the AMI line
//! and the disk size.
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched for
//! it, and no Amazon EC2 service is mounted in this crate's harness — so they are written
//! into the same `NodegroupCapacity::nodes` the create fills from those services, through
//! the helper `kubernetes_cluster_resources.rs` already owns. Every call under test is a
//! real request: a control-plane call through the shared wire harness, or one HTTP/1.1
//! exchange on the address the cluster published for its Kubernetes API.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::{
    POD_PHASE_FAILED, POD_PHASE_SUCCEEDED,
};
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    ComAmazonawsEksAwswesleyfrontendState, NodeInstance, STATUS_ACTIVE, STATUS_CREATING,
};

use crate::certificate_authority::{create_cluster, REGION};
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active};
use crate::kubernetes_cluster_resources::{instance, register_nodes};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_data_plane_settlement::{ready_condition, served_nodes};
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup, minimal_request};
use crate::wire::{emulator_with_engine, read_until};

/// The widest span any ONE move of this chain may be owed for.
///
/// Written out here rather than read off the service's own constants, so raising a span
/// cannot keep this suite green — the same reason the refusal sentences of
/// `asynchronous_control_plane_windows.rs` are spelled out there. The value is what the
/// rule needs: a client that creates the estate and then polls it drives the whole chain
/// inside one session, so every level of it has to fall due in seconds rather than in the
/// minutes a provisioning run takes, and it is the SAME bound for every level, because what
/// the rule bounds is one owed move rather than one particular resource.
const CLIENT_BUDGET: Duration = Duration::from_secs(3);

/// The pod every row runs and the container it declares.
const POD: &str = "budget-probe";
const CONTAINER: &str = "app";

/// The one-shot program that container declares: it writes a line and exits zero under a
/// restart policy that starts nothing again, so the pod reaches a terminal phase once — and
/// the span its run is reported over is the service's own rather than however long a loaded
/// host took to perform it.
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The image the pod declares: a reference no registry this emulator holds answers for, so
/// nothing here is decided about an image PULL — what is under test is the span of the
/// moves, and the pull is the sibling suites' subject.
const IMAGE: &str = "registry.example.com/budget-probe:1";

/// One instance a node group's Auto Scaling group launched, as `(instance id, Availability
/// Zone, instance type, private address)`.
type Launched = (&'static str, &'static str, &'static str, &'static str);

/// One row: the estate it deploys, how the node group was asked for, and the instances its
/// capacity holds.
struct Row {
    case: &'static str,
    cluster: &'static str,
    nodegroup: &'static str,
    /// Whether the create names every optional member of the launch shape, or only the
    /// members the operation requires.
    fully_specified: bool,
    launched: &'static [Launched],
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "one instance, the smallest create the operation accepts",
        cluster: "budget-one",
        nodegroup: "budget-minimal",
        fully_specified: false,
        launched: &[("i-0d1d1d1d1d1d1d1d1", "us-west-2a", "t3.medium", "10.0.4.41")],
    },
    Row {
        case: "two instances in two zones, a create naming the whole launch shape",
        cluster: "budget-two",
        nodegroup: "budget-specified",
        fully_specified: true,
        launched: &[
            ("i-0e2e2e2e2e2e2e2e2", "us-west-2b", "m5.large", "10.0.5.52"),
            ("i-0f3f3f3f3f3f3f3f3", "us-west-2c", "m5.large", "10.0.6.63"),
        ],
    },
];

impl Row {
    /// The `CreateNodegroup` body this row asks for its capacity with.
    fn request(&self) -> Value {
        if !self.fully_specified {
            return minimal_request(self.nodegroup);
        }
        let held = i64::try_from(self.launched.len()).unwrap_or(1);
        json!({
            "nodegroupName": self.nodegroup,
            "nodeRole": "arn:aws:iam::000000000000:role/eksNodeRole",
            "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
            "scalingConfig": { "minSize": 1, "maxSize": held, "desiredSize": held },
            "instanceTypes": ["m5.large"],
            "amiType": "AL2023_x86_64_STANDARD",
            "diskSize": 50,
        })
    }

    /// The instances this row's capacity holds, as the services that own them report them.
    fn instances(&self) -> Vec<NodeInstance> {
        self.launched
            .iter()
            .map(|(id, zone, instance_type, address)| instance(id, zone, instance_type, address))
            .collect()
    }
}

/// The span the service recorded between a record being created and the clock owing it its
/// terminal status: `due - created`, both instants as the service wrote them.
fn owed_span(case: &str, what: &str, created_at: SystemTime, due: Option<SystemTime>) -> Duration {
    let due = due.unwrap_or_else(|| {
        panic!("case {case:?}: the clock must owe {what} its terminal status, no instant is stored")
    });
    due.duration_since(created_at).unwrap_or_else(|error| {
        panic!("case {case:?}: {what} must be owed its move after it was created, got {error}")
    })
}

/// The span the cluster `cluster` records between its create and the `ACTIVE` move the
/// clock owes it.
fn cluster_owed_span(engine: &engine::InMemoryEngine, case: &str, cluster: &str) -> Duration {
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let guard = store.lock();
    let record = guard
        .clusters
        .get(&(REGION.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("case {case:?}: the cluster {cluster:?} must be in the store"));
    owed_span(case, "the cluster", record.created_at, record.active_at)
}

/// The same span for the node group `nodegroup` of `cluster`.
fn nodegroup_owed_span(
    engine: &engine::InMemoryEngine,
    case: &str,
    cluster: &str,
    nodegroup: &str,
) -> Duration {
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let guard = store.lock();
    let record = guard
        .nodegroups
        .get(&(
            REGION.to_string(),
            cluster.to_string(),
            nodegroup.to_string(),
        ))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the node group {nodegroup:?} must be in the store")
        });
    owed_span(case, "the node group", record.created_at, record.active_at)
}

/// Assert one owed span is a span a client's session covers: non-zero, so the transient
/// status the create answered with is observable, and no wider than [`CLIENT_BUDGET`].
fn assert_within_budget(case: &str, what: &str, span: Duration) {
    assert!(
        !span.is_zero(),
        "case {case:?}: {what} must be owed its move after a non-zero span, so a caller that \
         reads straight after the create still sees the transient status, got {span:?}"
    );
    assert!(
        span <= CLIENT_BUDGET,
        "case {case:?}: {what} must be owed its move within {CLIENT_BUDGET:?} of the call that \
         started it, got {span:?}"
    );
}

/// The instant a Kubernetes object reports at `member`, as whole seconds since the epoch —
/// the resolution the cluster's API serves them at.
fn reported_seconds(case: &str, member: &str, value: &Value) -> i64 {
    let text = value
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the pod must report {member}, got {value:?}"));
    ::aws_smithy_types::DateTime::from_str(text, ::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: {member} must be an RFC 3339 instant, got {text:?}: {error}")
        })
        .secs()
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — every move the deploy chain waits on is owed within a span a
// client's session covers, one span per level of the chain.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_move_the_deploy_chain_waits_on_is_owed_within_a_client_session() {
    let budget_seconds = i64::try_from(CLIENT_BUDGET.as_secs()).unwrap_or(i64::MAX);

    for row in ROWS {
        let case = row.case;
        let (router, engine) = emulator_with_engine();

        // LEVEL ONE: the cluster. The create answers with the transient status, and the
        // instant the record carries for its move is the span the service chose for it.
        let created = create_cluster(&router, REGION, row.cluster).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );
        assert_eq!(
            created.cluster()["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create reports the transient status a client polls on, got \
             {created:?}"
        );
        assert_within_budget(
            case,
            "the cluster",
            cluster_owed_span(&engine, case, row.cluster),
        );

        let described = poll_until_active(&router, REGION, row.cluster).await;
        let config = kubeconfig_of(row.cluster, &described);

        // LEVEL TWO: the node group on it, asked for the way this row asks.
        let group = create_nodegroup_in(&router, REGION, row.cluster, &row.request()).await;
        assert_eq!(
            group.status, 200,
            "case {case:?}: expected 200 from CreateNodegroup, got {group:?}"
        );
        assert_eq!(
            group.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create reports the transient status a client polls on, got \
             {group:?}"
        );
        assert_within_budget(
            case,
            "the node group",
            nodegroup_owed_span(&engine, case, row.cluster, row.nodegroup),
        );

        // LEVEL THREE: the instances its capacity holds become nodes of the cluster. That
        // is owed at the SAME move as the node group's own — so the read that first sees
        // the group `ACTIVE` already sees its nodes, rather than starting another wait.
        let instances = row.instances();
        register_nodes(&engine, row.cluster, row.nodegroup, &instances);
        let settled = read_until(
            case,
            "the node group to reach ACTIVE",
            || describe_nodegroup(&router, row.cluster, row.nodegroup),
            |answer| answer.body["nodegroup"]["status"] == json!(STATUS_ACTIVE),
        )
        .await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the node group must reach its terminal status, got {settled:?}"
        );

        let (listed, items) = served_nodes(&config, case).await;
        assert_eq!(
            items.len(),
            instances.len(),
            "case {case:?}: the read that first sees the group settled must already see one \
             node per instance it holds, got {listed:?}"
        );
        for expected in &instances {
            let name = expected.node_name();
            let node = items
                .iter()
                .find(|node| node["metadata"]["name"] == json!(name))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the node {name:?} must be served, got {items:?}")
                });
            let ready = ready_condition(case, node);
            assert_eq!(
                ready["status"],
                json!("True"),
                "case {case:?}: the node {name:?} of a settled group has registered, got {ready:?}"
            );
        }

        // LEVEL FOUR: the workload on that capacity. What the cluster reports for the pod
        // is where its start and its run are read off.
        let admitted = dial(
            &config,
            case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&json!({
                "metadata": { "name": POD },
                "spec": {
                    "restartPolicy": "Never",
                    "containers": [{
                        "name": CONTAINER,
                        "image": IMAGE,
                        "command": PROGRAM,
                    }],
                },
            })),
        )
        .await;
        assert_eq!(
            admitted.status, 201,
            "case {case:?}: expected 201 from the pod create, got {admitted:?}"
        );

        let concluded = pod_until(
            &config,
            case,
            POD,
            "the pod to reach a terminal phase",
            |read| {
                read.body["status"]["phase"] == json!(POD_PHASE_SUCCEEDED)
                    || read.body["status"]["phase"] == json!(POD_PHASE_FAILED)
            },
        )
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!(POD_PHASE_SUCCEEDED),
            "case {case:?}: the container's program exits zero, so the pod succeeds, got {}",
            concluded.body
        );

        let born = reported_seconds(
            case,
            "metadata.creationTimestamp",
            &concluded.body["metadata"]["creationTimestamp"],
        );
        let started = reported_seconds(
            case,
            "status.startTime",
            &concluded.body["status"]["startTime"],
        );
        let finished = reported_seconds(
            case,
            "status.containerStatuses[0].state.terminated.finishedAt",
            &concluded.body["status"]["containerStatuses"][0]["state"]["terminated"]["finishedAt"],
        );
        assert!(
            (0..=budget_seconds).contains(&(started - born)),
            "case {case:?}: the node must take the pod within {budget_seconds}s of its create, \
             got creationTimestamp {born} and startTime {started}"
        );
        assert!(
            (0..=budget_seconds).contains(&(finished - started)),
            "case {case:?}: the container's program must have run within {budget_seconds}s of \
             the pod starting, got startTime {started} and finishedAt {finished}"
        );
        assert!(
            (0..=budget_seconds).contains(&(finished - born)),
            "case {case:?}: the whole workload level must be owed within {budget_seconds}s, got \
             creationTimestamp {born} and finishedAt {finished}"
        );
    }
}
