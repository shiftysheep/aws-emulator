// SPDX-License-Identifier: CC0-1.0

//! That the cluster-mode resize walk a capacity-change client drives CONVERGES, stage by stage,
//! with nothing but the clock moving it on.
//!
//! RULE: every status change this service only BEGINS is owed to the CLOCK alone, at a due instant
//! the starting call stored — so once that instant has passed the NEXT read materialises it, with no
//! further mutating call and no second look needed. For the walk this suite drives that means three
//! things, which are the three places such a walk can stall: a created cluster-mode-enabled group
//! reaches `available` holding the shards its create asked for; a
//! `ModifyReplicationGroupShardConfiguration` answers with the group `modifying` and the group then
//! returns to `available` holding exactly the `NodeGroupCount` it was asked for, with every member
//! cluster of the shards it ended up with available too and the keyspace partitioned across them
//! exactly once; and a `DeleteReplicationGroup` carries the group AND those member clusters away, so
//! the cache subnet group they were placed in stops being in use.
//!
//! Why this suite stands beside [`crate::cluster_mode_shard_resize_walk`] and
//! [`crate::shard_resize_converges_for_a_polling_client`], which drive the same walk by WAITING: a
//! walk that converges eventually is not the same claim as a walk each of whose stages is owed at a
//! finite instant. Here the clock is DRIVEN — each stage's outstanding change is first held out of
//! reach ([`crate::harness::hold_pending_changes`]) and then made due
//! ([`crate::harness::release_pending_changes`]) — so every stage is asserted twice over: the
//! transient status is observable while the change is outstanding, and ONE read past the due instant
//! answers the settled state. A stage that needed a second mutating call, or that left nothing owed
//! at all, fails here however long a client waited.
//!
//! The rows span what the rule generalises over: the shard count the group is created with, the
//! replica count its shards carry, the DIRECTION of the reshard (grown by one, shrunk by naming the
//! shards to remove, grown by three at once) and the shard count it ends up with.
//!
//! Every assertion goes over the wire through the production router. Nothing sleeps for a span and
//! nothing asserts on the wall clock: the only thing this suite does to time is move the due instant
//! of a change the service itself scheduled.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
// The sentence this service refuses a cache subnet group a replication group is still placed in
// with is stated once, by the sibling suite that pins that class's wording.
use crate::cache_subnet_group_delete::in_use_message;
use crate::harness::{hold_pending_changes, params, release_pending_changes, Emulator, Reply};

/// One walk: the group's starting shape and the reshard driven over it.
struct Row {
    case: &'static str,
    /// The `NumNodeGroups` the create asks for.
    created_shards: usize,
    /// The `ReplicasPerNodeGroup` each of those shards carries.
    replicas: usize,
    /// The pairs the create sends beside the ones every row sends.
    extra_create: &'static [(&'static str, &'static str)],
    /// The `NodeGroupCount` the reshard asks for, which is what the group must then hold.
    resharded_shards: usize,
    /// The pairs the reshard sends beside `ReplicationGroupId`, `NodeGroupCount` and
    /// `ApplyImmediately`.
    extra_reshard: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "two shards without replicas, grown to three",
        created_shards: 2,
        replicas: 0,
        extra_create: &[],
        resharded_shards: 3,
        extra_reshard: &[],
    },
    Row {
        case: "three shards with a replica each, shrunk to one by naming the shards to remove",
        created_shards: 3,
        replicas: 1,
        extra_create: &[],
        resharded_shards: 1,
        extra_reshard: &[
            ("NodeGroupsToRemove.NodeGroupToRemove.1", "0002"),
            ("NodeGroupsToRemove.NodeGroupToRemove.2", "0003"),
        ],
    },
    Row {
        // A single-shard group is cluster mode enabled only because the create says so, which is
        // what `ClusterMode` is for: the shards of such a group can still be reconfigured.
        case: "one shard with a replica, grown to four at once",
        created_shards: 1,
        replicas: 1,
        extra_create: &[("ClusterMode", "enabled")],
        resharded_shards: 4,
        extra_reshard: &[],
    },
];

/// Read one replication group back, ONCE: what a client's next look answers.
async fn read_group(emulator: &Emulator, group: &str) -> Reply {
    emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", group)]),
        )
        .await
}

/// Assert that the `Slots` of the shards `reply` reports partition the whole keyspace exactly
/// once: every slot from 0 to the last one `NodeGroupConfiguration$Slots` documents
/// ("keyspaces range from 0 to 16,383") belongs to exactly one shard.
fn assert_keyspace_is_partitioned(case: &str, reply: &Reply) {
    let mut ranges: Vec<(i32, i32)> = reply
        .all("NodeGroups/NodeGroup/Slots")
        .into_iter()
        .map(|slots| {
            state::slot_range(slots)
                .unwrap_or_else(|refusal| panic!("case {case:?}: unreadable Slots {slots:?}: {refusal}"))
        })
        .collect();
    ranges.sort_unstable();
    let mut next = 0;
    for (start, end) in &ranges {
        assert_eq!(
            *start, next,
            "case {case:?}: the shards' keyspaces must cover slot {next} exactly once, got \
             {ranges:?}"
        );
        next = end + 1;
    }
    assert_eq!(
        next,
        state::KEYSPACE_SLOTS,
        "case {case:?}: the shards' keyspaces must cover the whole keyspace, got {ranges:?}"
    );
}

