// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for WHICH sentence each operation that resolves a HyperPod
//! cluster identifier states for one unresolvable identifier.
//!
//! RULE: the sentence a cluster-not-found refusal carries belongs to the OPERATION that
//! answered, and SageMaker words the fact two ways: for the ARN form, the cluster's own report
//! and the node-volume attachment name the class that answers for it in front of the condition,
//! while the delete, the node inventory and the node batches state the condition alone — so one
//! identifier this account holds no cluster for reads as exactly one of those two sentences
//! from every operation, never as a third. The NAME form, by contrast, reaches the control
//! plane's directory from every one of them alike, which names the identifier the request
//! carried. Under the one modelled not-found code these operations declare (`ResourceNotFound`,
//! HTTP 400: smithy_query query="operation"
//! operation="DescribeCluster,AttachClusterNodeVolume") the sentence that stays DIFFERENT from
//! both is the node lookup's.
//!
//! Why it matters on the wire: SageMaker answers every missing subject of this plane with the
//! one code `ResourceNotFound`, so a client tells "no such cluster" from "no such node" by the
//! MESSAGE — an equality test, a substring test for the class, or a split on `": "`. A wording
//! an operation invents for itself makes that test depend on which call happened to notice the
//! cluster was gone, so a caller that retries a flow through a
//! second operation reads the identical condition as an unclassified not-found.
//!
//! These rows assert the INVARIANT — each operation states the sentence it owes and the node arm
//! differs — where the
//! sibling `cluster_lookup_refusal_sentence` suite owns the wording tables, the request bodies
//! and the shared assertion. Rows differ along the identifier's form (ARN and name), along the
//! parts of the ARN its pattern leaves free (partition, Region, account, cluster id) and along
//! the name's shape.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! on the harness the `inference_deployment_lifecycle` suite stands up, and the cluster this
//! account DOES hold comes from the node suites' own fixture, which polls for the CONDITION the
//! clock owes rather than waiting a span out.

use std::collections::BTreeSet;

use serde_json::json;

use crate::cluster_lookup_refusal_sentence::{
    arn_cluster_sentence, cluster_operations, ARN_CLUSTER_NOT_FOUND,
    CLASS_PREFIXED_CLUSTER_NOT_FOUND, CLUSTER_NODE_NOT_FOUND,
};
use crate::hyperpod_cluster_node_replacement::in_service_cluster;
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The region every call below signs for.
const REGION: &str = "us-east-1";

/// The name of the cluster the account DOES hold throughout, so every refusal below is about
/// the identifier the request carried and not about an empty store.
const HELD: &str = "hyperpod-agreement";

/// A well-formed `VolumeId` (pattern `^vol-[a-f0-9]{8}(?:[a-f0-9]{9})?$`), so the volume half of
/// an attach request is well formed and only the cluster half can be at fault.
const VOLUME: &str = "vol-0123456789abcdef0";

/// Every sentence the operations that resolve `identifier` state for it, each paired with the
/// operation that stated it, after asserting each answered the modelled not-found.
async fn sentences_for(emulator: &Emulator, case: &str, identifier: &str) -> Vec<(String, String)> {
    let mut reported = Vec::new();
    for (operation, body) in cluster_operations(identifier) {
        let (status, refused) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {case}/{operation}: expected 400 ResourceNotFound, got {status} with {refused}"
        );
        reported.push((operation.to_string(), message(&refused)));
    }
    assert!(
        reported.len() > 1,
        "case {case}: the rule is about operations AGREEING, so more than one must have \
         answered, got {reported:?}"
    );
    reported
}

