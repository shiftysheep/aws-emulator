// SPDX-License-Identifier: CC0-1.0

//! WHICH FORM every endpoint a cache CLUSTER publishes takes: the DNS hostname the VPC it sits in
//! resolves for that endpoint, or an address of this emulator's own.
//!
//! RULE: `Endpoint$Address` is "the DNS hostname of the cache node", and what a cluster publishes
//! for every endpoint its nodes and its configuration endpoint have is an ADDRESS of the interface
//! this emulator's listeners are bound on — a value a client DIALS as it stands, because no
//! resolver a client of this emulator has answers a name this service composed. The names the VPC a
//! cluster sits in resolves for those endpoints
//! (`state::vpc_cache_node_names::cluster_authorities` records them) stand beside the published
//! address and answer the same plane, for a client inside that VPC that resolves one first.
//!
//! This suite is about the form of the CONFIGURATION endpoint beside each node's, which is the half
//! no sibling states: [`crate::published_node_endpoint_is_an_own_address`] states the same rule over
//! a NODE's endpoint and spans the group memberships, and this one takes the endpoint of the CLUSTER
//! itself — the `.cfg` endpoint a Memcached cluster is reached at and the one value a cluster served
//! at a single socket publishes for the cache and for every node of it — across the ENGINE the
//! cluster runs against whether it was PLACED in a VPC of the account, with a Memcached cluster in
//! no VPC of it as the boundary row. The second test spans the node a MODIFY mints later: published
//! in the same form as the nodes a create made, and moving no endpoint the cluster had already
//! published.
//!
//! What each published value then MEANS is the siblings' subject:
//! [`crate::memcached_published_endpoint_labels`] the labels of the names and what they answer with,
//! [`crate::in_vpc_cache_cluster_node_names`] what each name resolves to, and
//! [`crate::memcached_data_plane`] the wire a session opened on a published pair is served.
//!
//! Every assertion goes over a wire: the control-plane reads are `awsQuery` requests through the
//! production router, and the form of each published value is judged by the crate's own shared
//! reading of a published cache host (`crate::harness::assert_published_cache_host`). Nothing sleeps
//! for a span: a cluster is waited for by LOOKING AGAIN at what it reports.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::harness::{
    assert_published_cache_host, cluster_create_params, every_pending_change_due_in, params,
    poll_until, Emulator, Reply, REGION,
};

/// The cache subnet group the placed clusters of this suite sit in, which is what puts them in the
/// account's VPC.
const SUBNET_GROUP: &str = "endpoint-form-subnets";

/// One row: the cluster to stand up, whose endpoints are published at an address of this
/// emulator's own whatever its engine and placement.
struct Row {
    case: &'static str,
    id: &'static str,
    /// `Engine` — "valkey, memcached or redis", of which `memcached` names the cluster whose nodes
    /// are each reached at an endpoint of their own.
    engine: &'static str,
    nodes: usize,
    /// Whether the cluster is placed in [`SUBNET_GROUP`].
    placed: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "two memcached nodes in the account's VPC",
        id: "endpoint-form-mc-two",
        engine: "memcached",
        nodes: 2,
        placed: true,
    },
    Row {
        case: "a single memcached node in the account's VPC",
        id: "endpoint-form-mc-one",
        engine: "memcached",
        nodes: 1,
        placed: true,
    },
    Row {
        case: "two memcached nodes in no VPC of the account",
        id: "endpoint-form-mc-vpc-less",
        engine: "memcached",
        nodes: 2,
        placed: false,
    },
    Row {
        case: "a valkey cluster in the account's VPC",
        id: "endpoint-form-valkey",
        engine: "valkey",
        nodes: 1,
        placed: true,
    },
    Row {
        case: "a redis cluster in no VPC of the account",
        id: "endpoint-form-redis",
        engine: "redis",
        nodes: 1,
        placed: false,
    },
];

/// One endpoint the control plane published, as this suite reads it off the answer.
#[derive(Debug, Clone)]
struct Published {
    /// What the endpoint is, for the assertion messages.
    what: String,
    /// The `CacheNodeId` the endpoint belongs to, and `None` for the cluster's configuration
    /// endpoint.
    cache_node_id: Option<String>,
    /// `Endpoint$Address` — the value a client is handed.
    address: String,
    /// `Endpoint$Port` — the port a client dials that address at.
    port: String,
}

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

