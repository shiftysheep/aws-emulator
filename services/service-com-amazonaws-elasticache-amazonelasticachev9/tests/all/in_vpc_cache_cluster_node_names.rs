// SPDX-License-Identifier: CC0-1.0

//! What the DNS of a VPC answers for the node endpoints of a cache CLUSTER placed in it.
//!
//! RULE: a cache node that runs in the account's VPC is reached there by NAME — `Endpoint$Address`
//! is "the DNS hostname of the cache node" — and that name answers, inside that VPC, with exactly
//! ONE address: the private address the node's own interface holds, which lies in the subnet of
//! the Availability Zone the node sits in (`CacheNode$CustomerAvailabilityZone`). A cluster's
//! CONFIGURATION endpoint ("a Memcached cluster endpoint which can be used by an application to
//! connect to any node in the cluster") answers with the addresses of the nodes that cluster holds
//! and with no others. A name whose node no longer exists — one a change took away, or one of a
//! cluster that has been deleted — does NOT exist there, which is what a client reads once the
//! node it named is gone.
//!
//! A cluster whose nodes are each reached at an endpoint of their OWN — a Memcached cluster's,
//! which replicate nothing — PUBLISHES those very names when it was placed in a VPC: a published
//! endpoint is a value a connection to it is accepted at, and inside that VPC the name is both
//! resolved and served. So this suite reads the two together: the value the control plane
//! published, and what the VPC resolves it to. A Valkey or Redis OSS cluster is served at ONE
//! socket whose pair every client of the cache is handed, and a cluster in NO VPC of the account is
//! answered by no resolver a client of it has, so both publish an address of this emulator's own —
//! their nodes are NAMED in the VPC all the same, and those names answer the same plane.
//!
//! The rows span what the rule generalises over: how many nodes a cluster holds, whether they sit
//! in one Availability Zone or across two, which engine the cluster runs, and
//! whether the cluster was placed in a VPC of the account at all.
//!
//! Every assertion goes over a wire or through a register another crate reads: the control-plane
//! reads are `awsQuery` requests through the production router, the node addresses and the subnet
//! CIDRs come from Amazon EC2's OWN `DescribeNetworkInterfaces` / `DescribeSubnets`, and the
//! in-VPC answers come out of the register the DNS of a VPC resolves a resource name through.
//! Nothing sleeps for a span: a cluster is waited for by LOOKING AGAIN at its status.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use service_com_amazonaws_elasticache_amazonelasticachev9::state::ec2_cache_node_interfaces::{
    interface_description, CACHE_INTERFACE_REQUESTER,
};
use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};

use crate::cache_cluster_lifecycle::{
    account_subnet_ids, describe_cluster, poll_cluster_status, subnet_group_params,
};
use crate::harness::{params, Emulator, Reply, TEST_NODE_TYPE};

/// The cache subnet group every placed cluster of this suite sits in.
const SUBNET_GROUP: &str = "cluster-node-name-subnets";

/// One row: the cluster to stand up and the shape its placement has to produce.
struct Row {
    case: &'static str,
    id: &'static str,
    /// What the create sends beside the identity, the node type and the zones.
    extra: &'static [(&'static str, &'static str)],
    /// Which of the cache subnet group's Availability Zones the nodes are asked for, by index:
    /// one index puts every node in that zone, several put the n-th node in the n-th zone, and
    /// none names no zone at all (the row that is in no VPC).
    zones: &'static [usize],
    /// Whether the cluster is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// How many nodes it must end up with.
    nodes: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "two memcached nodes across two zones",
        id: "memcached-cross-az",
        extra: &[("Engine", "memcached"), ("NumCacheNodes", "2")],
        zones: &[0, 1],
        placed: true,
        nodes: 2,
    },
    Row {
        case: "three memcached nodes in one zone",
        id: "memcached-single-az",
        extra: &[("Engine", "memcached"), ("NumCacheNodes", "3")],
        zones: &[0],
        placed: true,
        nodes: 3,
    },
    Row {
        case: "a valkey cluster in the account's VPC",
        id: "valkey-in-vpc",
        extra: &[("Engine", "valkey"), ("NumCacheNodes", "1")],
        zones: &[1],
        placed: true,
        nodes: 1,
    },
    Row {
        case: "a memcached cluster in no VPC of the account",
        id: "memcached-vpc-less",
        extra: &[("Engine", "memcached"), ("NumCacheNodes", "2")],
        zones: &[],
        placed: false,
        nodes: 2,
    },
];

