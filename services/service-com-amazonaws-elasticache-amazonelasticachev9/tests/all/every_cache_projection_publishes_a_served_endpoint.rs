// SPDX-License-Identifier: CC0-1.0

//! WHICH HOST the endpoints of a cache name, WHICHEVER operation projected that cache.
//!
//! RULE: `Endpoint` "represents the information required for client programs to connect to a cache
//! node", its `Address` is "the DNS hostname of the cache node" and its `Port` "the port number
//! that the cache engine is listening on", so EVERY endpoint a response projects for a cache this
//! emulator serves an engine for — whatever member of whatever shape carries it, and whether the
//! answer came from a read or from the read-back a mutation echoes — is a pair a connection to that
//! cache's engine is ACCEPTED at, dialled exactly as published: an address THIS EMULATOR answers at
//! for that endpoint, carrying the port that cache's engine accepts connections on, never a name
//! this service composed in a zone of its own. One endpoint of one cache has ONE value, so the
//! operations that project the same cache publish the same pairs, and the two views of a single
//! node — a group's `NodeGroupMember$ReadEndpoint` and that member cluster's `CacheNode$Endpoint`
//! — are one value and not two.
//!
//! This suite's axis is the OPERATION, which is the axis the sibling suites hold fixed: they span
//! the shapes a cache can take and read every one of them through `DescribeReplicationGroups` /
//! `DescribeCacheClusters` ([`crate::replication_group_endpoints_address_this_emulator`],
//! [`crate::published_group_endpoint_is_an_own_address`],
//! [`crate::published_node_endpoint_is_an_own_address`]), while this one takes two caches and
//! drives every operation that echoes one — the create, the read, a modify, a failover, a reboot
//! and the delete acknowledgement — because each of those handlers answers from the same endpoint
//! projection and a copy that re-derived a host of its own would diverge only there.
//!
//! The endpoints are not named by path: every `Address`/`Port` pair the envelope carries under a
//! member whose name ends in `Endpoint` is taken, so an endpoint member this suite does not know
//! about is still judged by the rule.
//!
//! An engine this emulator serves a different WIRE for (Memcached) is served one socket per node,
//! so each of its endpoints is published at an address of its own, which is
//! [`crate::published_node_endpoint_is_an_own_address`]'s boundary row and not this suite's
//! subject; every cache here runs an engine this emulator serves a RESP wire for.
//!
//! Every assertion goes over a wire: the control plane is driven through the production router, and
//! each published pair is dialled exactly as published through the register of the data planes this
//! emulator serves ([`crate::cache_data_plane`]) — the vantage point a cache endpoint is reachable
//! from. Nothing sleeps for a span: a cache is waited for by LOOKING AGAIN at its status.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, open_in_vpc, Resp};
use crate::harness::{
    assert_published_cache_host, every_pending_change_due_in, params,
    poll_replication_group_available, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the caches of this suite sit in, which puts them in the account's VPC.
const SUBNET_GROUP: &str = "every-projection-subnets";

/// The `Port` the group of this suite is created with: a port of the range
/// `CreateReplicationGroup$Port` takes ("the port number on which each member of the replication
/// group accepts connections"), named so the create is one that configured a port of its own.
const GROUP_PORT: &str = "7011";

/// The `Port` the standalone cluster of this suite is created with; see [`GROUP_PORT`].
const CLUSTER_PORT: &str = "7012";

/// One published endpoint, as a client reads it: where it was serialized, and the pair it carries.
type Published = (String, String, String);

/// Every endpoint `reply` carries, as `(the element path the endpoint was serialized at, address,
/// port)`.
///
/// Read off the envelope by SHAPE rather than by a list of member names: an `Endpoint` structure is
/// an `Address` and a `Port` under a member whose name ends in `Endpoint` (`ConfigurationEndpoint`,
/// `PrimaryEndpoint`, `ReaderEndpoint`, `ReadEndpoint`, a cache node's own `Endpoint`), so an
/// operation that publishes an endpoint member this suite was not written for is judged all the
/// same.
fn published_endpoints(reply: &Reply) -> Vec<Published> {
    let mut members: BTreeMap<&str, (Vec<&str>, Vec<&str>)> = BTreeMap::new();
    for (path, text) in &reply.nodes {
        let Some((member, leaf)) = path.rsplit_once('/') else {
            continue;
        };
        if !member
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .ends_with("Endpoint")
        {
            continue;
        }
        let carried = members.entry(member).or_default();
        match leaf {
            "Address" => carried.0.push(text),
            "Port" => carried.1.push(text),
            _ => {}
        }
    }
    let mut endpoints: Vec<Published> = Vec::new();
    for (member, (addresses, ports)) in members {
        assert_eq!(
            addresses.len(),
            ports.len(),
            "{member} must carry an Address and a Port per endpoint, got {addresses:?} / {ports:?} \
             in {}",
            reply.body
        );
        for (address, port) in addresses.into_iter().zip(ports) {
            endpoints.push((member.to_string(), address.to_string(), port.to_string()));
        }
    }
    endpoints
}

/// The pairs `reply` published, without the paths they were serialized at: what a client would dial.
fn published_pairs(reply: &Reply) -> BTreeSet<(String, String)> {
    published_endpoints(reply)
        .into_iter()
        .map(|(_, address, port)| (address, port))
        .collect()
}

/// Assert every endpoint `reply` carries is a pair this emulator answers at for that endpoint: a
/// host it answers on, and the PORT that cache's engine accepts connections on — which is the port
/// every endpoint of the cache carries and the port a client dials.
///
/// `where_from` names the operation that answered, so a handler that re-derived a host of its own
/// is named by the failure.
fn assert_served_endpoints(case: &str, where_from: &str, reply: &Reply) {
    for (member, address, published_port) in published_endpoints(reply) {
        assert_published_cache_host(case, &format!("{where_from}'s {member}"), &address);
        assert!(
            published_port.parse::<u16>().is_ok_and(|port| port > 0),
            "case {case:?}: {where_from}'s {member} must carry the port the cache's engine accepts \
             connections on, got {published_port:?}"
        );
    }
}

/// Assert every pair `reply` publishes is one `published` publishes too: one endpoint of one cache
/// has one value, whichever operation reports it.
fn assert_pairs_are_the_published_ones(
    case: &str,
    where_from: &str,
    reply: &Reply,
    published: &BTreeSet<(String, String)>,
) {
    for pair in published_pairs(reply) {
        assert!(
            published.contains(&pair),
            "case {case:?}: {where_from} publishes {pair:?}, which the read does not publish, got \
             {published:?}"
        );
    }
}

/// Stand up the cache subnet group the caches of this suite sit in.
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

/// Dial `address`:`port` exactly as it was published and assert this emulator's engine answers
/// there.
async fn assert_dialable(emulator: &Emulator, case: &str, what: &str, address: &str, port: &str) {
    let mut session = open_in_vpc(emulator, case, address, port).await;
    let answered = command(case, &mut session, &["PING"]).await;
    assert_eq!(
        answered,
        Resp::Status("PONG".to_string()),
        "case {case:?}: {what}, {address}:{port}, must answer PING, got {answered:?}"
    );
}

/// Read one cache cluster back until it reports itself available, with its nodes.
async fn poll_cluster_available(emulator: &Emulator, case: &str, cluster: &str) -> Reply {
    poll_until(
        emulator,
        REGION,
        case,
        &format!("the cache cluster {cluster} settling at available"),
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", cluster), ("ShowCacheNodeInfo", "true")]),
        |reply| reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE),
    )
    .await
}

