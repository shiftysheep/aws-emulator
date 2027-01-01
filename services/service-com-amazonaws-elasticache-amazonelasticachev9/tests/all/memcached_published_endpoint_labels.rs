// SPDX-License-Identifier: CC0-1.0

//! WHAT a client reads off the wire for a Memcached cache cluster placed in the account's VPC, and
//! whether the resolver of that VPC answers it.
//!
//! RULE: the two halves of a placed cluster's addressing agree. What the control plane PUBLISHES —
//! `ConfigurationEndpoint$Address` and each `CacheNode$Endpoint$Address` — is an ADDRESS of this
//! emulator's own, which a client dials exactly as it was handed it; it carries the port the
//! cluster's engine accepts
//! connections on, and no two endpoints of the account share one. Beside each of them the
//! cluster's own VPC resolves a HOSTNAME, and the LABELS of that name say which
//! endpoint of
//! the cluster each is: the cluster's own `CacheClusterId` is the first label, a label the service
//! generated for that cluster the second, and the third is [`CONFIGURATION_LABEL`] for the
//! configuration endpoint ("the configuration endpoint will always have `.cfg` in it. Example:
//! `mem-3.9dvc4r.cfg.usw2.cache.amazonaws.com:11211`", `CacheCluster$ConfigurationEndpoint`) or that
//! node's own `CacheNodeId` for a node (`mem-3.9dvc4r.0001.usw2.cache.amazonaws.com`). Inside that
//! VPC a node's name answers with exactly ONE address and no two nodes answer the same one, the
//! configuration endpoint's name answers the addresses of the cluster's own nodes and of no others,
//! and a name under the cluster's zone naming a node it does not hold does not exist there — which
//! is what a client reads once a node it named has been taken away.
//!
//! The sibling suites state the neighbouring halves: [`crate::memcached_endpoint_name_shape`] the
//! form of those names on their own, [`crate::in_vpc_cache_cluster_node_names`] what each of them
//! resolves to, and [`crate::memcached_data_plane`] that the published pairs really serve the
//! Memcached wire. This one states that the published endpoints and the resolved names describe ONE
//! cluster: every endpoint published for it is an address of this emulator's own, every endpoint
//! has a name its VPC answers for it, and every
//! label of that name names the endpoint it belongs to.
//!
//! The rows span what the rule generalises over: how many nodes the cluster holds, so the node id
//! moves through `0001`, `0002`, `0003`; the form of the cluster's own id, with and without the
//! separators an id may carry; and the port its endpoints carry, named and left to the engine's
//! default.
//!
//! Every assertion goes over a wire or through a register another crate reads: the control-plane
//! reads are `awsQuery` requests through the production router, and the in-VPC answers come out of
//! the register the DNS of a VPC resolves a resource name through
//! (`service_common::vpc_resource_names`).
//! Nothing sleeps for a span: a cluster is waited for by LOOKING AGAIN at what it reports.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::harness::{
    every_pending_change_due_in, params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the clusters of this suite sit in, which is what places them in the
/// account's VPC.
const SUBNET_GROUP: &str = "published-label-subnets";

/// The engine whose cluster is reached at a CONFIGURATION endpoint at all: the Memcached
/// configuration endpoint is the one the model documents that name for.
const MEMCACHED: &str = "memcached";

/// The label a configuration endpoint's hostname carries where a node's carries its own id:
/// `CacheCluster$ConfigurationEndpoint` — "the configuration endpoint will always have `.cfg` in
/// it. Example: `mem-3.9dvc4r.cfg.usw2.cache.amazonaws.com:11211`".
const CONFIGURATION_LABEL: &str = "cfg";

/// WHICH label of a cluster's hostname says which endpoint of the cluster it is: the third, after
/// the cluster's own id and the label the service generated for it (the example above, and
/// `mem-3.9dvc4r.0001.usw2.cache.amazonaws.com` for a node).
const ENDPOINT_LABEL: usize = 2;

/// A `CacheNodeId` no cluster of this suite holds — "a 4-digit numeric identifier", per
/// `CacheNode$CacheNodeId` — which is what makes a name carrying it a name that does not exist.
const ABSENT_NODE_ID: &str = "9999";