/// Whether the cluster `row` stands up publishes a NAME per node: its nodes are each reached at an
/// endpoint of their own, which is what a Memcached cluster's nodes are (they replicate nothing),
/// and it was placed in a VPC of the account where this emulator answers those names.
fn names_its_nodes(row: &Row) -> bool {
    row.placed
        && row
            .extra
            .iter()
            .any(|(member, value)| *member == "Engine" && *value == "memcached")
}

/// What one node of a cluster reports, as this suite reads it off the control plane's answer.
#[derive(Debug, Clone)]
struct Node {
    cache_node_id: String,
    zone: String,
    /// `CacheNode$Endpoint$Address`: what a client is handed for this node.
    published: String,
}

/// The nodes `DescribeCacheClusters(ShowCacheNodeInfo=true)` reports, in the order it reports
/// them.
fn nodes_of(case: &str, reply: &Reply) -> Vec<Node> {
    let ids = reply.all("CacheNode/CacheNodeId");
    let zones = reply.all("CacheNode/CustomerAvailabilityZone");
    let published = reply.all("CacheNode/Endpoint/Address");
    for (what, column) in [("CustomerAvailabilityZone", &zones), ("Endpoint/Address", &published)] {
        assert_eq!(
            column.len(),
            ids.len(),
            "case {case:?}: every node must report {what}, got {column:?} for {ids:?} in {}",
            reply.body
        );
    }
    (0..ids.len())
        .map(|index| Node {
            cache_node_id: ids[index].to_string(),
            zone: zones[index].to_string(),
            published: published[index].to_string(),
        })
        .collect()
}

/// The private address the interface this service placed for each cache node holds, keyed by the
/// description that says which node it belongs to — read through Amazon EC2's own API.
async fn interface_addresses(emulator: &Emulator) -> BTreeMap<String, Ipv4Addr> {
    let placed_by_elasticache = ::aws_sdk_ec2::types::Filter::builder()
        .name("requester-id")
        .values(CACHE_INTERFACE_REQUESTER)
        .build();
    let described = emulator
        .ec2(crate::harness::REGION)
        .describe_network_interfaces()
        .filters(placed_by_elasticache)
        .send()
        .await
        .expect("EC2 must report the account's network interfaces");
    described
        .network_interfaces()
        .iter()
        .filter_map(|interface| {
            Some((
                interface.description()?.to_string(),
                interface.private_ip_address()?.parse().ok()?,
            ))
        })
        .collect()
}

/// The CIDR block of each subnet of [`SUBNET_GROUP`], by Availability Zone, read through Amazon
/// EC2's own API — the subnets a node of a cluster placed in it is given an address out of.
async fn subnet_cidrs(emulator: &Emulator, subnets: &[String]) -> BTreeMap<String, (Ipv4Addr, u32)> {
    let described = emulator
        .ec2(crate::harness::REGION)
        .describe_subnets()
        .send()
        .await
        .expect("EC2 must report the account's subnets");
    described
        .subnets()
        .iter()
        .filter(|subnet| {
            subnet
                .subnet_id()
                .is_some_and(|id| subnets.iter().any(|wanted| wanted == id))
        })
        .filter_map(|subnet| {
            let (base, prefix) = subnet.cidr_block()?.split_once('/')?;
            Some((
                subnet.availability_zone()?.to_string(),
                (base.parse().ok()?, prefix.parse().ok()?),
            ))
        })
        .collect()
}

/// Whether `address` lies inside the CIDR `base`/`prefix`.
fn inside(address: Ipv4Addr, (base, prefix): (Ipv4Addr, u32)) -> bool {
    let mask = match prefix {
        0 => 0,
        bits => u32::MAX << (32 - bits.min(32)),
    };
    u32::from(address) & mask == u32::from(base) & mask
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

/// The names this service publishes a cluster's endpoints under, read off the stored record so
/// the suite asks the resolver the very names the control plane hands out.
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

/// Stand up the cache subnet group every placed row sits in, and answer the VPC it is in, the
/// subnets it holds and the Availability Zone of each of them.
async fn placement(emulator: &Emulator) -> (String, Vec<String>, Vec<String>) {
    let reported = emulator.account_subnets().await;
    let vpc = reported
        .first()
        .map(|subnet| subnet.vpc.clone())
        .expect("the account must have a subnet to place a cluster in");
    let subnets = account_subnet_ids(emulator).await;
    let held: Vec<String> = subnets[..2].to_vec();
    let zones: Vec<String> = held
        .iter()
        .map(|id| {
            reported
                .iter()
                .find(|subnet| &subnet.id == id)
                .map(|subnet| subnet.zone.clone())
                .expect("every subnet of the group is one the account reported")
        })
        .collect();
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the clusters of this suite sit in",
                &held,
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheSubnetGroup must answer 200, got {} {}",
        created.status, created.body
    );
    (vpc, held, zones)
}

