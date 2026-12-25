// SPDX-License-Identifier: CC0-1.0

//! WHEN each asynchronous stage of standing a managed node group's data plane up falls
//! due — the fact a client that deploys one and waits for a verdict depends on.
//!
//! The RULE under test: **every asynchronous stage of bringing a cluster, its managed
//! node group and a workload on them up is owed by this service's CLOCK at an instant
//! the accepting call records on the record it writes — strictly after the instant that
//! record was created, so the transient state the call answered with (`Cluster$status`
//! and `Nodegroup$status` `CREATING`, a pod's `Pending` phase) is what every caller
//! reading inside the span is told, and no later than ONE settlement window after it, so
//! the next read made after that instant materialises the move and a client reaches the
//! terminal state — `ACTIVE`, a node carrying `{type: Ready, status: "True"}`, a terminal
//! pod phase — by LOOKING AGAIN inside the session that started the deploy. No stage of
//! the chain waits on being polled, and none of them is owed on the timescale real
//! provisioning takes.**
//!
//! That is the difference between a deploy a client can wait for and one it cannot. The
//! budgets such a client puts on these stages are minutes to half an hour each, and the
//! session it spends them in is far shorter: a stage whose move is owed on the far side of
//! that session, or owed at no instant at all, leaves the client with nothing decided —
//! no node group status, no node listing and no pod phase — rather than with a verdict.
//!
//! The rows differ along what the rule generalises over: WHICH stage of the chain is owed
//! the move (the cluster's activation, the node group's, and the start of the pod placed
//! on the nodes that joined), and HOW MANY instances the node group's capacity holds,
//! which is what a real deploy's span would grow with and this one must not.
//!
//! What this adds to the suites beside it: `nodegroup_settles_for_a_data_plane_client.rs`
//! and `nodegroup_deploy_and_pull_reaches_a_verdict.rs` drive the same chain and assert
//! the states it reaches; this suite asserts WHEN each of those moves is owed, read off
//! the store the accepting call wrote it to, which is what makes those states reachable
//! within a session at all. The rule's own assertion is ONE assertion, so the stage shape
//! and the window check are the ones `certificate_authority_settlement_window.rs` already
//! owns ([`crate::certificate_authority_settlement_window::assert_owed_promptly`]), held
//! here against the stages of a node-group deploy rather than those of a rotation.
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched
//! for it, and no Amazon EC2 service is mounted in this crate's harness — so the rows
//! write them into the same `NodegroupCapacity::nodes` the node-group create fills from
//! those services, through the helper `kubernetes_cluster_resources.rs` already owns. The
//! The pod's image is a reference no registry this emulator holds answers for, so nothing
//! is decided about the pull and what is under test is the span its start is owed in. Each
//! due instant is read from the STORE and held against the record's own `created_at`,
//! never against this test's clock, so the suite says the same thing on a fast host and on
//! a loaded one. Every terminal state is reached by LOOKING AGAIN until the condition
//! holds or a generous deadline passes; nothing here sleeps a span out or asserts on
//! elapsed time.

use std::sync::Arc;

use serde_json::json;
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::{
    POD_PHASE_FAILED, POD_PHASE_PENDING, POD_PHASE_SUCCEEDED,
};
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    ComAmazonawsEksAwswesleyfrontendState, STATUS_ACTIVE, STATUS_CREATING,
};

use crate::certificate_authority::{create_cluster, REGION};
use crate::certificate_authority_settlement_window::{
    assert_owed_promptly, cluster_activation, Owed,
};
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active};
use crate::kubernetes_cluster_resources::{instance, register_nodes};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_data_plane_settlement::ready_nodes;
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup};
use crate::wire::{emulator_with_engine, read_until};

/// The namespace the rows' pods are created in — the one every cluster holds.
const NAMESPACE: &str = "default";