/// THE RULE for the ARN form: every operation handed an ARN this account holds no cluster for
/// states the sentence it owes — one of the service's two wordings of that fact, and never the
/// node lookup's.
#[tokio::test]
async fn every_operation_agrees_on_the_arn_lookups_sentence() {
    let emulator = Emulator::new();
    let (held_arn, _nodes) =
        in_service_cluster(&emulator, HELD, &[("workers", "ml.m5.large", 1)]).await;

    // Rows differ along every part of the ARN the pattern leaves free
    // (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12}$`, smithy_query
    // query="operation" operation="AttachClusterNodeVolume").
    let rows: Vec<(&str, String)> = vec![
        (
            "an id nothing holds",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/0a1b2c3d4e5f"),
        ),
        (
            "an all-digit id",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/000000000000"),
        ),
        (
            "an ARN of another Region",
            format!("arn:aws:sagemaker:eu-west-1:{ACCOUNT}:cluster/abcdef012345"),
        ),
        (
            "an ARN of another account",
            format!("arn:aws:sagemaker:{REGION}:210987654321:cluster/9f8e7d6c5b4a"),
        ),
        (
            "an ARN of another partition",
            format!("arn:aws-us-gov:sagemaker:us-gov-west-1:{ACCOUNT}:cluster/beefbeefbeef"),
        ),
    ];

    for (case, identifier) in rows {
        let reported = sentences_for(&emulator, case, &identifier).await;
        for (operation, sentence) in &reported {
            let expected = arn_cluster_sentence(operation);
            assert_eq!(
                sentence, expected,
                "case {case:?}: {operation} states {expected:?} for one unresolvable ARN, got \
                 {reported:?}"
            );
        }
        let distinct: BTreeSet<&str> = reported
            .iter()
            .map(|(_, sentence)| sentence.as_str())
            .collect();
        assert!(
            distinct.is_subset(&BTreeSet::from([
                ARN_CLUSTER_NOT_FOUND,
                CLASS_PREFIXED_CLUSTER_NOT_FOUND,
            ])),
            "case {case:?}: the fact is worded in those two sentences and no other, got \
             {reported:?}"
        );
        assert!(
            !distinct.contains(CLUSTER_NODE_NOT_FOUND),
            "case {case:?}: the cluster sentence stays distinct from the node lookup's, got \
             {reported:?}"
        );
    }

    // The node half of the SAME operation, against the cluster the account does hold: this is
    // the sentence that has to differ, or a caller learns nothing from either.
    let (status, refused) = emulator
        .call(
            "AttachClusterNodeVolume",
            &json!({ "ClusterArn": &held_arn, "NodeId": "i-00000000", "VolumeId": VOLUME }),
        )
        .await;
    let reported = message(&refused);
    assert_eq!(
        (status, error_code(&refused).as_str(), reported.as_str()),
        (400, "ResourceNotFound", CLUSTER_NODE_NOT_FOUND),
        "case the node half: expected 400 ResourceNotFound {CLUSTER_NODE_NOT_FOUND:?}, got \
         {status} with {refused}"
    );
    assert_ne!(
        reported, CLASS_PREFIXED_CLUSTER_NOT_FOUND,
        "case the node half: the two conditions of one request must read apart, got {reported:?}"
    );

    // The cluster the account DOES hold is still served, so the refusals above are the
    // identifier failing to resolve and not the lookups refusing everything.
    let described = emulator
        .ok("DescribeCluster", &json!({ "ClusterName": &held_arn }))
        .await;
    assert_eq!(
        str_field(&described, "ClusterArn"),
        held_arn,
        "case the held cluster: it must still be served, got {described}"
    );
}

/// THE RULE for the NAME form: the operations agree there too, on the directory's sentence —
/// the identifier the request carried, with no class in front of it.
#[tokio::test]
async fn every_operation_agrees_on_the_directorys_sentence() {
    let emulator = Emulator::new();
    let (_held_arn, _nodes) =
        in_service_cluster(&emulator, HELD, &[("workers", "ml.m5.large", 1)]).await;

    // Rows differ along the name's shape: `ClusterName` is `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`
    // (smithy_query query="operation" operation="DescribeCluster"), so the shortest name, the
    // longest one, a digit-leading one and a near miss of the held cluster.
    let longest = format!("c{}", "a".repeat(62));
    let rows: Vec<(&str, String)> = vec![
        ("the shortest name", "c".to_string()),
        ("the longest name", longest),
        ("a digit-leading name", "9thcluster".to_string()),
        ("a near miss of the held cluster", format!("{HELD}s")),
    ];

    for (case, identifier) in rows {
        let expected = format!("Cluster with name {identifier} not found");
        let reported = sentences_for(&emulator, case, &identifier).await;
        let distinct: BTreeSet<&str> = reported
            .iter()
            .map(|(_, sentence)| sentence.as_str())
            .collect();
        assert_eq!(
            distinct,
            BTreeSet::from([expected.as_str()]),
            "case {case:?}: every operation states {expected:?} for one unresolvable name, got \
             {reported:?}"
        );
    }
}
