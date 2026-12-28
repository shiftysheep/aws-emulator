// SPDX-License-Identifier: CC0-1.0

//! WHAT `DescribeCacheClusters` publishes as a cache node's `Endpoint$Address`, for a node this
//! emulator serves an engine for.
//!
//! RULE: `Endpoint$Address` is "the DNS hostname of the cache node" — "the information required for
//! client programs to connect to a cache node" — so a node this emulator serves an engine for is
//! published at a HOST this emulator answers at for that node, carrying the port its cache's engine
//! was configured to accept connections on, whichever wire its clients speak. WHICH host that is
//! follows from the socket behind it: a node with a socket of its OWN in a cache placed in the
//! account's VPC — a Memcached cluster's, whose nodes replicate nothing — publishes the NAME that
//! VPC resolves for it, which this emulator serves as an address that node's own plane answers at
//! ([`crate::in_vpc_cache_cluster_node_names`]); a cache served at ONE socket, and a cache in no VPC
//! of the account, publish an ADDRESS of this emulator's own, with the names that VPC resolves
//! standing beside it ([`crate::in_vpc_replication_group_node_names`]). Either way a client dials
//! exactly what it was handed. The value is the node's own and no two nodes of
//! the account share one, and a client that takes `Address`:`Port` verbatim reaches that node's own
//! engine.
//!
//! The rows span what the rule generalises over: whether the cluster is a MEMBER of a replication
//! group or standalone (the shape the recorded divergence was read on is one row of several),
//! whether it was PLACED in a VPC of the account, whether the group's keyspace is partitioned,
//! which engine it runs, and how many nodes the cluster holds.
//!
//! Every assertion goes over a wire: the control-plane reads are `awsQuery` requests through the
//! production router, and each published pair is dialled exactly as it was published, through the
//! register of the data planes this emulator serves ([`crate::cache_data_plane`]) — the vantage
//! point a cache endpoint is reachable from, as on AWS. Nothing sleeps for a span: a cache is
//! waited for by LOOKING AGAIN at its status.

use std::collections::BTreeMap;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, open_in_vpc, Resp};
use crate::harness::{
    every_pending_change_due_in, params, poll_replication_group_available, poll_until, Emulator,
    Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed caches of this suite sit in.
const SUBNET_GROUP: &str = "published-node-address-subnets";

/// One row: the cache to stand up, and what its nodes must publish.
struct Row {
    case: &'static str,
    /// The identifier it is created with — a `ReplicationGroupId`, or a `CacheClusterId` for a
    /// standalone row.
    id: &'static str,
    /// What the create sends beside the identity and the node type.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cache is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// Whether the cache is a replication group; the standalone rows are cache clusters.
    group: bool,
    /// Whether the cache answers the RESP wire, which is what decides whether the session this
    /// suite opens on the published pair speaks RESP; the Memcached wire a Memcached cluster
    /// answers is driven by [`crate::memcached_data_plane`].
    resp_wire: bool,
    /// The cache cluster ids whose node endpoints this row reads.
    clusters: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a two-member replication group in the account's VPC",
        id: "own-node-group",
        extra: &[
            ("Engine", "redis"),
            ("NumCacheClusters", "2"),
            ("AutomaticFailoverEnabled", "true"),
        ],
        placed: true,
        group: true,
        resp_wire: true,
        clusters: &["own-node-group-001", "own-node-group-002"],
    },
    Row {
        case: "a replication group in no VPC of the account",
        id: "own-node-vpc-less",
        extra: &[("Engine", "redis"), ("NumCacheClusters", "2")],
        placed: false,
        group: true,
        resp_wire: true,
        clusters: &["own-node-vpc-less-001", "own-node-vpc-less-002"],
    },
    Row {
        case: "a partitioned keyspace of two shards, in the account's VPC",
        id: "own-node-sharded",
        extra: &[
            ("Engine", "redis"),
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "1"),
            ("AutomaticFailoverEnabled", "true"),
        ],
        placed: true,
        group: true,
        resp_wire: true,
        clusters: &[
            "own-node-sharded-0001-001",
            "own-node-sharded-0001-002",
            "own-node-sharded-0002-001",
            "own-node-sharded-0002-002",
        ],
    },
    Row {
        case: "a standalone valkey cluster in the account's VPC",
        id: "own-node-valkey",
        extra: &[("Engine", "valkey"), ("NumCacheNodes", "1")],
        placed: true,
        group: false,
        resp_wire: true,
        clusters: &["own-node-valkey"],
    },
    Row {
        case: "a standalone redis cluster in no VPC of the account",
        id: "own-node-standalone",
        extra: &[("Engine", "redis"), ("NumCacheNodes", "1")],
        placed: false,
        group: false,
        resp_wire: true,
        clusters: &["own-node-standalone"],
    },
    Row {
        // Another wire: a Memcached cluster's nodes each have a socket of their own, so each of
        // them publishes the name its VPC resolves for that node — the protocol those sockets answer
        // is driven by [`crate::memcached_data_plane`].
        case: "a three-node memcached cluster in the account's VPC",
        id: "own-node-memcached",
        extra: &[("Engine", "memcached"), ("NumCacheNodes", "3")],
        placed: true,
        group: false,
        resp_wire: false,
        clusters: &["own-node-memcached"],
    },
];

