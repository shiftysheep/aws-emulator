// SPDX-License-Identifier: CC0-1.0

//! The DNS names a WORKSPACE publishes for its own Grafana endpoint, and the address each one
//! resolves to, as the resolvers of this emulator ask for them.
//!
//! `WorkspaceDescription$endpoint` is "The URL that users can use to access the Grafana console
//! in the workspace", and the host Amazon Managed Grafana itself publishes for a workspace
//! ([`super::announced_endpoint::workspace_endpoint`]) is a name a client RESOLVES before it
//! dials. It is not what this control plane ANNOUNCES — that is an address this emulator answers
//! on ([`super::announced_endpoint::announced_workspace_endpoint`]) — but it IS a name this
//! emulator answers the workspace's Grafana HTTP API at, for a client whose own resolver points
//! it here. WHICH address that name answers at is this service's own fact and nobody else's: the
//! workspace is this service's record, and the Grafana HTTP API behind the name is served by this
//! process ([`crate::service::workspace_api`]).
//!
//! So this module is that one fact, answered through the register the owning service records
//! itself in ([`::service_common::published_resource_names`]), which is what every resolver of
//! this emulator asks: the service is recorded when it is mounted
//! ([`register_published_names`]) and each question is answered out of this service's live store,
//! so a workspace that has just been created, or whose accepted deletion has fallen due, is
//! answered out of what the store holds NOW and nothing is duplicated anywhere.
//!
//! What a name stands for follows from one rule:
//!
//! * a workspace's own endpoint name resolves to the address this emulator answers that
//!   workspace's Grafana HTTP API at — the interface the core binds its listeners on
//!   (`emulator_server::DEFAULT_BIND_ADDRESS`), because that plane is served at the FRONT DOOR
//!   and this emulator reads the name back to the workspace off the request's own `Host`
//!   ([`super::workspace_id_at_endpoint_host`]);
//! * every OTHER name under the workspace-endpoint zone of a Region — a well-formed workspace id
//!   no workspace of the account carries, and one whose workspace is gone — resolves to nothing,
//!   which is the name that does not exist a resolver answers `NXDOMAIN` for, carrying that
//!   zone's own `SOA` ([`workspace_endpoint_zone`]), so a client can tell a workspace that is
//!   published from a label nothing serves.
//!
//! Nothing else is decided here: a name that is no workspace endpoint host at all is one this
//! service says nothing about, and the resolver that asked goes on with its own reading of it.
//!
//! LOCK ORDER: this service's own store is the only one taken here, and the register releases its
//! own record before asking, so no resolution path holds two guards.

use ::std::net::IpAddr;
use ::std::sync::Arc;

use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames, ZoneAuthority,
};

use super::ComAmazonawsGrafanaAwsgrafanacontrolplaneState as ServiceState;

/// Record this service as the publisher of its workspaces' endpoint names on `engine`, so every
/// resolver of this emulator answers them out of this service's own store.
///
/// Called when the service is mounted; mounting it again records the same reading over the same
/// store. Nothing is recorded on an engine that vends no register or no store of this service,
/// where such a name is simply one no service covers, as it was before one existed.
pub fn register_published_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(register) = PublishedResourceNameRegister::of(engine) else {
        return;
    };
    let Some(state) = super::service_state(engine) else {
        return;
    };
    register.registering(
        super::GRAFANA_ARN_NAMESPACE,
        Arc::new(PublishedWorkspaceNames { state }),
    );
}

/// The endpoint names this service publishes, read off the store that holds the workspaces.
struct PublishedWorkspaceNames {
    /// The ONE shared store the control plane writes, so a name is answered out of the workspace a
    /// create or a delete has just persisted.
    state: ::engine::ServiceState<ServiceState>,
}

impl PublishedResourceNames for PublishedWorkspaceNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let (workspace_id, zone) = workspace_endpoint_host(name)?;
        let held = {
            let mut store = self.state.lock();
            // A workspace whose accepted deletion has fallen due stopped existing at the instant
            // it fell due, whether or not anybody called, so that removal is materialised before
            // the name is answered.
            store.release_deleted(::std::time::SystemTime::now());
            store.workspaces.contains_key(&workspace_id)
        };
        Some(match held {
            // The front door is where this workspace's Grafana HTTP API answers, so the name
            // stands for the interface the core binds its listeners on.
            true => PublishedNameAnswer::Addresses(vec![served_address()]),
            // A label of this zone naming no workspace of the account does not exist, which is
            // what lets a client tell "no such workspace" from "resolution broke".
            false => PublishedNameAnswer::Nonexistent(workspace_endpoint_zone(&zone)),
        })
    }
}

/// The address this emulator answers a workspace's Grafana HTTP API at: the interface the core
/// binds its listeners on, as the core itself states it.
///
/// The plane is served at the FRONT DOOR rather than on a socket of its own
/// ([`crate::service::workspace_api`]), so there is no per-workspace listener to read an address
/// off: every workspace of one emulator answers on the one interface that emulator is bound on.
fn served_address() -> IpAddr {
    ::emulator_server::DEFAULT_BIND_ADDRESS
}

