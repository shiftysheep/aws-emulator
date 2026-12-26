// SPDX-License-Identifier: CC0-1.0

//! The node role of an EKS Auto Mode cluster is resolved against IAM, and a refusal is
//! GROUNDED in what IAM answered — never assumed from a deployment that has no IAM to ask.
//!
//! RULE: `computeConfig.nodeRoleArn` names "The ARN of the IAM Role EKS will assign to EC2
//! Managed Instances in your EKS Auto Mode cluster" (`ComputeConfigRequest$nodeRoleArn`),
//! so Amazon EKS resolves it against IAM and refuses a value naming no role of the account
//! with `InvalidParameterException` (HTTP 400). The refusal is grounded in IAM's own answer
//! about that role, which is why this service — like every other place it resolves a
//! caller-supplied role — refuses NOTHING when no IAM answered at all: an emulator
//! assembled without one would otherwise refuse every Auto Mode create, which is the
//! failure that keeps a client from provisioning a cluster at all.
//!
//! This suite is that half of the rule, which is the half a single-service router can
//! assert: this emulator holds only Amazon EKS, so the in-process callback reaches no IAM,
//! and every row is SERVED and reads back carrying the role it named. The other half — IAM
//! answering that the account holds no such role, which earns the refusal and writes no
//! cluster — needs two services on one engine and lives in the router's own
//! `eks_auto_mode_node_role_resolves_in_iam` suite.
//!
//! The rows differ along what the rule generalises over: the role's name and the path it
//! sits under (IAM addresses a role by NAME, so a path is part of the ARN and not part of
//! the identity), and how many node pools the capability names.
//!
//! The wire harness (`Answer`, `emulator`, `call`, `encode_label`) is the shared one in
//! `tests/all/wire.rs`, and the `CreateCluster` body is `cluster_lifecycle`'s.

use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{minimal_request, REGION};
use crate::wire::{call, emulator, encode_label, Answer};

/// A role ARN of the account this emulator serves, under `path` (`""` for IAM's default
/// path), so every row is judged on the role's RESOLUTION rather than on a value the
/// caller could not pass at all.
fn node_role(path: &str, name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{path}{name}",
        engine::emulator_account_id()
    )
}

/// The `CreateCluster` body of an Auto Mode cluster: the three capabilities the mode is
/// made of, enabled together, with `pools` as the node pools and `role` as the role their
/// instances run as.
fn auto_mode_request(name: &str, role: &str, pools: &[&str]) -> serde_json::Value {
    let mut body = minimal_request(name);
    body["computeConfig"] = serde_json::json!({
        "enabled": true,
        "nodePools": pools,
        "nodeRoleArn": role,
    });
    body["storageConfig"] = serde_json::json!({ "blockStorage": { "enabled": true } });
    body["kubernetesNetworkConfig"] =
        serde_json::json!({ "elasticLoadBalancing": { "enabled": true } });
    body
}

async fn create_cluster(router: &MultiServiceRouter, body: &serde_json::Value) -> Answer {
    call(router, REGION, "POST", "/clusters", &body.to_string()).await
}

async fn describe_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}", encode_label(name)),
        "",
    )
    .await
}

/// RULE: see the module docs — with no IAM to ask, the node role grounds no refusal, and
/// the cluster the create stored reports the role it was given.
#[tokio::test]
async fn an_auto_mode_node_role_refuses_nothing_where_no_iam_answered() {
    let router = emulator();

    // (case, the path the role sits under, the role's name, the node pools)
    let rows: &[(&str, &str, &str, &[&str])] = &[
        (
            "a node role under IAM's default path",
            "",
            "eksAutoModeNodeRole",
            &["general-purpose"],
        ),
        (
            "a node role under a service path, with two pools",
            "service-role/",
            "AmazonEKSAutoNodeRole",
            &["general-purpose", "system"],
        ),
        (
            "a node role whose name no other row carries, with one pool no other row names",
            "",
            "another_node.role-1",
            &["system"],
        ),
    ];

    for (index, (case, path, name, pools)) in rows.iter().enumerate() {
        let cluster = format!("grounded-node-role-{index}");
        let role = node_role(path, name);
        let answer = create_cluster(&router, &auto_mode_request(&cluster, &role, pools)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: with no IAM to ask, the create must be served, got {answer:?}"
        );
        assert_eq!(
            answer.body["cluster"]["computeConfig"]["nodeRoleArn"],
            serde_json::json!(role),
            "case {case:?}: the create must echo the node role it was given, got {answer:?}"
        );

        // And the cluster it stored carries it, read back the way a client reads it.
        let read = describe_cluster(&router, &cluster).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the created cluster must read back, got {read:?}"
        );
        assert_eq!(
            read.body["cluster"]["computeConfig"]["nodeRoleArn"],
            serde_json::json!(role),
            "case {case:?}: the stored cluster must carry that node role, got {read:?}"
        );
        assert_eq!(
            read.body["cluster"]["computeConfig"]["nodePools"],
            serde_json::json!(pools),
            "case {case:?}: the stored cluster must carry the pools it was given, got {read:?}"
        );
    }
}
