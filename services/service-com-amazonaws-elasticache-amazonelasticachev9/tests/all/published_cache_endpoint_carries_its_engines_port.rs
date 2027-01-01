// SPDX-License-Identifier: CC0-1.0

//! The PORT every endpoint of a cache cluster, of its nodes and of the replication group they
//! belong to publishes.
//!
//! RULE: `Endpoint$Port` is "the port number that the cache engine is listening on" and
//! `CreateCacheCluster$Port` / `CreateReplicationGroup$Port` is "the port number on which each of
//! the cache nodes accepts connections", so the port a cache publishes is a property of the CACHE
//! and not of the process serving it: it is the `Port` the create configured, or the engine's own
//! default where the create named none (`state::default_port`), and it is the SAME figure on every
//! endpoint of that cache — the cluster's `ConfigurationEndpoint`, each `CacheNode$Endpoint`, and
//! the `NodeGroup$PrimaryEndpoint`, `NodeGroup$ReaderEndpoint` and `NodeGroupMember$ReadEndpoint`
//! of the group it belongs to — whichever operation projected the cache and however often it is
//! read. A port the core happened to assign one of this process's own listeners is this emulator's
//! internal addressing and is never what the control plane publishes; what tells two endpoints of
//! one cache apart is their ADDRESS, which is each endpoint's own.
//!
//! The rows span what the rule generalises over: WHICH kind of cache published the endpoint (a
//! cache cluster's node endpoint and its configuration endpoint, a replication group member's node
//! endpoint beside the group's own role endpoints, a Memcached node), which ENGINE it runs and
//! therefore which WIRE answers (RESP, the Memcached text protocol) and which DEFAULT port that
//! engine carries, whether the create NAMED a `Port` of the client's own choosing or took the
//! engine's default, and whether the cache was PLACED in a VPC of the account or in no VPC at all.
//!
//! The second test is the other half of the rule: two boots of the emulator — each binding its own
//! listeners on ports of their own — publish the SAME port for the same cache, because the port
//! published is the cache's configuration and not the run's.
//!
//! Every published pair is dialled exactly as it was published, through the register of the planes
//! this emulator serves ([`crate::cache_data_plane::open_in_vpc`], which asserts that the exact
//! published authority is the one this cache's own plane is held under) — the client the code this
//! emulator runs inside the cache's VPC has, and the vantage point an ElastiCache endpoint is
//! reachable from. The control plane is driven through the production router, the clock is driven
//! rather than waited on, and nothing reaches into the service's state.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, node_endpoint, open_in_vpc, Resp, Session};
use crate::harness::{
    every_pending_change_due_in, params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed rows of this suite sit in.
const SUBNET_GROUP: &str = "engine-port-subnets";

/// Which WIRE a row's cache answers, which is what the dial speaks there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wire {
    /// Valkey / Redis OSS, which answers `PING` with `+PONG`.
    Resp,
    /// The Memcached text protocol, which answers `version` with a `VERSION <release>` line.
    Memcached,
}

