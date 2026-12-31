// SPDX-License-Identifier: CC0-1.0

//! WHERE a pod's address comes from: the elastic network interfaces the cluster's
//! networking plugin holds on the node, as Amazon EC2 records them.
//!
//! RULE: **a pod the cluster places on a node is addressed by that node's networking
//! plugin out of the node's own subnet, and the address it is given is a SECONDARY
//! private IPv4 address of an interface the PLUGIN attached to the node's instance — an
//! * the node advertises how many such addresses it can hand out as the pods it takes
//!   (`status.allocatable.pods`), a figure bounded by its instance type's interface and
//!   address limits rather than unbounded;
//! * the plugin holds a WARM POOL: it takes addresses from Amazon EC2 ahead of the pods
//!   that need them, so the node's interfaces hold MORE secondary addresses than its pods
//!   do;
//! * and a pod that LEAVES the node gives its address back TO THAT POOL — the plugin
//!   keeps it on the node's interface — so the next pod of the node is given it again.**
//!
//! That is what makes a pod's address a real VPC address: a client that reads
//! `status.podIP` and then asks Amazon EC2 who holds it is told the node's own instance,
//! so security groups, interface accounting and subnet sizing are the same facts for a
//! pod as for anything else in the VPC.
//!
//! The rows differ along what the rule generalises over: WHICH namespace the pod is in
//! (the one every cluster holds and one the client created) and how many pods of the node
//! are addressed at once — the addresses of one node's pods come off its plugin's
//! interfaces, so a second and a third pod are addressed from the same estate without
//! being handed the address another pod holds.
//!
//! The estate is the one `kubernetes_pod_exec.rs` already stands up — a cluster whose node
//! is a REAL Amazon EC2 instance in a real subnet, every network resource created through
//! Amazon EC2's own API — and the node's instance is read out of the node object's
//! `spec.providerID`, the way a client that has only the cluster's API reads it. Every
//! settled state is reached by LOOKING AGAIN until it holds or a generous deadline passes;
//! nothing here sleeps a span out or asserts on elapsed time.

use crate::kubernetes_api::{dial, dial_until, Kubeconfig};
use crate::kubernetes_pod_exec::{cluster_with_an_addressed_node, ec2, ec2_element};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The prefix the Amazon VPC CNI gives every interface it attaches to a node, which is
/// what tells one of its interfaces from the instance's own.
const CNI_DESCRIPTION_PREFIX: &str = "aws-K8S-";

/// The bounds the pods a node advertises lie between, whatever its instance type: no
/// instance type of this account's estate takes fewer than the smallest published
/// max-pods figure or more than the largest one Amazon EKS publishes.
const FEWEST_PODS: u64 = 8;
/// See [`FEWEST_PODS`].
const MOST_PODS: u64 = 110;

/// One pod of a row: the namespace it is created in and its name.
struct Row {
    case: &'static str,
    namespace: &'static str,
    pod: &'static str,
}

/// The rows (see the module docs): pods of two namespaces, addressed one after the other
/// off the same node.
const ROWS: &[Row] = &[
    Row {
        case: "the first pod, in the namespace every cluster holds",
        namespace: "default",
        pod: "addressed-one",
    },
    Row {
        case: "a second pod of the same namespace",
        namespace: "default",
        pod: "addressed-two",
    },
    Row {
        case: "a pod of a namespace the client created",
        namespace: "addressing",
        pod: "addressed-three",
    },
];

/// The pod manifest a row creates: one container whose program ends at once, so the pod
/// is placed and addressed without anything being waited on.
fn pod_manifest(pod: &str) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": pod },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": "app",
                "image": "public.ecr.aws/docker/library/busybox:1.36",
                "command": ["sh", "-c", "echo addressed"],
            }],
        },
    })
}

/// The interfaces Amazon EC2 reports holding `address` as a private IPv4 address, as the
/// `ec2Query` answer it wrote: the question a client asks when it has a pod's address and
/// wants to know what in the VPC holds it.
async fn interfaces_holding(router: &MultiServiceRouter, address: &str) -> String {
    ec2(
        router,
        "DescribeNetworkInterfaces",
        &[
            ("Filter.1.Name", "addresses.private-ip-address"),
            ("Filter.1.Value.1", address),
        ],
    )
    .await
}

/// How many interfaces an `ec2Query` answer reports.
fn reported_interfaces(xml: &str) -> usize {
    xml.matches("<networkInterfaceId>").count()
}

/// How many SECONDARY private addresses an `ec2Query` answer reports: the entries the
/// interfaces hold beside their own primary one, which is what the plugin hands to pods.
fn reported_secondary_addresses(xml: &str) -> usize {
    xml.matches("<primary>false</primary>").count()
}

