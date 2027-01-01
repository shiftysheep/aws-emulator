// SPDX-License-Identifier: CC0-1.0

//! WHAT an ORDINARY SOCKET of this machine reaches of a cache, now that the pair the control plane
//! publishes is the cache's own configured endpoint.
//!
//! RULE: `Endpoint$Port` is "the port number that the cache engine is listening on" and the port a
//! cache answers on is the cache's own configuration — the `Port` the create named, or the engine's
//! default — so that is what every endpoint of it publishes
//! ([`crate::published_cache_endpoint_carries_its_engines_port`] is the suite that pins it). No
//! socket of this process is bound on a port a request named (`vendor/server/src/listeners.rs`
//! takes neither an address nor a port), so an ElastiCache endpoint is reached the way it is on
//! AWS: from INSIDE the cache's VPC, through the register of the planes this emulator serves, where
//! the published pair, the names that VPC resolves for the endpoint and the address the node's
//! interface holds there are all recorded as addresses that cache's own plane answers at.
//!
//! What an ordinary socket of this machine reaches is the LISTENER the core opened for the cache,
//! which this emulator records in that same register beside the published pair — so the cache has
//! an address of this machine's own that answers its wire, and the published endpoint and the
//! listener lead to the ONE engine over the ONE keyspace. That is this suite's subject: for each
//! row it reads the published endpoint, finds the pair the core assigned the cache's listener, and
//! dials THAT over a plain socket of this machine, where the cache's own RESP server answers.
//!
//! The rows span what the rule generalises over: which ENGINE the cluster runs (both spellings of
//! the engine this emulator serves a RESP wire for) and whether the create named a `Port` of the
//! client's own choosing or took the engine's default. Each row stands up an emulator of its own,
//! so the register holds that one cache's addresses.
//!
//! The control plane is driven through the production router, the clock is driven rather than
//! waited on, and nothing reaches into the service's state.

use std::time::Duration;

use service_common::dialable_data_planes::DialablePlanes;
use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, node_endpoint, open, Resp};
use crate::harness::{
    every_pending_change_due_in, params, poll_until, Emulator, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group this suite's clusters sit in, which puts them in the account's VPC.
const SUBNET_GROUP: &str = "ordinary-socket-subnets";

/// One row: the cluster to stand up and the port its engine accepts connections on.
struct Row {
    case: &'static str,
    cluster: &'static str,
    engine: &'static str,
    /// The `Port` the create names, or `None` for a create that names none and takes the engine's
    /// own default.
    port: Option<i32>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a redis cache cluster on the engine's own port",
        cluster: "ordinary-socket-redis",
        engine: "redis",
        port: None,
    },
    Row {
        case: "a valkey cache cluster on a port of the client's choosing",
        cluster: "ordinary-socket-valkey",
        engine: "valkey",
        port: Some(6390),
    },
];

/// The port the cluster of `row` accepts its clients' connections on: the `Port` the create named,
/// or the engine's own default where it named none (`state::default_port`).
fn engine_port(row: &Row) -> i32 {
    row.port.unwrap_or_else(|| state::default_port(row.engine))
}

/// Stand the cluster of `row` up in the account's VPC, guarded by a security group admitting its
/// engine's port, and answer the node endpoint it publishes once the clock has carried it to
/// `available`: `(address, port)`.
async fn served_cluster(emulator: &Emulator, row: &Row) -> (String, String) {
    let subnets = account_subnet_ids(emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets this suite's cluster sits in",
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
    emulator
        .authorize_tcp_ingress_from_anywhere(&security_group, engine_port(row))
        .await;
    let mut pairs = params(&[
        ("CacheClusterId", row.cluster),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", row.engine),
        ("NumCacheNodes", "1"),
        ("CacheSubnetGroupName", SUBNET_GROUP),
        ("SecurityGroupIds.SecurityGroupId.1", &security_group),
    ]);
    if let Some(port) = row.port {
        pairs.extend(params(&[("Port", &port.to_string())]));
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
        "the cluster reaching available with its node",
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
    .await;
    node_endpoint(emulator, row.case, row.cluster).await
}

/// The port the core assigned the LISTENER serving the cache, read out of the register of the
/// planes this emulator serves: the authority on this machine's loopback interface whose port is
/// not the one the control plane published, which is the socket's own.
fn listener_port(emulator: &Emulator, case: &str, published_port: &str) -> u16 {
    let published: u16 = published_port
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: {published_port} is a port"));
    let planes = DialablePlanes::of(&**emulator.engine())
        .expect("the engine vends the register of served data planes");
    let mut ports: Vec<u16> = planes
        .authorities_on_interface("127.0.0.1")
        .iter()
        .filter_map(|authority| {
            ::service_common::data_plane_addressing::addressed_port(Some(authority))
        })
        .filter_map(|port| u16::try_from(port).ok())
        .filter(|port| *port != published)
        .collect();
    ports.sort_unstable();
    ports.dedup();
    assert_eq!(
        ports.len(),
        1,
        "case {case:?}: the cache must be served by one listener of the core's beside the pair it \
         published, got {ports:?}"
    );
    ports[0]
}

#[tokio::test]
async fn the_listener_serving_a_cache_answers_an_ordinary_socket_of_this_machine() {
    for row in ROWS {
        // An emulator of its own per row, so the register holds this one cache's addresses.
        let emulator = Emulator::new();
        let (address, port) = served_cluster(&emulator, row).await;
        assert_eq!(
            port.parse::<i32>().ok(),
            Some(engine_port(row)),
            "case {:?}: the published endpoint must carry the port the cache's engine accepts \
             connections on, got {port}",
            row.case
        );

        // The published pair is one this emulator answers this cache at, which is what a client
        // inside the cache's VPC dials.
        let authority = ::service_common::data_plane_addressing::host_port_authority(
            &address,
            port.parse::<u16>()
                .unwrap_or_else(|_| panic!("case {:?}: {port} is a port", row.case)),
        );
        let planes = DialablePlanes::of(&**emulator.engine())
            .expect("the engine vends the register of served data planes");
        assert_eq!(
            planes.served_by(&authority).as_deref(),
            Some("elasticache"),
            "case {:?}: the published endpoint {authority} must be open as an address this \
             service serves a cache at",
            row.case
        );

        // And the listener the core opened for that cache answers an ordinary socket of this
        // machine, where the cache's own engine is what speaks.
        let listener = listener_port(&emulator, row.case, &port).to_string();
        let mut session = open(row.case, "127.0.0.1", &listener).await;
        let answered = command(row.case, &mut session, &["PING"]).await;
        assert_eq!(
            answered,
            Resp::Status("PONG".to_string()),
            "case {:?}: the listener serving {} at 127.0.0.1:{listener} must answer PING with \
             PONG, got {answered:?}",
            row.case,
            row.cluster
        );
    }
}