/// Create the cluster of `row` in the zones of `zones` it asks for, and read it back until it
/// reports itself `available`, which is when a client takes its endpoints.
async fn available_cluster(emulator: &Emulator, row: &Row, zones: &[String]) -> Reply {
    let mut pairs = params(&[("CacheClusterId", row.id), ("CacheNodeType", TEST_NODE_TYPE)]);
    pairs.extend(params(row.extra));
    match row.zones {
        [] => {}
        [only] => pairs.extend(params(&[(
            "PreferredAvailabilityZone",
            zones[*only].as_str(),
        )])),
        several => {
            for (position, index) in several.iter().enumerate() {
                pairs.extend(params(&[(
                    format!(
                        "PreferredAvailabilityZones.PreferredAvailabilityZone.{}",
                        position + 1
                    )
                    .as_str(),
                    zones[*index].as_str(),
                )]));
            }
        }
    }
    if row.placed {
        pairs.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let created = emulator.call("CreateCacheCluster", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateCacheCluster must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    poll_cluster_status(emulator, row.case, row.id, state::STATUS_AVAILABLE).await
}

#[tokio::test]
async fn a_clusters_node_endpoints_are_named_by_the_resolver_of_the_vpc_it_sits_in() {
    let emulator = Emulator::new();
    let (vpc, subnets, zones) = placement(&emulator).await;
    let cidrs = subnet_cidrs(&emulator, &subnets).await;
    // Every address any node of the account answers at, so no two nodes share one.
    let mut across: BTreeMap<Ipv4Addr, String> = BTreeMap::new();

    for row in ROWS {
        let described = available_cluster(&emulator, row, &zones).await;
        let nodes = nodes_of(row.case, &described);
        assert_eq!(
            nodes.len(),
            row.nodes,
            "case {:?}: the cluster must report {} node(s), got {nodes:?}",
            row.case,
            row.nodes
        );
        let (configuration_name, node_names) = published_names(&emulator, row.id);

        if !row.placed {
            // The boundary of the rule: a cluster in no VPC of the account is named by no
            // resolver of this emulator, so it keeps the address of this emulator's own that
            // such an endpoint is published at.
            for node in &nodes {
                let parsed: Ipv4Addr = node.published.parse().unwrap_or_else(|_| {
                    panic!(
                        "case {:?}: a cluster in no VPC publishes an address, got {:?}",
                        row.case, node.published
                    )
                });
                assert!(
                    parsed.is_loopback(),
                    "case {:?}: a cluster in no VPC publishes an address of the interface this \
                     emulator's listeners are bound on, got {:?}",
                    row.case,
                    node.published
                );
            }
            for (_, name) in &node_names {
                assert_eq!(
                    answered(&emulator, &vpc, name),
                    Some(InVpcNameAnswer::Nonexistent),
                    "case {:?}: a cluster in no VPC names no node in one",
                    row.case
                );
            }
            continue;
        }

        let placed = interface_addresses(&emulator).await;
        let mut held: BTreeSet<Ipv4Addr> = BTreeSet::new();
        for node in &nodes {
            let name = node_names
                .iter()
                .find(|(id, _)| *id == node.cache_node_id)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the stored cluster must hold node {}",
                        row.case, node.cache_node_id
                    )
                });
            // What the control plane PUBLISHED: for a cluster whose nodes are each reached at an
            // endpoint of their own — a Memcached cluster's — the node's own NAME inside this
            // VPC, which is the value the resolver below is asked about; a Valkey or Redis OSS
            // cluster is one socket whose pair every client of the cache is handed.
            match names_its_nodes(row) {
                true => assert_eq!(
                    node.published, name,
                    "case {:?}: a cluster whose nodes have endpoints of their own publishes the \
                     name its VPC resolves for each, got {:?}",
                    row.case, node.published
                ),
                false => {
                    let parsed: Ipv4Addr = node.published.parse().unwrap_or_else(|_| {
                        panic!(
                            "case {:?}: a cluster served at one socket publishes the pair that \
                             socket answers at, got the name {:?}",
                            row.case, node.published
                        )
                    });
                    assert!(
                        parsed.is_loopback(),
                        "case {:?}: that pair is on the interface this emulator's listeners are \
                         bound on, got {:?}",
                        row.case,
                        node.published
                    );
                }
            }

            // The node's NAME answers with exactly ONE address: the one this node's own
            // interface holds, inside the subnet of the zone the node sits in.
            let answers = resolved(&emulator, row.case, &vpc, &name);
            assert_eq!(
                answers.len(),
                1,
                "case {:?}: {name} must answer with exactly one address, got {answers:?}",
                row.case
            );
            let address = answers[0];
            let interface = placed
                .get(&interface_description(row.id, &node.cache_node_id))
                .copied()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: node {} must hold an interface in the account's network, got \
                         {placed:?}",
                        row.case, node.cache_node_id
                    )
                });
            assert_eq!(
                address, interface,
                "case {:?}: {name} must answer with the address its own interface holds",
                row.case
            );
            let cidr = cidrs.get(&node.zone).copied().unwrap_or_else(|| {
                panic!(
                    "case {:?}: the group must hold a subnet in {}, got {cidrs:?}",
                    row.case, node.zone
                )
            });
            assert!(
                inside(address, cidr),
                "case {:?}: {address} must lie in the subnet of {} ({cidr:?})",
                row.case,
                node.zone
            );
            if let Some(other) = across.insert(address, name.clone()) {
                panic!(
                    "case {:?}: {address} answers for {name} and for {other}",
                    row.case
                );
            }
            held.insert(address);

            // A name under the cluster's zone that names no node of it does not exist.
            let absent = name.replacen(&node.cache_node_id, "9999", 1);
            assert_eq!(
                answered(&emulator, &vpc, &absent),
                Some(InVpcNameAnswer::Nonexistent),
                "case {:?}: {absent} names no node of this cluster",
                row.case
            );
        }

        // The configuration endpoint answers with the cluster's node addresses and no others.
        let configuration = resolved(&emulator, row.case, &vpc, &configuration_name);
        assert_eq!(
            configuration.iter().copied().collect::<BTreeSet<_>>(),
            held,
            "case {:?}: {configuration_name} must answer with the addresses of this cluster's \
             nodes",
            row.case
        );
        // And a name asked in ANOTHER VPC names no node of this one.
        assert_eq!(
            answered(&emulator, "vpc-00000000000000000", &configuration_name),
            Some(InVpcNameAnswer::Nonexistent),
            "case {:?}: {configuration_name} names no node in another VPC",
            row.case
        );
    }
}

