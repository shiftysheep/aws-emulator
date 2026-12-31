// SPDX-License-Identifier: CC0-1.0

//! That the pair every ElastiCache endpoint publishes is one an ORDINARY SOCKET of this machine
//! reaches, at the host and the port it was handed over as, with nothing resolving, rewriting or
//! re-spelling it on the way.
//!
//! RULE: an endpoint a service publishes for a resource's data plane is a pair a connection to that
//! resource is ACCEPTED at, dialled exactly as published (`Endpoint`, "represents the information
//! required for client programs to connect to a cache node"; `Endpoint$Port`, "the port number that
//! the cache engine is listening on"). This emulator serves a cache on a socket the core opened for
//! it, and the core owns the bind interface and the port (`vendor/server/src/listeners.rs` takes
//! neither an address nor a port), so what every endpoint of a cache this emulator serves carries
//! is the pair THAT SOCKET answers at. The `Port` a create configured stays on the record — it is
//! the figure the security-group rules guarding the cache are read against — and is not published,
//! because no socket of this process is bound on it and a client dialling exactly what it was told
//! would be refused there.
//!
//! The rows span what the rule generalises over: WHICH kind of cache published the endpoint (a
//! cache cluster's node endpoint and its configuration endpoint, a replication group member's node
//! endpoint, a Memcached node), which ENGINE it runs and therefore which WIRE answers (RESP, the
//! Memcached text protocol), whether the create NAMED a `Port` of the client's own choosing or took
//! the engine's default, and whether the cache was PLACED in a VPC of the account or in no VPC at
//! all.
//!
//! The sibling suites dial the same published pairs through the register of the planes this
//! emulator serves, the way code it runs inside the cache's VPC does
//! ([`crate::published_cache_endpoint_is_a_pair_a_client_dials`],
//! [`crate::published_cache_endpoint_carries_the_configured_port`]); this one is the other half,
//! an ordinary client of this machine, because a published endpoint has to be reachable as it was
//! published and not only through a register.
//!
//! What that client holds the published pair to, exactly: the dial goes through this crate's own
//! loopback client ([`crate::cache_data_plane::open`]), which asserts that the published HOST names
//! the interface the core binds its listeners on and then connects to that interface at the
//! published PORT. So the port is dialled and the host is validated: under a bind that took every
//! local address of the interface, where a node is published at an address of its own in the
//! loopback block, it is the block that is dialled rather than that one address of it.
//!
//! The control plane is driven through the production router, the clock is driven rather than waited
//! on, and nothing reaches into the service's state.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, node_endpoint, open, Resp, Session};
use crate::harness::{
    every_pending_change_due_in, params, poll_until, Emulator, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed rows of this suite sit in.
const SUBNET_GROUP: &str = "ordinary-socket-subnets";

/// Which WIRE a row's cache answers, which is what the dial speaks there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wire {
    /// Valkey / Redis OSS, which answers `PING` with `+PONG`.
    Resp,
    /// The Memcached text protocol, which answers `version` with a `VERSION <release>` line.
    Memcached,
}

/// One row: the cache to stand up, and which of its endpoints is dialled.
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
    /// The `Port` the create names — the port the cache's ENGINE accepts connections on, which the
    /// security-group rules guarding it are read against — or `None` for a create that names none.
    port: Option<i32>,
    /// What the create sends beside the identity, the node type, the engine and the placement.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cache is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a redis cache cluster in the account's VPC on the engine's own port",
        cluster: "ordinary-socket-redis",
        group: None,
        engine: "redis",
        wire: Wire::Resp,
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
    Row {
        case: "a redis cache cluster on a port of the client's choosing",
        cluster: "ordinary-socket-own-port",
        group: None,
        engine: "redis",
        wire: Wire::Resp,
        port: Some(6390),
        extra: &[("NumCacheNodes", "1")],
        placed: true,
    },
    Row {
        case: "a valkey cache cluster in no VPC of the account",
        cluster: "ordinary-socket-valkey",
        group: None,
        engine: "valkey",
        wire: Wire::Resp,
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: false,
    },
    Row {
        case: "a member of a replication group in the account's VPC",
        cluster: "ordinary-socket-group-001",
        group: Some("ordinary-socket-group"),
        engine: "redis",
        wire: Wire::Resp,
        port: Some(6391),
        extra: &[("NumCacheClusters", "2"), ("TransitEncryptionEnabled", "false")],
        placed: true,
    },
    Row {
        case: "a node of a memcached cluster in the account's VPC",
        cluster: "ordinary-socket-memcached",
        group: None,
        engine: "memcached",
        wire: Wire::Memcached,
        port: Some(11222),
        extra: &[("NumCacheNodes", "2")],
        placed: true,
    },
];

