// SPDX-License-Identifier: CC0-1.0

//! WHAT a node of a cluster reports about itself to the client that waits for capacity.
//!
//! The RULE under test: **a node that has registered with a cluster's Kubernetes API server
//! reports the whole condition set its own kubelet posts — one condition for each resource
//! the kubelet would stop admitting pods under pressure on (`MemoryPressure`, `DiskPressure`
//! and `PIDPressure`), each `False` on a node that came up, and `Ready` `True`, every one
//! carrying the reason and the sentence the kubelet words it with and stamped with the
//! instant the node joined — whatever kind of capacity that node is and whatever it was
//! launched as.**
//!
//! That whole set is what a client reads off a node: a client waiting for worker capacity
//! takes the `Ready` entry (`kubectl wait --for=condition=Ready node`, and the `STATUS`
//! column `kubectl get nodes` prints), and one deciding whether a node can still take work
//! takes the three pressure entries — so a node that serves one condition of the four leaves
//! most of what a kubelet posts unanswerable, and a node whose `Ready` entry is missing or
//! `False` leaves the client waiting for capacity that never arrives.
//!
//! The rows differ along what the rule generalises over: WHICH capacity the node is — an
//! instance of a managed node group, and the AWS Fargate capacity a profile provisioned for a
//! pod it selects — the AMI family the node group launched it under (which decides the node's
//! architecture and operating system), the capacity type it was bought as, and how many
//! instances the group holds. None of those changes what the node's kubelet posts, which is
//! the point: one reading serves every node a cluster has.
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with. The nodes a
//! node group registered are the instances the Amazon EC2 services launched for it, and no
//! Amazon EC2 service is mounted in this crate's harness — so the node-group rows write their
//! instances into the same `NodegroupCapacity::nodes` the node-group create fills from those
//! services, through the helper `kubernetes_cluster_resources.rs` already owns. Every wait is
//! for a CONDITION, looked at again until it holds or a generous deadline passes; nothing
//! here measures elapsed time or sleeps a span out.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, published_cluster, register_nodes};
use crate::kubernetes_fargate_scheduling::active_profile;
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup};

/// How long a polled condition is given before the case fails. Generous: what is waited out
/// are the service's own node-group and pod-start spans, and nothing here measures elapsed
/// time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The conditions a node's own kubelet posts about it, as `(the condition's type, the status
/// it carries on a node that came up, the reason the kubelet words it with, the sentence the
/// kubelet words it with)`, in the order a kubelet posts them.
///
/// Source: the node status a kubelet maintains — one condition for each resource it would
/// stop admitting pods under pressure on, and `Ready`. Written out here rather than read back
/// off this service, so the rows hold the service to this set and not to itself. The scenario
/// this suite was written for cited the `Ready` entry alone; the three pressure entries are
/// the ones it never cited.
const POSTED: &[(&str, &str, &str, &str)] = &[
    (
        "MemoryPressure",
        "False",
        "KubeletHasSufficientMemory",
        "kubelet has sufficient memory available",
    ),
    (
        "DiskPressure",
        "False",
        "KubeletHasNoDiskPressure",
        "kubelet has no disk pressure",
    ),
    (
        "PIDPressure",
        "False",
        "KubeletHasSufficientPID",
        "kubelet has sufficient PID available",
    ),
    (
        "Ready",
        "True",
        "KubeletReady",
        "kubelet is posting ready status",
    ),
];

/// One instance an Auto Scaling group launched for a node group, as `(instance id,
/// Availability Zone, instance type, private address)`.
type Launched = (&'static str, &'static str, &'static str, &'static str);

/// A managed node group: its name, the AMI type and capacity type it launches its instances
/// under, and the instances its Auto Scaling group holds.
struct NodegroupSpec {
    name: &'static str,
    ami_type: &'static str,
    capacity_type: &'static str,
    launched: &'static [Launched],
}