/// The container the rows' pods declare, and the one-shot program it runs: it writes a
/// line and exits zero under a restart policy that starts nothing again, so the pod
/// reaches a terminal phase once its containers have been started.
const CONTAINER: &str = "app";
const PROGRAM: [&str; 3] = ["sh", "-c", "echo deployed-ok"];

/// The image the pod declares: a reference no registry this emulator holds answers for,
/// so nothing is decided about the PULL and the stage under test is the pod's start.
const IMAGE: &str = "registry.example.com/deploy-stage-probe:1";

/// The node role every row's node group runs under, and the subnets it spans — the
/// required members of `CreateNodegroup` that this suite does not vary.
const NODE_ROLE: &str = "arn:aws:iam::000000000000:role/eksNodeRole";
const SUBNETS: [&str; 2] = ["subnet-aaaa1111", "subnet-bbbb2222"];

/// One instance a node group's Auto Scaling group launched, as `(instance id,
/// Availability Zone, instance type, private address)`.
type Launched = (&'static str, &'static str, &'static str, &'static str);

/// One row: the estate it deploys and the instances its node group's capacity holds.
struct Row {
    case: &'static str,
    cluster: &'static str,
    nodegroup: &'static str,
    pod: &'static str,
    launched: &'static [Launched],
}

/// The rows (see the module docs): the capacity the node group holds, which a real
/// deploy's spans grow with.
const ROWS: &[Row] = &[
    Row {
        case: "one instance",
        cluster: "owed-stages-one",
        nodegroup: "stages-one",
        pod: "stage-probe-one",
        launched: &[("i-0a1a1a1a1a1a1a1a1", "us-west-2a", "t3.medium", "10.0.1.11")],
    },
    Row {
        case: "two instances in two zones",
        cluster: "owed-stages-two",
        nodegroup: "stages-two",
        pod: "stage-probe-two",
        launched: &[
            ("i-0b2b2b2b2b2b2b2b2", "us-west-2b", "t3.medium", "10.0.2.22"),
            ("i-0c3c3c3c3c3c3c3c3", "us-west-2c", "m5.large", "10.0.3.33"),
        ],
    },
];

/// The stage the node group `nodegroup` of `cluster` is owed its `ACTIVE` move at, as the
/// store holds it — the node-group counterpart of
/// [`crate::certificate_authority_settlement_window::cluster_activation`].
fn nodegroup_activation(
    engine: &Arc<engine::InMemoryEngine>,
    cluster: &str,
    nodegroup: &str,
) -> Owed {
    let handle = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let guard = handle.lock();
    let record = guard
        .nodegroups
        .get(&(
            REGION.to_string(),
            cluster.to_string(),
            nodegroup.to_string(),
        ))
        .unwrap_or_else(|| panic!("the node group {nodegroup:?} must be in the store"));
    Owed {
        created_at: record.created_at,
        due: record.active_at,
    }
}

