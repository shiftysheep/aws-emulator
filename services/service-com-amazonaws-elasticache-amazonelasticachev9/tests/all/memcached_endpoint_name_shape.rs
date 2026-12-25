// SPDX-License-Identifier: CC0-1.0

//! The SHAPE of the hostname the account's VPC resolves for a Memcached cache cluster's endpoints,
//! and what the control plane publishes beside it.
//!
//! RULE: `CacheCluster$ConfigurationEndpoint` documents the name ElastiCache gives a cluster's
//! endpoints — "the configuration endpoint will always have .cfg in it. Example:
//! `mem-3.9dvc4r.cfg.usw2.cache.amazonaws.com:11211`" — so the hostname is the cluster's OWN ID in
//! the first label, a label the SERVICE generated for that cluster in the second, and `cfg` in the
//! third, with the zone the names of that Region's caches sit under after it; a NODE's own name is
//! the same form with that node's `CacheNodeId` where the configuration endpoint carries `cfg`
//! (`mem-3.9dvc4r.0001.usw2.cache.amazonaws.com`). The id, the generated label and the zone are
//! values filling that template; what the template states is WHICH label carries what, so a client
//! that parses the name — Memcached auto-discovery, a DNS alias, `.cfg` detection — reads the same
//! thing off this emulator's names as off a real cluster's.
//!
//! The generated label is the SERVICE's: it is minted when the cluster is created, is the same on
//! every read of that cluster, and no two clusters of the account share one — so a reader that keys
//! anything by it keys it to one cluster.
//!
//! Those names are what the VPC the cluster sits in RESOLVES. What the control plane PUBLISHES is an
//! ADDRESS this emulator answers at for that endpoint ([`crate::memcached_data_plane`] dials them),
//! because a client dials exactly what it was handed and no resolver such a client has answers a
//! name this service composed.
//!
//! The rows span what the rule generalises over: how many nodes the cluster holds (so the node id
//! moves through `0001`, `0002`, `0003`), and the cluster's own id — including one carrying the
//! separators an id may hold, which the labels of a hostname may not.
//!
//! Every assertion goes over a wire or through a register another crate reads: the reads are
//! `awsQuery` requests through the production router, and the in-VPC answers come out of the
//! register the DNS of a VPC resolves a resource name through
//! (`service_common::vpc_resource_names`). Nothing sleeps for a span: a cluster is waited for by
//! LOOKING AGAIN at its status.

use std::collections::BTreeSet;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::harness::{is_own_host, params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE};

/// The cache subnet group the clusters of this suite sit in, which puts them in the account's VPC.
const SUBNET_GROUP: &str = "cfg-name-subnets";

/// The engine whose cluster is reached at a CONFIGURATION endpoint at all: the Memcached
/// configuration endpoint is the one the model documents the `.cfg` name for.
const MEMCACHED: &str = "memcached";

/// One row: the cluster to stand up and how many nodes it holds.
struct Row {
    case: &'static str,
    /// The `CacheClusterId` it is created with.
    id: &'static str,
    nodes: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "a two-node cluster",
        id: "cfgname-two",
        nodes: 2,
    },
    Row {
        case: "a single-node cluster",
        id: "cfgnameone",
        nodes: 1,
    },
    Row {
        case: "a three-node cluster whose id carries separators",
        id: "cfg-name-three-nodes",
        nodes: 3,
    },
];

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

/// Create the cluster of `row` and read it back with its node detail until it reports itself
/// available — the moment a client reads its configuration endpoint.
async fn available_cluster(emulator: &Emulator, row: &Row) -> Reply {
    let created = emulator
        .call(
            "CreateCacheCluster",
            &params(&[
                ("CacheClusterId", row.id),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("Engine", MEMCACHED),
                ("NumCacheNodes", &row.nodes.to_string()),
                ("AZMode", "cross-az"),
                ("CacheSubnetGroupName", SUBNET_GROUP),
            ]),
        )
        .await;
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

/// The labels of the hostname `host`, which is what a client that parses an endpoint name reads.
fn labels(host: &str) -> Vec<&str> {
    host.split('.').collect()
}

/// The label a cluster's name carries in its FIRST position: the cluster's own id as a DNS label.
///
/// An id may hold characters a label may not, so the service folds it to a label; the ids of this
/// suite's rows are already labels, which is what makes the first label readable as the id.
fn expected_first_label(row: &Row) -> &'static str {
    row.id
}

/// The name the account's VPC resolves for the CONFIGURATION endpoint of the cluster `id`, read off
/// this service's own store through the projection it composes that name by — so the suite asserts
/// against the name the resolver answers for rather than against a second spelling of it.
fn configuration_name(emulator: &Emulator, id: &str) -> String {
    emulator.with_state(|store| {
        let record = store
            .cache_clusters
            .get(id)
            .unwrap_or_else(|| panic!("the cluster {id} this suite created must be stored"));
        state::vpc_cache_node_names::configuration_host(record)
    })
}