/// The pod `pod` of `namespace`, read again until the plugin has addressed it.
async fn addressed_pod(config: &Kubeconfig, case: &str, namespace: &str, pod: &str) -> String {
    let read = dial_until(
        config,
        case,
        "the pod to be addressed by its node's networking plugin",
        &format!("/api/v1/namespaces/{namespace}/pods/{pod}"),
        |read| read.status == 200 && read.body["status"]["podIP"].is_string(),
    )
    .await;
    read.body["status"]["podIP"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the read above holds an address"))
        .to_string()
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — a pod's address is a secondary private address of an
// interface the cluster's networking plugin attached to the node's own instance, the node
// advertises a bounded number of them, and a pod that leaves gives its address back.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_pods_address_is_a_secondary_address_of_an_interface_the_plugin_holds_on_its_node() {
    let (router, _engine, config) = cluster_with_an_addressed_node("pod-address-cni").await;

    // The node the cluster registered, and the instance it IS — read the way a client
    // with only the cluster's API reads it, off `spec.providerID`.
    let nodes = dial_until(
        &config,
        "the node",
        "the node group's instance to register as a node",
        "/api/v1/nodes",
        |read| read.status == 200 && read.body["items"].as_array().is_some_and(|items| !items.is_empty()),
    )
    .await;
    let node = nodes.body["items"][0].clone();
    let provider_id = node["spec"]["providerID"]
        .as_str()
        .unwrap_or_else(|| panic!("the node must report its providerID, got {node}"))
        .to_string();
    let instance_id = provider_id
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(
        instance_id.starts_with("i-"),
        "the providerID names the node's instance, got {provider_id:?}"
    );

    // What the node advertises it can HOLD: a bounded number of pods, as its instance
    // type's interface and address limits decide.
    let allocatable = node["status"]["allocatable"]["pods"]
        .as_str()
        .and_then(|pods| pods.parse::<u64>().ok())
        .unwrap_or_else(|| panic!("the node must advertise the pods it takes, got {node}"));
    assert!(
        (FEWEST_PODS..=MOST_PODS).contains(&allocatable),
        "the pods a node advertises are bounded by its instance type, got {allocatable}"
    );

    let created = dial(
        &config,
        "setup",
        "POST",
        "/api/v1/namespaces",
        Some(&json!({
            "apiVersion": "v1",
            "kind": "Namespace",
            "metadata": { "name": "addressing" },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: the namespace must be created, got {created:?}"
    );

    let mut taken: Vec<String> = Vec::new();
    for row in ROWS {
        let Row {
            case,
            namespace,
            pod,
        } = row;
        let (case, namespace, pod) = (*case, *namespace, *pod);
        let admitted = dial(
            &config,
            case,
            "POST",
            &format!("/api/v1/namespaces/{namespace}/pods"),
            Some(&pod_manifest(pod)),
        )
        .await;
        assert_eq!(
            admitted.status, 201,
            "case {case:?}: expected 201 from the pod create, got {admitted:?}"
        );

        let address = addressed_pod(&config, case, namespace, pod).await;
        assert!(
            !taken.contains(&address),
            "case {case:?}: no two pods hold one address, got {address:?} among {taken:?}"
        );

        // WHAT HOLDS IT in the VPC: exactly one interface, attached to the node's own
        // instance, described after that instance by the plugin that attached it — and
        // the address is a SECONDARY one, never the interface's own.
        let holders = interfaces_holding(&router, &address).await;
        assert_eq!(
            reported_interfaces(&holders),
            1,
            "case {case:?}: exactly one interface holds the address {address:?}, got {holders}"
        );
        let description = ec2_element(&holders, "description");
        assert_eq!(
            description,
            format!("{CNI_DESCRIPTION_PREFIX}{instance_id}"),
            "case {case:?}: the plugin names the interface it attached after the node's \
             instance, got {description:?}"
        );
        assert_eq!(
            ec2_element(&holders, "instanceId"),
            instance_id,
            "case {case:?}: the interface holding the address is attached to the node's \
             instance, got {holders}"
        );
        assert_ne!(
            ec2_element(&holders, "privateIpAddress"),
            address,
            "case {case:?}: the pod's address is a secondary address of the interface, not \
             its own, got {holders}"
        );
        taken.push(address);
    }

    // THE WARM POOL: the plugin is holding more addresses on the node than its pods are,
    // because it takes them from Amazon EC2 ahead of the pods that need them.
    let on_the_node = ec2(
        &router,
        "DescribeNetworkInterfaces",
        &[
            ("Filter.1.Name", "attachment.instance-id"),
            ("Filter.1.Value.1", &instance_id),
        ],
    )
    .await;
    assert!(
        reported_secondary_addresses(&on_the_node) > taken.len(),
        "the plugin holds a surplus over the {} addresses its pods hold, got {on_the_node}",
        taken.len()
    );

    // A pod that LEAVES its node gives its address back TO THE PLUGIN: the address stays
    // on the node's interface, in the warm pool, and is what the next pod of that node is
    // given.
    let released = taken
        .first()
        .cloned()
        .unwrap_or_else(|| unreachable!("the rows above addressed at least one pod"));
    let deleted = dial(
        &config,
        "the release",
        "DELETE",
        &format!("/api/v1/namespaces/default/pods/{}", ROWS[0].pod),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "the delete of an addressed pod must be served, got {deleted:?}"
    );
    let still_held = interfaces_holding(&router, &released).await;
    assert_eq!(
        reported_interfaces(&still_held),
        1,
        "the address of a pod that left its node stays on the node's interface, got \
         {still_held}"
    );
    let reused = dial(
        &config,
        "the release",
        "POST",
        &format!("/api/v1/namespaces/{}/pods", ROWS[0].namespace),
        Some(&pod_manifest("addressed-again")),
    )
    .await;
    assert_eq!(
        reused.status, 201,
        "a pod created after the release must be admitted, got {reused:?}"
    );
    let next = addressed_pod(&config, "the release", ROWS[0].namespace, "addressed-again").await;
    assert_eq!(
        next, released,
        "the next pod of the node is given the address the plugin kept, got {next:?}"
    );
}
