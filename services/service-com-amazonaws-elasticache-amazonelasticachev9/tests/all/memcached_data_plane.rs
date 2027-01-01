// SPDX-License-Identifier: CC0-1.0

//! The DATA PLANE of a Memcached cache cluster: that the endpoints the control plane publishes
//! for it are addresses this emulator answers at, and that a Memcached client dialling one of
//! them is served that node's own items.
//!
//! RULE: an endpoint a service publishes is an address a client DIALS — `Endpoint` is "the
//! information required for client programs to connect to a cache node", and
//! `CacheCluster$ConfigurationEndpoint` is "a Memcached cluster endpoint which can be used by an
//! application to connect to any node in the cluster" — so every endpoint of a cache cluster is
//! published at an address this emulator accepts connections at, and what answers there speaks
//! the wire that cluster's clients speak: the Memcached text protocol, auto-discovery included.
//!
//! The tables below span what the rule generalises over: WHICH endpoint of the cluster is dialled
//! (the configuration endpoint and each node's own), how many nodes the cluster holds, whether the
//! cluster was placed in a VPC of the account, and WHICH command the session sends — storage
//! commands and their conditions, retrieval, deletion, arithmetic, expiry, the version banner and
//! the auto-discovery answer. The recorded case (a two-node cluster in a cache subnet group, read
//! back through `DescribeCacheClusters`) is one row of it.
//!
//! Every assertion goes over a connection opened to the exact address the control plane published,
//! through the register of the data planes this emulator serves — the vantage point a cache
//! endpoint is reachable from, as on AWS. Nothing sleeps for a span: a cluster is waited for by
//! LOOKING AGAIN at its status, and a reply is waited for by READING AGAIN until the protocol's own
//! terminator has arrived.

use std::collections::BTreeSet;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{open_in_vpc, Session};
use crate::harness::{is_own_host, params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE};

/// The cache subnet group the placed clusters of this suite sit in.
const SUBNET_GROUP: &str = "memcached-plane-subnets";

/// The engine whose clients speak the Memcached text protocol.
const MEMCACHED: &str = "memcached";

/// How long one reply may take to arrive before this suite calls the endpoint unanswered.
///
/// Generous on purpose: the reply is waited for by reading again until the protocol's own
/// terminator has arrived, and this only bounds a session that is never answered at all, so no
/// outcome of this suite depends on how fast the host runs.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// One row: the cluster to stand up.
struct Row {
    case: &'static str,
    id: &'static str,
    nodes: usize,
    /// Whether it is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a two-node cluster in the account's VPC",
        id: "memcached-plane-two",
        nodes: 2,
        placed: true,
    },
    Row {
        case: "a single-node cluster in the account's VPC",
        id: "memcached-plane-one",
        nodes: 1,
        placed: true,
    },
    Row {
        case: "a three-node cluster in no VPC of the account",
        id: "memcached-plane-three",
        nodes: 3,
        placed: false,
    },
];

/// Stand up the cache subnet group the placed clusters of this suite sit in.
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

/// Create the cluster of `row` and read it back, with its node detail, once it is available.
async fn available_cluster(emulator: &Emulator, row: &Row) -> Reply {
    let nodes = row.nodes.to_string();
    let mut pairs = params(&[
        ("CacheClusterId", row.id),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", MEMCACHED),
        ("NumCacheNodes", &nodes),
    ]);
    if row.placed {
        pairs.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let created = emulator.call("CreateCacheCluster", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateCacheCluster must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    poll_until(
        emulator,
        REGION,
        row.case,
        &format!("the cache cluster {} settling at available", row.id),
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", row.id), ("ShowCacheNodeInfo", "true")]),
        |reply| reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE),
    )
    .await
}

/// The endpoints the cluster `described` publishes: its configuration endpoint first, then one per
/// node, each as `(what, address, port)`.
fn published_endpoints(case: &str, described: &Reply) -> Vec<(String, String, String)> {
    let address = described
        .text("CacheCluster/ConfigurationEndpoint/Address")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the cluster must publish a configuration endpoint, got {}",
                described.body
            )
        });
    let port = described
        .text("CacheCluster/ConfigurationEndpoint/Port")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the configuration endpoint must carry a port, got {}",
                described.body
            )
        });
    let mut endpoints = vec![(
        "the configuration endpoint".to_string(),
        address.to_string(),
        port.to_string(),
    )];
    let ids = described.all("CacheNode/CacheNodeId");
    let addresses = described.all("CacheNode/Endpoint/Address");
    let ports = described.all("CacheNode/Endpoint/Port");
    assert_eq!(
        (ids.len(), addresses.len(), ports.len()),
        (ids.len(), ids.len(), ids.len()),
        "case {case:?}: every node must publish an endpoint, got {ids:?} / {addresses:?} / \
         {ports:?}"
    );
    for index in 0..ids.len() {
        endpoints.push((
            format!("node {}", ids[index]),
            addresses[index].to_string(),
            ports[index].to_string(),
        ));
    }
    endpoints
}

