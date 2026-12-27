// SPDX-License-Identifier: CC0-1.0

//! Every scheduler endpoint a cluster PUBLISHES is an address this emulator accepts a
//! connection at.
//!
//! RULE under test: `Cluster$endpoints` is "an endpoint available for interaction with the
//! scheduler" (`Endpoint`), whose `privateIpAddress`/`ipv6Address` and `port` are what a
//! client of a provisioned cluster DIALS — a workflow waits for `ACTIVE` and then connects to
//! the daemon it read there. So every `host:port` a cluster publishes has to be one this
//! emulator serves a connection at, for as long as the cluster publishes it: an endpoint the
//! control plane reports and nothing answers at is a data plane that was never stood up, and
//! a client cannot tell that apart from a cluster it cannot reach.
//!
//! WHERE the connection is opened from: a cluster's daemons answer at the private address of
//! the interface PCS creates in the caller's own subnet, so the client of such an address is
//! code this emulator itself runs inside that network, which opens its connections through
//! the register the owning service published the plane in
//! (`service_common::dialable_data_planes`). That register is what these cases dial, because
//! it is exactly what such a client resolves the published address against.
//!
//! The rows span what the rule generalises over: the subnet the address comes out of (a /24,
//! a /20, a /28, and a cluster whose create named no subnet at all), the address FAMILY the
//! cluster is addressed over (IPv4 and IPv6, which publish the address in different members),
//! and HOW MANY daemons the cluster runs — one endpoint, two and all three — which is what
//! puts several ports on the one address. The later cases span the changes that move the set:
//! an update that turns a daemon on and off, and the delete that takes every address away.

use std::time::Duration;

use serde_json::{json, Value};
use service_common::dialable_data_planes::DialablePlanes;
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::AsyncWriteExt as _;

use crate::cluster_lifecycle::{call, settled_cluster, settled_removal};
use crate::subnet_placement::{create_subnet, create_vpc, emulator_with_ec2_and_engine};

/// The VPC these cases carve their subnets out of, wide enough for every prefix length they
/// name.
const VPC_CIDR: &str = "10.88.0.0/16";

/// The SigV4 signing name the addresses of this service's planes are recorded under
/// (`sigv4Name` of `com.amazonaws.pcs#AWSParallelComputingService`), which is what the
/// register reports as answering there.
const SIGNING_NAME: &str = "pcs";

/// How much is written down one connection to prove the daemon is really SERVING it: more
/// than one in-process connection buffers before its writer waits for a reader, so a write
/// this size completes only because the other end is reading it.
const CARRIED_BYTES: usize = 256 * 1024;

/// How long one connection may take to open and carry [`CARRIED_BYTES`] before this suite
/// calls the plane broken. Generous on purpose — the work is a pipe inside this process — so
/// the speed of the host running these tests never decides the outcome.
const CONNECTION_DEADLINE: Duration = Duration::from_secs(60);

/// A port no daemon of a cluster is published on, for the negative rows: the register answers
/// an address by its PORT, so a port nothing published must resolve to nothing even on a host
/// whose other ports do.
const UNPUBLISHED_PORT: u16 = 7777;

/// One case of the table below: its name, the subnet's block when the create names one, the
/// `networkType` the cluster is addressed over, the `slurmConfiguration` it carries, and how
/// many endpoints it then publishes.
type PublishedCase = (
    &'static str,
    Option<&'static str>,
    &'static str,
    Option<Value>,
    usize,
);

/// A `CreateCluster` request over `subnets`, on `network_type`, carrying `slurm` as its
/// `slurmConfiguration` when one is given.
fn create_cluster(
    name: &str,
    subnets: &[String],
    network_type: &str,
    slurm: Option<Value>,
) -> Value {
    let mut body = json!({
        "clusterName": name,
        "scheduler": {"type": "SLURM", "version": "25.05"},
        "size": "SMALL",
        "networking": {"networkType": network_type},
    });
    // `subnetIds` is `@length(min: 1)`, so a create that places the cluster in no subnet at
    // all names the member not at all rather than naming it empty.
    if !subnets.is_empty() {
        body["networking"]["subnetIds"] = json!(subnets);
    }
    if let Some(slurm) = slurm {
        body["slurmConfiguration"] = slurm;
    }
    body
}

/// Both optional daemons on, so the cluster publishes all three endpoints.
fn every_daemon() -> Value {
    json!({
        "accounting": {"mode": "STANDARD"},
        "slurmRest": {"mode": "STANDARD"},
    })
}

/// The `host:port` a client dials ONE reported endpoint at: the address the endpoint carries
/// — its IPv6 address where it has one, which is the member an IPv6 cluster's address lives in
/// ("For clusters configured to use IPv6, this is an empty string",
/// `Endpoint$privateIpAddress`) — and the port beside it.
fn dialled_at(case: &str, endpoint: &Value) -> (String, u16) {
    let ipv6 = endpoint["ipv6Address"].as_str().unwrap_or_default();
    let private = endpoint["privateIpAddress"].as_str().unwrap_or_default();
    let host = if ipv6.is_empty() { private } else { ipv6 };
    assert!(
        !host.is_empty(),
        "case {case:?}: expected the endpoint to carry an address, got {endpoint}"
    );
    let port = endpoint["port"]
        .as_str()
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected a dialable port, got {endpoint}"));
    (host.to_string(), port)
}