/// What the capacity of one row IS.
enum Capacity {
    /// The instances of a managed node group.
    Nodegroup(NodegroupSpec),
    /// An AWS Fargate profile and the pod it selects, for which the cluster provisions
    /// capacity it registers as a node of its own.
    FargateProfile {
        profile: &'static str,
        pod: &'static str,
    },
}

/// One row: the cluster it runs on and the capacity its nodes are.
struct Row {
    case: &'static str,
    cluster: &'static str,
    capacity: Capacity,
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "one x86 on-demand instance of a managed node group",
        cluster: "node-conditions-x86",
        capacity: Capacity::Nodegroup(NodegroupSpec {
            name: "x86-workers",
            ami_type: "AL2023_x86_64_STANDARD",
            capacity_type: "ON_DEMAND",
            launched: &[("i-0a11a11a11a11a11a", "us-west-2a", "t3.medium", "10.0.1.21")],
        }),
    },
    Row {
        case: "two arm64 spot instances of a managed node group, in two zones",
        cluster: "node-conditions-arm",
        capacity: Capacity::Nodegroup(NodegroupSpec {
            name: "arm-workers",
            ami_type: "AL2023_ARM_64_STANDARD",
            capacity_type: "SPOT",
            launched: &[
                ("i-0b22b22b22b22b22b", "us-west-2b", "m6g.large", "10.0.2.22"),
                ("i-0c33c33c33c33c33c", "us-west-2c", "t4g.large", "10.0.3.23"),
            ],
        }),
    },
    Row {
        case: "the Fargate capacity a profile provisioned for a pod it selects",
        cluster: "node-conditions-fargate",
        capacity: Capacity::FargateProfile {
            profile: "selected-pods",
            pod: "fargate-probe",
        },
    },
];