/// The replies this protocol ends with: a session knows a reply is whole once its last line is one
/// of these.
const TERMINATORS: &[&str] = &[
    "END",
    "STORED",
    "NOT_STORED",
    "EXISTS",
    "NOT_FOUND",
    "DELETED",
    "TOUCHED",
    "OK",
    "ERROR",
];

/// Whether `reply` is a whole reply of this protocol: it ends at a line terminator, and its last
/// line is one the protocol ends a reply with.
fn whole(reply: &str) -> bool {
    if !reply.ends_with("\r\n") {
        return false;
    }
    let last = reply
        .trim_end_matches("\r\n")
        .rsplit("\r\n")
        .next()
        .unwrap_or_default();
    TERMINATORS.contains(&last)
        || last.starts_with("VERSION ")
        || last.starts_with("CLIENT_ERROR ")
        || last.starts_with("SERVER_ERROR ")
        || (!last.is_empty() && last.chars().all(|byte| byte.is_ascii_digit()))
}

/// Send `request` on `session` and read until the protocol's own terminator has arrived.
///
/// `pub(crate)` because the suite that drives the ADDRESS a memcached node's published name
/// resolves to inside its VPC ([`crate::in_vpc_resolved_node_addresses`]) speaks the same wire,
/// and a second copy of this read would be a second thing to keep correct.
pub(crate) async fn talk(case: &str, what: &str, session: &mut Session, request: &str) -> String {
    session
        .write_all(request.as_bytes())
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {what} must take {request:?}, got {error}"));
    session
        .flush()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {what} must take {request:?}, got {error}"));
    let mut reply = String::new();
    let mut chunk = vec![0u8; 8 * 1024];
    while !whole(&reply) {
        let read = ::tokio::time::timeout(ANSWERED_WITHIN, session.read(&mut chunk))
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "case {case:?}: {what} must answer {request:?}, got {reply:?} and then nothing"
                )
            })
            .unwrap_or_else(|error| {
                panic!("case {case:?}: {what} must answer {request:?}, got {error}")
            });
        assert!(
            read > 0,
            "case {case:?}: {what} closed the session on {request:?}, having answered {reply:?}"
        );
        reply.push_str(&String::from_utf8_lossy(&chunk[..read]));
    }
    reply
}

