// SPDX-License-Identifier: CC0-1.0

//! What a cluster an accepted `DeleteCluster` is taking out READS BACK AS, driven end
//! to end over the same `MultiServiceRouter` the emulator serves from, through the
//! shared harness in `tests/all/kafka_harness.rs`.
//!
//! RULE under test: a delete this service ACCEPTS for a resource whose deletion is
//! asynchronous is work the service carries out after the call returns — the resource
//! moves to the non-terminal state the delete answered with and STAYS resolvable there
//! for every one of its readers until the clock owes its removal, and only then do the
//! readers report it absent. `DeleteCluster` answers `State = DELETING`
//! (`smithy_query(query="operation",operation="DeleteCluster")`: output
//! `{clusterArn, state}` over the `ClusterState` enum, whose `DELETING` value exists
//! for exactly this window), so a read taken straight after it resolves the cluster and
//! reports `DELETING` rather than the absence a cluster that is GONE is reported with.
//!
//! The rows differ along what the rule generalises over: the cluster KIND the delete
//! takes out (a v1 provisioned create, a v2 provisioned one, a v2 serverless one), how
//! many broker nodes it holds (one, two, three, and none at all for the serverless
//! kind, which provisions its own), and WHICH reader is asked — the two describe
//! operations and the two listings, since a window one reader shows and another hides
//! is no window at all. The recorded case (`DescribeClusterV2` on a two-broker
//! provisioned cluster) is one row of it.
//!
//! Nothing here sleeps for the window: the removal the delete leaves owed is HELD at an
//! instant ahead of the reads taken inside it, so they report the window however fast the
//! host runs, and the removal that ends it is then made due and waited for by POLLING the
//! reader until it reports the absence ([`poll_until_deleted`]).

use std::time::Duration;

use serde_json::{json, Value};

use crate::kafka_harness::{
    hold_until, pct, poll_until_deleted, poll_until_read, v2_provisioned_body, ClusterRequest,
    Emulator, Owed, Reply, HELD_WINDOW,
};

/// The `ClusterState` a cluster an accepted delete is taking out is reported in, and
/// the one it is deleted FROM. Written out here rather than read from the service, so a
/// drift in its own constants fails this suite.
const DELETING: &str = "DELETING";
const ACTIVE: &str = "ACTIVE";

/// The whole refusal every cluster reader answers once the cluster is GONE: the status,
/// the wire code and the one fixed sentence (the apostrophe is U+2019, as the service
/// writes it), which is the answer this suite asserts is NOT given while the deletion is
/// still in flight.
const NOT_FOUND: (u16, &str, &str) = (
    404,
    "NotFoundException",
    "The requested resource doesn\u{2019}t exist.",
);

/// Which cluster kind a row stands a cluster up with. All three land in the one cluster
/// registry and are deleted by the one operation, so the window belongs to all three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `CreateCluster` (`POST /v1/clusters`).
    V1Provisioned,
    /// `CreateClusterV2` with a `Provisioned` body.
    V2Provisioned,
    /// `CreateClusterV2` with a `Serverless` body, which holds no broker node of its
    /// own and is served by the V2 reader alone.
    V2Serverless,
}

/// One row: the cluster to stand up, and how.
struct Row {
    case: &'static str,
    kind: Kind,
    /// How many broker nodes the cluster holds; ignored by the serverless kind. A
    /// provisioned cluster places its nodes across its client subnets, so each row
    /// names one subnet per node.
    brokers: i64,
}

/// The client subnets a row of `brokers` nodes is placed across: one per node, since a
/// broker count has to be a multiple of the subnet count.
fn subnets_for(brokers: i64) -> Vec<&'static str> {
    ["subnet-a", "subnet-b", "subnet-c"]
        .into_iter()
        .take(usize::try_from(brokers).unwrap_or(1).clamp(1, 3))
        .collect()
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape: a provisioned cluster of two brokers, created
            // through the v1 API.
            case: "window-v1-two-brokers",
            kind: Kind::V1Provisioned,
            brokers: 2,
        },
        Row {
            // A single-broker cluster, so the window is not keyed to a cluster of
            // several nodes.
            case: "window-v1-one-broker",
            kind: Kind::V1Provisioned,
            brokers: 1,
        },
        Row {
            // The same kind through the v2 create, and a third broker count.
            case: "window-v2-three-brokers",
            kind: Kind::V2Provisioned,
            brokers: 3,
        },
        Row {
            // The other cluster kind, which holds no broker node at all.
            case: "window-v2-serverless",
            kind: Kind::V2Serverless,
            brokers: 0,
        },
    ]
}

