// SPDX-License-Identifier: CC0-1.0

//! How the Amazon EKS pod of a REGISTERED job definition comes back on a read.
//!
//! RULE under test: **a described job definition materialises every list member of the
//! Kubernetes pod it carries — the pod's own `imagePullSecrets`, `containers`,
//! `initContainers` and `volumes`, and each container's `args`, `env` and `volumeMounts` —
//! so a member the registration supplied no elements for comes back as `[]` rather than as a
//! missing member, exactly as the revision's other collections already do.** A client that
//! treats absent as unknown and empty as known-empty can then tell a pod with no environment
//! variables from one whose environment was not reported, and one that iterates a member
//! needs no null guard.
//!
//! Sources for the member sets: `smithy_query(query="shape", shape="EksPodProperties")` —
//! the four members whose target is a list — and `smithy_query(query="shape",
//! shape="EksContainer")` — `args`, `env` and `volumeMounts`. A supplied collection is
//! reported exactly as it was supplied, and a member that is not a collection is untouched:
//! an absent scalar is not an empty one, and a pod the register supplied nothing for stays
//! absent.
//!
//! Every case drives real HTTP through the router, so what is asserted is the wire document
//! a `batch` SDK client sees. The rows differ along WHICH of the pod's collections the
//! registration supplies (none, some, all), along the SIZE of a supplied one (supplied
//! already empty, one entry, two entries), along whether the pod declares init containers
//! beside its containers, and along WHERE the pod sits on the revision — the definition's own
//! `eksProperties` and a multi-node range's, which is the same shape and so owes the same
//! document.

use serde_json::{json, Value};

use crate::job_lifecycle::Batch;

/// Every list member `EksPodProperties` declares, and therefore every member a read of an
/// Amazon EKS job definition materialises on the pod itself. Source: the model's own shape
/// (`smithy_query(query="shape", shape="EksPodProperties")`).
const POD_LIST_MEMBERS: &[&str] = &["imagePullSecrets", "containers", "initContainers", "volumes"];

/// Every list member `EksContainer` declares that a read materialises. Source:
/// `smithy_query(query="shape", shape="EksContainer")` — its list members are `command`,
/// `args`, `env` and `volumeMounts`, of which these three are the ones AWS Batch reports as
/// empty arrays on a read-back.
const CONTAINER_LIST_MEMBERS: &[&str] = &["args", "env", "volumeMounts"];

/// An image every row registers, so no row turns on which image it names.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2";

/// One row of the table: the `podProperties` the registration supplies.
struct Row {
    case: &'static str,
    pod: Value,
}

/// The rows, differing in which of the pod's collections the registration supplies, in the
/// size of a supplied one, and in whether init containers are declared at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one container, nothing but its image",
            pod: json!({"containers": [{"image": IMAGE}]}),
        },
        Row {
            case: "a container and an init container, each with nothing but an image",
            pod: json!({
                "containers": [{"name": "main", "image": IMAGE}],
                "initContainers": [{"name": "init", "image": IMAGE}],
            }),
        },
        Row {
            case: "a container stating a command only",
            pod: json!({"containers": [{"image": IMAGE, "command": ["sleep"]}]}),
        },
        Row {
            case: "a container stating args and one environment variable",
            pod: json!({
                "containers": [{
                    "image": IMAGE,
                    "args": ["60"],
                    "env": [{"name": "LANG", "value": "C"}],
                }],
            }),
        },
        Row {
            case: "collections supplied already empty",
            pod: json!({
                "imagePullSecrets": [],
                "volumes": [],
                "containers": [{"image": IMAGE, "args": [], "env": [], "volumeMounts": []}],
                "initContainers": [],
            }),
        },
        Row {
            case: "every pod and container collection supplied",
            pod: json!({
                "imagePullSecrets": [{"name": "registry-credentials"}],
                "volumes": [
                    {"name": "scratch", "emptyDir": {"medium": "Memory", "sizeLimit": "64Mi"}},
                    {"name": "host", "hostPath": {"path": "/tmp"}},
                ],
                "containers": [{
                    "name": "main",
                    "image": IMAGE,
                    "args": ["60", "--verbose"],
                    "env": [
                        {"name": "LANG", "value": "C"},
                        {"name": "TZ", "value": "UTC"},
                    ],
                    "volumeMounts": [{"name": "scratch", "mountPath": "/scratch"}],
                }],
                "initContainers": [{
                    "name": "init",
                    "image": IMAGE,
                    "args": ["--prepare"],
                    "env": [{"name": "STAGE", "value": "init"}],
                    "volumeMounts": [{"name": "host", "mountPath": "/host", "readOnly": true}],
                }],
            }),
        },
        Row {
            case: "two containers, only the second stating a collection",
            pod: json!({
                "containers": [
                    {"name": "first", "image": IMAGE},
                    {"name": "second", "image": IMAGE, "env": [{"name": "K", "value": "v"}]},
                ],
            }),
        },
    ]
}

