// SPDX-License-Identifier: CC0-1.0

//! WHAT every read of this service publishes as a cache's endpoint, across the kinds of cache it
//! serves.
//!
//! RULE: `Endpoint` "represents the information required for client programs to connect to a cache
//! node", so every endpoint this service publishes for a cache it SERVES is a pair a connection to
//! that cache is accepted at, dialled exactly as it was published: the DNS NAME the cache's own VPC
//! resolves for that endpoint where the cache was placed in one, and an ADDRESS this emulator
//! answers at where it was not — never a name nothing resolves — carrying the port the cache's
//! ENGINE was configured to accept connections on (`CreateCacheCluster$Port` /
//! `CreateReplicationGroup$Port`, or the engine's own default where the create named none), which is
//! what `Endpoint$Port` reports ("the port number that the cache engine is listening on"). The port
//! belongs to the CACHE, so it is the same figure on every endpoint of one cache and the HOST is
//! what tells two endpoints apart.
//!
//! The rows span what the rule generalises over: the kind of cache (a standalone cache cluster, a
//! cluster mode disabled replication group with a replica, a replication group whose keyspace is
//! partitioned across shards), whether the create NAMED a port of its own or took the engine's
//! default, which engine of the two this emulator serves a RESP wire for it runs, and whether the
//! cache was PLACED in a VPC of the account or in no VPC at all.
//!
//! Every assertion goes over a wire: the control-plane reads are `awsQuery` requests through the
//! production router, and every published pair is dialled at EXACTLY the value that was published,
//! through the register of the planes this emulator serves ([`crate::cache_data_plane::open_in_vpc`],
//! which asserts the published authority is the one the cache's own plane is held under). Nothing
//! sleeps for a span: a cache is waited for by LOOKING AGAIN at its status.

use std::collections::BTreeMap;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, open_in_vpc, Resp};
use crate::harness::{params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE};

/// The cache subnet group the placed rows of this suite sit in.
const SUBNET_GROUP: &str = "served-pairs-subnets";

/// Which kind of cache a row stands up, which decides the create it is made by and the read its
/// endpoints are published through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A standalone cache cluster: `CreateCacheCluster`, read through `DescribeCacheClusters`.
    Cluster,
    /// A replication group whose keyspace is not partitioned: role endpoints and per-member read
    /// endpoints.
    Group,
    /// A replication group whose keyspace IS partitioned: one configuration endpoint, and a
    /// primary endpoint per shard.
    ShardedGroup,
}

/// One row: the cache to stand up, and what every endpoint of it has to carry.
struct Row {
    case: &'static str,
    /// The `CacheClusterId` or `ReplicationGroupId` it is created with.
    id: &'static str,
    kind: Kind,
    /// The engine it runs, which decides the port its clients reach it on when the create names
    /// none.
    engine: &'static str,
    /// The `Port` the create names — the port the cache's ENGINE accepts connections on — or
    /// `None` for a create that names none and takes the engine's own default.
    port: Option<i32>,
    /// What the create sends beside the identity, the node type, the engine and the placement.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cache is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// The cache cluster ids whose node endpoints this row reads.
    clusters: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a standalone redis cluster in the account's VPC on a port the client chose",
        id: "served-pair-cluster",
        kind: Kind::Cluster,
        engine: "redis",
        port: Some(6390),
        extra: &[("NumCacheNodes", "1")],
        placed: true,
        clusters: &["served-pair-cluster"],
    },
    Row {
        case: "a standalone valkey cluster in no VPC of the account, on the engine's own port",
        id: "served-pair-valkey",
        kind: Kind::Cluster,
        engine: "valkey",
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: false,
        clusters: &["served-pair-valkey"],
    },
    Row {
        case: "a replication group with a replica in the account's VPC, on a port the client chose",
        id: "served-pair-group",
        kind: Kind::Group,
        engine: "redis",
        port: Some(6391),
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: true,
        clusters: &["served-pair-group-001", "served-pair-group-002"],
    },
    Row {
        case: "a replication group in no VPC of the account, on the engine's own port",
        id: "served-pair-vpc-less",
        kind: Kind::Group,
        engine: "valkey",
        port: None,
        extra: &[
            ("NumCacheClusters", "2"),
            ("AutomaticFailoverEnabled", "true"),
            // The Valkey line makes no in-transit encryption choice for the caller, and
            // this suite is about the endpoints a cache publishes.
            ("TransitEncryptionEnabled", "false"),
        ],
        placed: false,
        clusters: &["served-pair-vpc-less-001", "served-pair-vpc-less-002"],
    },
    Row {
        case: "a partitioned keyspace of two shards in the account's VPC",
        id: "served-pair-sharded",
        kind: Kind::ShardedGroup,
        engine: "redis",
        port: Some(6392),
        extra: &[
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "0"),
        ],
        placed: true,
        clusters: &["served-pair-sharded-0001-001", "served-pair-sharded-0002-001"],
    },
];

/// The port the cache of `row` accepts its clients' connections on: the `Port` the create named, or
/// the engine's own default where it named none.
fn engine_port(row: &Row) -> i32 {
    row.port.unwrap_or_else(|| state::default_port(row.engine))
}

/// Stand up the cache subnet group the placed rows sit in.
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

