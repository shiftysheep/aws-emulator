// SPDX-License-Identifier: CC0-1.0

//! WHERE a pod that states a `spec.nodeSelector` is placed.
//!
//! The RULE under test: "`nodeSelector` is the simplest recommended form of node
//! selection constraint … For the pod to be eligible to run on a node, the node must
//! have each of the indicated key-value pairs as labels". So the scheduler places such a
//! pod only on a node whose own `metadata.labels` carry EVERY pair the selector states,
//! and a pod no node of the cluster satisfies stays unscheduled — reported with the
//! reason the scheduler words for a node a pod was never eligible for — however much
//! capacity the cluster otherwise has.
//!
//! The labels the pairs are held against are the node's own, read off the very node a
//! client reads: an Amazon EKS node carries the well-known Kubernetes labels naming its
//! instance type and its placement beside the ones naming its node group.
//!
//! The suite drives that over a TABLE whose rows differ along what the rule generalises
//! over: how many pairs the selector states, whether each pair matches, which node of the
//! cluster it singles out, and a pod that states no selector at all.
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with, and the
//! cluster and its nodes come from `kubernetes_cluster_resources.rs`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// How long a polled condition is given before the case fails. Generous: the spans these
/// cases wait out are the service's own, and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often the condition is looked at again while waiting for it.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace Kubernetes creates with a cluster, which every case runs in.
const NAMESPACE: &str = "default";

/// One pod manifest named `name`, selecting the nodes `selector` describes.
fn pod(name: &str, selector: &Value) -> Value {
    let mut spec = json!({
        "containers": [{
            "name": "work",
            "image": "public.ecr.aws/docker/library/busybox:1.36",
        }],
    });
    if !selector.is_null() {
        spec["nodeSelector"] = selector.clone();
    }
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": name },
        "spec": spec,
    })
}

/// The pod `name` of the namespace, as the cluster's API server reports it.
async fn read_pod(config: &Kubeconfig, case: &str, name: &str) -> Value {
    let read = dial(
        config,
        case,
        "GET",
        &format!("/api/v1/namespaces/{NAMESPACE}/pods/{name}"),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the pod must be readable, got {read:?}"
    );
    read.body
}

/// Poll the pod `name` until it reports a node, and answer that node's name; `None` once
/// the deadline passes with the pod still unscheduled.
async fn placed_on(config: &Kubeconfig, case: &str, name: &str) -> Option<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let pod = read_pod(config, case, name).await;
        if let Some(node) = pod["spec"]["nodeName"].as_str() {
            return Some(node.to_string());
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a pod is placed only on a node whose labels carry every pair its
/// `spec.nodeSelector` states.
#[tokio::test]
async fn a_node_selector_decides_which_node_takes_the_pod() {
    let cluster = "selector-placement";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, "workers").await;
    // Two nodes that differ in both well-known labels a selector can single them out
    // by: the instance type each launched as and the zone each launched in.
    register_nodes(
        &engine,
        cluster,
        "workers",
        &[
            instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
            instance("i-0bbb2222bbb2222bb", "us-west-2b", "m5.large", "10.0.2.22"),
        ],
    );
    let first = "ip-10-0-1-11.us-west-2.compute.internal";
    let second = "ip-10-0-2-22.us-west-2.compute.internal";

    // (the case, the selector, the node that must take the pod — `None` for a pod no
    // node of the cluster is eligible to run)
    let rows: [(&str, Value, Option<&str>); 7] = [
        ("no selector at all", Value::Null, Some(first)),
        (
            "one pair, singling out the first node by its instance type",
            json!({"node.kubernetes.io/instance-type": "t3.medium"}),
            Some(first),
        ),
        (
            "one pair, singling out the second node by its instance type",
            json!({"node.kubernetes.io/instance-type": "m5.large"}),
            Some(second),
        ),
        (
            "one pair, singling out the second node by its zone",
            json!({"topology.kubernetes.io/zone": "us-west-2b"}),
            Some(second),
        ),
        (
            "two pairs both nodes carry",
            json!({
                "topology.kubernetes.io/region": "us-west-2",
                "eks.amazonaws.com/nodegroup": "workers",
            }),
            Some(first),
        ),
        (
            "two pairs only the second node carries",
            json!({
                "node.kubernetes.io/instance-type": "m5.large",
                "topology.kubernetes.io/zone": "us-west-2b",
            }),
            Some(second),
        ),
        (
            "two pairs no one node carries together",
            json!({
                "node.kubernetes.io/instance-type": "t3.medium",
                "topology.kubernetes.io/zone": "us-west-2b",
            }),
            None,
        ),
    ];
    for (index, (case, selector, expected)) in rows.into_iter().enumerate() {
        let name = format!("selected-{index}");
        let created = dial(
            &config,
            case,
            "POST",
            &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
            Some(&pod(&name, &selector)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected 201 from the create, got {created:?}"
        );
        match expected {
            Some(node) => {
                let placed = placed_on(&config, case, &name).await;
                assert_eq!(
                    placed.as_deref(),
                    Some(node),
                    "case {case:?}: the pod must be placed on the node its selector names"
                );
                // The node it landed on really carries every pair the selector states.
                let read = dial(
                    &config,
                    case,
                    "GET",
                    &format!("/api/v1/nodes/{node}"),
                    None,
                )
                .await;
                for (key, value) in selector.as_object().into_iter().flatten() {
                    assert_eq!(
                        read.body["metadata"]["labels"][key],
                        *value,
                        "case {case:?}: the node the pod was placed on carries {key:?}, got \
                         {read:?}"
                    );
                }
            }
            None => {
                let read = read_pod(&config, case, &name).await;
                assert!(
                    read["spec"]["nodeName"].is_null(),
                    "case {case:?}: a pod no node satisfies must stay unscheduled, got {read}"
                );
                // And it reports WHY, in the reason the scheduler words for a node a pod
                // was never eligible for.
                let scheduled = read["status"]["conditions"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .find(|condition| condition["type"] == json!("PodScheduled"))
                    .cloned()
                    .unwrap_or(Value::Null);
                let message = scheduled["message"].as_str().unwrap_or_default();
                assert!(
                    message.contains("didn't match Pod's node affinity/selector"),
                    "case {case:?}: the pod must report the selector as the reason, got {read}"
                );
            }
        }
    }
}
