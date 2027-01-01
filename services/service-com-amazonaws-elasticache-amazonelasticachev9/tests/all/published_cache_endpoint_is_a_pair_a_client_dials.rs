// SPDX-License-Identifier: CC0-1.0

//! The pair a CACHE CLUSTER's endpoints publish, and that a client dialling exactly that pair
//! reaches the cache's engine.
//!
//! RULE: an endpoint a service publishes for a resource's data plane is a pair a connection to that
//! resource is ACCEPTED at, dialled exactly as it was published, with nothing resolving, rewriting
//! or re-spelling it on the way (`Endpoint`, "represents the information required for client
//! programs to connect to a cache node"). Every endpoint a cache CLUSTER publishes — each
//! `CacheNode$Endpoint` and its `ConfigurationEndpoint` — carries the PORT that cluster's engine
//! accepts connections on, which is what `Endpoint$Port` reports ("the port number that the cache
//! engine is listening on") and what `CreateCacheCluster$Port` configured ("the port number on which
//! each of the cache nodes accepts connections"), at an address this emulator answers that endpoint
//! at — and a client dialling that pair, from inside the cache's VPC as on AWS, is served that
//! cluster's own engine. [`crate::published_cache_endpoint_carries_its_engines_port`] is the suite
//! that pins which port that is.
//!
//! The rows span what the rule generalises over: whether the create NAMED a `Port` and whether that
//! port is the engine's own default or one of the client's choosing, which ENGINE the cluster runs
//! (both spellings of the engine this emulator serves a RESP wire for), and whether the cluster was
//! PLACED in a VPC of the account (a cache subnet group over the account's own subnets, guarded by
//! a security group Amazon EC2 minted) or in no VPC at all. That configured port is also the port
//! the security-group rules guarding the cluster are read against, which is why each row's rule
//! names it — and [`crate::published_cache_endpoint_carries_the_configured_port`] is the sibling
//! rule for a REPLICATION GROUP, whose members are several nodes over several sockets.
//!
//! The second test is the other half of the rule: the pair a cluster publishes is reached on the RUN
//! that published it — two boots of the emulator each bind their own sockets, and each publishes a
//! pair of its own that ITS sockets answer behind, so a client of either boot reaches the cluster at
//! what that boot handed it.
//!
//! Every session here is opened at the EXACT pair the control plane published, through the register
//! of the planes this emulator serves ([`crate::cache_data_plane::open_in_vpc`], which asserts that
//! the published authority is the one this cache's own plane is held under) — the way the code this
//! emulator runs inside the cache's VPC, the vantage point an ElastiCache endpoint is reachable
//! from, opens one. Nothing reaches into the service's state, and nothing waits a fixed time for a
//! status.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, node_endpoint, open_in_vpc, Resp};
use crate::harness::{
    every_pending_change_due_in, params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE,
};
use crate::published_cache_endpoint_carries_the_configured_port::counter_round_trip;

/// The cache subnet group the placed rows of this suite sit in.
const SUBNET_GROUP: &str = "dialable-pair-subnets";