/// The stage the pod `pod` of that cluster is owed its start at: the instant its node is
/// owed to have taken it, which is when its containers are created.
fn pod_start(engine: &Arc<engine::InMemoryEngine>, cluster: &str, pod: &str) -> Owed {
    let handle = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let guard = handle.lock();
    let record = guard
        .kubernetes_api
        .get(&(REGION.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must serve a Kubernetes API"))
        .objects
        .namespaces
        .get(NAMESPACE)
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must hold the {NAMESPACE:?} namespace"))
        .pods
        .get(pod)
        .unwrap_or_else(|| panic!("the pod {pod:?} must be in the store"));
    Owed {
        created_at: record.created_at,
        due: record.concludes_at,
    }
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — each stage of the deploy is owed a move at an instant no
// earlier than the call that accepted it and no further out than the one window every
// owed move of this service falls due inside, so the whole chain reaches its verdict
// inside the session that started it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_stage_of_a_node_group_deploy_is_owed_inside_the_settlement_window() {
    for row in ROWS {
        let Row {
            case,
            cluster,
            nodegroup,
            pod,
            launched,
        } = row;
        let (router, engine) = emulator_with_engine();
        let mut stages: Vec<(String, Owed)> = Vec::new();

        // STAGE ONE: the cluster's control plane.
        let created = create_cluster(&router, REGION, cluster).await;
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
        stages.push((
            format!("the cluster {cluster:?} reaching ACTIVE"),
            cluster_activation(&engine, REGION, cluster),
        ));
        let described = poll_until_active(&router, REGION, cluster).await;
        let config = kubeconfig_of(cluster, &described);

        // STAGE TWO: the node group on it.
        let held = launched.len();
        let group = create_nodegroup_in(
            &router,
            REGION,
            cluster,
            &json!({
                "nodegroupName": nodegroup,
                "nodeRole": NODE_ROLE,
                "subnets": SUBNETS,
                "scalingConfig": { "minSize": 1, "maxSize": held, "desiredSize": held },
            }),
        )
        .await;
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
        stages.push((
            format!("the node group {nodegroup:?} reaching ACTIVE"),
            nodegroup_activation(&engine, cluster, nodegroup),
        ));

        // The instances that group's Auto Scaling group launched, as the services that
        // own them report them: capacity, not a settled node group.
        let instances: Vec<_> = launched
            .iter()
            .map(|(id, zone, instance_type, address)| instance(id, zone, instance_type, address))
            .collect();
        let names: Vec<String> = instances
            .iter()
            .map(|node| node.node_name().to_string())
            .collect();
        register_nodes(&engine, cluster, nodegroup, &instances);

        // The move the clock owed, materialised by LOOKING AGAIN and by nothing else:
        // the node group reports its terminal status and the cluster serves one Ready
        // node per instance the group holds.
        let settled = read_until(
            case,
            "the node group reaches its terminal status",
            || describe_nodegroup(&router, cluster, nodegroup),
            |answer| answer.body["nodegroup"]["status"] == json!(STATUS_ACTIVE),
        )
        .await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the node group reaches ACTIVE inside the session, got {settled:?}"
        );
        let nodes = ready_nodes(&config, case, held).await;
        for node in &nodes {
            let name = node["metadata"]["name"].as_str().unwrap_or_default();
            assert!(
                names.iter().any(|known| known == name),
                "case {case:?}: expected a node named for one of the group's instances \
                 {names:?}, got {name:?}"
            );
        }

        // STAGE THREE: the workload placed on that capacity.
        let admitted = dial(
            &config,
            case,
            "POST",
            &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
            Some(&json!({
                "metadata": { "name": pod },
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
        assert_eq!(
            admitted.body["status"]["phase"],
            json!(POD_PHASE_PENDING),
            "case {case:?}: the create reports the phase of a pod its node has not taken yet, \
             got {admitted:?}"
        );
        stages.push((
            format!("the pod {pod:?} being started on its node"),
            pod_start(&engine, cluster, pod),
        ));
        let concluded = pod_until(&config, case, pod, "the pod to reach a terminal phase", |read| {
            read.body["status"]["phase"] == json!(POD_PHASE_SUCCEEDED)
                || read.body["status"]["phase"] == json!(POD_PHASE_FAILED)
        })
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!(POD_PHASE_SUCCEEDED),
            "case {case:?}: the container's program exits zero, so the pod succeeds, got {}",
            concluded.body
        );

        // THE TABLE: every stage of the chain, held against the one window through the
        // rule's own assertion. A stage owed at or before the creation of the record it
        // is about could never be read in the transient state its accepting call answered
        // with; one owed past the window is one a client's session ends before, which is a
        // deploy that reaches no verdict.
        assert_eq!(
            stages.len(),
            3,
            "case {case:?}: the chain has three asynchronous stages, got {stages:?}"
        );
        for (stage, owed) in &stages {
            assert_owed_promptly(case, stage, owed);
        }
    }
}