/// One row: the cache to stand up, and which of its endpoints is read and dialled.
struct Row {
    case: &'static str,
    /// The `CacheClusterId` of the cluster the dialled endpoint belongs to — the cluster itself,
    /// or the member cluster of [`Row::group`].
    cluster: &'static str,
    /// The `ReplicationGroupId` to create instead of a standalone cluster, and `None` for a
    /// standalone one.
    group: Option<&'static str>,
    engine: &'static str,
    wire: Wire,
    /// The `Port` the create names — the port the cache's ENGINE accepts connections on — or
    /// `None` for a create that names none and takes the engine's own default.
    port: Option<i32>,
    /// What the create sends beside the identity, the node type, the engine and the placement.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cache is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a redis cache cluster in the account's VPC on the engine's own port",
        cluster: "engine-port-redis",
        group: None,
        engine: "redis",
        wire: Wire::Resp,
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
    Row {
        case: "a redis cache cluster on a port of the client's choosing",
        cluster: "engine-port-own-port",
        group: None,
        engine: "redis",
        wire: Wire::Resp,
        port: Some(6390),
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
    Row {
        case: "a valkey cache cluster in no VPC of the account",
        cluster: "engine-port-valkey",
        group: None,
        engine: "valkey",
        wire: Wire::Resp,
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: false,
    },
    Row {
        case: "a member of a replication group in the account's VPC",
        cluster: "engine-port-group-001",
        group: Some("engine-port-group"),
        engine: "redis",
        wire: Wire::Resp,
        port: Some(6391),
        extra: &[("NumCacheClusters", "2"), ("TransitEncryptionEnabled", "false")],
        placed: true,
    },
    Row {
        case: "a node of a memcached cluster in the account's VPC, on its own default port",
        cluster: "engine-port-memcached",
        group: None,
        engine: "memcached",
        wire: Wire::Memcached,
        port: None,
        extra: &[("NumCacheNodes", "2")],
        placed: true,
    },
    Row {
        case: "a node of a memcached cluster on a port of the client's choosing",
        cluster: "engine-port-memcached-own",
        group: None,
        engine: "memcached",
        wire: Wire::Memcached,
        port: Some(11222),
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
];

/// The port the cache of `row` accepts its clients' connections on: the `Port` the create named, or
/// the engine's own default where it named none — which is the figure every endpoint of that cache
/// publishes and the figure a client's inbound rule on the security group guarding it names.
///
/// The defaults come from the service's own reading of the engines' client ports
/// (`state::default_port`: 6379 for Valkey / Redis OSS, 11211 for Memcached).
fn engine_port(row: &Row) -> i32 {
    row.port.unwrap_or_else(|| state::default_port(row.engine))
}

/// Create the cache subnet group the placed rows sit in and the security group guarding them, with
/// one inbound rule per port the engines of this suite accept connections on, and answer that
/// group's id.
async fn placement(emulator: &Emulator, named: &str) -> String {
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
    let security_group = emulator.security_group_named(named).await;
    let mut ports: Vec<i32> = ROWS.iter().map(engine_port).collect();
    ports.sort_unstable();
    ports.dedup();
    for port in ports {
        emulator
            .authorize_tcp_ingress_from_anywhere(&security_group, port)
            .await;
    }
    security_group
}

/// Stand the cache of `row` up and poll it until the cluster whose endpoint is read reports itself
/// `available` with its node detail — the moment a client takes its endpoints.
async fn available_cache(emulator: &Emulator, row: &Row, security_group: &str) -> Reply {
    let mut pairs = match row.group {
        Some(group) => params(&[
            ("ReplicationGroupId", group),
            ("ReplicationGroupDescription", "a cache of this suite"),
            ("CacheNodeType", TEST_NODE_TYPE),
            ("Engine", row.engine),
        ]),
        None => params(&[
            ("CacheClusterId", row.cluster),
            ("CacheNodeType", TEST_NODE_TYPE),
            ("Engine", row.engine),
        ]),
    };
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
    let operation = match row.group {
        Some(_) => "CreateReplicationGroup",
        None => "CreateCacheCluster",
    };
    let created = emulator.call(operation, &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: {operation} must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    // The create reports the transient status, and the clock owes the cache the settled one; a
    // suite drives that clock rather than waiting for it to pass.
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_until(
        emulator,
        REGION,
        row.case,
        "the cluster reaching available with its nodes",
        "DescribeCacheClusters",
        &params(&[
            ("CacheClusterId", row.cluster),
            ("ShowCacheNodeInfo", "true"),
        ]),
        |reply| {
            reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE)
                && reply.text("CacheNodes/CacheNode/Endpoint/Address").is_some()
        },
    )
    .await
}

/// Assert every `Port` the projection `reply` carries is `expected`, and that it carried any at
/// all: one cache answers on ONE port, so every endpoint of it reports that one figure.
///
/// `where_from` names the operation that answered, so a projection that published another port is
/// named by the failure.
fn assert_every_port_is(case: &str, where_from: &str, reply: &Reply, expected: i32) {
    let ports = reply.all("Port");
    assert!(
        !ports.is_empty(),
        "case {case:?} ({where_from}): the answer must publish the cache's endpoints, got {}",
        reply.body
    );
    for port in &ports {
        assert_eq!(
            port.parse::<i32>().ok(),
            Some(expected),
            "case {case:?} ({where_from}): every endpoint must carry the port the cache's engine \
             accepts connections on, {expected}, got {ports:?}"
        );
    }
}

/// Speak `wire` on `session` and assert the cache's own engine answers there.
async fn assert_engine_answers(case: &str, what: &str, wire: Wire, session: &mut Session) {
    match wire {
        Wire::Resp => {
            let answered = command(case, session, &["PING"]).await;
            assert_eq!(
                answered,
                Resp::Status("PONG".to_string()),
                "case {case:?}: {what} must answer PING with PONG, got {answered:?}"
            );
        }
        Wire::Memcached => {
            session
                .write_all(b"version\r\n")
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: {what} must take a command, got {error}")
                });
            let mut read = [0_u8; 128];
            let taken = session
                .read(&mut read)
                .await
                .unwrap_or_else(|error| panic!("case {case:?}: {what} must answer, got {error}"));
            let answered = String::from_utf8_lossy(&read[..taken]).to_string();
            assert!(
                answered.starts_with("VERSION "),
                "case {case:?}: {what} must answer version with its engine's release, got \
                 {answered:?}"
            );
        }
    }
}

/// The configuration endpoint `described` publishes for the cluster of `row`: `(address, port)`.
fn configuration_endpoint(row: &Row, described: &Reply) -> (String, String) {
    let endpoint = ["Address", "Port"].map(|member| {
        described
            .text(&format!("ConfigurationEndpoint/{member}"))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: {} must publish a configuration endpoint {member}, got {}",
                    row.case, row.cluster, described.body
                )
            })
            .to_string()
    });
    let [address, port] = endpoint;
    (address, port)
}