/// Create the cluster `id` of `engine` with `nodes` nodes, placed in [`SUBNET_GROUP`] when
/// `placed`, and read it back with its node detail until it reports itself available with every
/// node — the moment a client takes its endpoints.
async fn available_cluster(
    emulator: &Emulator,
    case: &str,
    id: &str,
    engine: &str,
    nodes: usize,
    placed: bool,
) -> Reply {
    let count = nodes.to_string();
    let mut request = cluster_create_params(
        id,
        &[("Engine", engine), ("NumCacheNodes", count.as_str())],
    );
    if placed {
        request.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let created = emulator.call("CreateCacheCluster", &request).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateCacheCluster must answer 200, got {} {}",
        created.status, created.body
    );
    every_pending_change_due_in(emulator, Duration::ZERO);
    settled_cluster(emulator, case, id, nodes).await
}

/// Read the cluster `id` back, with its node detail, until it reports itself available holding
/// `nodes` nodes: the one place this suite waits for a change the clock owes, which it reaches by
/// LOOKING AGAIN rather than by waiting a fixed time.
async fn settled_cluster(emulator: &Emulator, case: &str, id: &str, nodes: usize) -> Reply {
    poll_until(
        emulator,
        REGION,
        case,
        &format!("the cache cluster {id} settling at available with {nodes} node(s)"),
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", id), ("ShowCacheNodeInfo", "true")]),
        |reply| {
            reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE)
                && reply.all("CacheNode/CacheNodeId").len() == nodes
        },
    )
    .await
}

/// Every endpoint `described` publishes for the cluster: its configuration endpoint first, then one
/// per node.
fn published_endpoints(case: &str, described: &Reply) -> Vec<Published> {
    let mut endpoints = vec![Published {
        what: "the configuration endpoint".to_string(),
        cache_node_id: None,
        address: described
            .text("CacheCluster/ConfigurationEndpoint/Address")
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the cluster must publish a configuration endpoint, got {}",
                    described.body
                )
            })
            .to_string(),
        port: described
            .text("CacheCluster/ConfigurationEndpoint/Port")
            .unwrap_or_default()
            .to_string(),
    }];
    let ids = described.all("CacheNode/CacheNodeId");
    let addresses = described.all("CacheNode/Endpoint/Address");
    let ports = described.all("CacheNode/Endpoint/Port");
    assert_eq!(
        addresses.len(),
        ids.len(),
        "case {case:?}: every node must publish an endpoint, got {addresses:?} for {ids:?} in {}",
        described.body
    );
    for index in 0..ids.len() {
        endpoints.push(Published {
            what: format!("the endpoint of node {}", ids[index]),
            cache_node_id: Some(ids[index].to_string()),
            address: addresses[index].to_string(),
            port: ports
                .get(index)
                .copied()
                .unwrap_or_default()
                .to_string(),
        });
    }
    endpoints
}

/// The name this service composes for one endpoint of the cluster `id`, read off the stored record
/// through the projection the resolver of its VPC answers that name for — which is what the
/// published value is held against, in both directions.
fn in_vpc_name(emulator: &Emulator, id: &str, cache_node_id: Option<&str>) -> String {
    emulator.with_state(|store| {
        let cluster = store
            .cache_clusters
            .get(id)
            .unwrap_or_else(|| panic!("the cluster {id} this suite created is stored"));
        match cache_node_id {
            Some(node) => state::vpc_cache_node_names::cluster_node_host(cluster, node),
            None => state::vpc_cache_node_names::configuration_host(cluster),
        }
    })
}

/// Assert that `endpoint` is published at an address of the interface this emulator's listeners
/// are bound on, rather than at the name its VPC resolves for it.
///
/// The NECESSARY condition every suite that reads an endpoint asserts is the crate's own
/// ([`assert_published_cache_host`]); that the published value is an ADDRESS — never the
/// composed name, which no resolver a client of this emulator has answers — is what this suite
/// is about, so it is asserted here beside it.
fn assert_published_form(emulator: &Emulator, row: &Row, endpoint: &Published) {
    assert_published_cache_host(row.case, &endpoint.what, &endpoint.address);
    let name = in_vpc_name(emulator, row.id, endpoint.cache_node_id.as_deref());
    assert_ne!(
        endpoint.address, name,
        "case {:?}: {} must be published at an address of this emulator's own rather than at the \
         name its VPC would resolve",
        row.case, endpoint.what
    );
    assert_ne!(
        endpoint.address, name,
        "case {:?}: {} must be published at an address of this emulator's own rather than at the \
         name its VPC would resolve",
        row.case, endpoint.what
    );
    let parsed: Ipv4Addr = endpoint.address.parse().unwrap_or_else(|_| {
        panic!(
            "case {:?}: {} must be published at an address a client dials, got the name {:?}",
            row.case, endpoint.what, endpoint.address
        )
    });
    assert!(
        parsed.is_loopback(),
        "case {:?}: {} must be published at an address of the interface this emulator's listeners \
         are bound on, got {}",
        row.case,
        endpoint.what,
        endpoint.address
    );
}

