// SPDX-License-Identifier: CC0-1.0

//! WHICH member of a replication group a connection to a ROLE of it reaches.
//!
//! A cluster mode disabled group placed in a VPC of the account is reached at an endpoint of its
//! WRITER's and one of its READER's, each published at an address of that role's own
//! (`ReplicationGroupRecord::role_endpoint_address_of`) beside the port the member holding that
//! role is reached on — so the two endpoints differ in their address and in nothing else, and
//! neither of them is a member's. WHICH member answers there is the role the member holds at the
//! instant the connection is opened: that is what a client of the writer endpoint is served by, and
//! what makes a failover move the writer onto the promoted member without the published value
//! changing. The role's own DNS name inside that VPC ([`super::super::vpc_cache_node_names`])
//! answers the same router, for the client that resolved the name there.
//!
//! So the plane recorded under a role is not a member's own: it is this router, which reads the
//! member holding the role out of the store on every connection and opens the connection to
//! THAT member's own plane ([`::service_common::dialable_data_planes`], where each member's
//! published pair is recorded). A role whose holder this emulator serves no plane for — a group
//! whose members are gone — refuses the connection, as a host does where nothing is listening.
//!
//! One pair of records per group, held for as long as the group's planes are
//! ([`super::CacheDataPlanes`]), because a role endpoint belongs to the GROUP and not to any
//! member: a replica added or dropped changes which member answers and never whether the address
//! answers at all.
//!
//! LOCK ORDER: this service's own store is taken and RELEASED before the register of in-process
//! planes is asked, and no connection is opened with either held.

use ::std::future::Future;
use ::std::net::SocketAddr;
use ::std::pin::Pin;
use ::std::sync::Arc;

use ::emulator_server::ListenerConn;
use ::service_common::data_plane_addressing as addressing;
use ::service_common::dialable_data_planes::{DialablePlane, DialablePlanes, OpenedPlanes};

use crate::state::{
    vpc_cache_node_names, ComAmazonawsElasticacheAmazonelasticachev9State, ROLE_PRIMARY,
};

use super::SIGNING_NAME;

/// One of the two roles a cluster mode disabled replication group publishes an endpoint for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Where a client WRITES: the member holding the primary role.
    Writer,
    /// Where a client READS: one of the replicas, or the member holding the primary role for a
    /// shard that has none — which is where its reads are served from, exactly as the control
    /// plane publishes it (`NodeGroupRecord::reader_endpoint`).
    Reader,
}

/// The plane the name of ONE role answers at: the member holding that role now.
struct RoleRouted {
    /// This service's own records, where the role a member holds is read on every connection.
    state: ::engine::ServiceState<ComAmazonawsElasticacheAmazonelasticachev9State>,
    /// The register the member's own plane is recorded in, which is what a connection to its
    /// published pair is served by.
    planes: DialablePlanes,
    /// The group whose role this is.
    replication_group_id: String,
    /// Which role.
    role: Role,
}

/// Written by hand rather than derived: the handles inside carry no `Debug`, and what is
/// diagnosable here is which role of which group this routes.
impl ::std::fmt::Debug for RoleRouted {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("RoleRouted")
            .field("replication_group_id", &self.replication_group_id)
            .field("role", &self.role)
            .finish()
    }
}

impl RoleRouted {
    /// The pair the member holding this role publishes, or `None` where no member holds it and
    /// for a member this emulator serves no plane for.
    fn holder(&self) -> Option<(String, u16)> {
        let store = self.state.lock();
        let group = store.replication_groups.get(&self.replication_group_id)?;
        let shard = group.node_groups.first()?;
        let primary = shard
            .members
            .iter()
            .find(|member| member.current_role == ROLE_PRIMARY);
        let member = match self.role {
            Role::Writer => primary?,
            Role::Reader => shard
                .members
                .iter()
                .find(|member| member.current_role != ROLE_PRIMARY)
                .or(primary)?,
        };
        let served = store
            .cache_clusters
            .get(&member.cache_cluster_id)?
            .served_endpoint
            .as_ref()?;
        Some((served.host.clone(), u16::try_from(served.port).ok()?))
    }
}

impl DialablePlane for RoleRouted {
    fn dial(
        &self,
        from: Option<SocketAddr>,
    ) -> Pin<Box<dyn Future<Output = ::std::io::Result<ListenerConn>> + Send>> {
        // The holder is resolved, and the register asked, with no guard held across the dial.
        let dialed = self
            .holder()
            .and_then(|(host, port)| self.planes.dialable(&host, port));
        Box::pin(async move {
            match dialed {
                Some(dialed) => dialed.plane.dial(from).await,
                None => Err(::std::io::Error::new(
                    ::std::io::ErrorKind::ConnectionRefused,
                    "no member of the replication group holds this role",
                )),
            }
        })
    }
}