/// RULE: a read of an Amazon EKS job definition reports every list member of its pod, and of
/// each of the pod's containers, as a present-and-empty list where the registration supplied
/// no elements — and reports a supplied collection exactly as it was supplied. Asserted in
/// BOTH places a revision carries a pod: its own `eksProperties` and a multi-node range's.
#[tokio::test]
async fn a_described_eks_job_definition_materialises_its_pod_collections() {
    let batch = Batch::new();
    for (index, row) in rows().iter().enumerate() {
        // 1. The definition's own eksProperties.
        let name = format!("jd-eks-projection-{index}");
        let described = register_and_describe(
            &batch,
            row.case,
            json!({
                "jobDefinitionName": &name,
                "type": "container",
                "eksProperties": {"podProperties": row.pod.clone()},
            }),
            &name,
        )
        .await;
        assert_pod_collections(row, "eksProperties", &described["eksProperties"]);

        // 2. The eksProperties of a multi-node range, the same shape in the other place a
        // revision carries one.
        let node_name = format!("jd-eks-node-projection-{index}");
        let described = register_and_describe(
            &batch,
            row.case,
            json!({
                "jobDefinitionName": &node_name,
                "type": "multinode",
                "nodeProperties": {
                    "numNodes": 2,
                    "mainNode": 0,
                    "nodeRangeProperties": [{
                        "targetNodes": "0:1",
                        "eksProperties": {"podProperties": row.pod.clone()},
                    }],
                },
            }),
            &node_name,
        )
        .await;
        let reported = described
            .pointer("/nodeProperties/nodeRangeProperties/0/eksProperties")
            .cloned()
            .unwrap_or(Value::Null);
        assert_pod_collections(row, "a node range's eksProperties", &reported);
    }
}

/// RULE (the boundary of the same rule): a revision that carries NO pod reports none — an
/// absent structure is not an empty one, so nothing is invented for a definition registered
/// with `containerProperties` instead.
#[tokio::test]
async fn a_definition_carrying_no_pod_reports_none() {
    let batch = Batch::new();
    let name = "jd-eks-absent-pod";
    let described = register_and_describe(
        &batch,
        "a container definition carrying no pod",
        json!({
            "jobDefinitionName": name,
            "type": "container",
            "containerProperties": {"image": IMAGE},
        }),
        name,
    )
    .await;
    assert!(
        described["eksProperties"].is_null(),
        "case a container definition carrying no pod: expected no eksProperties at all, got \
         {described}"
    );
}

/// Every list member of the pod `properties` reports is present, and holds what the row
/// supplied — or the empty list where the row supplied nothing.
fn assert_pod_collections(row: &Row, place: &str, properties: &Value) {
    let case = row.case;
    let pod = &properties["podProperties"];
    assert!(
        pod.is_object(),
        "case {case:?} in {place}: expected the described revision to report its pod, got \
         {properties}"
    );
    for member in POD_LIST_MEMBERS {
        let expected = row.pod.get(member).cloned().unwrap_or_else(|| json!([]));
        let actual = &pod[*member];
        if *member == "containers" || *member == "initContainers" {
            // The container lists carry entries of their own, each materialised below, so
            // what the list itself owes is to be present and to hold exactly the entries the
            // registration supplied.
            assert_eq!(
                actual.as_array().map(Vec::len),
                expected.as_array().map(Vec::len),
                "case {case:?} in {place}: expected {member} to report \
                 {} entries, got {actual}",
                expected.as_array().map_or(0, Vec::len)
            );
            continue;
        }
        assert_eq!(
            actual, &expected,
            "case {case:?} in {place}: expected {member} {expected}, got {actual} (the \
             described pod is {pod})"
        );
    }
    for list in ["containers", "initContainers"] {
        let supplied = row.pod.get(list).cloned().unwrap_or_else(|| json!([]));
        let reported = pod[list].as_array().cloned().unwrap_or_default();
        for (index, container) in reported.iter().enumerate() {
            let supplied_entry = supplied.get(index).cloned().unwrap_or(Value::Null);
            // Nothing else is rewritten: the members that are not collections come back as
            // the registration supplied them.
            assert_eq!(
                container["image"], supplied_entry["image"],
                "case {case:?} in {place}: expected {list}[{index}].image \
                 {}, got {container}",
                supplied_entry["image"]
            );
            for member in CONTAINER_LIST_MEMBERS {
                let expected = supplied_entry
                    .get(member)
                    .cloned()
                    .unwrap_or_else(|| json!([]));
                let actual = &container[*member];
                assert_eq!(
                    actual, &expected,
                    "case {case:?} in {place}: expected {list}[{index}].{member} {expected}, \
                     got {actual} (the described container is {container})"
                );
            }
        }
    }
}

/// Register `request`, then read the revision back TWICE: the projection a read reports is
/// also one a later read reports unchanged, because a describe writes nothing.
async fn register_and_describe(batch: &Batch, case: &str, request: Value, name: &str) -> Value {
    let (status, body) = batch.call("/v1/registerjobdefinition", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the registration to be accepted, got {status} {body}"
    );
    let first = describe(batch, case, name).await;
    let again = describe(batch, case, name).await;
    assert_eq!(
        first, again,
        "case {case:?}: a describe must change nothing a later describe sees, got {first} \
         then {again}"
    );
    first
}

/// The one revision registered under `name`.
async fn describe(batch: &Batch, case: &str, name: &str) -> Value {
    let (status, body) = batch
        .call(
            "/v1/describejobdefinitions",
            json!({"jobDefinitionName": name}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the describe to answer 200, got {status} {body}"
    );
    let definitions = body["jobDefinitions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        definitions.len(),
        1,
        "case {case:?}: expected exactly one described revision, got {body}"
    );
    definitions[0].clone()
}