#[tokio::test]
async fn which_form_a_clusters_endpoints_are_published_in_follows_its_placement_and_its_sockets() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    // Every value any cluster of the account published, so an endpoint of per-node sockets is
    // never published at a value another endpoint of the account already carries.
    let mut across: BTreeMap<String, String> = BTreeMap::new();

    for row in ROWS {
        let described = available_cluster(
            &emulator,
            row.case,
            row.id,
            row.engine,
            row.nodes,
            row.placed,
        )
        .await;
        let endpoints = published_endpoints(row.case, &described);
        assert_eq!(
            endpoints.len(),
            row.nodes + 1,
            "case {:?}: a cluster of {} node(s) publishes that many endpoints and its \
             configuration endpoint, got {endpoints:?}",
            row.case,
            row.nodes
        );

        for endpoint in &endpoints {
            assert_published_form(&emulator, row, endpoint);
        }

        // A cluster whose nodes are each reached at an endpoint of their OWN publishes a value of
        // that endpoint's own, and no endpoint of the account repeats one; a cluster served at ONE
        // socket publishes that socket's pair for the cluster and for every node it holds, which is
        // what makes the value the CACHE's endpoint rather than a node's.
        if row.engine == "memcached" {
            for endpoint in &endpoints {
                let pair = format!("{}:{}", endpoint.address, endpoint.port);
                let elsewhere = across.insert(pair.clone(), endpoint.what.clone());
                assert_eq!(
                    elsewhere, None,
                    "case {:?}: {} is published at {pair}, which {elsewhere:?} already publishes",
                    row.case, endpoint.what
                );
            }
        } else {
            let cache = format!("{}:{}", endpoints[0].address, endpoints[0].port);
            for endpoint in &endpoints {
                assert_eq!(
                    format!("{}:{}", endpoint.address, endpoint.port),
                    cache,
                    "case {:?}: {} must be the one pair this cache is served at",
                    row.case,
                    endpoint.what
                );
            }
            assert_eq!(
                across.insert(cache.clone(), row.case.to_string()),
                None,
                "case {:?}: {cache} is already published by another cache of the account",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_node_minted_by_a_modify_is_published_in_the_same_form() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    // The row whose nodes each have a socket of their own, grown after the create.
    let row = &Row {
        case: "a memcached cluster grown from one node to three",
        id: "endpoint-form-grown",
        engine: "memcached",
        nodes: 3,
        placed: true,
    };
    let described = available_cluster(&emulator, row.case, row.id, row.engine, 1, row.placed).await;
    let before: BTreeMap<Option<String>, String> = published_endpoints(row.case, &described)
        .into_iter()
        .map(|endpoint| (endpoint.cache_node_id, endpoint.address))
        .collect();

    let modified = emulator
        .call(
            "ModifyCacheCluster",
            &params(&[
                ("CacheClusterId", row.id),
                ("NumCacheNodes", "3"),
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
    let after = settled_cluster(&emulator, row.case, row.id, row.nodes).await;

    let endpoints = published_endpoints(row.case, &after);
    assert_eq!(
        endpoints.len(),
        row.nodes + 1,
        "case {:?}: the grown cluster publishes {} node endpoints and its configuration endpoint, \
         got {endpoints:?}",
        row.case,
        row.nodes
    );
    for endpoint in &endpoints {
        // A node the modify minted is published in the same form as the node the create made, and
        // the endpoints published before the growth have not moved.
        assert_published_form(&emulator, row, endpoint);
        if let Some(published) = before.get(&endpoint.cache_node_id) {
            assert_eq!(
                &endpoint.address, published,
                "case {:?}: {} was published at {published} before the growth",
                row.case, endpoint.what
            );
        }
    }
}