/// Create the cache of `row` and read it back until it reports itself available — the moment a
/// client takes its endpoints and dials them.
async fn available_cache(emulator: &Emulator, row: &Row) {
    let identity = match row.kind {
        Kind::Cluster => "CacheClusterId",
        _ => "ReplicationGroupId",
    };
    let mut request = params(&[
        (identity, row.id),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", row.engine),
    ]);
    if row.kind != Kind::Cluster {
        request.extend(params(&[(
            "ReplicationGroupDescription",
            "a cache of this suite",
        )]));
    }
    if let Some(port) = row.port {
        request.extend(params(&[("Port", &port.to_string())]));
    }
    request.extend(params(row.extra));
    if row.placed {
        request.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let action = match row.kind {
        Kind::Cluster => "CreateCacheCluster",
        _ => "CreateReplicationGroup",
    };
    let created = emulator.call(action, &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: {action} must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    if row.kind != Kind::Cluster {
        poll_until(
            emulator,
            REGION,
            row.case,
            &format!("the replication group {} settling at available", row.id),
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", row.id)]),
            |reply| reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
        )
        .await;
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

/// Every `(what, address, port)` the read `reply` publishes: one entry per `Address` beside the
/// `Port` reported with it, in document order, so a read that publishes an endpoint this suite does
/// not know about is covered too.
fn published_pairs(what: &str, reply: &Reply) -> Vec<(String, String, String)> {
    let addresses = reply.all("Address");
    let ports = reply.all("Port");
    assert_eq!(
        addresses.len(),
        ports.len(),
        "{what}: every published address carries a port, got {addresses:?} / {ports:?} in {}",
        reply.body
    );
    addresses
        .into_iter()
        .zip(ports)
        .enumerate()
        .map(|(index, (address, port))| {
            (
                format!("{what}, endpoint #{}", index + 1),
                address.to_string(),
                port.to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_published_cache_endpoint_is_an_address_this_emulator_serves_at_the_engines_port() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    // Every pair any cache of the account published, so no two endpoints of the account collide.
    let mut across: BTreeMap<String, &str> = BTreeMap::new();

    for row in ROWS {
        available_cache(&emulator, row).await;
        let expected_port = engine_port(row).to_string();

        // Every read that publishes an endpoint of this cache: the cache's own read, and — for a
        // replication group — each member cluster's read of the same node.
        let mut reads: Vec<(String, Reply)> = Vec::new();
        if row.kind != Kind::Cluster {
            reads.push((
                format!("the group read of {}", row.id),
                emulator
                    .call(
                        "DescribeReplicationGroups",
                        &params(&[("ReplicationGroupId", row.id)]),
                    )
                    .await,
            ));
        }
        for cluster in row.clusters {
            reads.push((
                format!("the cluster read of {cluster}"),
                emulator
                    .call(
                        "DescribeCacheClusters",
                        &params(&[("CacheClusterId", cluster), ("ShowCacheNodeInfo", "true")]),
                    )
                    .await,
            ));
        }

        let mut dialled = 0_usize;
        for (what, reply) in &reads {
            assert_eq!(
                reply.status, 200,
                "case {:?}: {what} must answer 200, got {} {}",
                row.case, reply.status, reply.body
            );
            let pairs = published_pairs(what, reply);
            assert!(
                !pairs.is_empty(),
                "case {:?}: {what} must publish an endpoint, got {}",
                row.case,
                reply.body
            );
            for (endpoint, address, port) in pairs {
                // The HOST: one this emulator answers at for that endpoint — the name the
                // cache's own VPC resolves for it where it was placed in one, and an address of
                // this emulator's own otherwise, never a name nothing resolves.
                assert!(
                    ::service_common::data_plane_addressing::names_the_loopback_interface(
                        &address
                    ),
                    "case {:?}: {endpoint} must be a host this emulator answers at, got \
                     {address:?}",
                    row.case
                );
                // The PORT: the one the cache's engine was configured to accept connections on,
                // on every endpoint of the cache.
                assert_eq!(
                    port, expected_port,
                    "case {:?}: {endpoint} must carry the port this cache's engine accepts \
                     connections on, got {port:?}",
                    row.case
                );
                // And the pair answers: a client dialling exactly what it was handed reaches a
                // cache of this account.
                let case = format!("{:?}: {endpoint}", row.case);
                let mut session = open_in_vpc(&emulator, &case, &address, &port).await;
                let answered = command(&case, &mut session, &["PING"]).await;
                assert_eq!(
                    answered,
                    Resp::Status("PONG".to_string()),
                    "case {:?}: {endpoint}, {address}:{port}, must answer PING, got {answered:?}",
                    row.case
                );
                dialled += 1;
                // Two caches of the account are never reached at one pair: the port is a
                // property of the cache, so the ADDRESS is what tells the endpoints of two
                // caches apart. One cache publishing the same pair through two reads of the same
                // endpoint is the point of the projection.
                let owner = across.entry(format!("{address}:{port}")).or_insert(row.id);
                assert_eq!(
                    *owner, row.id,
                    "case {:?}: {endpoint} is {address}:{port}, which the cache {owner} already \
                     publishes",
                    row.case
                );
            }
        }
        assert!(
            dialled > 0,
            "case {:?}: the reads of this cache must publish an endpoint to dial",
            row.case
        );
    }
}
