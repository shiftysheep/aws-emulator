// SPDX-License-Identifier: CC0-1.0

//! The SOCKETS a cluster's scheduler endpoints are served on, so an address this service
//! PUBLISHES is an address a client in the cluster's network can open a connection to.
//!
//! `Cluster$endpoints` is not a label: "An endpoint available for interaction with the
//! scheduler" (`Endpoint`), whose `privateIpAddress` and `port` are both `@required`, is the
//! one handle a client of a provisioned cluster has for reaching that cluster's daemons —
//! a workflow waits for `ACTIVE` and then CONNECTS to the controller. So an endpoint a
//! cluster publishes has to be an address this emulator ACCEPTS a connection at: a published
//! `host:port` nothing answers at is a control plane reporting a data plane that was never
//! stood up, and a client has no way to tell that apart from a cluster it cannot reach.
//!
//! The socket is the CORE's ([`::service_common::native_plane::open_tcp_plaintext`], which
//! owns the bind interface — `EMULATOR_BIND_ADDRESS`, loopback unless the operator says
//! otherwise — the port range, the connection caps, the idle timeout and the teardown); this
//! module only holds the handles and records WHERE the plane answers. A Slurm daemon's wire
//! is not TLS, so the connection is handed over in the clear, exactly as a client of one
//! opens it.
//!
//! WHERE A CLIENT REACHES IT. A cluster's daemons answer inside the caller's own subnet —
//! the private address of the interface PCS creates there
//! ([`super::ec2_subnets::control_plane_ipv4`]), which is what the published endpoint
//! carries — and a client of such an address is, in this emulator, code this emulator itself
//! runs inside that network. So each published `host:port` is recorded as an address this
//! emulator serves IN PROCESS ([`::service_common::dialable_data_planes`]): a connection
//! opened to it is a pipe whose other end this very handler is serving, which is how a
//! function attached to the cluster's VPC reaches a plane bound on the machine's own
//! interface. The socket's OWN address is recorded beside it, so a client on this machine
//! reaches the same plane at the address the core bound.
//!
//! WHAT ANSWERS. The daemon accepts the connection and reads what the client sends, bounded
//! by the core's own per-connection ceiling ([`MAX_BYTES_PER_CONNECTION`]), and answers
//! nothing: no Slurm controller, accounting daemon or REST daemon runs in this process, so
//! there is no scheduler state for an RPC to be answered from, and a reply synthesised for
//! one would report work nothing did. What this plane serves is therefore the part of the
//! endpoint's contract this emulator can serve honestly — the address is reachable and the
//! connection is accepted and bounded — and nothing beyond it.
//!
//! So nothing is READABLE or CHANGEABLE here: the handler answers no request, reports nothing
//! of this service's state and writes nothing to it, and the bytes a client sends reach no
//! reader of this emulator. A connection carries no privilege, which is why it asks the
//! client for none — the one thing a Slurm daemon would answer an authenticated client, the
//! scheduler's own state, is not here to be answered from.
//!
//! LIFETIME. The handles live on this service's own store, keyed by cluster id, so the
//! addresses a cluster publishes stay open for exactly as long as that cluster is readable:
//! they are opened by the call that provisions the cluster (PCS stands the daemons up while
//! the cluster is `CREATING` and publishes their endpoints once it is `ACTIVE`), reopened by
//! an update that changes WHICH daemons the cluster runs, and dropped when the cluster's
//! record is ([`super::ComAmazonawsPcsAwsparallelcomputingserviceState::settle`]) — which
//! closes the ports, severs every connection on them and withdraws the addresses, so nothing
//! resolves to a cluster that is gone.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use ::emulator_server::{listener_caps, ListenerConn, NativeHandler, ResourceListener};
use ::service_common::dialable_data_planes::{DialablePlanes, OpenedPlanes};
use ::tokio::io::AsyncReadExt as _;

/// The SigV4 signing name the addresses of this service's planes are recorded under, which
/// is what a diagnosis of a connection to one reports (`sigv4Name` of
/// `com.amazonaws.pcs#AWSParallelComputingService`).
const SIGNING_NAME: &str = "pcs";

/// How many bytes one connection to a scheduler endpoint may carry before it is closed: the
/// CORE's own per-connection ceiling, the same bound every native plane of this emulator
/// holds a connection to.
const MAX_BYTES_PER_CONNECTION: u64 = listener_caps::MAX_BYTES_PER_CONN;

/// How much of one read is buffered. Fixed, so what a connection holds is this buffer and
/// not the bytes a client announces.
const READ_BUFFER_BYTES: usize = 8 * 1024;

/// The sockets ONE cluster's scheduler endpoints answer on, and the records that make those
/// addresses resolve in process.
pub struct ClusterSchedulerPlanes {
    /// The `host:port` authorities the cluster PUBLISHES, in the order its endpoints are
    /// published in. What a later call compares against to decide whether the sockets it
    /// holds are still the ones the cluster's endpoints name.
    published: Vec<String>,
    /// The sockets themselves. Never read: they are held because dropping one closes its
    /// port and severs every connection on it.
    _listeners: Vec<ResourceListener>,
    /// The record that makes the published addresses resolve to this plane in process.
    /// Never read: it is held because dropping it withdraws them.
    _dialable: Option<OpenedPlanes>,
}

/// Written by hand rather than derived: a core `ResourceListener` carries no `Debug`. What
/// is diagnosable about a cluster's planes is the addresses they answer at.
impl std::fmt::Debug for ClusterSchedulerPlanes {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ClusterSchedulerPlanes")
            .field("published", &self.published)
            .finish()
    }
}