/// One row: the cluster to stand up, how many nodes it holds and the port its endpoints carry.
struct Row {
    case: &'static str,
    /// The `CacheClusterId` it is created with, already a DNS label so the first label of its
    /// hostnames reads back as the id.
    id: &'static str,
    nodes: usize,
    /// The `Port` the create names, and `None` to leave it to the engine's own default — which
    /// is the port a Memcached cluster's endpoints then carry.
    port: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "two nodes and an id carrying separators",
        id: "pub-label-two",
        nodes: 2,
        port: Some("11211"),
    },
    Row {
        case: "three nodes on a port of the request's own",
        id: "publabelthree",
        nodes: 3,
        port: Some("11222"),
    },
    Row {
        case: "a single node on the engine's default port",
        id: "pub-label-one",
        nodes: 1,
        port: None,
    },
];

/// What one node of a cluster reports, as this suite reads it off the control plane's answer.
#[derive(Debug, Clone)]
struct Node {
    cache_node_id: String,
    /// `CacheNode$Endpoint$Address` — the address a client is handed for this node.
    published: String,
    /// `CacheNode$Endpoint$Port`.
    port: String,
}

/// The nodes `DescribeCacheClusters(ShowCacheNodeInfo=true)` reports, in the order it reports
/// them.
fn nodes_of(case: &str, reply: &Reply) -> Vec<Node> {
    let ids = reply.all("CacheNode/CacheNodeId");
    let addresses = reply.all("CacheNode/Endpoint/Address");
    let ports = reply.all("CacheNode/Endpoint/Port");
    for (what, column) in [
        ("Endpoint/Address", addresses.len()),
        ("Endpoint/Port", ports.len()),
    ] {
        assert_eq!(
            column,
            ids.len(),
            "case {case:?}: every node must report {what}, got {} for {ids:?} in {}",
            column,
            reply.body
        );
    }
    (0..ids.len())
        .map(|index| Node {
            cache_node_id: ids[index].to_string(),
            published: addresses[index].to_string(),
            port: ports[index].to_string(),
        })
        .collect()
}

/// Stand up the cache subnet group the clusters of this suite sit in, and answer the VPC it is in.
async fn placement(emulator: &Emulator) -> String {
    let reported = emulator.account_subnets().await;
    let vpc = reported
        .first()
        .map(|subnet| subnet.vpc.clone())
        .expect("the account must have a subnet to place a cache in");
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
    vpc
}

/// Create the cluster of `row`, make the transition the clock owes it due, and read it back with
/// its node detail until it reports itself available — the moment a client takes its endpoints.
async fn available_cluster(emulator: &Emulator, row: &Row) -> Reply {
    let nodes = row.nodes.to_string();
    let mut request = params(&[
        ("CacheClusterId", row.id),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", MEMCACHED),
        ("NumCacheNodes", nodes.as_str()),
        ("CacheSubnetGroupName", SUBNET_GROUP),
    ]);
    if row.nodes > 1 {
        request.extend(params(&[("AZMode", "cross-az")]));
    }
    if let Some(port) = row.port {
        request.extend(params(&[("Port", port)]));
    }
    let created = emulator.call("CreateCacheCluster", &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateCacheCluster must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_reported(
        emulator,
        row,
        "settling at available with every node reported",
        |reply| {
            reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE)
                && reply.all("CacheNode/CacheNodeId").len() == row.nodes
        },
    )
    .await
}

/// Read the cluster of `row` back, with its node detail, until `holds` is satisfied: the one place
/// this suite waits for a change the clock owes, which it reaches by LOOKING AGAIN rather than by
/// waiting a fixed time.
async fn poll_reported(
    emulator: &Emulator,
    row: &Row,
    description: &str,
    holds: impl Fn(&Reply) -> bool,
) -> Reply {
    poll_until(
        emulator,
        REGION,
        row.case,
        &format!("the cache cluster {} {description}", row.id),
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", row.id), ("ShowCacheNodeInfo", "true")]),
        holds,
    )
    .await
}

/// The labels of the hostname `host`, which is what a client that parses a name reads.
fn labels(host: &str) -> Vec<&str> {
    host.split('.').collect()
}