#[tokio::test]
async fn every_published_cache_endpoint_carries_the_port_the_cache_was_configured_on() {
    let emulator = Emulator::new();
    let security_group = placement(&emulator, "engine-port-cache").await;
    // Every pair this suite's caches published, so no two endpoints of the account are reached at
    // one pair while all of them carry their own cache's one port.
    let mut endpoints: BTreeMap<String, String> = BTreeMap::new();

    for row in ROWS {
        let expected = engine_port(row);
        let described = available_cache(&emulator, row, &security_group).await;
        assert_every_port_is(row.case, "the cluster's own read", &described, expected);

        // The NODE endpoint, dialled exactly as the control plane published it.
        let (address, port) = node_endpoint(&emulator, row.case, row.cluster).await;
        let what = format!("the node endpoint of {}", row.cluster);
        let mut session = open_in_vpc(&emulator, row.case, &address, &port).await;
        assert_engine_answers(row.case, &what, row.wire, &mut session).await;
        let owner = endpoints.insert(format!("{address}:{port}"), what.clone());
        assert!(
            owner.is_none(),
            "case {:?}: {what} is {address}:{port}, which {owner:?} already publishes",
            row.case
        );

        // And the CONFIGURATION endpoint of the same cluster, which carries the same port.
        let (configuration_address, configuration_port) = configuration_endpoint(row, &described);
        assert_eq!(
            configuration_port, port,
            "case {:?}: the configuration endpoint and the node endpoint of {} must carry one \
             port, got {configuration_port} and {port}",
            row.case, row.cluster
        );
        let what = format!("the configuration endpoint of {}", row.cluster);
        let mut session = open_in_vpc(
            &emulator,
            row.case,
            &configuration_address,
            &configuration_port,
        )
        .await;
        assert_engine_answers(row.case, &what, row.wire, &mut session).await;

        // The GROUP's own endpoints, for a member of one: its shard's primary and reader
        // endpoints and every member's read endpoint carry that same port.
        if let Some(group) = row.group {
            let read = emulator
                .call(
                    "DescribeReplicationGroups",
                    &params(&[("ReplicationGroupId", group)]),
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {:?}: {group} must be a group of this account, got {} {}",
                row.case, read.status, read.body
            );
            assert_every_port_is(row.case, "the group's own read", &read, expected);
        }

        // And the read-back a MUTATION echoes: the cluster the delete answers with is the cluster
        // as it stood when the deletion began, so its endpoints carry that same one port. A
        // member of a replication group is deleted with its group, so the row that holds one
        // leaves the delete to that group's own suite.
        if row.group.is_none() {
            let deleted = emulator
                .call(
                    "DeleteCacheCluster",
                    &params(&[("CacheClusterId", row.cluster)]),
                )
                .await;
            assert_eq!(
                deleted.status, 200,
                "case {:?}: DeleteCacheCluster must answer 200, got {} {}",
                row.case, deleted.status, deleted.body
            );
            assert_every_port_is(row.case, "DeleteCacheCluster", &deleted, expected);
        }
    }
}

/// The row the per-boot test stands up: a cache cluster on a port of the client's choosing, which
/// is the value a client that captured the endpoint on one run compares against the next.
const ACROSS_BOOTS: &Row = &Row {
    case: "a cache cluster on a port of the client's choosing",
    cluster: "engine-port-per-boot",
    group: None,
    engine: "redis",
    wire: Wire::Resp,
    port: Some(6392),
    extra: &[("NumCacheNodes", "1")],
    placed: true,
};

/// RULE, the other half: the port a cache publishes is the port it was CONFIGURED on, so two boots
/// of the emulator publish the same one. Each boot binds its own listeners, on ports the core
/// assigns per boot — the difference between one run and the next — and neither of those ports
/// reaches the published endpoint of either boot.
#[tokio::test]
async fn every_boot_publishes_the_port_the_cache_was_configured_on() {
    let expected = engine_port(ACROSS_BOOTS);
    // Each boot builds its own engine, so each binds its own sockets.
    for boot in ["the first boot", "the second boot"] {
        let emulator = Emulator::new();
        let security_group = placement(&emulator, "engine-port-per-boot-cache").await;
        // The rule a client writes so the clients of this cache may open a connection to it at
        // all: one naming the port its engine accepts connections on.
        emulator
            .authorize_tcp_ingress_from_anywhere(&security_group, expected)
            .await;
        let described = available_cache(&emulator, ACROSS_BOOTS, &security_group).await;
        assert_every_port_is(ACROSS_BOOTS.case, boot, &described, expected);

        // And the endpoint that boot published answers on the boot that published it, dialled
        // exactly as it was handed over.
        let (address, port) = node_endpoint(&emulator, ACROSS_BOOTS.case, ACROSS_BOOTS.cluster).await;
        assert_eq!(
            port.parse::<i32>().ok(),
            Some(expected),
            "case {:?} ({boot}): the node endpoint must carry {expected}, got {port}",
            ACROSS_BOOTS.case
        );
        let what = format!("{boot}, the node endpoint of {}", ACROSS_BOOTS.cluster);
        let mut session = open_in_vpc(&emulator, ACROSS_BOOTS.case, &address, &port).await;
        assert_engine_answers(ACROSS_BOOTS.case, &what, ACROSS_BOOTS.wire, &mut session).await;
    }
}