impl ClusterSchedulerPlanes {
    /// The addresses this cluster's endpoints are published at and these sockets answer at.
    #[must_use]
    pub fn published(&self) -> &[String] {
        &self.published
    }
}

/// Hold open one socket per endpoint the cluster `cluster_id` publishes, at the very
/// `host:port` each of those endpoints reports.
///
/// Called by the operations that DECIDE which endpoints a cluster publishes — the create
/// that provisions it and an update that turns a daemon on or off — after the store guard is
/// released, because binding a socket is asynchronous. Idempotent: a cluster whose published
/// addresses are already open keeps the sockets it has, so a published address never moves
/// under a client, and the replacement for a cluster whose endpoints have CHANGED is
/// installed before the sockets it replaces are dropped.
///
/// Nothing is published for a cluster that is no longer in the store, and nothing here
/// refuses a call: an emulator whose engine vends no listeners, or a runtime that cannot
/// bind a socket at all, leaves the cluster without its own addresses rather than failing
/// the request that created it.
pub async fn ensure_cluster_planes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsPcsAwsparallelcomputingserviceState>,
    cluster_id: &str,
) {
    let wanted = {
        let store = state.lock();
        let Some(cluster) = store.clusters.get(cluster_id) else {
            return;
        };
        let wanted = cluster.published_endpoint_authorities();
        if store
            .scheduler_planes
            .get(cluster_id)
            .is_some_and(|held| held.published() == wanted)
        {
            return;
        }
        wanted
    };
    let Some(opened) = open_planes(engine, &wanted).await else {
        return;
    };
    let mut store = state.lock();
    // A cluster that has gone while these sockets were being bound has nothing to publish
    // them for, and the ports would be ones no later call would ever close: the handles are
    // dropped instead of stored, which closes them. The register of served addresses is taken
    // LAST — by that drop, and by the drop of the planes this insert replaces — so this
    // service's own guard is never held while another store takes one after it.
    if !store.clusters.contains_key(cluster_id) {
        drop(store);
        drop(opened);
        return;
    }
    store.scheduler_planes.insert(cluster_id.to_string(), opened);
}

/// Open one socket per address in `published` and record all of them, with the sockets' own
/// addresses, as served in process; `None` when no socket could be opened at all.
///
/// `published` is the cluster's own endpoint list, so it is bounded by the number of daemons
/// a cluster runs; an address that is not a `host:port` is left without a socket rather than
/// given one at an address nothing published.
async fn open_planes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    published: &[String],
) -> Option<ClusterSchedulerPlanes> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    // ONE handler for every daemon of the cluster, served at BOTH ends of each address: the
    // socket the core accepts a client's connections on, and the connections an IN-PROCESS
    // client opens to the address the control plane publishes.
    let served = Arc::new(SchedulerDaemonSocket);
    let mut listeners = Vec::new();
    let mut authorities = Vec::new();
    for authority in published {
        let handler: Arc<dyn NativeHandler> = Arc::clone(&served) as Arc<dyn NativeHandler>;
        let core = shared.listeners();
        // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one
        // built with no IO driver, which is what a host driving this emulator in process may
        // hand a request — leaves the cluster without an address instead of taking the
        // request down with it.
        let opened = ::tokio::spawn(async move {
            ::service_common::native_plane::open_tcp_plaintext(&core, handler)
                .await
                .ok()
        })
        .await;
        let Some(listener) = opened.ok().flatten() else {
            continue;
        };
        authorities.push(authority.clone());
        // The address the CORE says the socket is dialable at, read through the one shared
        // reading of it: a wildcard bind has no single address to dial and is published as
        // loopback, and an IPv6 bind keeps its brackets.
        authorities.push(::service_common::data_plane_addressing::listener_authority(
            &listener,
        ));
        listeners.push(listener);
    }
    if listeners.is_empty() {
        return None;
    }
    let dialable = DialablePlanes::of(engine).map(|planes| {
        let plane = ::service_common::dialable_data_planes::served_in_process(
            Arc::clone(&served),
            // The wire is handed over in the clear on the socket (`tcp_plaintext`), so a
            // connection opened in process meets the same byte 0 a client dialling the
            // published address meets.
            None,
        );
        planes.opening(authorities, SIGNING_NAME, &plane)
    });
    Some(ClusterSchedulerPlanes {
        published: published.to_vec(),
        _listeners: listeners,
        _dialable: dialable,
    })
}

/// What answers on a cluster's scheduler endpoints: the connection itself, bounded (see the
/// module docs for what this plane serves and what it does not).
struct SchedulerDaemonSocket;

impl NativeHandler for SchedulerDaemonSocket {
    /// One call per accepted connection.
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(serve_connection(conn))
    }
}

/// Serve one accepted connection: read what the client sends until it closes the connection
/// or has sent as much as one connection may carry, and answer nothing.
///
/// The read is what keeps the connection OPEN for as long as its client holds it, which is
/// what a client that has connected to a daemon observes; the ceiling is what keeps a client
/// that never stops sending from holding this process's memory, and the core's idle timeout
/// closes one that goes quiet.
async fn serve_connection(mut conn: ListenerConn) {
    let mut buffer = [0_u8; READ_BUFFER_BYTES];
    let mut carried: u64 = 0;
    while carried < MAX_BYTES_PER_CONNECTION {
        match conn.read(&mut buffer).await {
            // The client closed its end, or the connection failed: either way this one is
            // over and the next is served normally.
            Ok(0) | Err(_) => return,
            Ok(read) => {
                carried = carried.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
            }
        }
    }
}