/// The port the cache of `row` accepts its clients' connections on: the `Port` the create named, or
/// the engine's own default where it named none — the figure a client's inbound rule on the
/// security group guarding the cache names, which is what those rules are read against.
fn engine_port(row: &Row) -> i32 {
    row.port.unwrap_or_else(|| {
        ::service_com_amazonaws_elasticache_amazonelasticachev9::state::default_port(row.engine)
    })
}

/// Create the cache subnet group the placed rows sit in and the security group guarding them, with
/// one inbound rule per port the engines of this suite accept connections on, and answer that
/// group's id.
async fn placement(emulator: &Emulator) -> String {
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
    let security_group = emulator.security_group_named("ordinary-socket-cache").await;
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

/// Stand the cache of `row` up and poll it until the cluster whose endpoint is dialled reports
/// itself `available` with its node detail.
async fn available_cache(emulator: &Emulator, row: &Row, security_group: &str) {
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
            reply.text("CacheCluster/CacheClusterStatus") == Some("available")
                && reply.text("CacheNodes/CacheNode/Endpoint/Address").is_some()
        },
    )
    .await;
}

/// Open a connection to `address`:`port` over an ORDINARY SOCKET of this machine, at the pair the
/// control plane published.
///
/// Through the one client this crate has for that ([`crate::cache_data_plane::open`]), which asserts
/// first that the published host names the interface the core binds its listeners on — so a pair
/// published on a host this machine does not answer fails there rather than being quietly dialled
/// somewhere else — and then dials that interface at the published port.
async fn dial(case: &str, what: &str, address: &str, port: &str) -> Session {
    open(&format!("{case:?}: {what}"), address, port).await
}

/// Speak `wire` on `session` and assert the cache's own engine answers.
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

#[tokio::test]
async fn every_published_cache_endpoint_answers_an_ordinary_socket_of_this_machine() {
    let emulator = Emulator::new();
    let security_group = placement(&emulator).await;

    for row in ROWS {
        available_cache(&emulator, row, &security_group).await;

        // The NODE endpoint, dialled exactly as the control plane published it.
        let (address, port) = node_endpoint(&emulator, row.case, row.cluster).await;
        let what = format!("the node endpoint of {}", row.cluster);
        let mut session = dial(row.case, &what, &address, &port).await;
        assert_engine_answers(row.case, &what, row.wire, &mut session).await;

        // And the CONFIGURATION endpoint of the same cluster, which is published the same way.
        let described = emulator
            .call(
                "DescribeCacheClusters",
                &params(&[
                    ("CacheClusterId", row.cluster),
                    ("ShowCacheNodeInfo", "true"),
                ]),
            )
            .await;
        let configuration = ["Address", "Port"].map(|member| {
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
        let [configuration_address, configuration_port] = configuration;
        let what = format!("the configuration endpoint of {}", row.cluster);
        let mut session = dial(
            row.case,
            &what,
            &configuration_address,
            &configuration_port,
        )
        .await;
        assert_engine_answers(row.case, &what, row.wire, &mut session).await;
    }
}