/// Stand up the cache subnet group every placed row sits in.
async fn subnet_group(emulator: &Emulator) {
    let subnets = account_subnet_ids(emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the caches of this suite sit in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheSubnetGroup must answer 200, got {} {}",
        created.status, created.body
    );
}

/// Create the cache of `row`, make the transition the clock owes it due, and read it back until it
/// reports itself available — the moment a client takes its endpoints.
async fn available_cache(emulator: &Emulator, row: &Row) {
    let identity = match row.group {
        true => "ReplicationGroupId",
        false => "CacheClusterId",
    };
    let mut request = params(&[(identity, row.id), ("CacheNodeType", TEST_NODE_TYPE)]);
    if row.group {
        request.extend(params(&[(
            "ReplicationGroupDescription",
            "a cache of this suite",
        )]));
    }
    request.extend(params(row.extra));
    if row.placed {
        request.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let action = match row.group {
        true => "CreateReplicationGroup",
        false => "CreateCacheCluster",
    };
    let created = emulator.call(action, &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: {action} must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    every_pending_change_due_in(emulator, Duration::ZERO);
    if row.group {
        poll_replication_group_available(emulator, row.case, row.id).await;
    }
    for cluster in row.clusters {
        poll_until(
            emulator,
            REGION,
            row.case,
            &format!("the cache cluster {cluster} settling at available"),
            "DescribeCacheClusters",
            &params(&[("CacheClusterId", cluster), ("ShowCacheNodeInfo", "true")]),
            |reply| reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE),
        )
        .await;
    }
}

/// Assert that `address` is the host `row`'s cache publishes for one of its nodes: the NAME its own
/// VPC resolves for the node where that node has a SOCKET of its own — a Memcached cluster's, whose
/// nodes replicate nothing — and an ADDRESS of this emulator's own otherwise, which is every cache
/// served at ONE socket and every cache in no VPC of the account (the names that VPC resolves stand
/// beside such an address and are not what the control plane publishes).
fn assert_published_node_host(row: &Row, what: &str, address: &str) {
    if row.placed && !row.group && !row.resp_wire {
        assert!(
            address.parse::<::std::net::IpAddr>().is_err()
                && ::service_common::data_plane_addressing::names_the_loopback_interface(address),
            "case {:?}: {what} is a node of a placed cluster with a socket of its own, so it \
             publishes the name that VPC resolves for the node, got {address:?}",
            row.case
        );
        return;
    }
    let parsed: ::std::net::IpAddr = address.parse().unwrap_or_else(|_| {
        panic!(
            "case {:?}: {what} publishes the pair its own socket answers at, so it must be an \
             address this emulator answers at, got the name {address:?}",
            row.case
        )
    });
    assert!(
        parsed.is_loopback(),
        "case {:?}: {what} must publish an address of the interface this emulator's listeners \
         are bound on, got {address:?}",
        row.case
    );
}

/// The name the VPC of the group `replication_group_id` resolves for the node `cache_node_id` of
/// its member cluster `cache_cluster_id`, composed by the service's own one reading of it — a name
/// that stands INSIDE that VPC and is never what the control plane publishes.
fn in_vpc_member_host(
    emulator: &Emulator,
    replication_group_id: &str,
    cache_cluster_id: &str,
    cache_node_id: &str,
) -> Option<String> {
    emulator.with_state(|store| {
        let group = store.replication_groups.get(replication_group_id)?;
        Some(state::vpc_cache_node_names::node_host(
            group,
            cache_cluster_id,
            cache_node_id,
        ))
    })
}

/// Every node endpoint `DescribeCacheClusters(ShowCacheNodeInfo=true)` publishes for `cluster`, as
/// `(node id, address, port)` — read exactly as a client reads it.
async fn published_nodes(emulator: &Emulator, case: &str, cluster: &str) -> Vec<(String, String, String)> {
    let described = emulator
        .call(
            "DescribeCacheClusters",
            &params(&[("CacheClusterId", cluster), ("ShowCacheNodeInfo", "true")]),
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeCacheClusters({cluster}) must answer 200, got {} {}",
        described.status, described.body
    );
    let ids = described.all("CacheNode/CacheNodeId");
    let addresses = described.all("CacheNode/Endpoint/Address");
    let ports = described.all("CacheNode/Endpoint/Port");
    assert!(
        !ids.is_empty(),
        "case {case:?}: {cluster} must report its nodes, got {}",
        described.body
    );
    assert_eq!(
        (addresses.len(), ports.len()),
        (ids.len(), ids.len()),
        "case {case:?}: every node of {cluster} must publish an endpoint, got {addresses:?} / \
         {ports:?} for {ids:?} in {}",
        described.body
    );
    (0..ids.len())
        .map(|index| {
            (
                ids[index].to_string(),
                addresses[index].to_string(),
                ports[index].to_string(),
            )
        })
        .collect()
}

/// The `NodeGroupMember$ReadEndpoint$Address` the group `id` publishes for each of its member
/// clusters, which is the same node's endpoint read through the group.
async fn read_endpoints(emulator: &Emulator, case: &str, id: &str) -> BTreeMap<String, String> {
    let described = emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeReplicationGroups({id}) must answer 200, got {} {}",
        described.status, described.body
    );
    described
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .map(str::to_string)
        .zip(
            described
                .all("NodeGroupMember/ReadEndpoint/Address")
                .into_iter()
                .map(str::to_string),
        )
        .collect()
}