/// The endpoints `GetCluster` reports for a cluster that has finished provisioning, which is
/// when a cluster publishes any.
async fn published_endpoints(router: &MultiServiceRouter, identifier: &str) -> Vec<Value> {
    let cluster = settled_cluster(router, identifier).await;
    let endpoints = cluster["endpoints"].as_array().cloned().unwrap_or_default();
    assert!(
        !endpoints.is_empty(),
        "case {identifier:?}: expected an ACTIVE cluster to publish its endpoints, got {cluster}"
    );
    endpoints
}

/// Assert that this emulator ACCEPTS a connection at `host`:`port` and that the plane there
/// is this service's: the connection is opened the way a client inside the cluster's own
/// network opens one, and enough is written down it that only a plane reading the other end
/// could take it.
async fn accepts_a_connection(planes: &DialablePlanes, case: &str, host: &str, port: u16) {
    let dialed = planes.dialable(host, port).unwrap_or_else(|| {
        panic!("case {case:?}: expected {host}:{port} to be an address this emulator serves")
    });
    assert_eq!(
        dialed.served_by, SIGNING_NAME,
        "case {case:?}: expected {host}:{port} to be served by {SIGNING_NAME}, got {dialed:?}"
    );
    let opened = tokio::time::timeout(CONNECTION_DEADLINE, dialed.plane.dial(None))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: {host}:{port} never accepted a connection"));
    let mut connection = opened
        .unwrap_or_else(|error| panic!("case {case:?}: {host}:{port} refused a connection: {error}"));
    let carried = vec![0_u8; CARRIED_BYTES];
    let written = tokio::time::timeout(CONNECTION_DEADLINE, connection.write_all(&carried)).await;
    let written = written.unwrap_or_else(|_| {
        panic!("case {case:?}: {host}:{port} never read what was written to it")
    });
    assert!(
        written.is_ok(),
        "case {case:?}: expected {host}:{port} to carry {CARRIED_BYTES} bytes, got {written:?}"
    );
}

/// Assert that this emulator serves NOTHING at `host`:`port`, which is what a client opening
/// a connection to an address nothing listens at has to find.
fn serves_nothing(planes: &DialablePlanes, case: &str, host: &str, port: u16) {
    let dialed = planes.dialable(host, port);
    assert!(
        dialed.is_none(),
        "case {case:?}: expected nothing served at {host}:{port}, got {dialed:?}"
    );
}

#[tokio::test]
async fn every_published_endpoint_is_an_address_this_emulator_accepts_a_connection_at() {
    let (router, ec2, engine) = emulator_with_ec2_and_engine();
    let planes = DialablePlanes::of(&*engine).expect("the engine vends the register of planes");
    let vpc = create_vpc(&ec2, VPC_CIDR).await;

    let rows: [PublishedCase; 5] = [
        ("a /24 subnet, the controller alone", Some("10.88.0.0/24"), "IPV4", None, 1),
        (
            "a /20 subnet, accounting on as well",
            Some("10.88.16.0/20"),
            "IPV4",
            Some(json!({"accounting": {"mode": "STANDARD"}})),
            2,
        ),
        (
            "a /28 subnet, every daemon",
            Some("10.88.1.16/28"),
            "IPV4",
            Some(every_daemon()),
            3,
        ),
        (
            "a cluster whose create named no subnet",
            None,
            "IPV4",
            Some(every_daemon()),
            3,
        ),
        (
            "a cluster addressed over IPv6",
            Some("10.88.2.0/24"),
            "IPV6",
            Some(every_daemon()),
            3,
        ),
    ];

    for (index, (case, block, network_type, slurm, published)) in rows.into_iter().enumerate() {
        let subnets = match block {
            Some(block) => vec![create_subnet(&ec2, &vpc, block).await],
            None => Vec::new(),
        };
        let name = format!("served-endpoints-{index}");
        let (status, created) = call(
            &router,
            "CreateCluster",
            &create_cluster(&name, &subnets, network_type, slurm),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} with {created}"
        );

        let endpoints = published_endpoints(&router, &name).await;
        assert_eq!(
            endpoints.len(),
            published,
            "case {case:?}: expected {published} published endpoints, got {endpoints:?}"
        );
        for endpoint in &endpoints {
            let kind = endpoint["type"].as_str().unwrap_or_default();
            let (host, port) = dialled_at(case, endpoint);
            accepts_a_connection(&planes, &format!("{case}: {kind}"), &host, port).await;
            // The PORT is what tells one daemon of the cluster from another: a port the
            // cluster publishes no endpoint on answers nothing, on the very host its daemons
            // answer on.
            serves_nothing(
                &planes,
                &format!("{case}: an unpublished port of {kind}'s host"),
                &host,
                UNPUBLISHED_PORT,
            );
        }
    }
}