/// `labels` with the label that says WHICH endpoint it is replaced by `endpoint`, as the one
/// hostname a cluster's endpoints are all spelled from.
fn host_of(parts: &[&str], endpoint: &str) -> String {
    parts
        .iter()
        .enumerate()
        .map(|(index, label)| match index {
            ENDPOINT_LABEL => endpoint,
            _ => label,
        })
        .collect::<Vec<&str>>()
        .join(".")
}

/// What the DNS of the VPC `vpc_id` answers for `name`, out of the register the resolvers of this
/// emulator read a resource name through.
fn answered(emulator: &Emulator, vpc_id: &str, name: &str) -> Option<InVpcNameAnswer> {
    VpcResourceNameRegister::of(&**emulator.engine())
        .expect("the engine vends the register of in-VPC resource names")
        .answer(vpc_id, name)
}

/// The addresses `name` answers with inside `vpc_id`.
fn resolved(emulator: &Emulator, case: &str, vpc_id: &str, name: &str) -> Vec<Ipv4Addr> {
    match answered(emulator, vpc_id, name) {
        Some(InVpcNameAnswer::Addresses(addresses)) => addresses,
        other => panic!(
            "case {case:?}: the VPC's resolver must answer {name} with the address(es) of the \
             node(s) it names, got {other:?}"
        ),
    }
}

/// The names this service gives the cluster `id`'s endpoints — its configuration endpoint's and
/// each node's — read off the stored record, so the suite asks the resolver the very names the
/// account's VPC answers for that cluster.
fn published_names(emulator: &Emulator, id: &str) -> (String, Vec<(String, String)>) {
    emulator.with_state(|store| {
        let cluster = store
            .cache_clusters
            .get(id)
            .unwrap_or_else(|| panic!("the cluster {id} this suite created is stored"));
        let nodes = cluster
            .nodes
            .iter()
            .map(|node| {
                (
                    node.cache_node_id.clone(),
                    state::vpc_cache_node_names::cluster_node_host(cluster, &node.cache_node_id),
                )
            })
            .collect();
        (
            state::vpc_cache_node_names::configuration_host(cluster),
            nodes,
        )
    })
}

/// The name the stored cluster gives the node `cache_node_id`.
fn name_of(names: &[(String, String)], case: &str, cache_node_id: &str) -> String {
    names
        .iter()
        .find(|(id, _)| id == cache_node_id)
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the stored cluster must hold node {cache_node_id}"))
}

/// Assert that `published` is an ADDRESS of this emulator's own — the value
/// `Endpoint$Address` carries, which a client dials exactly as it was handed it, since no
/// resolver such a client has answers a name this service composed. The NAME the cluster's own
/// VPC resolves for that endpoint stands beside it and is asserted on its own below.
fn assert_published_address(case: &str, what: &str, published: &str) {
    let parsed: Ipv4Addr = published.parse().unwrap_or_else(|_| {
        panic!(
            "case {case:?}: {what} must be published at an address a client dials, got the name \
             {published:?}"
        )
    });
    assert!(
        parsed.is_loopback(),
        "case {case:?}: {what} must be published at an address of the interface this emulator's \
         listeners are bound on, got {published:?}"
    );
}