#[tokio::test]
async fn a_removed_nodes_name_stops_resolving_and_the_configuration_endpoint_follows() {
    let emulator = Emulator::new();
    let (vpc, _, zones) = placement(&emulator).await;
    let row = &ROWS[0];
    let described = available_cluster(&emulator, row, &zones).await;
    let nodes = nodes_of(row.case, &described);
    assert_eq!(
        nodes.len(),
        2,
        "setup: the cluster must hold two nodes, got {nodes:?}"
    );
    let (configuration_name, node_names) = published_names(&emulator, row.id);
    let removed = nodes[1].cache_node_id.clone();
    let kept = nodes[0].cache_node_id.clone();
    let name_of = |wanted: &str| {
        node_names
            .iter()
            .find(|(id, _)| id == wanted)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| panic!("the stored cluster holds node {wanted}"))
    };
    let kept_address = resolved(&emulator, "before the removal", &vpc, &name_of(&kept));

    let modified = emulator
        .call(
            "ModifyCacheCluster",
            &params(&[
                ("CacheClusterId", row.id),
                ("NumCacheNodes", "1"),
                ("CacheNodeIdsToRemove.CacheNodeId.1", removed.as_str()),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        modified.status, 200,
        "ModifyCacheCluster must answer 200, got {} {}",
        modified.status, modified.body
    );
    poll_cluster_status(
        &emulator,
        "the shrunk cluster",
        row.id,
        state::STATUS_AVAILABLE,
    )
    .await;
    let after = describe_cluster(&emulator, row.id).await;
    assert_eq!(
        nodes_of("the shrunk cluster", &after).len(),
        1,
        "the cluster must hold one node once the removal is through, got {}",
        after.body
    );

    // The removed node's name does not exist any longer, and the configuration endpoint answers
    // only the kept node's address.
    assert_eq!(
        answered(&emulator, &vpc, &name_of(&removed)),
        Some(InVpcNameAnswer::Nonexistent),
        "the removed node's name must stop resolving, got {:?}",
        answered(&emulator, &vpc, &name_of(&removed))
    );
    assert_eq!(
        resolved(&emulator, "after the removal", &vpc, &configuration_name),
        kept_address,
        "the configuration endpoint must answer only the kept node's address"
    );
}