/// The two roles a cluster mode disabled group publishes an endpoint for, with the label
/// ElastiCache gives each: the one list, so the planes recorded below and the roles the control
/// plane publishes an endpoint for are the same two.
const ROLES: [(Role, &str); 2] = [
    (Role::Writer, vpc_cache_node_names::WRITER_LABEL),
    (Role::Reader, vpc_cache_node_names::READER_LABEL),
];

/// Record the two role endpoints of the group `replication_group_id` as addresses this emulator
/// answers at, each routed to the member holding that role ([`RoleRouted`]).
///
/// TWO spellings per role: the ADDRESS the control plane publishes for it
/// (`ReplicationGroupRecord::role_endpoint_address_of`, the address a client dials verbatim) and
/// the NAME that role answers at inside the group's own VPC
/// ([`vpc_cache_node_names::role_host`]), which a client there may resolve and dial instead. This
/// one router answers both — so whichever role a client reaches this group by, it reaches the
/// member holding that role now.
///
/// Each spelling is recorded at the port EVERY member of the group is served on, because the port
/// a role endpoint publishes is the port the member holding that role is reached on
/// (`NodeGroupRecord::primary_endpoint`): a failover moves the role onto a member served by
/// another socket, so the pair the control plane publishes for the role is a pair this register
/// holds whichever member holds it.
///
/// Called once the group's members are served ([`super::serve_replication_group_holding`]), and
/// only for a group placed in a VPC of the account: a group in no VPC of it publishes no endpoint
/// of the role's own — its role endpoints carry the address of the member holding the role — so
/// there is nothing of the group's to answer at. A group whose records are already there keeps
/// them, since a member added or dropped changes neither address.
pub(super) fn publish_role_planes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsElasticacheAmazonelasticachev9State>,
    replication_group_id: &str,
) {
    let Some(planes) = DialablePlanes::of(engine) else {
        return;
    };
    // The addresses and names each role answers at, and the ports a client reaches the group's
    // members on, read under one guard that is released before the register is written.
    let named = {
        let store = state.lock();
        if store
            .cache_data_planes
            .group_roles(replication_group_id)
            .is_some()
        {
            return;
        }
        store
            .replication_groups
            .get(replication_group_id)
            .filter(|group| group.cache_subnet_group_name.is_some())
            .map(|group| {
                // The PORTS a role endpoint is published at: the port each member of the group is
                // served on, since the role carries the port of whichever member holds it. A group
                // this emulator serves no member of falls back to the port its engine was
                // configured on, which is all a client has for it.
                let mut ports: Vec<u16> = group
                    .node_groups
                    .iter()
                    .flat_map(|shard| shard.members.iter())
                    .filter_map(|member| store.cache_clusters.get(&member.cache_cluster_id))
                    .filter_map(|cluster| cluster.served_endpoint.as_ref())
                    .filter_map(|served| u16::try_from(served.port).ok())
                    .collect();
                ports.sort_unstable();
                ports.dedup();
                if ports.is_empty() {
                    ports.extend(u16::try_from(group.port).ok());
                }
                let answered = ROLES.map(|(_, label)| {
                    // ONE pair per role, read through the projection the control plane publishes
                    // it by (`ReplicationGroupRecord::role_endpoint_address_of`) beside the name
                    // that role answers at inside the group's VPC, so the value a client is
                    // handed, the name it resolves there and the addresses recorded here cannot
                    // drift apart.
                    (
                        group.role_endpoint_address_of(label),
                        vpc_cache_node_names::role_host(group, label),
                    )
                });
                (answered, ports)
            })
    };
    let Some((answered, ports)) = named else {
        return;
    };
    let records: Vec<OpenedPlanes> = ROLES
        .into_iter()
        .zip(answered)
        .map(|((role, _label), (host, name))| {
            let routed: Arc<dyn DialablePlane> = Arc::new(RoleRouted {
                state: state.clone(),
                planes: planes.clone(),
                replication_group_id: replication_group_id.to_string(),
                role,
            });
            let authorities: Vec<String> = ports
                .iter()
                .flat_map(|port| {
                    [
                        addressing::host_port_authority(&host, *port),
                        addressing::host_port_authority(&name, *port),
                    ]
                })
                .collect();
            planes.opening(authorities, SIGNING_NAME, &routed)
        })
        .collect();
    state
        .lock()
        .cache_data_planes
        .set_group_roles(replication_group_id, records);
}
