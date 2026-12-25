// SPDX-License-Identifier: CC0-1.0

//! The MEMBER cache clusters a `DeleteReplicationGroup` takes stop resolving on a clock of their
//! own, not only on the pass that purges the group.
//!
//! The rule: a delete this service only BEGINS leaves every resource it takes in its transient
//! status for a bounded span, after which each of those resources CEASES TO EXIST — so whichever
//! call arrives first once that span has passed must resolve each of them to nothing, including a
//! call that names a member cache cluster and reads no replication group at all. The operations
//! that resolve a cluster by identity reach the records through the cluster path
//! ([`state::ComAmazonawsElasticacheAmazonelasticachev9State::settled_cluster_mut`]), so a member
//! whose removal was owed only to the GROUP's purge would still be answered for by every one of
//! them: a reboot, a settings change, a snapshot of it or a delete of it would be told the cluster
//! is in the wrong state, where AWS tells a caller naming a cluster the account no longer has that
//! it does not exist.
//!
//! The rows span what the rule generalises over: WHICH operation is the first to arrive (a reboot,
//! a settings change, a snapshot, a delete), and the SHAPE of the group the member belonged to
//! (one cluster, two clusters, a partitioned keyspace with one node per shard, and shards with a
//! replica each) — one group per row, because the operation under test has to be the only call the
//! service takes once the removal has fallen due.
//!
//! Every assertion goes over the wire: `awsQuery` form-urlencoded requests through the production
//! router, read back as HTTP status plus XML body.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{
    assert_refusal, params, release_pending_changes, settle_pending_changes, Emulator,
    TEST_NODE_TYPE,
};

/// One row: the group to stand up, and the operation that is the only call the service takes once
/// the teardown it began has fallen due.
struct Row {
    case: &'static str,
    id: &'static str,
    /// What the create sends beside the identity and the node type.
    extra: &'static [(&'static str, &'static str)],
    /// How many member cache clusters the group is made of.
    members: usize,
    action: &'static str,
    /// What the request carries beside `CacheClusterId`.
    request: &'static [(&'static str, &'static str)],
    /// The refusal's sentence, built from the member cluster's own id — each operation words this
    /// fault its own way, so the row carries the template rather than the text.
    message: fn(&str) -> String,
}

const ROWS: &[Row] = &[
    Row {
        case: "a reboot of the member of a one-cluster group",
        id: "member-gone-reboot",
        extra: &[("Engine", "redis")],
        members: 1,
        action: "RebootCacheCluster",
        request: &[("CacheNodeIdsToReboot.CacheNodeId.1", "0001")],
        message: state::cache_cluster_not_found_message,
    },
    Row {
        case: "a settings change of a member of a two-cluster group",
        id: "member-gone-modify",
        extra: &[("Engine", "redis"), ("NumCacheClusters", "2")],
        members: 2,
        action: "ModifyCacheCluster",
        request: &[("ApplyImmediately", "true"), ("SnapshotRetentionLimit", "1")],
        message: state::cache_cluster_not_found_message,
    },
    Row {
        case: "a snapshot of a shard member of a partitioned group",
        id: "member-gone-snapshot",
        extra: &[
            ("Engine", "redis"),
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "3"),
            ("ReplicasPerNodeGroup", "0"),
        ],
        members: 3,
        action: "CreateSnapshot",
        request: &[("SnapshotName", "a-snapshot-of-a-cluster-that-is-gone")],
        message: state::snapshot_source_cluster_not_found_message,
    },
    Row {
        case: "a delete of a shard member of a group with a replica per shard",
        id: "member-gone-delete",
        extra: &[
            ("Engine", "redis"),
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "1"),
        ],
        members: 4,
        action: "DeleteCacheCluster",
        request: &[],
        message: state::cache_cluster_not_found_message,
    },
];

/// Stand up `row`'s group, settled, and answer the member cache cluster ids the control plane
/// reports for it.
///
/// The create's own transient phase is not what this suite is about, so the change the clock
/// already owes the new group is carried through here exactly as the next call of the service
/// would ([`settle_pending_changes`]).
async fn settled_members(emulator: &Emulator, row: &Row) -> Vec<String> {
    let mut pairs = params(&[
        ("ReplicationGroupId", row.id),
        ("ReplicationGroupDescription", "a group this suite tears down"),
        ("CacheNodeType", TEST_NODE_TYPE),
    ]);
    pairs.extend(params(row.extra));
    let created = emulator.call("CreateReplicationGroup", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: the create must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    settle_pending_changes(emulator);
    let described = emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", row.id)]),
        )
        .await;
    assert_eq!(
        (described.status, described.text("ReplicationGroup/Status")),
        (200, Some(state::STATUS_AVAILABLE)),
        "case {:?}: the group must be settled before it is deleted, got {} {}",
        row.case,
        described.status,
        described.body
    );
    let members: Vec<String> = described
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(
        members.len(),
        row.members,
        "case {:?}: the group must be made of {} member clusters, got {members:?}",
        row.case,
        row.members
    );
    members
}

