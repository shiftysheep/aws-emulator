// SPDX-License-Identifier: CC0-1.0

//! WHICH HOST every endpoint a replication-group read publishes names.
//!
//! RULE: `Endpoint` "represents the information required for client programs to connect to a cache
//! node" and its `Address` is "the DNS hostname of the cache node", so every address a read
//! publishes (`NodeGroup$PrimaryEndpoint`, `NodeGroup$ReaderEndpoint`,
//! `NodeGroupMember$ReadEndpoint`, and the `ConfigurationEndpoint` of a group whose keyspace is
//! partitioned) is a host THIS EMULATOR answers at for that endpoint, at the port `Port` reports
//! ("the port number that the cache engine is listening on") — never a name no resolver a client of
//! this emulator has would answer. The published pair is dialled VERBATIM by whoever was handed it
//! and reaches that group's own engine. The name the endpoint answers at inside the VPC the group
//! was placed in stands beside it ([`crate::published_group_endpoints_resolve_in_their_vpc`]),
//! resolved there to the same plane.
//!
//! The rows span what the rule generalises over: whether the group was PLACED in a VPC of the
//! account (the placement that decides whether its nodes are named in one at all), how many
//! members it holds (one, two, three), whether its keyspace is partitioned — a cluster mode
//! enabled group is reached through its own configuration endpoint and publishes no per-member
//! read endpoint — and whether the create named a `Port` of its own or took the engine's default.
//!
//! Every assertion goes over a wire: the reads are `awsQuery` requests through the production
//! router, and each published pair is dialled exactly as it was published, through the register of
//! the data planes this emulator serves ([`crate::cache_data_plane`]) — the vantage point a client
//! of a cache reaches one from. Nothing sleeps for a span: the group is waited for by LOOKING
//! AGAIN at its status.

use std::time::Duration;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, open_in_vpc, Resp};
use crate::harness::{
    assert_published_cache_host, every_pending_change_due_in, params,
    poll_replication_group_available, Emulator, Reply, TEST_NODE_TYPE,
};

/// The cache subnet group the placed groups of this suite sit in.
const SUBNET_GROUP: &str = "endpoint-host-subnets";

/// The `Port` the rows that name one of their own are created with: a port of the range
/// `CreateReplicationGroup$Port` takes ("the port number on which each member of the replication
/// group accepts connections"), chosen away from the engine's default so the published port can be
/// told from it.
const EXPLICIT_PORT: &str = "7001";

/// One row: the group to stand up and the shape of what it must publish.
struct Row {
    case: &'static str,
    /// The `ReplicationGroupId` it is created with.
    id: &'static str,
    /// What the create sends beside the identity, the node type and the engine.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the group is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// The `Port` the create names, or `None` to take the engine's own default.
    port: Option<&'static str>,
    /// Whether the keyspace is partitioned: such a group is reached through its own
    /// `ConfigurationEndpoint` and reports neither role endpoint nor per-member read endpoint.
    sharded: bool,
    /// How many `NodeGroupMember$ReadEndpoint`s the group reports.
    read_endpoints: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "two members in the account's VPC, on a port the create named",
        id: "endpoint-host-two",
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: true,
        port: Some(EXPLICIT_PORT),
        sharded: false,
        read_endpoints: 2,
    },
    Row {
        case: "a single member in the account's VPC, on the engine's default port",
        id: "endpoint-host-one",
        extra: &[("NumCacheClusters", "1")],
        placed: true,
        port: None,
        sharded: false,
        read_endpoints: 1,
    },
    Row {
        case: "three members across two zones, in the account's VPC",
        id: "endpoint-host-three",
        extra: &[
            ("NumCacheClusters", "3"),
            ("AutomaticFailoverEnabled", "true"),
            ("MultiAZEnabled", "true"),
        ],
        placed: true,
        port: None,
        sharded: false,
        read_endpoints: 3,
    },
    Row {
        case: "a partitioned keyspace of two shards, in the account's VPC",
        id: "endpoint-host-sharded",
        extra: &[
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "0"),
        ],
        placed: true,
        port: Some(EXPLICIT_PORT),
        sharded: true,
        read_endpoints: 0,
    },
    Row {
        case: "a group in no VPC of the account",
        id: "endpoint-host-vpc-less",
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: false,
        port: None,
        sharded: false,
        read_endpoints: 2,
    },
];

