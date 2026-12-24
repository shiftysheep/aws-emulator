// SPDX-License-Identifier: CC0-1.0

//! What a client that WAITS on the data plane of a managed node group is served, read after
//! read after read.
//!
//! The RULE under test: **a managed node group settles into a runnable data plane the
//! cluster's own Kubernetes API observes — once the span this service owes the create has
//! passed, `DescribeNodegroup` reports the group `ACTIVE` (`Nodegroup$status`, the
//! `NodegroupStatus` enum over `CREATING | ACTIVE | UPDATING | DELETING | CREATE_FAILED |
//! DELETE_FAILED | DEGRADED`), the cluster reports one node per instance the group launched
//! carrying `{type: Ready, status: "True"}`, and a pod placed on that node has its image
//! pulled (a reference under the `ecrRepositoryPrefix` of a pull through cache rule by
//! caching the upstream image into this account's private registry,
//! `CreatePullThroughCacheRule`) and its program run to a terminal phase — and every read of
//! that settled estate is REPORTING ONLY: looking again at the nodes, at one node, at the
//! pods, at one pod, at the node group or at the registry reports the state the clock
//! settled on and changes none of it, so the node stays Ready, the pod keeps the one
//! terminal phase and the one container termination it recorded, its container is not
//! started again, and no further image is imported.**
//!
//! That second half is what a bring-up client actually does with this estate: it polls
//! `kubectl get nodes` until a node is Ready and then polls its pod until the pod reports a
//! phase, hundreds of reads in all, so a data plane whose reads moved it would leave such a
//! client watching a node leave Ready or a finished pod start over instead of converging on
//! a verdict.
//!
//! The rows differ along what the rule generalises over: WHICH read is repeated — a
//! collection and a single object, of the nodes and of the pods — since each is served by a
//! reader of its own and each is one a waiting client makes.
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched for
//! it and no Amazon EC2 service is mounted in this crate's harness, so the estate is the one
//! `nodegroup_node_pulls_its_cached_image.rs` already stands up — this service beside Amazon
//! ECR and IAM on one engine, with the group's instance written the way those services report
//! one. Every wait is for a CONDITION, re-read until it holds or a generous deadline passes;
//! nothing here measures elapsed time or sleeps a span out.

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::STATUS_ACTIVE;

use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_lifecycle::describe_nodegroup;
use crate::nodegroup_node_pulls_its_cached_image::{
    cluster_with_a_ready_node, create_cache_rule, described_repositories, described_tags, emulator,
    node_role, proxy_registry_host, CONTAINER, ECR_READ_POLICY, NODEGROUP, WORKER_NODE_POLICY,
};

/// The cluster this suite's estate is, and the instance its node group's Auto Scaling group
/// launched for it.
const CLUSTER: &str = "polled-data-plane";
const INSTANCE: &str = "i-0bc77777bc77777bc";
const ADDRESS: &str = "10.0.7.74";

/// The pull through cache rule the pod's image is addressed under, and the upstream image it
/// asks for: a path and a release NEITHER of the suites beside this one pulls, so what is
/// asserted is the rule rather than one remembered reference.
const CACHE_PREFIX: &str = "polled-mirror";
const UPSTREAM_PATH: &str = "docker/library/busybox";
const UPSTREAM_TAG: &str = "1.36";

/// The pod the client runs, and the one-shot program its container declares: it writes a
/// line and exits zero under the policy that restarts nothing, so the pod reaches the
/// terminal phase the client is waiting for.
const POD: &str = "mirror-probe";
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// How many times each row's read is repeated once the estate has settled. Small and fixed:
/// what is under test is that a read changes nothing, which the FIRST repeat already decides
/// and the ones after it hold through a series the length a client's poll loop makes.
const REPEATS: usize = 4;

/// Which read of the settled estate a row repeats.
#[derive(Debug, Clone, Copy)]
enum Read {
    /// The node collection, which is the read `kubectl get nodes` makes.
    NodeCollection,
    /// One node by name, which is the read a client narrows to once it knows the name.
    NodeByName,
    /// The pod collection of the namespace the client submitted its workload into.
    PodCollection,
    /// One pod by name, which is the read a client polls a workload's phase with.
    PodByName,
}

