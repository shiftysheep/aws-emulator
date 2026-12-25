// SPDX-License-Identifier: CC0-1.0

//! A managed node group SETTLES into a data plane the cluster it belongs to serves,
//! and a client observes that happening inside its own session.
//!
//! The RULE under test: **a node group's instances are nodes of its cluster exactly
//! while the node group's own status says it has registered them. The create answers
//! with the transient status a client polls on (`Nodegroup$status`, which the model
//! targets at `NodegroupStatus`) and the cluster serves no node for the group for as
//! long as the clock still owes it that move; once the clock owes it, the move is
//! materialised by LOOKING AGAIN — no call brings it forward and nothing prompts it —
//! and from then on every instance the group holds is reported at the address the
//! cluster published for its Kubernetes API (`Cluster$endpoint`, "the endpoint for
//! your Kubernetes API server") as a node carrying `{type: Ready, status: "True"}`,
//! onto which the scheduler places a pod that then runs its program to a terminal
//! phase.**
//!
//! That is the whole chain a client waiting on capacity drives — `aws eks wait
//! nodegroup-active`, then `kubectl wait --for=condition=Ready node`, then a workload
//! — so the suites below assert it in the order the client observes it rather than
//! only at its ends.
//!
//! The rows differ along what the rule generalises over: how many instances the node
//! group holds and what each one launched as (its type and its Availability Zone),
//! which is what decides how many nodes the cluster serves and what each reports.
//!
//! The nodes a node group registered are the instances the Amazon EC2 services
//! launched for it, and no Amazon EC2 service is mounted in this crate's harness — so
//! the instances are written into the same `NodegroupCapacity::nodes` the node-group
//! create fills from those services, through the helper
//! `kubernetes_cluster_resources.rs` already owns. Every call under test is a real
//! request: a control-plane call through the shared wire harness, or one HTTP/1.1
//! exchange on the address the cluster published. Every wait is for a CONDITION,
//! re-read until it holds or a generous deadline passes; nothing here measures
//! elapsed time, and the one span a case has to OBSERVE is driven on the record
//! rather than raced, through the clock-driving writer the sibling
//! `asynchronous_control_plane_windows.rs` already owns
//! ([`hold_nodegroup_activation`]).

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    NodeInstance, OWED_MOVE_SETTLEMENT_WINDOW, STATUS_CREATING,
};

use crate::asynchronous_control_plane_windows::hold_nodegroup_activation;
use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup, minimal_request};
use crate::wire::read_until;

/// One instance an Auto Scaling group launched for a node group, as
/// `(instance id, Availability Zone, instance type, private address)`.
type Launched = (&'static str, &'static str, &'static str, &'static str);

/// One row: the node group, and the instances its Auto Scaling group holds.
struct Row {
    case: &'static str,
    nodegroup: &'static str,
    launched: &'static [Launched],
}

/// The rows. They differ along how many instances the group holds and what each
/// launched as, which is what the first rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "one instance",
        nodegroup: "settling-one",
        launched: &[("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11")],
    },
    Row {
        case: "two instances, in two zones and of two types",
        nodegroup: "settling-two",
        launched: &[
            ("i-0bbb2222bbb2222bb", "us-west-2b", "m5.large", "10.0.2.22"),
            ("i-0ccc3333ccc3333cc", "us-west-2c", "t3.large", "10.0.3.33"),
        ],
    },
];

/// The pod every placement case runs, and the program its container declares: a
/// one-shot program that writes a line and exits, under the policy that restarts
/// nothing, so the pod reaches a terminal phase.
const POD: &str = "capacity-probe";
const CONTAINER: &str = "app";
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The image the pod declares: a reference no registry this emulator holds answers
/// for, so nothing is decided about the PULL and what is under test is the node the
/// pod was placed on and what its container did there.
const IMAGE: &str = "registry.example.com/capacity-probe:1";

/// The instances of one row, as the services that own them report them.
fn launched_instances(row: &Row) -> Vec<NodeInstance> {
    row.launched
        .iter()
        .map(|(id, zone, instance_type, address)| instance(id, zone, instance_type, address))
        .collect()
}

