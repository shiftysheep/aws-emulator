// SPDX-License-Identifier: CC0-1.0

//! Whose replica count decides that a failover cannot be tested: the SHARD's.
//!
//! The rule under test: `TestFailover` "tests automatic failover on a specified node group
//! (called shard in the console) in a replication group", so whether there is anything to
//! fail over to is a property of the ONE shard the request names — the primary role moves
//! to a replica OF THAT SHARD — and a shard holding none is refused as the bad combination
//! of `ReplicationGroupId` and `NodeGroupId` it is (`InvalidParameterCombination`, HTTP
//! 400), in AWS's words: `Node group <NodeGroupId> needs a replica in order to test
//! failover`, whose only variable part is the node group the request named. A sibling shard
//! of the same group that DOES hold a replica is unaffected: its failover is tested and
//! answered 200.
//!
//! This is the PER-SHARD axis of that rule: a group that holds replicas is not a group
//! every shard of which does, so neither the group's own replica count nor its
//! `AutomaticFailover` setting can stand in for the named shard's. The rows differ along
//! which shard of the group is scaled down to no replica, so the refused shard and the
//! served one swap — a refusal keyed on anything but the named shard reports the wrong one
//! of the two. The companion
//! [`crate::test_failover::a_shard_with_no_replica_is_a_bad_parameter_combination`] spans
//! how the shard came to hold no replica and what the group around it is configured for.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, and the shard is scaled down through `DecreaseReplicaCount`'s own
//! `ReplicaConfiguration`, so the state the refusal is decided from is one the service's
//! own operations put there.

use crate::harness::{params, settle_pending_changes, Emulator};

/// How many shards the group each row is built on holds, and how many replicas each of them
/// starts with: enough that one shard can be left without a replica while another keeps one.
const SHARDS: &str = "2";
/// See [`SHARDS`].
const REPLICAS_PER_SHARD: &str = "1";

#[tokio::test]
async fn a_shard_without_a_replica_is_refused_while_its_sibling_fails_over() {
    // `(the shard scaled down to no replica, the sibling that keeps its replica)`.
    for (index, (replica_less, sibling)) in [("0001", "0002"), ("0002", "0001")]
        .iter()
        .enumerate()
    {
        let case = format!("shard {replica_less} without a replica, {sibling} with one");
        let emulator = Emulator::new();
        let id = format!("per-shard-replicas-{index}");

        let created = emulator
            .call(
                "CreateReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", id.as_str()),
                    (
                        "ReplicationGroupDescription",
                        "the per-shard replica count suite",
                    ),
                    ("NumNodeGroups", SHARDS),
                    ("ReplicasPerNodeGroup", REPLICAS_PER_SHARD),
                ]),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateReplicationGroup must answer 200, got {} {}",
            created.status, created.body
        );
        settle_pending_changes(&emulator);

        // ONE shard loses its replica: "a list of ConfigureShard objects that can be used to
        // configure each shard in a … replication group", so the group keeps replicas while
        // the named shard has none.
        let decreased = emulator
            .call(
                "DecreaseReplicaCount",
                &params(&[
                    ("ReplicationGroupId", id.as_str()),
                    ("ApplyImmediately", "true"),
                    (
                        "ReplicaConfiguration.ConfigureShard.1.NodeGroupId",
                        replica_less,
                    ),
                    ("ReplicaConfiguration.ConfigureShard.1.NewReplicaCount", "0"),
                ]),
            )
            .await;
        assert_eq!(
            decreased.status, 200,
            "case {case:?}: DecreaseReplicaCount must answer 200, got {} {}",
            decreased.status, decreased.body
        );
        settle_pending_changes(&emulator);

        // The group itself is available with automatic failover on, so neither stands in for
        // the shard's own replica count below.
        let described = emulator
            .call(
                "DescribeReplicationGroups",
                &params(&[("ReplicationGroupId", id.as_str())]),
            )
            .await;
        assert_eq!(
            (
                described.status,
                described.text("ReplicationGroup/Status"),
                described.text("ReplicationGroup/AutomaticFailover"),
            ),
            (200, Some("available"), Some("enabled")),
            "case {case:?}: the row must be set up on an available group with automatic \
             failover on, got {} {}",
            described.status,
            described.body
        );

        // The shard that holds no replica: the bad combination of the two identifiers the
        // request pairs, worded over the node group the request named.
        let refused = emulator
            .call(
                "TestFailover",
                &params(&[
                    ("ReplicationGroupId", id.as_str()),
                    ("NodeGroupId", replica_less),
                ]),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, "InvalidParameterCombination"),
            "case {case:?}: expected 400 InvalidParameterCombination, got {} {} {}",
            refused.status,
            refused.error_code(),
            refused.body
        );
        let expected = format!("Node group {replica_less} needs a replica in order to test failover");
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected the message {expected:?}, got {:?}",
            refused.error_message()
        );

        // The sibling shard still holds a replica, so its failover IS tested: the refusal
        // above was about the named shard and nothing wider.
        let accepted = emulator
            .call(
                "TestFailover",
                &params(&[
                    ("ReplicationGroupId", id.as_str()),
                    ("NodeGroupId", sibling),
                ]),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: TestFailover on the shard that holds a replica must answer 200, \
             got {} {}",
            accepted.status, accepted.body
        );
    }
}
