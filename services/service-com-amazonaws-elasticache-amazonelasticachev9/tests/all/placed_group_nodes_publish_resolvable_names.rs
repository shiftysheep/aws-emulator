// SPDX-License-Identifier: CC0-1.0

//! WHAT a cache placed in a VPC of the account publishes for each of its nodes, and what that
//! VPC's resolver answers for the node's own NAME.
//!
//! RULE: `Endpoint$Address` is "the DNS hostname of the cache node" — the information a client
//! program needs in order to connect — so a MEMBER of a replication group placed in a VPC of the
//! account publishes the node's own DNS NAME, which that VPC's resolver answers with exactly ONE
//! `A` record: the address that node's own interface holds there, inside the CIDR of the subnet of
//! the member's `PreferredAvailabilityZone` and distinct from every other node's. A client INSIDE
//! the VPC that resolves the name reaches the same node's engine the name itself leads to. A cache
//! in NO VPC of the account is named by no resolver of this emulator at all, and a standalone
//! Valkey or Redis OSS cluster is served at one socket whose pair every client of the cache is
//! handed — so both publish an address of this emulator's own instead, carrying the port their
//! engine was configured on.
//!
//! And the endpoint is ONE endpoint per node, whichever operation reports it: the endpoint
//! `DescribeCacheClusters` publishes for a member's node and the `ReadEndpoint`
//! `DescribeReplicationGroups` publishes for that same member are the same host, so a client that
//! reads either reaches the same node.
//!
//! The rows span what the rule generalises over: how many members the group holds, whether its
//! keyspace is partitioned (a cluster mode enabled group reports no per-member read endpoint),
//! whether the group was placed in a VPC of the account at all, and a standalone cluster placed in
//! the same VPC — the endpoint whose pair is its socket's own.
//!
//! Every assertion goes over a wire or through a register another crate reads: the control-plane
//! reads are `awsQuery` requests through the production router, the node addresses and the subnet
//! CIDRs come from Amazon EC2's OWN `DescribeNetworkInterfaces` / `DescribeSubnets`, the in-VPC
//! answers out of the register the DNS of a VPC resolves a resource name through
//! (`service_common::vpc_resource_names`), and every session is opened on the exact published pair.
//! Nothing sleeps for a span: a resource is waited for by LOOKING AGAIN at its status.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};
use state::ec2_cache_node_interfaces::{interface_description, CACHE_INTERFACE_REQUESTER};
use state::vpc_cache_node_names::{group_zone, node_host_in};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, node_endpoint, open_in_vpc, Resp};
use crate::harness::{
    every_pending_change_due_in, params, poll_replication_group_available, poll_until, Emulator,
    Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed caches of this suite sit in.
const SUBNET_GROUP: &str = "published-name-subnets";

/// One row: the cache to stand up and what it has to publish.
struct Row {
    case: &'static str,
    /// The identifier it is created with — a `ReplicationGroupId`, or a `CacheClusterId` for the
    /// standalone row.
    id: &'static str,
    /// What the create sends beside the identity, the node type and the engine.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cache is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// Whether the cache is a replication group; the one standalone row is a cache cluster.
    group: bool,
    /// How many member clusters it runs.
    members: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "three members across two zones, in the account's VPC",
        id: "published-name-three",
        extra: &[
            ("NumCacheClusters", "3"),
            ("AutomaticFailoverEnabled", "true"),
            ("MultiAZEnabled", "true"),
        ],
        placed: true,
        group: true,
        members: 3,
    },
    Row {
        case: "a single member, in the account's VPC",
        id: "published-name-one",
        extra: &[("NumCacheClusters", "1")],
        placed: true,
        group: true,
        members: 1,
    },
    Row {
        case: "a partitioned keyspace of two shards, in the account's VPC",
        id: "published-name-sharded",
        extra: &[
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "1"),
            ("AutomaticFailoverEnabled", "true"),
        ],
        placed: true,
        group: true,
        members: 4,
    },
    Row {
        case: "a group in no VPC of the account",
        id: "published-name-vpc-less",
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: false,
        group: true,
        members: 2,
    },
    Row {
        case: "a standalone cluster in the account's VPC",
        id: "published-name-standalone",
        extra: &[("NumCacheNodes", "1")],
        placed: true,
        group: false,
        members: 1,
    },
];