/// The workspace a name names and the ZONE it sits under — `grafana-workspace.<region>.<suffix>`
/// — or `None` for a name that is no workspace endpoint host of this service.
///
/// The reading is [`super::workspace_id_at_endpoint_host`]'s, so a name this service PUBLISHES is
/// exactly a name it answers a request at; the zone is what the rest of the host spells, which is
/// the zone whose own authority states that a name it publishes nothing under does not exist.
fn workspace_endpoint_host(name: &str) -> Option<(String, String)> {
    let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
    let workspace_id = super::workspace_id_at_endpoint_host(&asked)?;
    let zone = asked
        .strip_prefix(&workspace_id)
        .and_then(|rest| rest.strip_prefix('.'))?
        .to_string();
    Some((workspace_id, zone))
}

/// The AUTHORITY the workspace-endpoint zone states for a name it publishes nothing under: that
/// zone's own `SOA`, which a negative answer carries so a resolver can cache the absence
/// (RFC 2308 §3).
///
/// The PRIMARY NAME SERVER is this machine's own name
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]): the names are answered by the
/// resolvers of this emulator, which run here, and no name-server host is published for the zone
/// — so the record names where the authority really is rather than a host of Amazon Web Services'
/// own that nothing here answers at. The fields that follow it, and the record's TTL, are the
/// tree's one reading of what the `SOA` of a zone Amazon Web Services operates carries
/// ([`::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL`]), so two negative answers of this
/// emulator cannot state different ones.
fn workspace_endpoint_zone(zone: &str) -> ZoneAuthority {
    ZoneAuthority {
        zone: zone.to_string(),
        start_of_authority: format!(
            "{}. {}",
            ::service_common::data_plane_addressing::LOOPBACK_ZONE,
            ::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL
        ),
        ttl: ::service_common::dns_record_wire::ZONE_SOA_TTL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a name is a workspace's own endpoint host when it carries a `WorkspaceId`, the fixed
    /// `grafana-workspace` label, a Region label and the DNS suffix an endpoint of this provider
    /// sits beneath — and nothing else is one; the zone it sits under is the rest of the host.
    ///
    /// The rows span what the reading generalises over: the id (a minted one, the lowest, the
    /// highest), the Region label, the spellings a resolver may hand a name in (fully qualified,
    /// in another case), and the names outside the class (the zone itself, a first label that is
    /// no workspace id, an id in upper case which `WorkspaceId` admits nowhere, a host carrying an
    /// extra label, another service's endpoint host, and a name of somebody else's zone).
    #[test]
    fn only_a_workspaces_own_endpoint_host_is_read_as_one() {
        // (case, the name asked about, the workspace and the zone it names)
        type Row<'a> = (&'a str, &'a str, Option<(&'a str, &'a str)>);
        let rows: &[Row<'_>] = &[
            (
                "a workspace's own endpoint host",
                "g-0123456789.grafana-workspace.eu-west-1.amazonaws.com",
                Some(("g-0123456789", "grafana-workspace.eu-west-1.amazonaws.com")),
            ),
            (
                "the lowest id, in another Region",
                "g-0000000000.grafana-workspace.us-west-2.amazonaws.com",
                Some(("g-0000000000", "grafana-workspace.us-west-2.amazonaws.com")),
            ),
            (
                "the highest id",
                "g-ffffffffff.grafana-workspace.ap-northeast-2.amazonaws.com",
                Some((
                    "g-ffffffffff",
                    "grafana-workspace.ap-northeast-2.amazonaws.com",
                )),
            ),
            (
                "the same name fully qualified and in upper case",
                "G-0123456789.GRAFANA-WORKSPACE.EU-WEST-1.AMAZONAWS.COM.",
                Some(("g-0123456789", "grafana-workspace.eu-west-1.amazonaws.com")),
            ),
            ("the zone itself", "grafana-workspace.eu-west-1.amazonaws.com", None),
            (
                "a first label that is no workspace id",
                "console.grafana-workspace.eu-west-1.amazonaws.com",
                None,
            ),
            (
                "a host carrying a label in front of the workspace id",
                "console.g-0123456789.grafana-workspace.eu-west-1.amazonaws.com",
                None,
            ),
            (
                "another service's endpoint host",
                "grafana.eu-west-1.amazonaws.com",
                None,
            ),
            ("a name of somebody else's zone", "grafana.example.com", None),
            ("no name at all", "", None),
        ];
        for (case, name, expected) in rows {
            let read = workspace_endpoint_host(name);
            let expected = expected
                .map(|(workspace_id, zone)| (workspace_id.to_string(), zone.to_string()));
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} for {name:?}, got {read:?}"
            );
        }
    }

    /// RULE: the authority a negative answer carries names where the authority really is — this
    /// machine — and the zone the name sits under, so a resolver can cache the absence.
    #[test]
    fn a_negative_answer_carries_the_zones_own_authority() {
        let zone = "grafana-workspace.eu-west-1.amazonaws.com";
        let authority = workspace_endpoint_zone(zone);
        assert_eq!(
            authority.zone, zone,
            "case \"the zone\": expected {zone:?}, got {:?}",
            authority.zone
        );
        assert!(
            authority
                .start_of_authority
                .starts_with(::service_common::data_plane_addressing::LOOPBACK_ZONE),
            "case \"the primary name server\": expected this machine's own name, got {:?}",
            authority.start_of_authority
        );
    }
}