/// [`configuration_name`] for ONE node of that cluster.
fn node_name(emulator: &Emulator, id: &str, cache_node_id: &str) -> String {
    emulator.with_state(|store| {
        let record = store
            .cache_clusters
            .get(id)
            .unwrap_or_else(|| panic!("the cluster {id} this suite created must be stored"));
        state::vpc_cache_node_names::cluster_node_host(record, cache_node_id)
    })
}

#[tokio::test]
async fn a_cluster_endpoint_name_carries_the_generated_label_between_its_id_and_cfg() {
    let emulator = Emulator::new();
    let vpc = placement(&emulator).await;
    // The generated label of every cluster of the account, so no two of them share one.
    let mut generated: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let described = available_cluster(&emulator, row).await;
        let published = described
            .text("CacheCluster/ConfigurationEndpoint/Address")
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the cluster must publish a configuration endpoint, got {}",
                    row.case, described.body
                )
            })
            .to_string();
        // What is PUBLISHED is an address this emulator answers at for that endpoint; the NAME
        // below is what the account's VPC resolves for it.
        assert!(
            is_own_host(&published),
            "case {:?}: the configuration endpoint must be published at an address this \
             emulator answers at, got {published:?}",
            row.case
        );
        let configuration = configuration_name(&emulator, row.id);
        let parts = labels(&configuration);
        assert!(
            parts.len() >= 4,
            "case {:?}: the configuration endpoint must carry the id, the generated label, {:?} \
             and the zone its names sit under, got {configuration:?}",
            row.case,
            state::vpc_cache_node_names::CONFIGURATION_LABEL
        );
        assert_eq!(
            parts[0],
            expected_first_label(row),
            "case {:?}: the cluster's own id is the first label of {configuration:?}",
            row.case
        );
        assert_eq!(
            parts[2],
            state::vpc_cache_node_names::CONFIGURATION_LABEL,
            "case {:?}: {:?} is the third label of a configuration endpoint, got {configuration:?}",
            row.case,
            state::vpc_cache_node_names::CONFIGURATION_LABEL
        );
        let label = parts[1].to_string();
        assert!(
            !label.is_empty()
                && label != state::vpc_cache_node_names::CONFIGURATION_LABEL
                && label
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric()),
            "case {:?}: the second label is the one the service generated for this cluster, got \
             {label:?} in {configuration:?}",
            row.case
        );
        assert!(
            generated.insert(label.clone()),
            "case {:?}: the generated label {label:?} is already another cluster's",
            row.case
        );

        // Each NODE's own name is the same form with that node's id where the configuration
        // endpoint carries `cfg`, and the two names share every other label.
        let node_ids: Vec<String> = described
            .all("CacheNode/CacheNodeId")
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            node_ids.len(),
            row.nodes,
            "case {:?}: every one of the {} nodes must be reported, got {node_ids:?}",
            row.case,
            row.nodes
        );
        for cache_node_id in &node_ids {
            let name = node_name(&emulator, row.id, cache_node_id);
            let parts = labels(&name);
            let expected: Vec<&str> = labels(&configuration)
                .into_iter()
                .enumerate()
                .map(|(index, part)| match index {
                    2 => cache_node_id.as_str(),
                    _ => part,
                })
                .collect();
            assert_eq!(
                parts, expected,
                "case {:?}: the node {cache_node_id}'s name must be the cluster's name with the \
                 node id in the third label, got {name:?}",
                row.case
            );
        }

        // A published endpoint is stable: a second read answers the same address, so a client
        // that keyed a connection pool by it still reaches this cluster.
        let again = available_cluster_read(&emulator, row).await;
        assert_eq!(
            again.text("CacheCluster/ConfigurationEndpoint/Address"),
            Some(published.as_str()),
            "case {:?}: a second read must publish the same configuration endpoint",
            row.case
        );

        // And the name EXISTS where the VPC resolves it: the resolver of the VPC the cluster sits
        // in answers it for the cluster's nodes rather than leaving it a name nothing holds.
        let answered = VpcResourceNameRegister::of(&**emulator.engine())
            .expect("the engine vends the register of in-VPC resource names")
            .answer(&vpc, &configuration);
        assert!(
            matches!(answered, Some(InVpcNameAnswer::Addresses(_))),
            "case {:?}: {configuration} must be a name the cluster's own VPC answers, got \
             {answered:?}",
            row.case
        );
    }
}

/// Read the cluster of `row` back, with its node detail, as a client reads it a second time.
async fn available_cluster_read(emulator: &Emulator, row: &Row) -> Reply {
    let read = emulator
        .call(
            "DescribeCacheClusters",
            &params(&[("CacheClusterId", row.id), ("ShowCacheNodeInfo", "true")]),
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case {:?}: DescribeCacheClusters must answer 200, got {} {}",
        row.case, read.status, read.body
    );
    read
}