/// Stand up the cache subnet group the placed rows sit in.
async fn subnet_group(emulator: &Emulator) {
    let subnets = account_subnet_ids(emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the groups of this suite sit in",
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

/// Create the group of `row`, make the transition the clock owes it due, and read it back until it
/// reports `available` — the moment a client takes its endpoints.
async fn available_group(emulator: &Emulator, row: &Row) -> Reply {
    let mut request = params(&[
        ("ReplicationGroupId", row.id),
        ("ReplicationGroupDescription", "a group of this suite"),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", "redis"),
    ]);
    request.extend(params(row.extra));
    if let Some(port) = row.port {
        request.extend(params(&[("Port", port)]));
    }
    if row.placed {
        request.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let created = emulator.call("CreateReplicationGroup", &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateReplicationGroup must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_replication_group_available(emulator, row.case, row.id).await
}

/// Every endpoint `described` publishes, as `(what it is, address, port)`: the two role endpoints
/// of a group whose keyspace is not partitioned or the configuration endpoint of one whose is, and
/// each member's own read endpoint.
fn published_endpoints(row: &Row, described: &Reply) -> Vec<(String, String, String)> {
    let mut endpoints: Vec<(String, String, String)> = Vec::new();
    let group_endpoints: &[(&str, &str)] = match row.sharded {
        true => &[("the configuration endpoint", "ConfigurationEndpoint")],
        false => &[
            ("the writer endpoint", "NodeGroup/PrimaryEndpoint"),
            ("the reader endpoint", "NodeGroup/ReaderEndpoint"),
        ],
    };
    for (what, path) in group_endpoints {
        let [address, port] = ["Address", "Port"].map(|member| {
            described
                .text(&format!("{path}/{member}"))
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: {what} must carry an {member}, got {}",
                        row.case, described.body
                    )
                })
                .to_string()
        });
        endpoints.push(((*what).to_string(), address, port));
    }
    let addresses = described.all("NodeGroupMember/ReadEndpoint/Address");
    let ports = described.all("NodeGroupMember/ReadEndpoint/Port");
    let members = described.all("NodeGroupMember/CacheClusterId");
    assert_eq!(
        (addresses.len(), ports.len()),
        (row.read_endpoints, row.read_endpoints),
        "case {:?}: the group must report {} member read endpoint(s), got {addresses:?} / \
         {ports:?} in {}",
        row.case,
        row.read_endpoints,
        described.body
    );
    for ((member, address), port) in members.iter().zip(addresses).zip(ports) {
        endpoints.push((
            format!("{member}'s read endpoint"),
            address.to_string(),
            port.to_string(),
        ));
    }
    endpoints
}

#[tokio::test]
async fn every_published_group_endpoint_names_a_host_this_emulator_answers_at() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;

    for row in ROWS {
        let described = available_group(&emulator, row).await;
        let endpoints = published_endpoints(row, &described);
        assert!(
            !endpoints.is_empty(),
            "case {:?}: the group must publish an endpoint, got {}",
            row.case,
            described.body
        );

        for (what, address, port) in &endpoints {
            assert_published_cache_host(row.case, what, address);
            let parsed: Option<u16> = port.parse().ok();
            assert!(
                parsed.is_some_and(|port| port > 0),
                "case {:?}: {what} must carry the port the group's members accept connections on, \
                 got {port:?}",
                row.case
            );

            // And the pair is one a client that dials exactly what it was handed reaches this
            // group's own engine at.
            let mut session = open_in_vpc(&emulator, row.case, address, port).await;
            let answered = command(row.case, &mut session, &["PING"]).await;
            assert_eq!(
                answered,
                Resp::Status("PONG".to_string()),
                "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
                row.case
            );
        }

        // The two ROLE endpoints of a group are two endpoints, so a client that writes and a
        // client that reads are not handed one and the same pair.
        if !row.sharded {
            // The group's own endpoints come first ([`published_endpoints`]), the members' after.
            let roles = &endpoints[..2];
            assert_ne!(
                (&roles[0].1, &roles[0].2),
                (&roles[1].1, &roles[1].2),
                "case {:?}: the writer and the reader endpoint must be two pairs, got {roles:?}",
                row.case
            );
        }

        // A published address is stable for the life of the resource: the same read answers the
        // same endpoints, so a client that stored one still holds the address it was handed.
        let again = emulator
            .call(
                "DescribeReplicationGroups",
                &params(&[("ReplicationGroupId", row.id)]),
            )
            .await;
        assert_eq!(
            published_endpoints(row, &again),
            endpoints,
            "case {:?}: a second read must publish the same endpoints",
            row.case
        );
    }
}

#[tokio::test]
async fn a_modify_read_back_publishes_the_same_hosts_as_the_read() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    // The row with a replica and a port of its own: the endpoints a modify's own envelope carries
    // come from the same projection the read does, so they are the same hosts.
    let row = &ROWS[0];
    let described = available_group(&emulator, row).await;
    let read = published_endpoints(row, &described);

    let modified = emulator
        .call(
            "ModifyReplicationGroup",
            &params(&[
                ("ReplicationGroupId", row.id),
                ("ReplicationGroupDescription", "renamed by this suite"),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        modified.status, 200,
        "case {:?}: ModifyReplicationGroup must answer 200, got {} {}",
        row.case, modified.status, modified.body
    );
    for (what, address, port) in published_endpoints(row, &modified) {
        assert_published_cache_host(row.case, &what, &address);
        assert!(
            read.iter()
                .any(|(_, published, served)| *published == address && *served == port),
            "case {:?}: {what} of the modify envelope, {address}:{port}, must be an endpoint the \
             read publishes too, got {read:?}",
            row.case
        );
    }
}