#[tokio::test]
async fn every_stage_of_the_resize_walk_settles_on_the_next_read() {
    let emulator = Emulator::new();
    let subnets = account_subnet_ids(&emulator).await;

    for (index, row) in ROWS.iter().enumerate() {
        let subnet_group = format!("clock-walk-{index}");
        let group = format!("clock-walk-group-{index}");

        let placed = emulator
            .call(
                "CreateCacheSubnetGroup",
                &subnet_group_params(
                    &subnet_group,
                    "a group this walk places members in",
                    &subnets,
                ),
            )
            .await;
        assert_eq!(
            placed.status, 200,
            "case {:?}: CreateCacheSubnetGroup must answer 200, got {} {}",
            row.case, placed.status, placed.body
        );

        // STAGE ONE: the create. Its own answer carries the transient status, and the group it
        // leaves behind is owed `available`.
        let mut create = params(&[
            ("ReplicationGroupId", group.as_str()),
            ("ReplicationGroupDescription", "a group this walk reshards"),
            ("Engine", "redis"),
            ("CacheNodeType", crate::harness::TEST_NODE_TYPE),
            ("AutomaticFailoverEnabled", "true"),
            ("CacheSubnetGroupName", subnet_group.as_str()),
        ]);
        create.push(("NumNodeGroups".to_string(), row.created_shards.to_string()));
        create.push(("ReplicasPerNodeGroup".to_string(), row.replicas.to_string()));
        create.extend(params(row.extra_create));
        let created = emulator.call("CreateReplicationGroup", &create).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreateReplicationGroup must answer 200, got {} {}",
            row.case, created.status, created.body
        );
        assert_eq!(
            created.text("ReplicationGroup/Status"),
            Some(state::STATUS_CREATING),
            "case {:?}: the create's own answer must report the group creating, got {}",
            row.case,
            created.body
        );

        // While the change is outstanding the group is still reported in the phase the create
        // put it in: a read waits for nothing.
        hold_pending_changes(&emulator);
        let held = read_group(&emulator, &group).await;
        assert_eq!(
            (held.status, held.text("ReplicationGroup/Status")),
            (200, Some(state::STATUS_CREATING)),
            "case {:?}: a read inside the create's span must report the group creating, got {} {}",
            row.case,
            held.status,
            held.body
        );

        // And once it is due, ONE read answers the settled group — nothing else was needed.
        release_pending_changes(&emulator);
        let settled = read_group(&emulator, &group).await;
        assert_eq!(
            settled.text("ReplicationGroup/Status"),
            Some(state::STATUS_AVAILABLE),
            "case {:?}: the first read past the create's due instant must report the group \
             available, got {} {}",
            row.case,
            settled.status,
            settled.body
        );
        let shards = settled.all("NodeGroups/NodeGroup/NodeGroupId");
        assert_eq!(
            shards.len(),
            row.created_shards,
            "case {:?}: the created group must hold {} shards, got {shards:?}",
            row.case,
            row.created_shards
        );

        // STAGE TWO: the reshard. Its own answer reports the group in the transient status the
        // work it began leaves it in, under the id the request named.
        let mut request = params(&[
            ("ReplicationGroupId", group.as_str()),
            ("ApplyImmediately", "true"),
        ]);
        request.push((
            "NodeGroupCount".to_string(),
            row.resharded_shards.to_string(),
        ));
        request.extend(params(row.extra_reshard));
        let resharded = emulator
            .call("ModifyReplicationGroupShardConfiguration", &request)
            .await;
        assert_eq!(
            resharded.status, 200,
            "case {:?}: the reshard must answer 200, got {} {}",
            row.case, resharded.status, resharded.body
        );
        assert_eq!(
            resharded.text("ReplicationGroup/ReplicationGroupId"),
            Some(group.as_str()),
            "case {:?}: the reshard must answer for the group it was asked about, got {}",
            row.case,
            resharded.body
        );
        assert_eq!(
            resharded.text("ReplicationGroup/Status"),
            Some(state::STATUS_MODIFYING),
            "case {:?}: the reshard's own answer must report the group modifying, got {}",
            row.case,
            resharded.body
        );

        hold_pending_changes(&emulator);
        let under_way = read_group(&emulator, &group).await;
        assert_eq!(
            (under_way.status, under_way.text("ReplicationGroup/Status")),
            (200, Some(state::STATUS_MODIFYING)),
            "case {:?}: a read inside the reshard's span must report the group modifying, got {} {}",
            row.case,
            under_way.status,
            under_way.body
        );

        // And ONE read past the due instant answers the resharded group: available, holding
        // exactly the shard count the request asked for.
        release_pending_changes(&emulator);
        let reshaped = read_group(&emulator, &group).await;
        assert_eq!(
            reshaped.text("ReplicationGroup/Status"),
            Some(state::STATUS_AVAILABLE),
            "case {:?}: the first read past the reshard's due instant must report the group \
             available, got {} {}",
            row.case,
            reshaped.status,
            reshaped.body
        );
        let shards = reshaped.all("NodeGroups/NodeGroup/NodeGroupId");
        assert_eq!(
            shards.len(),
            row.resharded_shards,
            "case {:?}: the resharded group must hold the {} shards it was asked for, got \
             {shards:?}",
            row.case,
            row.resharded_shards
        );
        for status in reshaped.all("NodeGroups/NodeGroup/Status") {
            assert_eq!(
                status,
                state::STATUS_AVAILABLE,
                "case {:?}: every shard of the settled group must be available, got {:?}",
                row.case,
                reshaped.all("NodeGroups/NodeGroup/Status")
            );
        }
        assert_keyspace_is_partitioned(row.case, &reshaped);

        // Every member cluster of the shards the group ended up with is a cluster of this
        // account, available: one per shard, plus the replicas each shard carries.
        let members: Vec<String> = reshaped
            .all("MemberClusters/ClusterId")
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            members.len(),
            row.resharded_shards * (row.replicas + 1),
            "case {:?}: the resharded group must report one member per node of its {} shards, \
             got {members:?}",
            row.case,
            row.resharded_shards
        );
        for member in &members {
            let cluster = emulator
                .call(
                    "DescribeCacheClusters",
                    &params(&[("CacheClusterId", member)]),
                )
                .await;
            assert_eq!(
                (cluster.status, cluster.text("CacheClusterStatus")),
                (200, Some(state::STATUS_AVAILABLE)),
                "case {:?}: the member cluster {member} must be available, got {} {}",
                row.case,
                cluster.status,
                cluster.body
            );
        }

        // STAGE THREE: the teardown. The delete only BEGINS the group's removal, so while that
        // removal is outstanding the cache subnet group its members are placed in is still in
        // use.
        let deleted = emulator
            .call(
                "DeleteReplicationGroup",
                &params(&[("ReplicationGroupId", group.as_str())]),
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {:?}: DeleteReplicationGroup must answer 200, got {} {}",
            row.case, deleted.status, deleted.body
        );
        assert_eq!(
            deleted.text("ReplicationGroup/Status"),
            Some(state::STATUS_DELETING),
            "case {:?}: the delete must answer with the group deleting, got {}",
            row.case,
            deleted.body
        );
        hold_pending_changes(&emulator);
        let in_use = emulator
            .call(
                "DeleteCacheSubnetGroup",
                &params(&[("CacheSubnetGroupName", subnet_group.as_str())]),
            )
            .await;
        assert_eq!(
            (in_use.status, in_use.error_code()),
            (400, "CacheSubnetGroupInUse"),
            "case {:?}: the subnet group the group is still placed in must be refused as in use, \
             got {} {}",
            row.case,
            in_use.status,
            in_use.body
        );
        assert_eq!(
            in_use.error_message(),
            in_use_message(&subnet_group),
            "case {:?}: expected the in-use sentence for {subnet_group:?}, got {}",
            row.case,
            in_use.body
        );

        // And once the removal is due, the group and the member clusters of every shard it ended
        // up with are gone — so the FIRST call past that instant deletes the subnet group they
        // were placed in.
        release_pending_changes(&emulator);
        let released = emulator
            .call(
                "DeleteCacheSubnetGroup",
                &params(&[("CacheSubnetGroupName", subnet_group.as_str())]),
            )
            .await;
        assert_eq!(
            released.status, 200,
            "case {:?}: the cache subnet group must be deletable once the group's removal is \
             due, got {} {}",
            row.case, released.status, released.body
        );
        let gone = read_group(&emulator, &group).await;
        assert_eq!(
            (gone.status, gone.error_code()),
            (404, "ReplicationGroupNotFoundFault"),
            "case {:?}: the group must be gone once its removal is due, got {} {}",
            row.case,
            gone.status,
            gone.body
        );
        for member in &members {
            let cluster = emulator
                .call(
                    "DescribeCacheClusters",
                    &params(&[("CacheClusterId", member)]),
                )
                .await;
            assert_eq!(
                (cluster.status, cluster.error_code()),
                (404, "CacheClusterNotFound"),
                "case {:?}: the member cluster {member} must go with the group, got {} {}",
                row.case,
                cluster.status,
                cluster.body
            );
        }
    }
}
