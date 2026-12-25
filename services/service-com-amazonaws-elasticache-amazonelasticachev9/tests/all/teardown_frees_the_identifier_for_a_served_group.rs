// SPDX-License-Identifier: CC0-1.0

//! An identifier a completed teardown gave back is an identifier this service SERVES a group at
//! again.
//!
//! The other half of the teardown rule, and the shape a delete-then-recreate workflow takes: once
//! the removal a `DeleteReplicationGroup` began has been carried through, the group and the
//! clusters it was made of hold nothing any more — not the identifier, and not the sockets their
//! endpoints were published at — so a create that reuses that identifier is served, reaches
//! `available` again, and the nodes of the NEW group answer their own published endpoints. A
//! teardown that gave the id back but left the data plane behind would answer the control plane's
//! reads while no client could reach the cache it published.
//!
//! The group is dialled on the endpoint the control plane published for each of its nodes, through
//! the register of the data planes this emulator serves — which is how a client INSIDE the cache's
//! VPC reaches one, and the only vantage point a VPC-only cache endpoint is reachable from.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, node_endpoint, open_in_vpc, Resp};
use crate::harness::{params, poll_until, settle_pending_changes, Emulator, REGION, TEST_NODE_TYPE};

/// The cache subnet group the group of this suite sits in — the account's own VPC, which is where
/// a cluster-mode group a client bootstraps from a configuration endpoint runs.
const SUBNET_GROUP: &str = "freed-identifier-subnets";

/// The one identifier both passes below create a group under: the second pass is only a create of
/// the same id, which is what makes it a test of what the teardown gave back.
const GROUP: &str = "freed-identifier-group";

/// How many shards the group is partitioned over, and so how many member clusters it is made of.
const SHARDS: usize = 3;

#[tokio::test]
async fn an_identifier_a_teardown_gave_back_serves_a_new_groups_data_plane() {
    let emulator = Emulator::new();
    let subnets = account_subnet_ids(&emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the group of this suite sits in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the cache subnet group must be created, got {} {}",
        created.status, created.body
    );

    for pass in ["the first group under the identifier", "the group that reuses it"] {
        let created = emulator
            .call(
                "CreateReplicationGroup",
                &params(&[
                    ("ReplicationGroupId", GROUP),
                    ("ReplicationGroupDescription", "a group this suite tears down"),
                    ("CacheNodeType", TEST_NODE_TYPE),
                    ("Engine", "redis"),
                    ("ClusterMode", "enabled"),
                    ("NumNodeGroups", &SHARDS.to_string()),
                    ("ReplicasPerNodeGroup", "0"),
                    ("CacheSubnetGroupName", SUBNET_GROUP),
                ]),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {pass:?}: the create must answer 200, got {} {}",
            created.status, created.body
        );
        settle_pending_changes(&emulator);
        let described = poll_until(
            &emulator,
            REGION,
            pass,
            "the group reaching available",
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", GROUP)]),
            |reply| reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
        )
        .await;
        let members: Vec<String> = described
            .all("NodeGroupMember/CacheClusterId")
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            members.len(),
            SHARDS,
            "case {pass:?}: the group must be made of {SHARDS} member clusters, got {members:?}"
        );

        // Each node answers at the endpoint the control plane published for it — the new group's
        // own sockets, which is what the teardown of the first one had to give back.
        for member in &members {
            let (address, port) = node_endpoint(&emulator, pass, member).await;
            let mut session = open_in_vpc(&emulator, pass, &address, &port).await;
            let answered = command(pass, &mut session, &["PING"]).await;
            assert!(
                matches!(&answered, Resp::Status(reply) if reply == "PONG"),
                "case {pass:?}: {address}:{port} must answer PING for {member}, got {answered:?}"
            );
        }

        // And the teardown that frees the identifier for the next pass: accepted, then carried
        // through by the service's own clock, which the poll below waits out.
        let deleted = emulator
            .call(
                "DeleteReplicationGroup",
                &params(&[("ReplicationGroupId", GROUP)]),
            )
            .await;
        assert_eq!(
            (deleted.status, deleted.text("ReplicationGroup/Status")),
            (200, Some(state::STATUS_DELETING)),
            "case {pass:?}: the delete must answer the group going away, got {} {}",
            deleted.status,
            deleted.body
        );
        let gone = poll_until(
            &emulator,
            REGION,
            pass,
            "the deleted group ceasing to exist",
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", GROUP)]),
            |reply| reply.status != 200,
        )
        .await;
        assert_eq!(
            gone.status, 404,
            "case {pass:?}: the group must stop resolving, got {} {}",
            gone.status, gone.body
        );
    }
}