/// Read `/api/v1/nodes` on the cluster's published address until it serves at least
/// `wanted` nodes, and answer them; fail naming `case` when the deadline passes first.
async fn nodes_until(config: &Kubeconfig, case: &str, wanted: usize) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read: ApiAnswer = dial(config, case, "GET", "/api/v1/nodes", None).await;
        let items = read.body["items"].as_array().cloned().unwrap_or_default();
        if read.status == 200 && items.len() >= wanted {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the cluster to serve {wanted} node(s); the last answer was \
             {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Assert that `node` reports exactly the condition set a kubelet posts, each entry stamped
/// with the instant the node joined.
fn assert_posted_conditions(case: &str, node: &Value) {
    let name = node["metadata"]["name"].clone();
    let joined = node["metadata"]["creationTimestamp"].clone();
    let served = node["status"]["conditions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let served_types: Vec<Value> = served
        .iter()
        .map(|condition| condition["type"].clone())
        .collect();
    let posted_types: Vec<Value> = POSTED.iter().map(|(kind, ..)| json!(kind)).collect();
    assert_eq!(
        served_types, posted_types,
        "case {case:?}: the node {name} must report the conditions its kubelet posts, in the \
         order it posts them, got {served:?}"
    );
    for (kind, status, reason, message) in POSTED {
        let condition = served
            .iter()
            .find(|condition| condition["type"] == json!(kind))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the node {name} must report {kind}, got {served:?}")
            });
        assert_eq!(
            (
                condition["status"].clone(),
                condition["reason"].clone(),
                condition["message"].clone()
            ),
            (json!(status), json!(reason), json!(message)),
            "case {case:?}: the node {name} must report {kind} as its kubelet posts it, got \
             {condition:?}"
        );
        assert_eq!(
            (
                condition["lastHeartbeatTime"].clone(),
                condition["lastTransitionTime"].clone()
            ),
            (joined.clone(), joined.clone()),
            "case {case:?}: {kind} on the node {name} must be stamped with the instant the node \
             joined, got {condition:?}"
        );
    }
}

/// Give `cluster` a managed node group holding `launched`, and answer the node names it
/// registers.
async fn nodegroup_capacity(
    router: &MultiServiceRouter,
    held: &engine::InMemoryEngine,
    case: &str,
    cluster: &str,
    spec: &NodegroupSpec,
) {
    let NodegroupSpec {
        name,
        ami_type,
        capacity_type,
        launched,
    } = spec;
    let created = create_nodegroup_in(
        router,
        REGION,
        cluster,
        &json!({
            "nodegroupName": name,
            "nodeRole": "arn:aws:iam::000000000000:role/eksNodeRole",
            "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
            "amiType": ami_type,
            "capacityType": capacity_type,
            "scalingConfig": {
                "minSize": launched.len(),
                "maxSize": launched.len(),
                "desiredSize": launched.len(),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateNodegroup, got {created:?}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = describe_nodegroup(router, cluster, name).await;
        if read.body["nodegroup"]["status"] == json!("ACTIVE") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the node group to reach ACTIVE, the last answer was {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let instances: Vec<_> = launched
        .iter()
        .map(|(id, zone, instance_type, address)| instance(id, zone, instance_type, address))
        .collect();
    register_nodes(held, cluster, name, &instances);
}

/// Give `cluster` Fargate capacity: a profile selecting every pod of the namespace the pod
/// below is created in, and that pod.
async fn fargate_capacity(
    router: &MultiServiceRouter,
    config: &Kubeconfig,
    case: &str,
    cluster: &str,
    profile: &str,
    pod: &str,
) {
    active_profile(router, cluster, profile, &json!([{ "namespace": "default" }])).await;
    let created = dial(
        config,
        case,
        "POST",
        "/api/v1/namespaces/default/pods",
        Some(&json!({
            "apiVersion": "v1",
            "kind": "Pod",
            "metadata": { "name": pod },
            "spec": {
                "restartPolicy": "Never",
                "containers": [{
                    "name": "app",
                    "image": "public.ecr.aws/nginx/nginx:1.27",
                }],
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected 201 from the pod create, got {created:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — every node a cluster serves reports the whole condition set
// its kubelet posts, whatever kind of capacity it is.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_node_a_cluster_serves_reports_the_conditions_its_kubelet_posts() {
    for row in ROWS {
        let Row {
            case,
            cluster,
            capacity,
        } = row;
        let (router, held, config) = published_cluster(cluster).await;

        // Before any capacity exists the cluster serves no node at all, so what the rows
        // read below is the capacity they gave it and not a node this service invented.
        let empty = dial(&config, case, "GET", "/api/v1/nodes", None).await;
        assert_eq!(
            (empty.status, empty.body["items"].clone()),
            (200, json!([])),
            "case {case:?}: a cluster with no capacity serves no node, got {empty:?}"
        );

        let wanted = match capacity {
            Capacity::Nodegroup(spec) => {
                nodegroup_capacity(&router, &held, case, cluster, spec).await;
                spec.launched.len()
            }
            Capacity::FargateProfile { profile, pod } => {
                fargate_capacity(&router, &config, case, cluster, profile, pod).await;
                1
            }
        };

        let served = nodes_until(&config, case, wanted).await;
        assert_eq!(
            served.len(),
            wanted,
            "case {case:?}: expected one node per piece of capacity the cluster holds, got {:?}",
            served
                .iter()
                .map(|node| node["metadata"]["name"].clone())
                .collect::<Vec<Value>>()
        );
        for node in &served {
            assert_posted_conditions(case, node);
        }

        // And a read of ONE node by name answers the same set: the conditions are the node's
        // own, not something the collection read composed.
        for node in &served {
            let name = node["metadata"]["name"].as_str().unwrap_or_default();
            let one = dial(
                &config,
                case,
                "GET",
                &format!("/api/v1/nodes/{name}"),
                None,
            )
            .await;
            assert_eq!(
                one.status, 200,
                "case {case:?}: the node {name:?} must be readable by name, got {one:?}"
            );
            assert_posted_conditions(case, &one.body);
        }
    }
}
