// SPDX-License-Identifier: CC0-1.0

//! What a cluster-scoped MSK call answers for a cluster ARN of the caller's OWN
//! account that this endpoint's Region resolves no cluster under, driven end to end
//! over the same `MultiServiceRouter` the emulator serves from (the shared
//! `kafka_harness`).
//!
//! RULE under test: an absence is not a policy decision, so no cluster-scoped call
//! answers one as a denial. A well-formed cluster ARN of the caller's own account
//! that this endpoint's Region holds no cluster under is reported as the absence it
//! is — HTTP 404 `NotFoundException`, this service's one absence sentence, and the
//! member that carried the reference named in `invalidParameter` — whichever
//! operation named that target and whichever part of the cluster it acts on. A
//! document attached to a cluster can only ever widen a grant on a cluster that
//! exists, so its absence from a cluster that does not exist withholds nothing.
//!
//! The rows differ along what the rule generalises over: the OPERATION that names the
//! target (a reader of the cluster, a mutation of its brokers or monitoring, the
//! configuration of the surface clients connect to it over, the management of a
//! connection made over that surface's multi-VPC half, the listings keyed on the
//! cluster) crossed with the way this endpoint comes to hold no cluster under the
//! submitted ARN (a name never created, another identifier, another revision suffix,
//! a cluster created and then deleted, and a live cluster's own ARN seen from another
//! Region's endpoint).
//!
//! The boundaries are pinned beside it: an ARN of an ACCOUNT this emulator does not
//! serve is a decision a policy really refuses and stays the authorization refusal,
//! and the cluster this endpoint DOES hold is served.

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::{CLUSTER_ARN_MEMBER, RESOURCE_NOT_FOUND_MESSAGE};

use crate::kafka_harness::{
    pct, poll_until_active, poll_until_deleted, ClusterRequest, Emulator, Reply, ACCOUNT, REGION,
};

/// The status and wire code this service reports an absent resource with, written out
/// here rather than read from the service so a drift in its own constants fails this
/// suite.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";

/// The code an authorization refusal carries, which no row of the rule may answer.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// An account this emulator does not serve, so nothing it holds carries a policy over
/// a resource an ARN of that account names.
const OTHER_ACCOUNT: &str = "999999999999";

/// A second Region's endpoint, for the row that addresses a live cluster from an
/// endpoint that does not hold it.
const OTHER_REGION: &str = "eu-west-1";

/// One cluster-scoped call: the operation, the method and the suffix the model binds
/// after the `ClusterArn` path label, and the body it carries — every other member
/// present and legal, so a row exercises the target rather than the request.
struct Call {
    operation: &'static str,
    method: &'static str,
    suffix: &'static str,
    body: Option<Value>,
}

/// A `CurrentVersion` the caller quotes. The target is resolved before any member of
/// the body is read, so a row's version only has to be present: this one is the bare
/// ordinal a client holding a stale description quotes, which no cluster of this
/// service is ever at.
const QUOTED_VERSION: &str = "1";

/// Every call the rule is driven over: a reader of the cluster, mutations of parts of
/// it that differ in what they change, the configuration of the surface clients
/// connect to the cluster over, the management of a connection made over that
/// surface's multi-VPC private half, and the listings keyed on the cluster.
fn cluster_calls() -> Vec<Call> {
    vec![
        Call {
            operation: "UpdateConnectivity",
            method: "PUT",
            suffix: "/connectivity",
            body: Some(json!({
                "currentVersion": QUOTED_VERSION,
                "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
            })),
        },
        Call {
            operation: "UpdateConnectivity (zookeeper access)",
            method: "PUT",
            suffix: "/connectivity",
            body: Some(json!({
                "currentVersion": QUOTED_VERSION,
                "zookeeperAccess": { "enabled": true },
            })),
        },
        Call {
            operation: "RejectClientVpcConnection",
            method: "PUT",
            suffix: "/client-vpc-connection",
            body: Some(json!({
                "vpcConnectionArn": format!(
                    "arn:aws:kafka:{REGION}:{ACCOUNT}:vpc-connection/{ACCOUNT}/never-made/\
                     11111111-2222-4333-8444-555555555555"
                ),
            })),
        },
        Call {
            operation: "DescribeCluster",
            method: "GET",
            suffix: "",
            body: None,
        },
        Call {
            operation: "UpdateStorage",
            method: "PUT",
            suffix: "/storage",
            body: Some(json!({ "currentVersion": QUOTED_VERSION, "volumeSizeGB": 200 })),
        },
        Call {
            operation: "UpdateMonitoring",
            method: "PUT",
            suffix: "/monitoring",
            body: Some(json!({
                "currentVersion": QUOTED_VERSION,
                "enhancedMonitoring": "PER_BROKER",
            })),
        },
        Call {
            operation: "GetBootstrapBrokers",
            method: "GET",
            suffix: "/bootstrap-brokers",
            body: None,
        },
        Call {
            operation: "ListClusterOperations",
            method: "GET",
            suffix: "/operations",
            body: None,
        },
        Call {
            operation: "ListNodes",
            method: "GET",
            suffix: "/nodes",
            body: None,
        },
        Call {
            operation: "ListScramSecrets",
            method: "GET",
            suffix: "/scram-secrets",
            body: None,
        },
    ]
}