#[tokio::test]
async fn an_update_serves_the_endpoint_it_publishes_and_stops_serving_the_one_it_withdraws() {
    let (router, ec2, engine) = emulator_with_ec2_and_engine();
    let planes = DialablePlanes::of(&*engine).expect("the engine vends the register of planes");
    let vpc = create_vpc(&ec2, VPC_CIDR).await;
    let subnet = create_subnet(&ec2, &vpc, "10.88.3.0/24").await;
    let name = "served-endpoints-updated";

    let (status, created) = call(
        &router,
        "CreateCluster",
        &create_cluster(
            name,
            std::slice::from_ref(&subnet),
            "IPV4",
            Some(json!({"accounting": {"mode": "STANDARD"}})),
        ),
    )
    .await;
    assert_eq!(status, 200, "case setup: CreateCluster got {status} with {created}");

    // The address the accounting daemon is published at while the cluster runs it, so the
    // rows below can ask the register about it once the update has taken it away.
    let accounting_at = {
        let endpoints = published_endpoints(&router, name).await;
        let accounting = endpoints
            .iter()
            .find(|endpoint| endpoint["type"] == json!("SLURMDBD"))
            .cloned()
            .unwrap_or_else(|| panic!("case setup: expected a SLURMDBD endpoint, got {endpoints:?}"));
        dialled_at("accounting on", &accounting)
    };

    // (case, the accounting mode the update applies, whether the daemon is then published)
    let rows: [(&str, &str, bool); 3] = [
        ("accounting turned off", "NONE", false),
        ("accounting turned on again", "STANDARD", true),
        ("accounting turned off once more", "NONE", false),
    ];
    for (case, mode, published) in rows {
        let (status, updated) = call(
            &router,
            "UpdateCluster",
            &json!({
                "clusterIdentifier": name,
                "slurmConfiguration": {"accounting": {"mode": mode}},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be served, got {status} with {updated}"
        );

        let endpoints = published_endpoints(&router, name).await;
        let types: Vec<&str> = endpoints
            .iter()
            .map(|endpoint| endpoint["type"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            types.contains(&"SLURMDBD"),
            published,
            "case {case:?}: expected the accounting endpoint published={published}, got {types:?}"
        );

        // The controller's own endpoint is published throughout, and answers throughout.
        for endpoint in &endpoints {
            let kind = endpoint["type"].as_str().unwrap_or_default();
            let (host, port) = dialled_at(case, endpoint);
            accepts_a_connection(&planes, &format!("{case}: {kind}"), &host, port).await;
        }
        // And the daemon the cluster no longer runs answers nowhere: the socket its endpoint
        // was served on closed with the endpoint that published it.
        let (host, port) = &accounting_at;
        if published {
            accepts_a_connection(&planes, &format!("{case}: SLURMDBD again"), host, *port).await;
        } else {
            serves_nothing(&planes, &format!("{case}: the withdrawn SLURMDBD"), host, *port);
        }
    }
}

#[tokio::test]
async fn the_addresses_of_a_deleted_cluster_stop_answering() {
    let (router, ec2, engine) = emulator_with_ec2_and_engine();
    let planes = DialablePlanes::of(&*engine).expect("the engine vends the register of planes");
    let vpc = create_vpc(&ec2, VPC_CIDR).await;
    let subnet = create_subnet(&ec2, &vpc, "10.88.4.0/24").await;
    let name = "served-endpoints-deleted";

    let (status, created) = call(
        &router,
        "CreateCluster",
        &create_cluster(
            name,
            std::slice::from_ref(&subnet),
            "IPV4",
            Some(every_daemon()),
        ),
    )
    .await;
    assert_eq!(status, 200, "case setup: CreateCluster got {status} with {created}");

    let published = published_endpoints(&router, name).await;
    let addresses: Vec<(String, u16)> = published
        .iter()
        .map(|endpoint| dialled_at("before the delete", endpoint))
        .collect();
    for (host, port) in &addresses {
        accepts_a_connection(&planes, "before the delete", host, *port).await;
    }
    let open_before = planes.len();

    let (status, deleted) = call(
        &router,
        "DeleteCluster",
        &json!({"clusterIdentifier": name}),
    )
    .await;
    assert_eq!(status, 200, "case the delete: got {status} with {deleted}");
    // The record goes when the removal the delete owes falls due; the addresses go with it.
    settled_removal(
        &router,
        "the delete",
        "GetCluster",
        &json!({"clusterIdentifier": name}),
    )
    .await;

    for (host, port) in &addresses {
        serves_nothing(&planes, "after the delete", host, *port);
    }
    assert!(
        planes.len() < open_before,
        "case after the delete: expected the cluster's own addresses to be withdrawn, \
         {open_before} were open and {} are",
        planes.len()
    );
}