#[tokio::test]
async fn a_served_nodes_published_endpoint_is_an_address_this_emulator_answers_at() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    // Every endpoint any node of the account published, so no two nodes share one: a node is
    // reached at an endpoint of its own, and one address wearing every node's name is one backend.
    let mut across: BTreeMap<String, String> = BTreeMap::new();

    for row in ROWS {
        available_cache(&emulator, row).await;
        let through_the_group = match row.group {
            true => read_endpoints(&emulator, row.case, row.id).await,
            false => BTreeMap::new(),
        };

        for cluster in row.clusters {
            for (node, address, port) in published_nodes(&emulator, row.case, cluster).await {
                let what = format!("{cluster}'s node {node}");
                // A node publishes the address its own plane answers at, whether or not its
                // cache was placed in a VPC of the account.
                assert_published_node_host(row, &what, &address);
                let endpoint = format!("{address}:{port}");
                let elsewhere = across.insert(endpoint.clone(), what.clone());
                assert_eq!(
                    elsewhere, None,
                    "case {:?}: {what} is published at {endpoint}, which {elsewhere:?} already \
                     publishes",
                    row.case
                );
                if !row.resp_wire {
                    // The session below speaks RESP, which is not the wire this node answers;
                    // its own wire is driven by [`crate::memcached_data_plane`].
                    continue;
                }

                // ONE endpoint per node whichever operation reports it: the group reports the
                // same host for that member's read endpoint.
                if let Some(read_endpoint) = through_the_group.get(*cluster) {
                    assert_eq!(
                        read_endpoint, &address,
                        "case {:?}: {what} and the member's ReadEndpoint must name the same node, \
                         got {read_endpoint:?} and {address:?}",
                        row.case
                    );
                }

                // And the published pair reaches THIS node's engine, dialled exactly as it was
                // published.
                let mut session = open_in_vpc(&emulator, row.case, &address, &port).await;
                let answered = command(row.case, &mut session, &["CLUSTER", "MYID"]).await;
                assert_eq!(
                    answered,
                    Resp::Bulk(state::slot_routing::node_name(cluster)),
                    "case {:?}: the session opened at {endpoint}, which the control plane \
                     published for {what}, must be served by that node itself, got {answered:?}",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn a_member_added_after_the_create_publishes_an_own_address_too() {
    // The rule holds for a node this emulator minted later, not only for the ones a create made:
    // a replica added to a placed group is published at an address of this emulator's own too — and
    // the endpoints the group already published do not move.
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let case = "a replica added to a placed group";
    let id = "own-node-scaled";
    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", id),
                ("ReplicationGroupDescription", "a group this suite scales"),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("Engine", "redis"),
                ("NumCacheClusters", "2"),
                ("AutomaticFailoverEnabled", "true"),
                ("CacheSubnetGroupName", SUBNET_GROUP),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateReplicationGroup must answer 200, got {} {}",
        created.status, created.body
    );
    every_pending_change_due_in(&emulator, Duration::ZERO);
    poll_replication_group_available(&emulator, case, id).await;
    let before = read_endpoints(&emulator, case, id).await;

    let scaled = emulator
        .call(
            "IncreaseReplicaCount",
            &params(&[
                ("ReplicationGroupId", id),
                ("NewReplicaCount", "2"),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        scaled.status, 200,
        "case {case:?}: IncreaseReplicaCount must answer 200, got {} {}",
        scaled.status, scaled.body
    );
    every_pending_change_due_in(&emulator, Duration::ZERO);
    let settled: Reply = poll_until(
        &emulator,
        REGION,
        case,
        "the group holding three members, all available",
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", id)]),
        |reply| {
            reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE)
                && reply.all("NodeGroupMember/CacheClusterId").len() == 3
        },
    )
    .await;
    let members: Vec<String> = settled
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .map(str::to_string)
        .collect();
    let added = members
        .iter()
        .find(|member| !before.contains_key(*member))
        .unwrap_or_else(|| panic!("case {case:?}: the scale must add a member, got {members:?}"));

    for (node, address, port) in published_nodes(&emulator, case, added).await {
        let parsed: ::std::net::IpAddr = address.parse().unwrap_or_else(|_| {
            panic!(
                "case {case:?}: the added member's node {node} must publish an address this \
                 emulator answers at, got the name {address:?}"
            )
        });
        assert!(
            parsed.is_loopback(),
            "case {case:?}: the added member's node {node} must publish an address of the \
             interface this emulator's listeners are bound on, got {address:?}"
        );
        // The name that group's VPC resolves for the node stands beside it, and is not it.
        assert_ne!(
            Some(address.as_str()),
            in_vpc_member_host(&emulator, id, added, &node).as_deref(),
            "case {case:?}: the added member's node {node} must publish an address rather than \
             the name its group's VPC resolves for it"
        );
        let mut session = open_in_vpc(&emulator, case, &address, &port).await;
        let answered = command(case, &mut session, &["CLUSTER", "MYID"]).await;
        assert_eq!(
            answered,
            Resp::Bulk(state::slot_routing::node_name(added)),
            "case {case:?}: the session opened at {address}:{port} must be served by the added \
             member itself, got {answered:?}"
        );
    }

    // And the members the group already published are published where they were: adding a node
    // moves no other node's endpoint.
    let after = read_endpoints(&emulator, case, id).await;
    for (member, endpoint) in &before {
        assert_eq!(
            after.get(member),
            Some(endpoint),
            "case {case:?}: {member} was published at {endpoint:?} before the scale, got {:?}",
            after.get(member)
        );
    }
}