/// One row: the cluster to stand up, and what its endpoint has to be.
struct Row {
    case: &'static str,
    /// The `CacheClusterId` it is created with.
    id: &'static str,
    /// The engine it runs, which decides the port its clients reach it on when the create names
    /// none.
    engine: &'static str,
    /// The `Port` the create names — the port the cluster's ENGINE accepts connections on — or
    /// `None` for a create that names none and takes the engine's own.
    port: Option<i32>,
    /// What the create sends beside the identity, the node type, the engine and the placement.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cluster is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a single-node redis cluster in the account's VPC on the engine's own port",
        id: "dialable-pair-cluster",
        engine: "redis",
        port: Some(6379),
        extra: &[("NumCacheNodes", "1"), ("TransitEncryptionEnabled", "false")],
        placed: true,
    },
    Row {
        case: "a redis cluster in the account's VPC on a port the client chose",
        id: "dialable-pair-own-port",
        engine: "redis",
        port: Some(6380),
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
    Row {
        case: "a valkey cluster in the account's VPC naming no port",
        id: "dialable-pair-valkey",
        engine: "valkey",
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
    Row {
        case: "a redis cluster in no VPC of the account",
        id: "dialable-pair-vpc-less",
        engine: "redis",
        port: Some(6379),
        extra: &[("NumCacheNodes", "1")],
        placed: false,
    },
];

/// The port the cluster of `row` accepts its clients' connections on: the `Port` the create named,
/// or the engine's own default where it named none — the figure a client's rule on the security
/// group guarding the cluster names, which is what those rules are read against whatever pair the
/// endpoint publishes.
fn engine_port(row: &Row) -> i32 {
    row.port.unwrap_or_else(|| state::default_port(row.engine))
}

/// Create the cluster of `row`, make the transition the clock owes it due, and read it back with
/// its node detail until it reports itself `available` — the moment a client takes its endpoint and
/// dials it.
async fn available_cluster(emulator: &Emulator, row: &Row, security_group: &str) -> Reply {
    let mut pairs = params(&[
        ("CacheClusterId", row.id),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", row.engine),
    ]);
    if let Some(port) = row.port {
        pairs.extend(params(&[("Port", &port.to_string())]));
    }
    pairs.extend(params(row.extra));
    if row.placed {
        pairs.extend(params(&[
            ("CacheSubnetGroupName", SUBNET_GROUP),
            ("SecurityGroupIds.SecurityGroupId.1", security_group),
        ]));
    }
    let created = emulator.call("CreateCacheCluster", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateCacheCluster must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    // The create reports the transient status, and the clock owes the cluster the settled one; a
    // suite drives that clock rather than waiting for it to pass.
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_until(
        emulator,
        REGION,
        row.case,
        "the cluster reaching available",
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", row.id), ("ShowCacheNodeInfo", "true")]),
        |reply| reply.text("CacheCluster/CacheClusterStatus") == Some("available"),
    )
    .await
}

/// Assert every `Port` the read `reply` carries is the port the cluster's engine accepts
/// connections on — the same figure on every endpoint of one cluster, because the port a cache
/// answers on is the cache's own configuration — and answer the first of them.
///
/// `where_from` names the read, so a failure says WHICH projection published the wrong port.
fn assert_every_port_is_served(row: &Row, where_from: &str, reply: &Reply) -> String {
    let ports = reply.all("Port");
    assert!(
        !ports.is_empty(),
        "case {:?} ({where_from}): the read must publish the cluster's endpoints, got {}",
        row.case,
        reply.body
    );
    let expected = ports[0].to_string();
    for port in &ports {
        assert!(
            port.parse::<u16>().is_ok_and(|port| port > 0),
            "case {:?} ({where_from}): every endpoint must carry the port the cluster's engine \
             accepts connections on, got {ports:?}",
            row.case
        );
        assert_eq!(
            *port, expected,
            "case {:?} ({where_from}): a cluster publishes its engine's one port on every \
             endpoint, got {ports:?}",
            row.case
        );
    }
    expected
}

/// Create the cache subnet group the placed rows sit in and the security group guarding them, with
/// one inbound rule per port the engines of this suite accept connections on — the port those rules
/// are read against — and answer that group's id.
async fn placement(emulator: &Emulator, group_name: &str) -> String {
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
        "setup: the cache subnet group must be created, got {} {}",
        created.status, created.body
    );
    let security_group = emulator.security_group_named(group_name).await;
    let ports: BTreeSet<i32> = ROWS.iter().map(engine_port).collect();
    for port in ports {
        emulator
            .authorize_tcp_ingress_from_anywhere(&security_group, port)
            .await;
    }
    security_group
}

#[tokio::test]
async fn every_cluster_endpoint_is_a_pair_a_client_dials_and_is_served_at() {
    let emulator = Emulator::new();
    let security_group = placement(&emulator, "dialable-pair-cache").await;

    // Every pair the clusters of this suite published, so no two of them are reached at one
    // endpoint while they are all reachable.
    let mut endpoints: BTreeMap<String, String> = BTreeMap::new();
    for row in ROWS {
        let described = available_cluster(&emulator, row, &security_group).await;
        let published = assert_every_port_is_served(row, "the cluster's own read", &described);
        let (address, port) = node_endpoint(&emulator, row.case, row.id).await;
        assert_eq!(
            port, published,
            "case {:?}: the node endpoint must carry the port the cluster's read published, got \
             {port}",
            row.case
        );
        let what = format!("the node endpoint of {}", row.id);
        let owner = endpoints.insert(format!("{address}:{port}"), what.clone());
        assert!(
            owner.is_none(),
            "case {:?}: {what} is {address}:{port}, which {owner:?} already publishes",
            row.case
        );

        // The dial: at exactly the pair that was published, and what answers it is this cluster's
        // own engine.
        let case = format!("{:?}: {what}", row.case);
        let mut session = open_in_vpc(&emulator, &case, &address, &port).await;
        let answered = command(row.case, &mut session, &["PING"]).await;
        assert_eq!(
            answered,
            Resp::Status("PONG".to_string()),
            "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
            row.case
        );
        let key = format!("{}:hits", row.id);
        counter_round_trip(row.case, &mut session, &key).await;

        // And a SECOND connection to that same pair reads what the first one wrote: the endpoint
        // is served out of THIS cluster's own keyspace, not a fresh one per connection.
        let mut again = open_in_vpc(&emulator, &case, &address, &port).await;
        let read = command(row.case, &mut again, &["GET", &key]).await;
        assert_eq!(
            read,
            Resp::Bulk("102".to_string()),
            "case {:?}: a second session at {what}, {address}:{port}, must read what the first \
             wrote to {key}, got {read:?}",
            row.case
        );
    }
}

/// RULE, the other half: the pair a cluster publishes is reached on the RUN that published it. Two
/// boots of the emulator each open their own listeners, on ports the core assigns per boot, and each
/// boot publishes a pair of its own — carrying the cluster's configured port, which does not move
/// between runs — that ITS sockets answer behind.
#[tokio::test]
async fn every_boot_publishes_a_pair_its_own_sockets_answer_at() {
    // Each boot builds its own engine, so each binds its own sockets.
    let boots = [
        ("the first boot", Emulator::new()),
        ("the second boot", Emulator::new()),
    ];
    let row = &ROWS[0];
    for (boot, emulator) in &boots {
        let security_group = placement(emulator, "per-boot-cache").await;
        let described = available_cluster(emulator, row, &security_group).await;
        assert_every_port_is_served(row, boot, &described);
        let (address, port) = node_endpoint(emulator, row.case, row.id).await;
        let what = format!("{boot}, the node endpoint of {}", row.id);
        let case = format!("{:?}: {what}", row.case);
        let mut session = open_in_vpc(emulator, &case, &address, &port).await;
        let answered = command(row.case, &mut session, &["PING"]).await;
        assert_eq!(
            answered,
            Resp::Status("PONG".to_string()),
            "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
            row.case
        );
    }
}
