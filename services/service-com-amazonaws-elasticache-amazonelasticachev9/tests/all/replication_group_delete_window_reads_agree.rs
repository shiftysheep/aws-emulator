// SPDX-License-Identifier: CC0-1.0

//! The two reads of a replication group AGREE at every instant of its teardown.
//!
//! RULE: a delete this service only BEGINS leaves one record behind, so the read that resolves
//! a group by identity and the read that reports the account's groups answer from it alike:
//! while the removal the clock owes is still outstanding the group is REPORTED by both, in the
//! transient status the delete answered with (`deleting`, which `ReplicationGroup$Status`
//! documents among the statuses a group carries) and with every one of its node groups in that
//! same status; once that removal has fallen due the group is reported by NEITHER — the by-id
//! read is refused the modelled `ReplicationGroupNotFoundFault` (HTTP 404) with that reader's
//! own message and the collection read no longer lists it. A client polling one of the two can
//! therefore never be told the group is gone by one read and served it by the other.
//!
//! What this adds to [`crate::replication_group_teardown_completes`], which is about the
//! teardown ENDING: the two readers are asked at the same instant, on both sides of the
//! removal, so the pair cannot diverge — a group dropped from the listing while the by-id read
//! still serves it would make a teardown poll conclude the group is gone and the very next
//! by-id read answer it in full.
//!
//! The rows span what the rule generalises over: over how many node groups (shards) the
//! keyspace is partitioned — the cluster-mode shapes as well as the unpartitioned one — and
//! whether the group was placed in the account's VPC.
//!
//! Every assertion goes over the wire: `awsQuery` form-urlencoded requests through the
//! production router, read back as HTTP status plus XML body.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::harness::{
    assert_refusal, hold_pending_changes, params, poll_until, release_pending_changes,
    settle_pending_changes, Emulator, Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed rows sit in.
const SUBNET_GROUP: &str = "delete-window-subnets";

/// One row: the group to stand up and tear down.
struct Row {
    case: &'static str,
    id: &'static str,
    /// What the create sends beside the identity and the node type.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the group is placed in [`SUBNET_GROUP`].
    placed: bool,
    /// How many node groups (shards) the group's keyspace is partitioned over.
    shards: usize,
}

const ROWS: &[Row] = &[
    // The cluster-mode shape a client bootstraps from a configuration endpoint: a keyspace
    // partitioned over three shards, in the account's VPC.
    Row {
        case: "three shards in the account's VPC",
        id: "window-three-shards",
        extra: &[
            ("Engine", "redis"),
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "3"),
            ("ReplicasPerNodeGroup", "0"),
        ],
        placed: true,
        shards: 3,
    },
    Row {
        case: "two shards with a replica each",
        id: "window-two-shards",
        extra: &[
            ("Engine", "redis"),
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "1"),
        ],
        placed: true,
        shards: 2,
    },
    Row {
        case: "one unpartitioned group outside any VPC",
        id: "window-unpartitioned",
        extra: &[
            ("Engine", "valkey"),
            ("TransitEncryptionEnabled", "false"),
            ("NumCacheClusters", "2"),
        ],
        placed: false,
        shards: 1,
    },
];

/// Create `row`'s group and look again until it reports `available`.
async fn available_group(emulator: &Emulator, row: &Row) {
    let mut pairs = params(&[
        ("ReplicationGroupId", row.id),
        ("ReplicationGroupDescription", "a group this suite tears down"),
        ("CacheNodeType", TEST_NODE_TYPE),
    ]);
    pairs.extend(params(row.extra));
    if row.placed {
        pairs.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let created = emulator.call("CreateReplicationGroup", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: the create must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    // The create's own transient phase is not what this suite is about.
    settle_pending_changes(emulator);
    let described = poll_until(
        emulator,
        REGION,
        row.case,
        "the group reaching available",
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", row.id)]),
        |reply| reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
    )
    .await;
    assert_eq!(
        described.all("NodeGroup/NodeGroupId").len(),
        row.shards,
        "case {:?}: the group must report {} node group(s), got {}",
        row.case,
        row.shards,
        described.body
    );
}

/// `DescribeReplicationGroups` resolving one group by identity.
async fn by_id(emulator: &Emulator, id: &str) -> Reply {
    emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await
}

/// `DescribeReplicationGroups` reporting the account's groups.
async fn listed(emulator: &Emulator, case: &str) -> Reply {
    let reply = emulator
        .call("DescribeReplicationGroups", &params(&[]))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the collection read must answer 200, got {} {}",
        reply.status, reply.body
    );
    reply
}

#[tokio::test]
async fn the_by_id_and_collection_reads_agree_on_both_sides_of_a_teardown() {
    let emulator = Emulator::new();
    let subnets = account_subnet_ids(&emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the groups of this suite sit in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the cache subnet group must be created, got {} {}",
        created.status, created.body
    );

    for row in ROWS {
        available_group(&emulator, row).await;

        let deleted = emulator
            .call(
                "DeleteReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", row.id),
                    ("RetainPrimaryCluster", "false"),
                ]),
            )
            .await;
        assert_eq!(
            (deleted.status, deleted.text("ReplicationGroup/Status")),
            (200, Some(state::STATUS_DELETING)),
            "case {:?}: the delete must answer the group going away, got {} {}",
            row.case,
            deleted.status,
            deleted.body
        );

        // INSIDE the window: the removal the clock owes is held out of reach, so both reads
        // are taken while the teardown is still outstanding rather than racing the span.
        hold_pending_changes(&emulator);
        let resolved = by_id(&emulator, row.id).await;
        let reported = listed(&emulator, row.case).await;
        assert_eq!(
            (resolved.status, resolved.text("ReplicationGroup/Status")),
            (200, Some(state::STATUS_DELETING)),
            "case {:?}: the by-id read must still serve the group in {}, got {} {}",
            row.case,
            state::STATUS_DELETING,
            resolved.status,
            resolved.body
        );
        let shard_statuses = resolved.all("NodeGroup/Status");
        assert_eq!(
            shard_statuses,
            vec![state::STATUS_DELETING; row.shards],
            "case {:?}: every node group of a group going away must report {}, got {}",
            row.case,
            state::STATUS_DELETING,
            resolved.body
        );
        assert!(
            reported
                .all("ReplicationGroup/ReplicationGroupId")
                .contains(&row.id),
            "case {:?}: the collection read must report the group the by-id read serves, got {}",
            row.case,
            reported.body
        );

        // PAST the window: the removal falls due, and the first pair of reads taken after it
        // both resolve the group to nothing.
        release_pending_changes(&emulator);
        let gone = poll_until(
            &emulator,
            REGION,
            row.case,
            "the deleted group ceasing to exist",
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", row.id)]),
            |reply| reply.status != 200,
        )
        .await;
        assert_refusal(
            row.case,
            &gone,
            404,
            "ReplicationGroupNotFoundFault",
            &state::replication_group_not_found_message(row.id),
        );
        let reported = listed(&emulator, row.case).await;
        assert!(
            !reported
                .all("ReplicationGroup/ReplicationGroupId")
                .contains(&row.id),
            "case {:?}: the collection read must stop reporting a group the by-id read refuses, \
             got {}",
            row.case,
            reported.body
        );
        // And the by-id read keeps refusing it: a removal the clock carried through is not
        // undone by the read that materialised it.
        let again = by_id(&emulator, row.id).await;
        assert_refusal(
            row.case,
            &again,
            404,
            "ReplicationGroupNotFoundFault",
            &state::replication_group_not_found_message(row.id),
        );
    }
}