#[tokio::test]
async fn every_published_endpoint_of_a_memcached_cluster_serves_its_own_items() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    // Every endpoint any cluster of the account published, so no two of them share one: an
    // endpoint is an address of its own, and one address wearing every endpoint's name is one
    // backend.
    let mut across: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let described = available_cluster(&emulator, row).await;
        let endpoints = published_endpoints(row.case, &described);
        assert_eq!(
            endpoints.len(),
            row.nodes + 1,
            "case {:?}: a cluster of {} node(s) publishes that many endpoints and its \
             configuration endpoint, got {endpoints:?}",
            row.case,
            row.nodes
        );
        for (what, address, port) in &endpoints {
            assert!(
                is_own_host(address),
                "case {:?}: {what} must be published at a host this emulator answers at, \
                 got {address:?}",
                row.case
            );
            assert!(
                port.parse::<u16>().is_ok_and(|port| port > 0),
                "case {:?}: {what} must carry the port the cluster's engine accepts connections \
                 on, got {port:?}",
                row.case
            );
            assert!(
                across.insert(format!("{address}:{port}")),
                "case {:?}: {what} is published at {address}:{port}, which another endpoint of \
                 the account already publishes",
                row.case
            );
        }

        // Every published endpoint ANSWERS, dialled exactly as it was published, and what
        // answers is this cluster's engine: its own version banner.
        let engine_version = described
            .text("CacheCluster/EngineVersion")
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the cluster must report its engine version, got {}",
                    row.case, described.body
                )
            })
            .to_string();
        for (what, address, port) in &endpoints {
            let mut session = open_in_vpc(&emulator, row.case, address, port).await;
            let answered = talk(row.case, what, &mut session, "version\r\n").await;
            assert_eq!(
                answered,
                format!("VERSION {engine_version}\r\n"),
                "case {:?}: {what} must be served by this cluster's own engine",
                row.case
            );
        }

        // A node holds its OWN items: a key stored on one node is not held by another, because
        // the nodes of a Memcached cluster replicate nothing.
        let nodes: Vec<(String, String, String)> = endpoints[1..].to_vec();
        let (first_what, first_address, first_port) = &nodes[0];
        let mut first = open_in_vpc(&emulator, row.case, first_address, first_port).await;
        let stored = talk(
            row.case,
            first_what,
            &mut first,
            "set only-here 0 0 5\r\nhello\r\n",
        )
        .await;
        assert_eq!(
            stored, "STORED\r\n",
            "case {:?}: {first_what} must store the item",
            row.case
        );
        let read = talk(row.case, first_what, &mut first, "get only-here\r\n").await;
        assert_eq!(
            read, "VALUE only-here 0 5\r\nhello\r\nEND\r\n",
            "case {:?}: {first_what} must answer the item it stored",
            row.case
        );
        for (what, address, port) in &nodes[1..] {
            let mut session = open_in_vpc(&emulator, row.case, address, port).await;
            let answered = talk(row.case, what, &mut session, "get only-here\r\n").await;
            assert_eq!(
                answered, "END\r\n",
                "case {:?}: {what} holds its own items, so a key stored on {first_what} is not \
                 held here",
                row.case
            );
        }

        // The auto-discovery answer an ElastiCache client dials the configuration endpoint for:
        // the version of the node list, and every node of the cluster as `<host>|<ip>|<port>` —
        // the host that node answers at (the name its VPC resolves for it, where the cluster was
        // placed in one), the address that node holds inside the cluster's VPC, and the port its
        // engine accepts connections on.
        let (configuration_what, configuration_address, configuration_port) = &endpoints[0];
        let mut session = open_in_vpc(
            &emulator,
            row.case,
            configuration_address,
            configuration_port,
        )
        .await;
        let answered = talk(
            row.case,
            configuration_what,
            &mut session,
            "config get cluster\r\n",
        )
        .await;
        for (what, address, port) in &nodes {
            // A cluster placed in a VPC of the account lists each node under the NAME that VPC
            // resolves for it, composed by the service's own one reading of that name; a
            // cluster in no VPC of the account has no such name and lists the address the node
            // was published at.
            let node_id = what.rsplit(' ').next().unwrap_or_default().to_string();
            let expected_host = match row.placed {
                true => emulator.with_state(|store| {
                    let cluster = store.cache_clusters.get(row.id).unwrap_or_else(|| {
                        panic!("case {:?}: the cluster {} is stored", row.case, row.id)
                    });
                    state::vpc_cache_node_names::cluster_node_host(cluster, &node_id)
                }),
                false => address.clone(),
            };
            let listed = answered
                .split_whitespace()
                .find(|entry| {
                    let fields: Vec<&str> = entry.split('|').collect();
                    fields.first() == Some(&expected_host.as_str())
                        && fields.get(2) == Some(&port.as_str())
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the auto-discovery answer must list {what} under \
                         {expected_host} at the port it was published on ({port}), which is \
                         missing from {answered:?}",
                        row.case
                    )
                })
                .to_string();
            let fields: Vec<&str> = listed.split('|').collect();
            assert_eq!(
                fields.len(),
                3,
                "case {:?}: {what} must be listed as <host>|<ip>|<port>, got {listed:?}",
                row.case
            );
            // The ADDRESS beside the host is the one that node answers at inside the cluster's
            // VPC: a client that takes it out of the listing and opens a connection there is
            // served by this very node's engine.
            let ip: ::std::net::Ipv4Addr = fields[1].parse().unwrap_or_else(|_| {
                panic!(
                    "case {:?}: {what} must be listed beside the address it holds in the \
                     cluster's VPC, got {listed:?}",
                    row.case
                )
            });
            assert_eq!(
                ip.is_loopback(),
                !row.placed,
                "case {:?}: {what} is listed at the address it answers at — one of the account's \
                 network for a cluster placed in its VPC, and this emulator's own for a cluster \
                 in no VPC of it, got {listed:?}",
                row.case
            );
            let dialled = ip.to_string();
            let mut node = open_in_vpc(&emulator, row.case, &dialled, port).await;
            let banner = talk(row.case, what, &mut node, "version\r\n").await;
            assert_eq!(
                banner,
                format!("VERSION {engine_version}\r\n"),
                "case {:?}: {what}, dialled at the address it was listed at ({dialled}:{port}), \
                 must answer this cluster's engine version",
                row.case
            );
        }
        let header = answered
            .split_once("\r\n")
            .map(|(header, _)| header.to_string())
            .unwrap_or_default();
        let payload = answered
            .split_once("\r\n")
            .and_then(|(_, rest)| rest.strip_suffix("\r\nEND\r\n").map(str::to_string))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the auto-discovery answer must end at END, got {answered:?}",
                    row.case
                )
            });
        assert_eq!(
            header,
            format!("CONFIG cluster 0 {}", payload.len()),
            "case {:?}: the block must carry the byte count of the configuration it holds, got \
             {header:?} for {payload:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_commands_a_memcached_client_sends_read_the_items_they_wrote() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let row = Row {
        case: "the command surface of a Memcached node",
        id: "memcached-plane-commands",
        nodes: 1,
        placed: true,
    };
    let described = available_cluster(&emulator, &row).await;
    let endpoints = published_endpoints(row.case, &described);
    let (what, address, port) = &endpoints[1];
    let mut session = open_in_vpc(&emulator, row.case, address, port).await;

    // The axis: the command, and the reply the protocol states for it. Each row reads the items
    // the rows before it wrote.
    let rows: &[(&str, &str, &str)] = &[
        ("a key nothing stored", "get absent\r\n", "END\r\n"),
        ("set", "set a 7 0 3\r\nxyz\r\n", "STORED\r\n"),
        ("get it back", "get a\r\n", "VALUE a 7 3\r\nxyz\r\nEND\r\n"),
        (
            "add on a key that is taken",
            "add a 0 0 1\r\nz\r\n",
            "NOT_STORED\r\n",
        ),
        (
            "add on a key that is free",
            "add b 0 0 1\r\nz\r\n",
            "STORED\r\n",
        ),
        (
            "replace on a key that is free",
            "replace free 0 0 1\r\nz\r\n",
            "NOT_STORED\r\n",
        ),
        ("append", "append b 0 0 2\r\nzz\r\n", "STORED\r\n"),
        ("the appended item", "get b\r\n", "VALUE b 0 3\r\nzzz\r\nEND\r\n"),
        ("prepend", "prepend b 0 0 1\r\ny\r\n", "STORED\r\n"),
        (
            "the prepended item",
            "get b\r\n",
            "VALUE b 0 4\r\nyzzz\r\nEND\r\n",
        ),
        ("a counter", "set n 0 0 1\r\n7\r\n", "STORED\r\n"),
        ("incr", "incr n 2\r\n", "9\r\n"),
        ("decr", "decr n 4\r\n", "5\r\n"),
        ("decr below zero", "decr n 99\r\n", "0\r\n"),
        ("incr on a key that is free", "incr free 1\r\n", "NOT_FOUND\r\n"),
        (
            "incr on a value that is no number",
            "incr a 1\r\n",
            "CLIENT_ERROR cannot increment or decrement non-numeric value\r\n",
        ),
        ("touch", "touch a 100\r\n", "TOUCHED\r\n"),
        ("touch a key that is free", "touch free 100\r\n", "NOT_FOUND\r\n"),
        ("delete", "delete b\r\n", "DELETED\r\n"),
        ("delete it again", "delete b\r\n", "NOT_FOUND\r\n"),
        (
            "an item stored to expire at once",
            "set gone 0 -1 1\r\nz\r\n",
            "STORED\r\n",
        ),
        ("the expired item", "get gone\r\n", "END\r\n"),
        ("flush_all", "flush_all\r\n", "OK\r\n"),
        ("every item after the flush", "get a\r\n", "END\r\n"),
        ("a command this engine does not know", "frobnicate\r\n", "ERROR\r\n"),
        (
            "a configuration this node does not serve",
            "config get slabs\r\n",
            "ERROR\r\n",
        ),
    ];
    for (case, request, expected) in rows {
        let answered = talk(case, what, &mut session, request).await;
        assert_eq!(
            &answered, expected,
            "case {case:?}: {request:?} must be answered {expected:?}, got {answered:?}"
        );
    }

    // `gets` carries the item's `cas` identity, and a `cas` write is taken only while nobody has
    // written since it was read.
    let stored = talk(row.case, what, &mut session, "set c 0 0 1\r\nq\r\n").await;
    assert_eq!(
        stored, "STORED\r\n",
        "case {:?}: the item a cas write is read for must be stored",
        row.case
    );
    let read = talk(row.case, what, &mut session, "gets c\r\n").await;
    let identity = read
        .split_whitespace()
        .nth(4)
        .unwrap_or_default()
        .to_string();
    assert!(
        identity.chars().all(|byte| byte.is_ascii_digit()) && !identity.is_empty(),
        "case {:?}: gets must carry the item's cas identity, got {read:?}",
        row.case
    );
    let taken = talk(
        row.case,
        what,
        &mut session,
        &format!("cas c 0 0 1 {identity}\r\nr\r\n"),
    )
    .await;
    assert_eq!(
        taken, "STORED\r\n",
        "case {:?}: a cas write carrying the identity just read must be taken",
        row.case
    );
    let stale = talk(
        row.case,
        what,
        &mut session,
        &format!("cas c 0 0 1 {identity}\r\ns\r\n"),
    )
    .await;
    assert_eq!(
        stale, "EXISTS\r\n",
        "case {:?}: a cas write carrying a stale identity must be refused",
        row.case
    );
}