/// Stand up the cache subnet group every placed row sits in, and answer the VPC it is in beside
/// the subnets it holds.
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

/// Create the cache of `row`, make the transition the clock owes it due, and read it back until
/// it reports itself `available` — the moment a client takes its endpoints.
async fn available_cache(emulator: &Emulator, row: &Row) -> Reply {
    let identity = match row.group {
        true => "ReplicationGroupId",
        false => "CacheClusterId",
    };
    let mut request = params(&[
        (identity, row.id),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", "redis"),
    ]);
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
                |reply| reply.text("CacheClusterStatus") == Some(state::STATUS_AVAILABLE),
            )
            .await
        }
    }
}

/// The private address the interface this service placed for each node holds in the account's
/// VPC, by the description that interface carries, read through `ec2:DescribeNetworkInterfaces`.
async fn interface_addresses(emulator: &Emulator) -> BTreeMap<String, Ipv4Addr> {
    let placed_by_elasticache = ::aws_sdk_ec2::types::Filter::builder()
        .name("requester-id")
        .values(CACHE_INTERFACE_REQUESTER)
        .build();
    let described = emulator
        .ec2(REGION)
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

/// The addresses the DNS of the VPC `vpc_id` answers `name` with, out of the register its
/// resolvers read a resource name through.
fn resolved(emulator: &Emulator, case: &str, vpc_id: &str, name: &str) -> Vec<Ipv4Addr> {
    let answered = VpcResourceNameRegister::of(&**emulator.engine())
        .expect("the engine vends the register of in-VPC resource names")
        .answer(vpc_id, name);
    match answered {
        Some(InVpcNameAnswer::Addresses(addresses)) => addresses,
        other => panic!(
            "case {case:?}: the VPC's resolver must answer {name} with the address of the node it \
             names, got {other:?}"
        ),
    }
}

/// One member of a group, as the control plane reports it.
struct Member {
    cache_cluster_id: String,
    cache_node_id: String,
    zone: String,
    /// `NodeGroupMember$ReadEndpoint$Address`, for a group that reports one.
    read_endpoint: Option<String>,
}

/// The members `described` reports, in the order it reports them.
fn members_of(row: &Row, described: &Reply) -> Vec<Member> {
    if !row.group {
        // A standalone cluster is its own one member, named by the cluster it is.
        return vec![Member {
            cache_cluster_id: row.id.to_string(),
            cache_node_id: described
                .text("CacheNodes/CacheNode/CacheNodeId")
                .unwrap_or("0001")
                .to_string(),
            zone: described
                .text("PreferredAvailabilityZone")
                .unwrap_or_default()
                .to_string(),
            read_endpoint: None,
        }];
    }
    let clusters = described.all("NodeGroupMember/CacheClusterId");
    let nodes = described.all("NodeGroupMember/CacheNodeId");
    let zones = described.all("NodeGroupMember/PreferredAvailabilityZone");
    let read_endpoints = described.all("NodeGroupMember/ReadEndpoint/Address");
    assert_eq!(
        (clusters.len(), nodes.len(), zones.len()),
        (row.members, row.members, row.members),
        "case {:?}: the group must report {} members carrying a cluster, a node and a zone, got \
         {}",
        row.case,
        row.members,
        described.body
    );
    (0..row.members)
        .map(|index| Member {
            cache_cluster_id: clusters[index].to_string(),
            cache_node_id: nodes[index].to_string(),
            zone: zones[index].to_string(),
            read_endpoint: read_endpoints.get(index).map(|host| (*host).to_string()),
        })
        .collect()
}

#[tokio::test]
async fn a_placed_members_node_is_published_at_an_own_address_and_named_by_its_vpc() {
    let emulator = Emulator::new();
    let (vpc, subnets) = placement(&emulator).await;
    let cidrs = subnet_cidrs(&emulator, &subnets).await;
    // Every host any node of the account is published at, so no two nodes share one.
    let mut across: BTreeMap<String, String> = BTreeMap::new();

    for row in ROWS {
        let described = available_cache(&emulator, row).await;
        let members = members_of(row, &described);
        let placed = interface_addresses(&emulator).await;
        let zone = row.group.then(|| {
            emulator.with_state(|store| {
                group_zone(
                    store
                        .replication_groups
                        .get(row.id)
                        .expect("the group this suite created is stored"),
                )
            })
        });

        for member in &members {
            let what = format!("{}'s node endpoint", member.cache_cluster_id);
            // The endpoint the control plane publishes for that node, read exactly as a client
            // reads it.
            let (address, port) =
                node_endpoint(&emulator, row.case, &member.cache_cluster_id).await;
            // ONE name per node, whichever operation reports it: a member's `ReadEndpoint` and
            // its cluster's node endpoint are the same host.
            if let Some(read_endpoint) = member.read_endpoint.as_deref() {
                assert_eq!(
                    read_endpoint, address,
                    "case {:?}: {what} and the member's ReadEndpoint must name the same node, \
                     got {read_endpoint:?} and {address:?}",
                    row.case
                );
            }
            assert_eq!(
                across.insert(address.clone(), what.clone()),
                None,
                "case {:?}: {what} is {address:?}, which another node of the account already \
                 publishes",
                row.case
            );

            // What is PUBLISHED for a node AWS gives an endpoint of its own in the account's VPC
            // — a member of a replication group — is the NAME that VPC's own resolver answers
            // for it; a standalone Valkey or Redis OSS cluster is one socket whose pair every
            // client of the cache is handed, and a cache in no VPC of the account is named by no
            // resolver a client of it has, so both publish an address of this emulator's own.
            {
                let named = row.placed && row.group;
                let parsed = address.parse::<::std::net::IpAddr>();
                assert_eq!(
                    parsed.is_err(),
                    named,
                    "case {:?}: {what} is {address:?}; a member of a group in a VPC of the \
                     account publishes the DNS name that VPC resolves for the node, and every \
                     other cache publishes an address of this emulator's own",
                    row.case
                );
                assert!(
                    ::service_common::data_plane_addressing::names_the_loopback_interface(
                        &address
                    ),
                    "case {:?}: {what} must be a host this emulator answers at, got {address:?}",
                    row.case
                );
                if let Ok(parsed) = parsed {
                    assert!(
                        parsed.is_loopback(),
                        "case {:?}: {what} must be on the interface this emulator's listeners are \
                         bound on, got {address:?}",
                        row.case
                    );
                }
            }

            // A member of a group placed in the account's VPC is NAMED there BESIDE that address:
            // the name that VPC's resolver answers for the node, with exactly one address — the one
            // this node's own interface holds, inside the subnet of the zone the node sits in. A
            // cache in no VPC of the account is named by no resolver of this emulator at all.
            if row.placed && row.group {
                let zone = zone.as_deref().expect("a group row carries a zone");
                let name = node_host_in(zone, &member.cache_cluster_id, &member.cache_node_id);
                let answers = resolved(&emulator, row.case, &vpc, &name);
                assert_eq!(
                    answers.len(),
                    1,
                    "case {:?}: {name} must answer with exactly one address, got {answers:?}",
                    row.case
                );
                let held = placed
                    .get(&interface_description(
                        &member.cache_cluster_id,
                        &member.cache_node_id,
                    ))
                    .copied();
                assert_eq!(
                    held,
                    Some(answers[0]),
                    "case {:?}: {name} must answer with the address this node's own interface \
                     holds in {vpc}, got {:?}",
                    row.case,
                    answers[0]
                );
                let cidr = cidrs.get(&member.zone).copied().unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the account must have a subnet in {}",
                        row.case, member.zone
                    )
                });
                assert!(
                    inside(answers[0], cidr),
                    "case {:?}: {name} must answer inside the CIDR {}/{} of the subnet of {}, got \
                     {}",
                    row.case,
                    cidr.0,
                    cidr.1,
                    member.zone,
                    answers[0]
                );
            }

            // And the published pair is one a client inside the VPC really reaches that node's
            // own engine at, dialled exactly as it was published.
            let mut session = open_in_vpc(&emulator, row.case, &address, &port).await;
            let answered = command(row.case, &mut session, &["PING"]).await;
            assert_eq!(
                answered,
                Resp::Status("PONG".to_string()),
                "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
                row.case
            );
        }
    }
}