/// Stand this row's cluster up and hand back its ARN.
async fn create(emulator: &Emulator, row: &Row) -> String {
    match row.kind {
        Kind::V1Provisioned => {
            emulator
                .create_ok(&ClusterRequest {
                    brokers: row.brokers,
                    subnets: subnets_for(row.brokers),
                    ..ClusterRequest::named(row.case)
                })
                .await
        }
        Kind::V2Provisioned => {
            let mut body = v2_provisioned_body(row.case, "3.9.x", "kafka.m5.large");
            body["provisioned"]["numberOfBrokerNodes"] = json!(row.brokers);
            body["provisioned"]["brokerNodeGroupInfo"]["clientSubnets"] =
                json!(subnets_for(row.brokers));
            let reply = emulator.create_cluster_v2(body).await;
            assert_eq!(
                reply.status, 200,
                "case {}: expected CreateClusterV2 to return 200, got {} {}",
                row.case, reply.status, reply.body
            );
            reply.body["clusterArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {}: the create reported no ARN", row.case))
                .to_string()
        }
        Kind::V2Serverless => {
            emulator
                .create_serverless_ok(row.case, &[vec!["subnet-a", "subnet-b"]], None)
                .await
        }
    }
}

/// `DescribeClusterV2`, the reader that serves a cluster of EITHER kind.
async fn describe_v2(emulator: &Emulator, arn: &str) -> Reply {
    emulator.describe_v2(arn).await
}

/// The entry `ListClustersV2` reports for `arn`, or `None` when that listing no longer
/// carries the cluster at all.
async fn listed_v2(emulator: &Emulator, arn: &str) -> Option<Value> {
    emulator
        .list_v2("")
        .await
        .at("/clusterInfoList")
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["clusterArn"].as_str() == Some(arn))
                .cloned()
        })
}

/// The entry `ListClusters` reports for `arn` — the v1 listing, which reports the
/// provisioned kind only.
async fn listed_v1(emulator: &Emulator, arn: &str) -> Option<Value> {
    emulator
        .list("")
        .await
        .at("/clusterInfoList")
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["clusterArn"].as_str() == Some(arn))
                .cloned()
        })
}

#[tokio::test]
async fn an_accepted_delete_leaves_the_cluster_readable_in_deleting_until_its_removal_is_due() {
    let emulator = Emulator::new();
    let rows = rows();
    let mut arns = Vec::new();
    for row in &rows {
        arns.push(create(&emulator, row).await);
    }

    for (row, arn) in rows.iter().zip(&arns) {
        let case = row.case;
        // A cluster is deletable once the clock has brought it up, so this LOOKS
        // AGAIN through the reader that serves both kinds until it has settled.
        poll_until_read(
            &emulator,
            case,
            "the cluster reaching ACTIVE",
            &format!("/api/v2/clusters/{}", pct(arn)),
            |read| read.at("/clusterInfo/state").as_str() == Some(ACTIVE),
        )
        .await;

        // The delete is ACCEPTED, and what it answers is the non-terminal state.
        let deleted = emulator
            .call("DELETE", &format!("/v1/clusters/{}", pct(arn)), None)
            .await;
        assert_eq!(
            (
                deleted.status,
                deleted.at("/clusterArn").as_str(),
                deleted.at("/state").as_str()
            ),
            (200, Some(arn.as_str()), Some(DELETING)),
            "case {case:?}: expected the delete to answer 200 with the cluster in {DELETING}, \
             got {} {}",
            deleted.status,
            deleted.body
        );

        // IMMEDIATELY afterwards, with nothing waited out: the cluster is still this
        // endpoint's, and every reader of it reports the state it is leaving through.
        // The removal the delete left owed is HELD, so every read below is taken
        // inside the window however fast the host runs.
        hold_until(&emulator, Owed::ClusterRemoval(arn), HELD_WINDOW);
        let read = describe_v2(&emulator, arn).await;
        assert_eq!(
            (read.status, read.at("/clusterInfo/state").as_str()),
            (200, Some(DELETING)),
            "case {case:?}: expected DescribeClusterV2 to resolve the cluster and report \
             {DELETING}, got {} {}",
            read.status,
            read.body
        );
        let entry = listed_v2(&emulator, arn).await;
        assert_eq!(
            entry
                .as_ref()
                .and_then(|entry| entry["state"].as_str()),
            Some(DELETING),
            "case {case:?}: expected ListClustersV2 to still carry the cluster in {DELETING}, \
             got {entry:?}"
        );
        if row.kind != Kind::V2Serverless {
            // The v1 reader and listing serve the provisioned kind, and they agree.
            let read_v1 = emulator.describe(arn).await;
            assert_eq!(
                (read_v1.status, read_v1.at("/clusterInfo/state").as_str()),
                (200, Some(DELETING)),
                "case {case:?}: expected DescribeCluster to resolve the cluster and report \
                 {DELETING}, got {} {}",
                read_v1.status,
                read_v1.body
            );
            let entry_v1 = listed_v1(&emulator, arn).await;
            assert_eq!(
                entry_v1
                    .as_ref()
                    .and_then(|entry| entry["state"].as_str()),
                Some(DELETING),
                "case {case:?}: expected ListClusters to still carry the cluster in {DELETING}, \
                 got {entry_v1:?}"
            );
            // The broker count the cluster was created with is still reported: the
            // record is the cluster's own, not a placeholder standing in for it.
            assert_eq!(
                read_v1.at("/clusterInfo/numberOfBrokerNodes").as_i64(),
                Some(row.brokers),
                "case {case:?}: expected the cluster being deleted to report its own broker \
                 count, got {}",
                read_v1.body
            );
        }

        // And once the removal the clock owed the cluster has fallen due, every reader
        // reports the absence — the SAME refusal a cluster that was never created is
        // reported with. Polled for the condition, never slept for.
        hold_until(&emulator, Owed::ClusterRemoval(arn), Duration::ZERO);
        poll_until_deleted(&emulator, arn, case).await;
        let gone = describe_v2(&emulator, arn).await;
        assert_eq!(
            (gone.status, gone.error_code(), gone.error_message()),
            NOT_FOUND,
            "case {case:?}: expected the V2 reader to report the absence once the deletion \
             completed, got {} {}",
            gone.status,
            gone.body
        );
        assert_eq!(
            listed_v2(&emulator, arn).await,
            None,
            "case {case:?}: expected ListClustersV2 to drop the cluster once it was removed"
        );
        if row.kind != Kind::V2Serverless {
            let gone_v1 = emulator.describe(arn).await;
            assert_eq!(
                (gone_v1.status, gone_v1.error_code(), gone_v1.error_message()),
                NOT_FOUND,
                "case {case:?}: expected DescribeCluster to report the absence once the \
                 deletion completed, got {} {}",
                gone_v1.status,
                gone_v1.body
            );
            assert_eq!(
                listed_v1(&emulator, arn).await,
                None,
                "case {case:?}: expected ListClusters to drop the cluster once it was removed"
            );
        }
    }
}