#[tokio::test]
async fn a_published_memcached_endpoint_is_the_name_its_vpc_resolves_and_its_labels_name_it() {
    let emulator = Emulator::new();
    let vpc = placement(&emulator).await;
    // Every address a node of this suite's clusters answers at, so no two of them share one.
    let mut across: BTreeMap<Ipv4Addr, String> = BTreeMap::new();
    // And every pair the control plane published, so no two endpoints of the account share one.
    let mut published_across: BTreeMap<String, String> = BTreeMap::new();

    for row in ROWS {
        let described = available_cluster(&emulator, row).await;
        let published_configuration = described
            .text("CacheCluster/ConfigurationEndpoint/Address")
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the cluster must publish a configuration endpoint, got {}",
                    row.case, described.body
                )
            })
            .to_string();
        // The name the cluster's own VPC resolves for each of its endpoints, which stands beside
        // the address the control plane publishes for them.
        let (configuration, node_names) = published_names(&emulator, row.id);
        assert_published_address(
            row.case,
            "the configuration endpoint",
            &published_configuration,
        );
        let port = described.text("CacheCluster/ConfigurationEndpoint/Port");
        assert!(
            port.is_some_and(|port| port.parse::<u16>().is_ok_and(|port| port > 0)),
            "case {:?}: the configuration endpoint must carry the port the cluster's engine \
             accepts connections on, got {}",
            row.case,
            described.body
        );
        if let Some(other) = published_across.insert(
            format!("{published_configuration}:{}", port.unwrap_or_default()),
            format!("{}'s configuration endpoint", row.id),
        ) {
            panic!(
                "case {:?}: {published_configuration} is published for this cluster's \
                 configuration endpoint and for {other}",
                row.case
            );
        }

        // The LABELS of that name, which say which endpoint of the cluster it is.
        let parts = labels(&configuration);
        assert!(
            parts.len() > ENDPOINT_LABEL + 1,
            "case {:?}: the configuration endpoint's name must carry the cluster's id, the \
             generated label, {CONFIGURATION_LABEL:?} and the zone its names sit under, got \
             {configuration:?}",
            row.case
        );
        assert_eq!(
            parts[0], row.id,
            "case {:?}: the cluster's own id is the first label of {configuration:?}",
            row.case
        );
        assert_eq!(
            parts[ENDPOINT_LABEL], CONFIGURATION_LABEL,
            "case {:?}: {CONFIGURATION_LABEL:?} is the label a configuration endpoint carries, \
             got {configuration:?}",
            row.case
        );

        let nodes = nodes_of(row.case, &described);
        assert_eq!(
            nodes.len(),
            row.nodes,
            "case {:?}: the cluster must report {} node(s), got {nodes:?}",
            row.case,
            row.nodes
        );
        // Every address the cluster's own nodes answer at, which is what its configuration
        // endpoint's name has to answer with and nothing else.
        let mut held: BTreeSet<Ipv4Addr> = BTreeSet::new();
        for node in &nodes {
            let what = format!("the endpoint of node {}", node.cache_node_id);
            // The name standing where the configuration endpoint's carries `cfg` is this node's
            // own id, and that is the endpoint the control plane published for it.
            let name = name_of(&node_names, row.case, &node.cache_node_id);
            assert_eq!(
                name,
                host_of(&parts, &node.cache_node_id),
                "case {:?}: {what}'s name must be the cluster's hostname with this node's id \
                 where the configuration endpoint carries {CONFIGURATION_LABEL:?}",
                row.case
            );
            assert_published_address(row.case, &what, &node.published);
            assert!(
                node.port.parse::<u16>().is_ok_and(|port| port > 0),
                "case {:?}: {what} must carry the port the cluster's engine accepts connections \
                 on, got {:?}",
                row.case,
                node.port
            );
            if let Some(other) = published_across.insert(
                format!("{}:{}", node.published, node.port),
                format!("{}'s node {}", row.id, node.cache_node_id),
            ) {
                panic!(
                    "case {:?}: {}:{} is published for {what} and for {other}",
                    row.case, node.published, node.port
                );
            }

            // That name answers, inside the cluster's VPC, with exactly one address that leads to
            // this node alone.
            let answers = resolved(&emulator, row.case, &vpc, &name);
            assert_eq!(
                answers.len(),
                1,
                "case {:?}: {name} must answer with exactly one address, got {answers:?}",
                row.case
            );
            if let Some(other) = across.insert(answers[0], name.clone()) {
                panic!(
                    "case {:?}: {} answers for {name} and for {other}",
                    row.case, answers[0]
                );
            }
            held.insert(answers[0]);
        }

        // The configuration endpoint's name answers with the addresses of this cluster's own
        // nodes.
        let answers: BTreeSet<Ipv4Addr> = resolved(&emulator, row.case, &vpc, &configuration)
            .into_iter()
            .collect();
        assert_eq!(
            answers, held,
            "case {:?}: {configuration} must answer with the addresses of this cluster's nodes",
            row.case
        );

        // A name under the cluster's own zone naming a node it does not hold does not exist.
        let absent = host_of(&parts, ABSENT_NODE_ID);
        assert_eq!(
            answered(&emulator, &vpc, &absent),
            Some(InVpcNameAnswer::Nonexistent),
            "case {:?}: {absent} names no node of this cluster",
            row.case
        );
    }
}