#[tokio::test]
async fn malformed_input_is_refused_and_leaves_the_node_serving() {
    // The protocol is read off a byte stream an untrusted client controls, so this drives the
    // shapes that framing goes wrong in: a key past the length the protocol allows, a data block
    // whose byte count the client miscounted, a line that is not text at all, and two commands
    // pipelined in one write. Each is refused with what the protocol states for it, and the node
    // keeps serving the next command — one bad input costs that command and nothing else.
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let row = Row {
        case: "malformed input on a Memcached node",
        id: "memcached-plane-malformed",
        nodes: 1,
        placed: true,
    };
    let described = available_cluster(&emulator, &row).await;
    let endpoints = published_endpoints(row.case, &described);
    let (what, address, port) = &endpoints[1];
    let mut session = open_in_vpc(&emulator, row.case, address, port).await;

    // The longest key the protocol allows, and one byte past it.
    let longest = "k".repeat(250);
    let too_long = "k".repeat(251);
    let rows: Vec<(String, String, String)> = vec![
        (
            "the longest key allowed".to_string(),
            format!("set {longest} 0 0 1\r\nz\r\n"),
            "STORED\r\n".to_string(),
        ),
        (
            "one byte past the longest key".to_string(),
            format!("set {too_long} 0 0 1\r\n"),
            "CLIENT_ERROR bad command line format\r\n".to_string(),
        ),
        (
            "a byte count the client miscounted".to_string(),
            "set miscounted 0 0 2\r\nabcd".to_string(),
            "CLIENT_ERROR bad data chunk\r\n".to_string(),
        ),
        (
            "a byte count that is no number".to_string(),
            "set nan 0 0 many\r\n".to_string(),
            "CLIENT_ERROR bad command line format\r\n".to_string(),
        ),
        (
            "a storage command missing its arguments".to_string(),
            "set short 0\r\n".to_string(),
            "CLIENT_ERROR bad command line format\r\n".to_string(),
        ),
        (
            "a retrieval naming no key".to_string(),
            "get\r\n".to_string(),
            "CLIENT_ERROR bad command line format\r\n".to_string(),
        ),
        (
            "a line that is not text at all".to_string(),
            "\u{80}\u{12}junk\r\n".to_string(),
            "ERROR\r\n".to_string(),
        ),
        (
            "a flush delay no clock can reach".to_string(),
            "flush_all 18446744073709551615\r\n".to_string(),
            "CLIENT_ERROR bad command line format\r\n".to_string(),
        ),
        (
            "an expiry at the top of its range".to_string(),
            "set faraway 0 9223372036854775807 1\r\nz\r\n".to_string(),
            "STORED\r\n".to_string(),
        ),
        (
            "the item that expiry named".to_string(),
            "get faraway\r\n".to_string(),
            "VALUE faraway 0 1\r\nz\r\nEND\r\n".to_string(),
        ),
        (
            "the node still serving afterwards".to_string(),
            format!("get {longest}\r\n"),
            format!("VALUE {longest} 0 1\r\nz\r\nEND\r\n"),
        ),
    ];
    for (case, request, expected) in &rows {
        let answered = talk(case, what, &mut session, request).await;
        assert_eq!(
            &answered, expected,
            "case {case:?}: {request:?} must be answered {expected:?}, got {answered:?}"
        );
    }

    // Two commands pipelined in ONE write are both answered, which is what makes the framing a
    // stream's rather than a datagram's.
    let pipelined = talk(row.case, what, &mut session, "version\r\nversion\r\n").await;
    let banners = pipelined.matches("VERSION ").count();
    assert_eq!(
        banners, 2,
        "case {:?}: two commands in one write must both be answered, got {pipelined:?}",
        row.case
    );

    // A data block larger than this node will buffer at all is refused and the session ends,
    // rather than this process holding a block no cache could store.
    let mut session = open_in_vpc(&emulator, row.case, address, port).await;
    let refused = talk(
        row.case,
        what,
        &mut session,
        "set enormous 0 0 99999999\r\n",
    )
    .await;
    assert_eq!(
        refused, "SERVER_ERROR object too large for cache\r\n",
        "case {:?}: an item past what the cache may hold must be refused",
        row.case
    );

    // And a RETRIEVAL asking for more than one reply may carry is refused rather than built: a
    // `get` names a list of keys and a key may repeat, so the answer's size is the product of
    // the two and is bounded by neither alone.
    let mut session = open_in_vpc(&emulator, row.case, address, port).await;
    let large = "x".repeat(1024 * 1024);
    let stored = talk(
        row.case,
        what,
        &mut session,
        &format!("set large 0 0 {}\r\n{large}\r\n", large.len()),
    )
    .await;
    assert_eq!(
        stored, "STORED\r\n",
        "case {:?}: the largest item this cache may hold must be stored",
        row.case
    );
    let repeated = vec!["large"; 16].join(" ");
    let amplified = talk(
        row.case,
        what,
        &mut session,
        &format!("get {repeated}\r\n"),
    )
    .await;
    assert_eq!(
        amplified, "SERVER_ERROR output line too long\r\n",
        "case {:?}: a retrieval asking for more than one reply may carry must be refused",
        row.case
    );
    let single = talk(row.case, what, &mut session, "get large\r\n").await;
    assert_eq!(
        single.len(),
        format!("VALUE large 0 {}\r\n", large.len()).len() + large.len() + "\r\nEND\r\n".len(),
        "case {:?}: the node still answers a retrieval it can carry, got {} bytes",
        row.case,
        single.len()
    );
}