#[tokio::test]
async fn a_cluster_being_deleted_takes_no_second_delete_and_frees_its_name_when_it_is_gone() {
    let emulator = Emulator::new();
    let name = "window-second-delete";
    let arn = emulator.create_ok(&ClusterRequest::named(name)).await;
    poll_until_read(
        &emulator,
        name,
        "the cluster reaching ACTIVE",
        &format!("/api/v2/clusters/{}", pct(&arn)),
        |read| read.at("/clusterInfo/state").as_str() == Some(ACTIVE),
    )
    .await;
    let accepted = emulator
        .call("DELETE", &format!("/v1/clusters/{}", pct(&arn)), None)
        .await;
    assert_eq!(
        accepted.at("/state").as_str(),
        Some(DELETING),
        "expected the first delete to be accepted, got {} {}",
        accepted.status,
        accepted.body
    );

    // A cluster the service is ALREADY taking out is one it owns: a second delete is
    // refused on the state the cluster is in, in the service's one sentence for that
    // condition, and the cluster is left exactly as it was.
    let again = emulator
        .call("DELETE", &format!("/v1/clusters/{}", pct(&arn)), None)
        .await;
    assert_eq!(
        (again.status, again.error_code(), again.error_message()),
        (
            400,
            "BadRequestException",
            format!("You can't delete cluster in {DELETING} state.").as_str()
        ),
        "expected a second delete to be refused on the cluster's state, got {} {}",
        again.status,
        again.body
    );
    // The name is still this cluster's while the cluster is still held, so a create
    // under it is the conflict.
    let retaken = emulator.create(&ClusterRequest::named(name)).await;
    assert_eq!(
        (retaken.status, retaken.error_code()),
        (409, "ConflictException"),
        "expected the name of a cluster being deleted to still be taken, got {} {}",
        retaken.status,
        retaken.body
    );

    // Once the cluster is gone the name is free again, and the cluster created under
    // it is a NEW one.
    poll_until_deleted(&emulator, &arn, name).await;
    let reborn = emulator.create_ok(&ClusterRequest::named(name)).await;
    assert_ne!(
        reborn, arn,
        "a cluster recreated under a freed name must get an ARN of its own"
    );
}