/// Accept the delete of `id` and make the removals the clock owes it DUE, without letting any
/// other call of the service observe them.
///
/// The service's own span is what the teardown suite waits out; here only the due INSTANT is moved
/// ([`release_pending_changes`]), so each row below asks one question: does the operation under
/// test materialise a removal that is already due?
async fn delete_and_let_the_teardown_fall_due(emulator: &Emulator, case: &str, id: &str) {
    let deleted = emulator
        .call(
            "DeleteReplicationGroup",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await;
    assert_eq!(
        (deleted.status, deleted.text("ReplicationGroup/Status")),
        (200, Some(state::STATUS_DELETING)),
        "case {case:?}: the delete must answer the group going away, got {} {}",
        deleted.status,
        deleted.body
    );
    release_pending_changes(emulator);
}

#[tokio::test]
async fn no_operation_resolves_a_member_cluster_the_teardown_has_taken() {
    let emulator = Emulator::new();
    for row in ROWS {
        let members = settled_members(&emulator, row).await;
        let member = members
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {:?}: the group reports its members", row.case));
        delete_and_let_the_teardown_fall_due(&emulator, row.case, row.id).await;

        let mut request = params(&[("CacheClusterId", member.as_str())]);
        request.extend(params(row.request));
        let refused = emulator.call(row.action, &request).await;
        assert_refusal(
            row.case,
            &refused,
            404,
            "CacheClusterNotFound",
            &(row.message)(&member),
        );
    }
}

#[tokio::test]
async fn an_accepted_delete_owes_every_member_it_takes_its_own_removal() {
    // The record behind the rule above: the delete schedules the member clusters' removal on the
    // CLUSTERS, at the instant the group's own falls due, so the two go together whichever pass
    // materialises them first — and a primary the request asked to KEEP is owed none, because it
    // stays behind as a cluster of its own.
    let emulator = Emulator::new();
    for retain in [false, true] {
        let case = match retain {
            true => "a delete that keeps the primary",
            false => "a delete that takes the whole group",
        };
        let id = match retain {
            true => "owed-removal-retained",
            false => "owed-removal-whole",
        };
        let row = Row {
            case,
            id,
            extra: &[("Engine", "redis"), ("NumCacheClusters", "2")],
            members: 2,
            action: "DescribeCacheClusters",
            request: &[],
            message: state::cache_cluster_not_found_message,
        };
        let members = settled_members(&emulator, &row).await;

        let mut pairs = params(&[("ReplicationGroupId", id)]);
        if retain {
            pairs.extend(params(&[("RetainPrimaryCluster", "true")]));
        }
        let deleted = emulator.call("DeleteReplicationGroup", &pairs).await;
        assert_eq!(
            (deleted.status, deleted.text("ReplicationGroup/Status")),
            (200, Some(state::STATUS_DELETING)),
            "case {case:?}: the delete must answer the group going away, got {} {}",
            deleted.status,
            deleted.body
        );

        let owed = emulator.with_state(|store| {
            let group = store
                .replication_groups
                .get(id)
                .map(|group| group.pending_removal);
            let clusters: Vec<(String, bool)> = members
                .iter()
                .map(|member| {
                    (
                        member.clone(),
                        store
                            .cache_clusters
                            .get(member)
                            .is_some_and(|cluster| cluster.pending_removal == group.flatten()),
                    )
                })
                .collect();
            (group.flatten(), clusters)
        });
        let (group_due, clusters) = owed;
        assert!(
            group_due.is_some(),
            "case {case:?}: the group must be owed its removal, got {group_due:?}"
        );
        let agreeing = clusters.iter().filter(|(_, agrees)| *agrees).count();
        let expected = match retain {
            // The primary that stays is not going away, so one of the two members keeps no
            // removal of its own.
            true => members.len() - 1,
            false => members.len(),
        };
        assert_eq!(
            agreeing, expected,
            "case {case:?}: {expected} of {} member cluster(s) must be owed their removal at the \
             group's own instant, got {clusters:?}",
            members.len()
        );
    }
}