/// Assert `reply` reported the absence of the cluster the request addressed: the
/// service's one absence sentence as the WHOLE message, the member that carried the
/// reference named at fault, and nothing of the submitted ARN in the text.
fn assert_reported_absent(reply: &Reply, case: &str, target: &str) {
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (NOT_FOUND_STATUS, NOT_FOUND_CODE, RESOURCE_NOT_FOUND_MESSAGE),
        "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND_CODE} \
         {RESOURCE_NOT_FOUND_MESSAGE:?}, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(CLUSTER_ARN_MEMBER),
        "case {case:?}: expected the refusal to name {CLUSTER_ARN_MEMBER} at fault, got {}",
        reply.body
    );
    assert!(
        !reply.error_message().contains(target),
        "case {case:?}: the sentence carries no part of the request, got {:?}",
        reply.error_message()
    );
}

/// RULE: every cluster-scoped call reports an absent target of the caller's own
/// account as the absence it is, and none of them answers it as an authorization
/// refusal.
#[tokio::test]
async fn an_absent_cluster_is_reported_absent_by_every_cluster_scoped_call() {
    let emulator = Emulator::new();
    // A cluster this endpoint really holds: the row that addresses it from another
    // Region's endpoint, and the control at the end, are served for it.
    let live = emulator
        .create_ok(&ClusterRequest::named("absence-not-a-denial"))
        .await;
    let version = poll_until_active(&emulator, &live, "the created cluster").await;

    // A cluster created and then DELETED: this endpoint holds no cluster under its
    // ARN any more, which the rule covers exactly as a name never created.
    let deleted = emulator
        .create_ok(&ClusterRequest::named("absence-not-a-denial-deleted"))
        .await;
    let deleted_version = poll_until_active(&emulator, &deleted, "the cluster to delete").await;
    let removed = emulator
        .call(
            "DELETE",
            &format!(
                "/v1/clusters/{}?currentVersion={deleted_version}",
                pct(&deleted)
            ),
            None,
        )
        .await;
    assert_eq!(
        removed.status, 200,
        "case \"deleted\": expected DeleteCluster to be accepted, got {} {}",
        removed.status, removed.body
    );
    // The delete is asynchronous, so the cluster is waited out of the registry before
    // the rows ask what an absent cluster answers.
    poll_until_deleted(&emulator, &deleted, "deleted").await;

    // Every way this endpoint comes to hold no cluster under a well-formed cluster ARN
    // of the caller's own account, as `(case, ARN, the endpoint's region)`.
    let targets: Vec<(&str, String, &str)> = vec![
        (
            "never-created",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-created/\
                 11111111-2222-4333-8444-555555555555-1"
            ),
            REGION,
        ),
        (
            "another-name-and-identifier",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/other-name/\
                 99999999-8888-4777-8666-555555555555-1"
            ),
            REGION,
        ),
        (
            "another-revision-suffix",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-created/\
                 11111111-2222-4333-8444-555555555555-7"
            ),
            REGION,
        ),
        ("deleted", deleted.clone(), REGION),
        ("another-region", live.clone(), OTHER_REGION),
    ];

    for (target_case, target, region) in &targets {
        for call in cluster_calls() {
            let case = format!("{target_case}/{}", call.operation);
            let reply = emulator
                .call_in(
                    region,
                    call.method,
                    &format!("/v1/clusters/{}{}", pct(target), call.suffix),
                    call.body.clone(),
                )
                .await;
            assert_reported_absent(&reply, &case, target);
            assert_ne!(
                reply.error_code(),
                ACCESS_DENIED_CODE,
                "case {case:?}: an absence is not a policy decision, got {} {}",
                reply.status,
                reply.body
            );
        }
    }

    // The boundary beside the rule: an ARN of an account this emulator does not serve
    // names a resource it can hold no policy over, which IS a decision a policy
    // refuses, so that one stays the authorization refusal.
    for (target_case, target, region) in &targets {
        let foreign = target.replace(ACCOUNT, OTHER_ACCOUNT);
        let reply = emulator
            .call_in(
                region,
                "PUT",
                &format!("/v1/clusters/{}/connectivity", pct(&foreign)),
                Some(json!({
                    "currentVersion": QUOTED_VERSION,
                    "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
                })),
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (403, ACCESS_DENIED_CODE),
            "case {target_case:?}/another-account: expected the authorization refusal, got {} {}",
            reply.status,
            reply.body
        );
    }

    // The boundary above the rule: the cluster this endpoint DOES hold is served, so
    // the rows above are answers about the target rather than about a service refusing
    // everything.
    let accepted = emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/connectivity", pct(&live)),
            Some(json!({
                "currentVersion": version,
                "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
            })),
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "case \"a cluster this endpoint holds\": expected the update to be accepted, got {} {}",
        accepted.status, accepted.body
    );
    assert!(
        accepted.at("/clusterOperationArn").is_string(),
        "case \"a cluster this endpoint holds\": an accepted update must answer with the \
         cluster operation it filed, got {}",
        accepted.body
    );
}

/// RULE (the sequence a client probing an ARN makes): the connectivity update and the
/// cluster read that follows it report the same absence for the same ARN, so a client
/// that re-resolves the cluster after the refusal is told the same thing.
#[tokio::test]
async fn probing_an_absent_cluster_reports_the_absence_on_both_legs() {
    let emulator = Emulator::new();
    let ghost = format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-created-probe/\
         00000000-0000-0000-0000-000000000000-1"
    );

    let updated = emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/connectivity", pct(&ghost)),
            Some(json!({
                "currentVersion": QUOTED_VERSION,
                "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
            })),
        )
        .await;
    assert_reported_absent(&updated, "UpdateConnectivity", &ghost);

    let described = emulator.describe(&ghost).await;
    assert_reported_absent(&described, "DescribeCluster", &ghost);

    let described_v2 = emulator.describe_v2(&ghost).await;
    assert_reported_absent(&described_v2, "DescribeClusterV2", &ghost);
}