/// The nodes the cluster serves, read at the address it published for its Kubernetes
/// API the way a client reads them.
pub(crate) async fn served_nodes(config: &Kubeconfig, case: &str) -> (ApiAnswer, Vec<Value>) {
    let listed = dial(config, case, "GET", "/api/v1/nodes", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the cluster's nodes must be served, got {listed:?}"
    );
    let items = listed.body["items"].as_array().cloned().unwrap_or_default();
    (listed, items)
}

/// The `Ready` condition of a node document, which is the one a client waits on.
pub(crate) fn ready_condition(case: &str, node: &Value) -> Value {
    node["status"]["conditions"]
        .as_array()
        .and_then(|conditions| {
            conditions
                .iter()
                .find(|condition| condition["type"] == json!("Ready"))
                .cloned()
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected a Ready condition, got {node:?}"))
}

/// How long [`ready_nodes`] gives the cluster to serve the nodes a node group's capacity
/// holds, and how often it looks again. Generous: the span waited on is the service's own
/// node-group settlement span, and nothing here measures elapsed time.
const READY_NODE_DEADLINE: Duration = Duration::from_secs(60);
const READY_NODE_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The cluster's nodes, re-read at the address it published for its Kubernetes API until
/// it serves exactly `wanted` of them and every one reports `{type: Ready, status:
/// "True"}`; fails naming the case and the last answer when the deadline passes first.
///
/// Beside [`served_nodes`] and [`ready_condition`] so the suites that WAIT for a node
/// group's capacity to show up as Ready nodes look again through one loop rather than
/// through a copy of it. Nothing but the cluster's own address is called while it polls:
/// the move being waited for is one the control plane owes the node group.
pub(crate) async fn ready_nodes(config: &Kubeconfig, case: &str, wanted: usize) -> Vec<Value> {
    let deadline = Instant::now() + READY_NODE_DEADLINE;
    loop {
        let (listed, items) = served_nodes(config, case).await;
        let all_ready = items.len() == wanted
            && items.iter().all(|node| {
                node["status"]["conditions"]
                    .as_array()
                    .is_some_and(|conditions| {
                        conditions.iter().any(|condition| {
                            condition["type"] == json!("Ready")
                                && condition["status"] == json!("True")
                        })
                    })
            });
        if all_ready {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} Ready node(s) of the node group; the last answer \
             was {listed:?}"
        );
        tokio::time::sleep(READY_NODE_POLL_INTERVAL).await;
    }
}

// ---------------------------------------------------------------------------
// RULE: a node group's instances are nodes of its cluster exactly while its status
// says it has registered them — none while the clock still owes the group its
// `ACTIVE` move, and one Ready node per instance once that move is materialised by a
// read.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_node_groups_instances_become_ready_nodes_when_the_group_reaches_active() {
    for row in ROWS {
        let Row {
            case,
            nodegroup,
            launched: _,
        } = row;
        let cluster = format!("{nodegroup}-cluster");
        let (router, engine, config) = published_cluster(&cluster).await;

        let created =
            create_nodegroup_in(&router, REGION, &cluster, &minimal_request(nodegroup)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateNodegroup, got {created:?}"
        );
        assert_eq!(
            created.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create reports the transient status, got {created:?}"
        );

        // The group's Auto Scaling group already holds its instances, and the clock
        // still owes the group its move: held past the window every owed move of this
        // service falls due inside, so what follows is what a client reads WHILE the
        // group is still coming up, whatever the host's speed.
        hold_nodegroup_activation(
            &engine,
            &cluster,
            nodegroup,
            SystemTime::now() + 2 * OWED_MOVE_SETTLEMENT_WINDOW,
        );
        let instances = launched_instances(row);
        register_nodes(&engine, &cluster, nodegroup, &instances);

        let pending = describe_nodegroup(&router, &cluster, nodegroup).await;
        assert_eq!(
            pending.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: a group whose move is still owed reports the transient status, \
             got {pending:?}"
        );
        let (listed, items) = served_nodes(&config, case).await;
        assert!(
            items.is_empty(),
            "case {case:?}: a group that has not registered its instances contributes no \
             node, got {listed:?}"
        );
        for expected in &instances {
            let name = expected.node_name();
            let read = dial(&config, case, "GET", &format!("/api/v1/nodes/{name}"), None).await;
            assert_eq!(
                (read.status, read.body["reason"].clone()),
                (404, json!("NotFound")),
                "case {case:?}: the instance {name:?} is no node of the cluster yet, got \
                 {read:?}"
            );
        }

        // The clock now owes the move. It is reached by LOOKING AGAIN: nothing but the
        // reporting call a client was already making materialises it.
        hold_nodegroup_activation(
            &engine,
            &cluster,
            nodegroup,
            SystemTime::now() - Duration::from_secs(1),
        );
        let settled = read_until(
            case,
            "the node group to reach ACTIVE",
            || describe_nodegroup(&router, &cluster, nodegroup),
            |answer| answer.body["nodegroup"]["status"] == json!("ACTIVE"),
        )
        .await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!("ACTIVE"),
            "case {case:?}: the group must reach ACTIVE, got {settled:?}"
        );

        let (listed, items) = served_nodes(&config, case).await;
        assert_eq!(
            items.len(),
            instances.len(),
            "case {case:?}: one node per instance the group holds, got {listed:?}"
        );
        for expected in &instances {
            let name = expected.node_name();
            let node = items
                .iter()
                .find(|node| node["metadata"]["name"] == json!(name))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the node {name:?} must be reported, got {items:?}")
                });
            let ready = ready_condition(case, node);
            assert_eq!(
                ready["status"],
                json!("True"),
                "case {case:?}: the node {name:?} of a settled group has registered, got \
                 {ready:?}"
            );
            assert_eq!(
                node["spec"]["providerID"],
                json!(format!(
                    "aws:///{}/{}",
                    expected.availability_zone, expected.instance_id
                )),
                "case {case:?}: the node {name:?} names the instance behind it, got {node:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: the capacity a settled node group registered is capacity the cluster
// SCHEDULES ON — a pod admitted to such a cluster is placed on one of that group's
// own instances and its container runs there to a terminal phase.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_pod_runs_on_an_instance_the_settled_node_group_registered() {
    for row in ROWS {
        let Row {
            case,
            nodegroup,
            launched: _,
        } = row;
        let cluster = format!("{nodegroup}-workload");
        let (router, engine, config) = published_cluster(&cluster).await;

        // The node group as a client gets one: created, then polled until it reports
        // ACTIVE, with nothing prompting the move.
        active_nodegroup(&router, &cluster, nodegroup).await;
        let instances = launched_instances(row);
        register_nodes(&engine, &cluster, nodegroup, &instances);

        let created = dial(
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
            created.status, 201,
            "case {case:?}: the pod must be created, got {created:?}"
        );

        let concluded = pod_until(&config, case, POD, "the pod to terminate", |read| {
            read.body["status"]["phase"] == json!("Succeeded")
                || read.body["status"]["phase"] == json!("Failed")
        })
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!("Succeeded"),
            "case {case:?}: a pod whose one container completed succeeded, got {concluded:?}"
        );

        // It ran on an instance THIS node group holds, rather than on a node nothing
        // launched.
        let names: Vec<String> = instances
            .iter()
            .map(|held| held.node_name().to_string())
            .collect();
        let placed = concluded.body["spec"]["nodeName"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            names.contains(&placed),
            "case {case:?}: expected the pod on one of {names:?}, got {placed:?}"
        );

        let statuses = concluded.body["status"]["containerStatuses"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            statuses.len(),
            1,
            "case {case:?}: one status per container, got {concluded:?}"
        );
        assert_eq!(
            statuses[0]["state"]["terminated"]["exitCode"],
            json!(0),
            "case {case:?}: the program the container declared completed, got {:?}",
            statuses[0]
        );
    }
}