#[tokio::test]
async fn every_replication_group_projection_publishes_the_served_endpoints() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let case = "two members with automatic failover, on a port the create named, in the account's \
                VPC";
    let id = "every-projection-group";

    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", id),
                ("ReplicationGroupDescription", "a group of this suite"),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("Engine", "redis"),
                ("NumCacheClusters", "2"),
                ("AutomaticFailoverEnabled", "true"),
                ("Port", GROUP_PORT),
                ("CacheSubnetGroupName", SUBNET_GROUP),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateReplicationGroup must answer 200, got {} {}",
        created.status, created.body
    );
    // The create answers the group in the transient status its nodes are provisioned in, so it may
    // carry no endpoint at all — and whatever it does carry is already the published pair.
    assert_served_endpoints(case, "CreateReplicationGroup", &created);

    every_pending_change_due_in(&emulator, Duration::ZERO);
    let described = poll_replication_group_available(&emulator, case, id).await;
    let endpoints = published_endpoints(&described);
    assert!(
        !endpoints.is_empty(),
        "case {case:?}: an available group must publish its endpoints, got {}",
        described.body
    );
    assert_served_endpoints(case, "DescribeReplicationGroups", &described);
    let published = published_pairs(&described);

    // Each published pair reaches this group's own engine, dialled exactly as it was published.
    for (member, address, port) in &endpoints {
        assert_dialable(&emulator, case, member, address, port).await;
    }

    // The member clusters' own view of the same nodes is the same value: a client that enumerates
    // the nodes through `DescribeCacheClusters` is handed the endpoint the group published for that
    // member, not a second address for the same node.
    let members: Vec<String> = described
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .map(str::to_string)
        .collect();
    let read_endpoints: Vec<(String, String)> = described
        .all("NodeGroupMember/ReadEndpoint/Address")
        .into_iter()
        .map(str::to_string)
        .zip(
            described
                .all("NodeGroupMember/ReadEndpoint/Port")
                .into_iter()
                .map(str::to_string),
        )
        .collect();
    assert_eq!(
        (members.len(), read_endpoints.len()),
        (2, 2),
        "case {case:?}: the group must report both members and their read endpoints, got \
         {members:?} / {read_endpoints:?}"
    );
    for (member, read_endpoint) in members.iter().zip(&read_endpoints) {
        let cluster = poll_cluster_available(&emulator, case, member).await;
        assert_served_endpoints(case, &format!("DescribeCacheClusters({member})"), &cluster);
        let nodes = published_pairs(&cluster);
        assert!(
            nodes.contains(read_endpoint),
            "case {case:?}: {member}'s node must publish the endpoint the group publishes for it, \
             {read_endpoint:?}, got {nodes:?}"
        );
    }

    // And every other operation that echoes the group echoes those same pairs: a modify's
    // read-back, the failover acknowledgement, and the delete acknowledgement a client keeps as its
    // last snapshot of the resource.
    let modified = emulator
        .call(
            "ModifyReplicationGroup",
            &params(&[
                ("ReplicationGroupId", id),
                ("ReplicationGroupDescription", "renamed by this suite"),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        modified.status, 200,
        "case {case:?}: ModifyReplicationGroup must answer 200, got {} {}",
        modified.status, modified.body
    );
    assert_served_endpoints(case, "ModifyReplicationGroup", &modified);
    assert_pairs_are_the_published_ones(case, "ModifyReplicationGroup", &modified, &published);
    every_pending_change_due_in(&emulator, Duration::ZERO);
    poll_replication_group_available(&emulator, case, id).await;

    // A failover moves WHICH member answers at a role endpoint, never the pair that endpoint is
    // published at, so the acknowledgement carries the pairs the read did.
    let failed_over = emulator
        .call(
            "TestFailover",
            &params(&[("ReplicationGroupId", id), ("NodeGroupId", "0001")]),
        )
        .await;
    assert_eq!(
        failed_over.status, 200,
        "case {case:?}: TestFailover must answer 200, got {} {}",
        failed_over.status, failed_over.body
    );
    assert_served_endpoints(case, "TestFailover", &failed_over);
    assert_pairs_are_the_published_ones(case, "TestFailover", &failed_over, &published);
    every_pending_change_due_in(&emulator, Duration::ZERO);
    let settled = poll_replication_group_available(&emulator, case, id).await;
    assert_eq!(
        published_pairs(&settled),
        published,
        "case {case:?}: a failover must not move the pairs the group publishes"
    );

    let deleted = emulator
        .call(
            "DeleteReplicationGroup",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteReplicationGroup must answer 200, got {} {}",
        deleted.status, deleted.body
    );
    assert_served_endpoints(case, "DeleteReplicationGroup", &deleted);
    assert_pairs_are_the_published_ones(case, "DeleteReplicationGroup", &deleted, &published);
}

#[tokio::test]
async fn every_cache_cluster_projection_publishes_the_served_endpoints() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let case = "a standalone valkey cluster on a port the create named, in the account's VPC";
    let id = "every-projection-cluster";

    let created = emulator
        .call(
            "CreateCacheCluster",
            &params(&[
                ("CacheClusterId", id),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("Engine", "valkey"),
                ("NumCacheNodes", "1"),
                ("Port", CLUSTER_PORT),
                ("CacheSubnetGroupName", SUBNET_GROUP),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateCacheCluster must answer 200, got {} {}",
        created.status, created.body
    );
    assert_served_endpoints(case, "CreateCacheCluster", &created);

    every_pending_change_due_in(&emulator, Duration::ZERO);
    let described = poll_cluster_available(&emulator, case, id).await;
    let endpoints = published_endpoints(&described);
    assert!(
        !endpoints.is_empty(),
        "case {case:?}: an available cluster must publish its node endpoints, got {}",
        described.body
    );
    assert_served_endpoints(case, "DescribeCacheClusters", &described);
    let published = published_pairs(&described);
    for (member, address, port) in &endpoints {
        assert_dialable(&emulator, case, member, address, port).await;
    }

    let modified = emulator
        .call(
            "ModifyCacheCluster",
            &params(&[
                ("CacheClusterId", id),
                ("AutoMinorVersionUpgrade", "false"),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        modified.status, 200,
        "case {case:?}: ModifyCacheCluster must answer 200, got {} {}",
        modified.status, modified.body
    );
    assert_served_endpoints(case, "ModifyCacheCluster", &modified);
    assert_pairs_are_the_published_ones(case, "ModifyCacheCluster", &modified, &published);
    every_pending_change_due_in(&emulator, Duration::ZERO);
    poll_cluster_available(&emulator, case, id).await;

    let rebooted = emulator
        .call(
            "RebootCacheCluster",
            &params(&[
                ("CacheClusterId", id),
                // `CacheNodeIdsList`'s member carries `xmlName: CacheNodeId`, which is the name an
                // awsQuery client flattens the list under.
                ("CacheNodeIdsToReboot.CacheNodeId.1", "0001"),
            ]),
        )
        .await;
    assert_eq!(
        rebooted.status, 200,
        "case {case:?}: RebootCacheCluster must answer 200, got {} {}",
        rebooted.status, rebooted.body
    );
    assert_served_endpoints(case, "RebootCacheCluster", &rebooted);
    assert_pairs_are_the_published_ones(case, "RebootCacheCluster", &rebooted, &published);
    every_pending_change_due_in(&emulator, Duration::ZERO);
    let settled = poll_cluster_available(&emulator, case, id).await;
    assert_eq!(
        published_pairs(&settled),
        published,
        "case {case:?}: a reboot must not move the pairs the cluster publishes"
    );

    let deleted = emulator
        .call("DeleteCacheCluster", &params(&[("CacheClusterId", id)]))
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteCacheCluster must answer 200, got {} {}",
        deleted.status, deleted.body
    );
    assert_served_endpoints(case, "DeleteCacheCluster", &deleted);
    assert_pairs_are_the_published_ones(case, "DeleteCacheCluster", &deleted, &published);
}