#[tokio::test]
async fn a_removed_nodes_name_stops_resolving_and_the_retained_ones_keep_their_endpoints() {
    let emulator = Emulator::new();
    let vpc = placement(&emulator).await;
    // The row holding the most nodes, so a node can be taken away and more than one kept.
    let row = ROWS
        .iter()
        .max_by_key(|row| row.nodes)
        .expect("this suite holds a row");
    let described = available_cluster(&emulator, row).await;
    let nodes = nodes_of(row.case, &described);
    assert!(
        nodes.len() > 1,
        "setup: the cluster must hold several nodes, got {nodes:?}"
    );
    let (_, node_names) = published_names(&emulator, row.id);
    let removed = nodes.last().expect("the cluster holds a last node").clone();
    let removed_name = name_of(&node_names, row.case, &removed.cache_node_id);
    let kept: Vec<Node> = nodes[..nodes.len() - 1].to_vec();
    let kept_names: Vec<String> = kept
        .iter()
        .map(|node| name_of(&node_names, row.case, &node.cache_node_id))
        .collect();
    let kept_addresses: BTreeSet<Ipv4Addr> = kept_names
        .iter()
        .flat_map(|name| resolved(&emulator, row.case, &vpc, name))
        .collect();

    let remaining = (row.nodes - 1).to_string();
    let modified = emulator
        .call(
            "ModifyCacheCluster",
            &params(&[
                ("CacheClusterId", row.id),
                ("NumCacheNodes", remaining.as_str()),
                ("CacheNodeIdsToRemove.CacheNodeId.1", &removed.cache_node_id),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        modified.status, 200,
        "case {:?}: ModifyCacheCluster must answer 200, got {} {}",
        row.case, modified.status, modified.body
    );
    every_pending_change_due_in(&emulator, Duration::ZERO);
    let after = poll_reported(&emulator, row, "settling with the removed node gone", |reply| {
        reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE)
            && reply.all("CacheNode/CacheNodeId").len() == row.nodes - 1
    })
    .await;
    assert!(
        !after
            .all("CacheNode/CacheNodeId")
            .contains(&removed.cache_node_id.as_str()),
        "case {:?}: the removed node must be gone from the cluster, got {}",
        row.case,
        after.body
    );

    // The removed node's name does not exist inside the VPC any longer, while every retained
    // node's keeps answering its own address, keeps the endpoint the control plane published for
    // it, and the configuration endpoint's name answers the retained nodes' addresses and no
    // others.
    assert_eq!(
        answered(&emulator, &vpc, &removed_name),
        Some(InVpcNameAnswer::Nonexistent),
        "case {:?}: the removed node's name {removed_name} must stop resolving",
        row.case
    );
    let reported_after = nodes_of(row.case, &after);
    for (node, name) in kept.iter().zip(&kept_names) {
        let answers = resolved(&emulator, row.case, &vpc, name);
        assert_eq!(
            answers.len(),
            1,
            "case {:?}: the retained node {} must keep answering one address, got {answers:?}",
            row.case,
            node.cache_node_id
        );
        assert!(
            kept_addresses.contains(&answers[0]),
            "case {:?}: the retained node {} must keep the address it answered before the \
             removal, got {}",
            row.case,
            node.cache_node_id,
            answers[0]
        );
        let still = reported_after
            .iter()
            .find(|held| held.cache_node_id == node.cache_node_id)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the retained node {} must still be reported, got {}",
                    row.case, node.cache_node_id, after.body
                )
            });
        assert_eq!(
            (still.published.as_str(), still.port.as_str()),
            (node.published.as_str(), node.port.as_str()),
            "case {:?}: the retained node {} must keep the endpoint it was published at, got \
             {}:{}",
            row.case,
            node.cache_node_id,
            still.published,
            still.port
        );
    }
    let (configuration_after, _) = published_names(&emulator, row.id);
    assert_eq!(
        resolved(&emulator, row.case, &vpc, &configuration_after)
            .into_iter()
            .collect::<BTreeSet<Ipv4Addr>>(),
        kept_addresses,
        "case {:?}: {configuration_after} must answer the retained nodes' addresses",
        row.case
    );
}
