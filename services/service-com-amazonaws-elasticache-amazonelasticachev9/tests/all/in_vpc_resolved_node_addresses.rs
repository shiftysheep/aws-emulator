// SPDX-License-Identifier: CC0-1.0

//! WHAT a client inside a cache's VPC gets when it resolves the endpoint it was handed, and
//! whether the ADDRESS that resolution answers serves the cache.
//!
//! RULE: an endpoint of a cache that AWS addresses PER NODE — a replication group's members and
//! its two role endpoints, a Memcached cluster's nodes and its `.cfg` configuration endpoint — is
//! published at an ADDRESS this emulator answers at (`Endpoint$Address`, "the DNS hostname of the
//! cache node"), because a client dials exactly what it was handed. For a cache placed in a VPC of
//! the account that VPC's own resolver answers a NAME for each of those endpoints beside it: a
//! node's name answers exactly ONE `A` record, the private address the node's own interface holds in
//! the subnet of the node's Availability Zone and distinct per node; and this emulator ACCEPTS the
//! cache's connections at that address and port, so a client that resolves the name and
//! dials the answer is served by that node's own engine. A cache in no VPC of the account is named
//! by no resolver of this emulator, and the address it publishes is all there is.
//!
//! The rows span what the rule generalises over: the kind of cache whose nodes carry per-node
//! endpoints (a replication group of several members across two zones, a Memcached cluster of
//! several nodes), the wire its clients speak (RESP, the Memcached text protocol), how many nodes
//! it holds, and the boundary — a cache in no VPC of the account.
//!
//! Every assertion goes over a wire or through a register another crate reads: the control-plane
//! reads are `awsQuery` requests through the production router, the subnet CIDRs and the node
//! addresses come from Amazon EC2's OWN `DescribeSubnets` / `DescribeNetworkInterfaces`, the
//! resolution comes out of the register the DNS of a VPC answers a resource name through
//! (`service_common::vpc_resource_names`), and every session is opened through the register of the
//! planes this emulator serves, exactly as the code of a function attached to that VPC opens one.
//! Nothing sleeps for a span: a cache is waited for by LOOKING AGAIN at its status.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, open_in_vpc, Resp};
use crate::harness::{
    every_pending_change_due_in, params, poll_replication_group_available, poll_until, Emulator,
    Reply, REGION, TEST_NODE_TYPE,
};
use crate::memcached_data_plane::talk;

/// The cache subnet group the placed caches of this suite sit in.
const SUBNET_GROUP: &str = "resolved-address-subnets";

/// Which wire a row's cache answers, which is the protocol this suite speaks to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wire {
    /// The RESP wire a Valkey or Redis OSS cache answers.
    Resp,
    /// The Memcached text protocol.
    Memcached,
}

/// One row: the cache to stand up, and what its nodes have to resolve to.
struct Row {
    case: &'static str,
    /// The identifier it is created with — a `ReplicationGroupId` for a group, a `CacheClusterId`
    /// for a cluster.
    id: &'static str,
    /// What the create sends beside the identity, the node type and the engine.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cache is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// Whether the cache is a replication group; the other rows are cache clusters.
    group: bool,
    /// The wire its clients speak.
    wire: Wire,
    /// How many nodes carrying an endpoint of their own it must end up with.
    nodes: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "three members of a replication group across two zones",
        id: "resolved-group-three",
        extra: &[
            ("Engine", "redis"),
            ("NumCacheClusters", "3"),
            ("AutomaticFailoverEnabled", "true"),
            ("MultiAZEnabled", "true"),
        ],
        placed: true,
        group: true,
        wire: Wire::Resp,
        nodes: 3,
    },
    Row {
        case: "a single-member replication group",
        id: "resolved-group-one",
        extra: &[
            ("Engine", "valkey"),
            ("NumCacheClusters", "1"),
            ("TransitEncryptionEnabled", "false"),
        ],
        placed: true,
        group: true,
        wire: Wire::Resp,
        nodes: 1,
    },
    Row {
        case: "a two-node memcached cluster",
        id: "resolved-memcached-two",
        extra: &[("Engine", "memcached"), ("NumCacheNodes", "2")],
        placed: true,
        group: false,
        wire: Wire::Memcached,
        nodes: 2,
    },
    Row {
        case: "a replication group in no VPC of the account",
        id: "resolved-group-vpc-less",
        extra: &[("Engine", "redis"), ("NumCacheClusters", "2")],
        placed: false,
        group: true,
        wire: Wire::Resp,
        nodes: 2,
    },
];