/// One row: the read it repeats.
struct Row {
    case: &'static str,
    read: Read,
}

/// The rows. They differ along which read is repeated, each one a waiting client makes.
const ROWS: &[Row] = &[
    Row {
        case: "the node collection, as a client waiting for capacity lists it",
        read: Read::NodeCollection,
    },
    Row {
        case: "one node by name",
        read: Read::NodeByName,
    },
    Row {
        case: "the pod collection of the namespace the workload went into",
        read: Read::PodCollection,
    },
    Row {
        case: "one pod by name, as a client polling a workload's phase reads it",
        read: Read::PodByName,
    },
];

/// The path a row's read is made on.
fn path_of(read: Read, node: &str) -> String {
    match read {
        Read::NodeCollection => "/api/v1/nodes".to_string(),
        Read::NodeByName => format!("/api/v1/nodes/{node}"),
        Read::PodCollection => "/api/v1/namespaces/default/pods".to_string(),
        Read::PodByName => format!("/api/v1/namespaces/default/pods/{POD}"),
    }
}

/// The `Ready` condition's status on `node`, or `Value::Null` when the node carries none.
fn ready_status(node: &Value) -> Value {
    node["status"]["conditions"]
        .as_array()
        .and_then(|conditions| {
            conditions
                .iter()
                .find(|condition| condition["type"] == json!("Ready"))
                .map(|condition| condition["status"].clone())
        })
        .unwrap_or(Value::Null)
}

/// What a node reports that a repeated read may not change: which node it is and whether it
/// is Ready.
fn node_marks(node: &Value) -> Value {
    json!({
        "name": node["metadata"]["name"].clone(),
        "ready": ready_status(node),
    })
}

/// What a pod reports that a repeated read may not change: the phase it reached, the node it
/// was placed on, how often its container was started again, and the one termination that
/// container recorded.
fn pod_marks(pod: &Value) -> Value {
    let container = pod["status"]["containerStatuses"]
        .as_array()
        .and_then(|statuses| statuses.first().cloned())
        .unwrap_or(Value::Null);
    json!({
        "name": pod["metadata"]["name"].clone(),
        "phase": pod["status"]["phase"].clone(),
        "node": pod["spec"]["nodeName"].clone(),
        "restartCount": container["restartCount"].clone(),
        "terminated": container["state"]["terminated"].clone(),
    })
}

/// The items of a collection answer, or the one object of a single-object answer.
fn items_of(body: &Value) -> Vec<Value> {
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| vec![body.clone()])
}

/// What a row's read reports, projected onto the marks a repeated read may not change.
fn project(read: Read, body: &Value) -> Value {
    let items = items_of(body);
    match read {
        Read::NodeCollection | Read::NodeByName => {
            json!(items.iter().map(node_marks).collect::<Vec<_>>())
        }
        Read::PodCollection | Read::PodByName => {
            json!(items.iter().map(pod_marks).collect::<Vec<_>>())
        }
    }
}

/// The manifest of the pod the client submits: one container pulling `image` and running the
/// one-shot program, restarting nothing.
fn manifest(image: &str) -> Value {
    json!({
        "metadata": { "name": POD },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": CONTAINER,
                "image": image,
                "command": PROGRAM,
            }],
        },
    })
}