/// One node of a row's cache, as the control plane reports it.
struct Node {
    /// The member cluster the node belongs to, which is the row's own id for a cluster.
    cache_cluster_id: String,
    cache_node_id: String,
    /// The Availability Zone the node sits in, whose subnet its address has to come out of.
    zone: String,
    /// `Endpoint$Address` — what a client is handed for this node.
    published: String,
    /// `Endpoint$Port`.
    port: String,
    /// `NodeGroupMember$CurrentRole` for a member of a replication group, and empty for a node of
    /// a cluster, which holds no role.
    role: String,
}

/// Stand up the cache subnet group the placed rows sit in, and answer the VPC it is in.
async fn placement(emulator: &Emulator) -> (String, Vec<String>) {
    let reported = emulator.account_subnets().await;
    let vpc = reported
        .first()
        .map(|subnet| subnet.vpc.clone())
        .expect("the account must have a subnet to place a cache in");
    let subnets = account_subnet_ids(emulator).await;
    let held: Vec<String> = subnets[..2].to_vec();
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the caches of this suite sit in",
                &held,
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheSubnetGroup must answer 200, got {} {}",
        created.status, created.body
    );
    (vpc, held)
}

/// Create the cache of `row`, make the transition the clock owes it due, and read it back until it
/// reports itself available — the moment a client takes its endpoints.
async fn available_cache(emulator: &Emulator, row: &Row) -> Reply {
    let identity = match row.group {
        true => "ReplicationGroupId",
        false => "CacheClusterId",
    };
    let mut request = params(&[(identity, row.id), ("CacheNodeType", TEST_NODE_TYPE)]);
    if row.group {
        request.extend(params(&[(
            "ReplicationGroupDescription",
            "a cache of this suite",
        )]));
    }
    request.extend(params(row.extra));
    if row.placed {
        request.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let action = match row.group {
        true => "CreateReplicationGroup",
        false => "CreateCacheCluster",
    };
    let created = emulator.call(action, &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: {action} must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    every_pending_change_due_in(emulator, Duration::ZERO);
    match row.group {
        true => poll_replication_group_available(emulator, row.case, row.id).await,
        false => {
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
    }
}

/// The nodes of a GROUP, read off `DescribeReplicationGroups`.
fn group_nodes(row: &Row, described: &Reply) -> Vec<Node> {
    let clusters = described.all("NodeGroupMember/CacheClusterId");
    let ids = described.all("NodeGroupMember/CacheNodeId");
    let zones = described.all("NodeGroupMember/PreferredAvailabilityZone");
    let addresses = described.all("NodeGroupMember/ReadEndpoint/Address");
    let ports = described.all("NodeGroupMember/ReadEndpoint/Port");
    let roles = described.all("NodeGroupMember/CurrentRole");
    assert_eq!(
        (clusters.len(), ids.len(), zones.len(), addresses.len()),
        (row.nodes, row.nodes, row.nodes, row.nodes),
        "case {:?}: the group must report {} members carrying a cluster, a node, a zone and a \
         read endpoint, got {}",
        row.case,
        row.nodes,
        described.body
    );
    (0..row.nodes)
        .map(|index| Node {
            cache_cluster_id: clusters[index].to_string(),
            cache_node_id: ids[index].to_string(),
            zone: zones[index].to_string(),
            published: addresses[index].to_string(),
            port: ports[index].to_string(),
            role: roles.get(index).map(|role| (*role).to_string()).unwrap_or_default(),
        })
        .collect()
}

/// The nodes of a CLUSTER, read off `DescribeCacheClusters(ShowCacheNodeInfo=true)`.
fn cluster_nodes(row: &Row, described: &Reply) -> Vec<Node> {
    let ids = described.all("CacheNode/CacheNodeId");
    let zones = described.all("CacheNode/CustomerAvailabilityZone");
    let addresses = described.all("CacheNode/Endpoint/Address");
    let ports = described.all("CacheNode/Endpoint/Port");
    assert_eq!(
        (ids.len(), zones.len(), addresses.len()),
        (row.nodes, row.nodes, row.nodes),
        "case {:?}: the cluster must report {} node(s) carrying a zone and an endpoint, got {}",
        row.case,
        row.nodes,
        described.body
    );
    (0..row.nodes)
        .map(|index| Node {
            cache_cluster_id: row.id.to_string(),
            cache_node_id: ids[index].to_string(),
            zone: zones[index].to_string(),
            published: addresses[index].to_string(),
            port: ports[index].to_string(),
            role: String::new(),
        })
        .collect()
}

/// The nodes of the cache `row` stands up, however that kind of cache reports them.
fn nodes_of(row: &Row, described: &Reply) -> Vec<Node> {
    match row.group {
        true => group_nodes(row, described),
        false => cluster_nodes(row, described),
    }
}

/// The CIDR block of each subnet the placed caches sit in, by Availability Zone, read through
/// `ec2:DescribeSubnets`.
async fn subnet_cidrs(emulator: &Emulator, subnets: &[String]) -> BTreeMap<String, (Ipv4Addr, u32)> {
    let described = emulator
        .ec2(REGION)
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

/// What the DNS of the VPC `vpc_id` answers for `name`, out of the register its resolvers read a
/// resource name through.
fn answered(emulator: &Emulator, vpc_id: &str, name: &str) -> Option<InVpcNameAnswer> {
    VpcResourceNameRegister::of(&**emulator.engine())
        .expect("the engine vends the register of in-VPC resource names")
        .answer(vpc_id, name)
}

/// The ONE address the VPC `vpc_id` answers the in-VPC name `name` with.
fn resolved_address(emulator: &Emulator, case: &str, vpc_id: &str, name: &str) -> Ipv4Addr {
    match answered(emulator, vpc_id, name) {
        Some(InVpcNameAnswer::Addresses(addresses)) if addresses.len() == 1 => addresses[0],
        other => panic!(
            "case {case:?}: {name} must answer with exactly one address inside {vpc_id}, got \
             {other:?}"
        ),
    }
}

/// The NAME the DNS of the cache's VPC answers for `node`, composed through the service's own one
/// reading of it: the name a client INSIDE that VPC resolves, which stands beside the ADDRESS the
/// control plane publishes for the node.
fn in_vpc_name_of(emulator: &Emulator, row: &Row, node: &Node) -> String {
    emulator.with_state(|store| match row.group {
        true => {
            let group = store
                .replication_groups
                .get(row.id)
                .unwrap_or_else(|| panic!("the group {} this suite created is stored", row.id));
            state::vpc_cache_node_names::node_host(
                group,
                &node.cache_cluster_id,
                &node.cache_node_id,
            )
        }
        false => {
            let cluster = store
                .cache_clusters
                .get(row.id)
                .unwrap_or_else(|| panic!("the cluster {} this suite created is stored", row.id));
            state::vpc_cache_node_names::cluster_node_host(cluster, &node.cache_node_id)
        }
    })
}

/// The names the DNS of the cache's VPC answers for the endpoints of the CACHE itself, as
/// `(what, name)`: the two role names of a cluster mode disabled replication group, and the
/// configuration name of a Memcached cluster.
fn in_vpc_cache_endpoint_names(emulator: &Emulator, row: &Row) -> Vec<(String, String)> {
    emulator.with_state(|store| match row.group {
        true => {
            let group = store
                .replication_groups
                .get(row.id)
                .unwrap_or_else(|| panic!("the group {} this suite created is stored", row.id));
            vec![
                (
                    "the writer endpoint".to_string(),
                    state::vpc_cache_node_names::role_host(
                        group,
                        state::vpc_cache_node_names::WRITER_LABEL,
                    ),
                ),
                (
                    "the reader endpoint".to_string(),
                    state::vpc_cache_node_names::role_host(
                        group,
                        state::vpc_cache_node_names::READER_LABEL,
                    ),
                ),
            ]
        }
        false => {
            let cluster = store
                .cache_clusters
                .get(row.id)
                .unwrap_or_else(|| panic!("the cluster {} this suite created is stored", row.id));
            vec![(
                "the configuration endpoint".to_string(),
                state::vpc_cache_node_names::configuration_host(cluster),
            )]
        }
    })
}

#[tokio::test]
async fn a_published_address_is_dialable_and_the_in_vpc_name_resolves_to_an_in_zone_address() {
    let emulator = Emulator::new();
    let (vpc, subnets) = placement(&emulator).await;
    let cidrs = subnet_cidrs(&emulator, &subnets).await;
    // Every address any node of the account answers at, so no two nodes share one.
    let mut across: BTreeMap<Ipv4Addr, String> = BTreeMap::new();

    for row in ROWS {
        let described = available_cache(&emulator, row).await;
        let nodes = nodes_of(row, &described);

        for node in &nodes {
            let what = format!("{}'s node {}", node.cache_cluster_id, node.cache_node_id);
            if !row.placed {
                // The boundary of the rule: a cache in no VPC of the account is named by no
                // resolver of this emulator, so what it publishes is an address of this
                // emulator's own and nothing of this service answers a name for it.
                let published: Ipv4Addr = node.published.parse().unwrap_or_else(|_| {
                    panic!(
                        "case {:?}: {what} is in no VPC of the account, so it publishes an \
                         address this emulator answers at, got {:?}",
                        row.case, node.published
                    )
                });
                assert!(
                    published.is_loopback(),
                    "case {:?}: {what} must publish an address of the interface this emulator's \
                     listeners are bound on, got {published}",
                    row.case
                );
                continue;
            }

            // What a client is handed for a node of a STANDALONE cluster placed in the VPC is the
            // NAME that VPC answers for it — `Endpoint$Address` is "the DNS hostname of the cache
            // node", and this emulator serves that name as an address the node's own plane answers
            // at, so the value handed over is dialable as it stands (the suite that dials it,
            // `published_cache_endpoints_are_served_pairs`, holds that half). A MEMBER of a
            // replication group is published at an ADDRESS of this emulator's own, with the name
            // its group's zone carries standing beside it. Either way that name resolves to exactly
            // one address: the one this node's own interface holds, inside the subnet of its zone.
            let name = in_vpc_name_of(&emulator, row, node);
            match row.group {
                false => assert_eq!(
                    node.published, name,
                    "case {:?}: {what} must publish the name its VPC resolves for it, got {:?}",
                    row.case, node.published
                ),
                true => {
                    let published: Ipv4Addr = node.published.parse().unwrap_or_else(|_| {
                        panic!(
                            "case {:?}: {what} publishes an address a client dials, got the name \
                             {:?}",
                            row.case, node.published
                        )
                    });
                    assert!(
                        published.is_loopback(),
                        "case {:?}: {what} must publish an address of the interface this \
                         emulator's listeners are bound on, got {published}",
                        row.case
                    );
                }
            }
            let address = resolved_address(&emulator, row.case, &vpc, &name);
            let cidr = cidrs.get(&node.zone).copied().unwrap_or_else(|| {
                panic!(
                    "case {:?}: the account must hold a subnet in {}, got {cidrs:?}",
                    row.case, node.zone
                )
            });
            assert!(
                inside(address, cidr),
                "case {:?}: {name} answers {address}, which is outside the CIDR {}/{} of the \
                 subnet of {}",
                row.case,
                cidr.0,
                cidr.1,
                node.zone
            );
            if let Some(other) = across.insert(address, what.clone()) {
                panic!(
                    "case {:?}: {address} answers for {what} and for {other}",
                    row.case
                );
            }

            // And a client that RESOLVED the published name and dialled the answer reaches this
            // very node's engine: the address the VPC handed it is one this emulator accepts the
            // cache's connections at.
            let dialled = address.to_string();
            match row.wire {
                Wire::Resp => {
                    let mut session =
                        open_in_vpc(&emulator, row.case, &dialled, &node.port).await;
                    let answered = command(row.case, &mut session, &["PING"]).await;
                    assert_eq!(
                        answered,
                        Resp::Status("PONG".to_string()),
                        "case {:?}: {what}, dialled at the address its name resolved to \
                         ({dialled}:{}), must answer PING, got {answered:?}",
                        row.case,
                        node.port
                    );
                    // The keyspace behind that address is the CACHE's own: what a write at the
                    // member holding the primary role stored is what every member answers, which
                    // is what makes the address one of this cache and of no other.
                    let key = format!("resolved-{}", row.id);
                    if node.role != "replica" {
                        let stored =
                            command(row.case, &mut session, &["SET", &key, row.id]).await;
                        assert_eq!(
                            stored,
                            Resp::Status("OK".to_string()),
                            "case {:?}: {what} holds the primary role, so it must take a write at \
                             {dialled}, got {stored:?}",
                            row.case
                        );
                    }
                    let read = command(row.case, &mut session, &["GET", &key]).await;
                    assert_eq!(
                        read,
                        Resp::Bulk(row.id.to_string()),
                        "case {:?}: {what} must answer what was written to this cache, got \
                         {read:?} at {dialled}",
                        row.case
                    );
                }
                Wire::Memcached => {
                    let mut session =
                        open_in_vpc(&emulator, row.case, &dialled, &node.port).await;
                    // Its own items, held by this node alone: what it stores it reads back.
                    let key = format!("resolved-{}", node.cache_node_id);
                    let stored = talk(
                        row.case,
                        &what,
                        &mut session,
                        &format!("set {key} 0 60 5\r\nhello\r\n"),
                    )
                    .await;
                    assert_eq!(
                        stored, "STORED\r\n",
                        "case {:?}: {what}, dialled at the address its name resolved to \
                         ({dialled}:{}), must store an item",
                        row.case, node.port
                    );
                    let read = talk(row.case, &what, &mut session, &format!("get {key}\r\n")).await;
                    assert_eq!(
                        read,
                        format!("VALUE {key} 0 5\r\nhello\r\nEND\r\n"),
                        "case {:?}: {what} must answer the item it stored at {dialled}",
                        row.case
                    );
                }
            }
        }

        if !row.placed {
            continue;
        }

        // The endpoints of the CACHE rather than of a node are published and resolved the same
        // way: a STANDALONE cluster's configuration endpoint carries the name its VPC resolves for
        // it, a group's role endpoints are published at an address of this emulator's own, and the
        // name the VPC answers for either — a group's two roles, a Memcached cluster's
        // configuration endpoint — answers addresses of the cache's own nodes and of no others.
        let addresses: Vec<Ipv4Addr> = nodes
            .iter()
            .map(|node| {
                let name = in_vpc_name_of(&emulator, row, node);
                resolved_address(&emulator, row.case, &vpc, &name)
            })
            .collect();
        let named = in_vpc_cache_endpoint_names(&emulator, row);
        for (what, published) in cache_endpoints(row, &described) {
            if !row.group {
                assert!(
                    named.iter().any(|(_, name)| *name == published),
                    "case {:?}: {what} must be published at the name its VPC resolves for it, got \
                     {published:?} beside {named:?}",
                    row.case
                );
                continue;
            }
            let parsed: Ipv4Addr = published.parse().unwrap_or_else(|_| {
                panic!(
                    "case {:?}: {what} must be published at an address a client dials, got the \
                     name {published:?}",
                    row.case
                )
            });
            assert!(
                parsed.is_loopback(),
                "case {:?}: {what} must be published at an address of the interface this \
                 emulator's listeners are bound on, got {published}",
                row.case
            );
        }
        for (what, name) in named {
            let answered = answered(&emulator, &vpc, &name);
            let Some(InVpcNameAnswer::Addresses(answered)) = answered else {
                panic!(
                    "case {:?}: {what} ({name}) must answer the addresses of the cache's own \
                     nodes, got {answered:?}",
                    row.case
                )
            };
            assert!(
                !answered.is_empty() && answered.iter().all(|answer| addresses.contains(answer)),
                "case {:?}: {what} ({name}) answers {answered:?}, which is not among this \
                 cache's own node addresses {addresses:?}",
                row.case
            );
        }
    }
}

/// The endpoints of the CACHE itself that `described` publishes, as `(what, address)`: the two role
/// endpoints of a cluster mode disabled replication group, and the configuration endpoint of a
/// Memcached cluster.
fn cache_endpoints(row: &Row, described: &Reply) -> Vec<(String, String)> {
    let members: &[(&str, &str)] = match row.group {
        true => &[
            ("the writer endpoint", "NodeGroup/PrimaryEndpoint/Address"),
            ("the reader endpoint", "NodeGroup/ReaderEndpoint/Address"),
        ],
        false => &[(
            "the configuration endpoint",
            "CacheCluster/ConfigurationEndpoint/Address",
        )],
    };
    members
        .iter()
        .map(|(what, path)| {
            let published = described.text(path).unwrap_or_else(|| {
                panic!(
                    "case {:?}: the cache must publish {what}, got {}",
                    row.case, described.body
                )
            });
            ((*what).to_string(), published.to_string())
        })
        .collect()
}