/// Read `path` once and answer its body, failing when the cluster did not serve it.
async fn read_body(config: &Kubeconfig, case: &str, path: &str) -> Value {
    let read = dial(config, case, "GET", path, None).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected 200 from {path:?}, got {read:?}"
    );
    read.body
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — the node group settles into a data plane whose node is Ready
// and whose pod ran its pulled image to a terminal phase, and every read of that estate
// reports it without changing it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn polling_a_settled_node_groups_data_plane_reports_it_without_changing_it() {
    let (router, engine) = emulator();
    let role = node_role(
        &router,
        "polled-data-plane-nodes",
        &[WORKER_NODE_POLICY, ECR_READ_POLICY],
    )
    .await;
    create_cache_rule(&router, CACHE_PREFIX).await;

    // The estate: the node group settles and its instance joins the cluster as a Ready node.
    let (config, node) =
        cluster_with_a_ready_node(&router, &engine, CLUSTER, &role, INSTANCE, ADDRESS).await;

    // The workload, addressed through the cache rule at the registry Amazon ECR itself hands
    // a client to pull with.
    let image = format!(
        "{}/{CACHE_PREFIX}/{UPSTREAM_PATH}:{UPSTREAM_TAG}",
        proxy_registry_host(&router).await
    );
    let admitted = dial(
        &config,
        CLUSTER,
        "POST",
        "/api/v1/namespaces/default/pods",
        Some(&manifest(&image)),
    )
    .await;
    assert_eq!(
        admitted.status, 201,
        "expected 201 from the pod create, got {admitted:?}"
    );

    let settled = pod_until(&config, CLUSTER, POD, "the pod to reach a terminal phase", |read| {
        read.body["status"]["phase"] == json!("Succeeded")
            || read.body["status"]["phase"] == json!("Failed")
    })
    .await;
    assert_eq!(
        settled.body["status"]["phase"],
        json!("Succeeded"),
        "a pod whose one container exited zero succeeded, got {settled:?}"
    );
    assert_eq!(
        settled.body["spec"]["nodeName"],
        json!(node.clone()),
        "expected the pod on the node group's own node {node:?}, got {settled:?}"
    );

    // The pull that started it mirrored the upstream image into the private registry, under
    // the rule's prefix and the release the reference asked for.
    let mirrored = format!("{CACHE_PREFIX}/{UPSTREAM_PATH}");
    let repositories = described_repositories(&router).await;
    assert!(
        repositories.contains(&mirrored),
        "expected the mirrored repository {mirrored:?} in the registry, got {repositories:?}"
    );
    let tags = described_tags(&router, &mirrored).await;
    assert_eq!(
        tags,
        vec![UPSTREAM_TAG.to_string()],
        "expected the mirrored image under the tag that was asked for, got {tags:?}"
    );

    // What every row's read reports the first time it is made: the baseline the repeats are
    // held against.
    let mut baselines = Vec::new();
    for row in ROWS {
        let path = path_of(row.read, &node);
        let marks = project(row.read, &read_body(&config, row.case, &path).await);
        baselines.push(marks);
    }
    let settled_group = describe_nodegroup(&router, CLUSTER, NODEGROUP).await;
    assert_eq!(
        settled_group.body["nodegroup"]["status"],
        json!(STATUS_ACTIVE),
        "the node group reached its terminal status, got {settled_group:?}"
    );

    // And every read made again reports exactly that, however many times a client looks.
    for round in 1..=REPEATS {
        for (row, baseline) in ROWS.iter().zip(&baselines) {
            let path = path_of(row.read, &node);
            let marks = project(row.read, &read_body(&config, row.case, &path).await);
            assert_eq!(
                &marks, baseline,
                "case {:?} (read {round} of {REPEATS}): expected {path:?} to report \
                 {baseline} again, got {marks}",
                row.case
            );
        }

        let again = describe_nodegroup(&router, CLUSTER, NODEGROUP).await;
        assert_eq!(
            again.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "read {round} of {REPEATS}: the node group's terminal status stands, got {again:?}"
        );
        let repositories_again = described_repositories(&router).await;
        assert_eq!(
            repositories_again, repositories,
            "read {round} of {REPEATS}: polling the data plane imported nothing further; \
             expected {repositories:?}, got {repositories_again:?}"
        );
        let tags_again = described_tags(&router, &mirrored).await;
        assert_eq!(
            tags_again, tags,
            "read {round} of {REPEATS}: expected the mirrored image to keep its tags {tags:?}, \
             got {tags_again:?}"
        );
    }
}
