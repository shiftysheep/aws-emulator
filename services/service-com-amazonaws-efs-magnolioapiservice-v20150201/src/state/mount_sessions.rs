// SPDX-License-Identifier: CC0-1.0

//! The ENDPOINTS a mount session hands a client, and the addresses behind them.
//!
//! # The rule this module implements
//!
//! `CreateMountSession` "creates a mount session for an Amazon EFS file system and returns a
//! set of endpoints that you can use to mount the file system. Each endpoint includes an IP
//! address, a port, and a mount token that a client presents when it connects to the
//! endpoint. To create a mount session, the file system's lifecycle state must be
//! available." The lifecycle state of the file system is the WHOLE precondition: the session
//! is served by Amazon EFS itself, in the Availability Zones the file system is served in,
//! and not out of the mount targets the account created in its own subnets — a mount target
//! is the other way to reach a file system (an address inside one VPC, reached on the NFS
//! port, [`super::nfs_data_plane`]), which is why `CreateMountSession` takes no subnet, names
//! no mount target, and declares no error about one.
//!
//! So a session of an `available` file system reports an endpoint per zone that file system
//! is served in — every Availability Zone of its Region for a regional file system, and its
//! own single zone for a One Zone file system, "in which the file system's One Zone storage
//! classes exist" (`FileSystemDescription$AvailabilityZoneName`) — each with an IPv4 and an
//! IPv6 address to connect to, the port a mount session is connected to on
//! ([`MOUNT_SESSION_PORT`]), a mount token of its own and the instant it was issued.
//! `PreferredAvailabilityZoneId` narrows that set to one zone where that zone has an
//! endpoint, "best effort: if Amazon EFS can't provide an endpoint in the preferred
//! Availability Zone, it returns endpoints in another Availability Zone instead of failing
//! the request."
//!
//! # What backs an endpoint, and what the mount token is for
//!
//! An endpoint is an ADDRESS a client connects to, so the addresses are held on the file
//! system's own record and the data plane ANSWERS at them: a client that mounts the address a
//! session reported, PRESENTING the mount token that session issued for it, reaches the file
//! system's own tree ([`super::nfs_data_plane`]). The addresses are minted ONCE per file
//! system and zone and kept, so two sessions of one file system report the same endpoint
//! addresses; only the mount token and the issue time belong to one session.
//!
//! The token is the CREDENTIAL of that connection — "an opaque token that the client presents
//! when it connects to this endpoint to mount the file system. Treat the mount token as a
//! credential and keep it secret" — so it is enforced rather than merely reported: the
//! endpoint ADMITS a mount that presents a token one of its own sessions issued and refuses
//! one that presents none or another, which is what makes a session's endpoint reachable only
//! by the client that was handed the session. What is kept is the DIGEST of each issued token
//! and never the token itself, so the store holds nothing a reader of it could present, and
//! only the last [`ADMITTED_TOKENS_PER_ENDPOINT`] sessions' tokens are kept, so a caller
//! cannot grow this store by asking for sessions.
//!
//! The addresses are of the interface THIS process answers on, which is the loopback
//! interface: nothing here opens a socket, and the server reached through the address is this
//! emulator's own in-process NFS server rather than a host anywhere else. The IPv6 address is
//! the IPv4-mapped form of the same address, so both spellings of one endpoint name one
//! server.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, Ipv6Addr};

use ::sha2::{Digest, Sha256};

use super::{AvailabilityZonePlacement, ComAmazonawsEfsMagnolioapiserviceV20150201State};

/// The port a client connects to a mount session's endpoint on.
///
/// `MountSessionEndpoint$Port` is "the port to connect to for this endpoint", and a mount
/// session is connected to over TLS, with the endpoint's mount token presented on that
/// connection — so the port Amazon EFS issues an endpoint at is the TLS port, 443, and not
/// the NFS port a mount target of a VPC answers on ([`super::nfs_data_plane::NFS_PORT`]).
pub const MOUNT_SESSION_PORT: u16 = 443;

/// The mount OPTION a client presents the endpoint's mount token in, which is how the token
/// reaches this data plane from inside the machine that mounts the file system
/// ([`super::nfs_data_plane`]): `mount -t nfs4 -o mounttoken=<token> <address>:/ <target>`.
pub const MOUNT_TOKEN_OPTION: &str = "mounttoken";

/// How many sessions' mount tokens one endpoint goes on admitting: the tokens of the last so
/// many sessions issued for it, oldest dropped first.
///
/// A bound rather than every token ever issued, because a caller chooses how many sessions it
/// creates and nothing of this service reads a session back — so without it one caller could
/// grow this store by asking. Generous enough that a client holding a token from a few
/// sessions ago still mounts with it.
pub const ADMITTED_TOKENS_PER_ENDPOINT: usize = 16;

/// ONE endpoint Amazon EFS serves a file system at for a mount session: the zone it is
/// located in, the two addresses it is reached at, and the mount tokens it admits.
#[derive(Debug, Clone)]
pub struct SessionEndpoint {
    /// `MountSessionEndpoint$AvailabilityZoneId` — "the ID of the Availability Zone in which
    /// the endpoint is located", as the OWNER of Availability Zones reports it.
    pub availability_zone_id: String,
    /// That zone's NAME, which is what the file system's own zone is recorded as and what
    /// decides which zone an endpoint belongs to.
    pub availability_zone_name: String,
    /// `MountSessionEndpoint$Ipv4Address` — "the IPv4 address to connect to for this
    /// endpoint".
    pub ipv4_address: String,
    /// `MountSessionEndpoint$Ipv6Address` — "the IPv6 address to connect to for this
    /// endpoint", the IPv4-mapped form of the same address.
    pub ipv6_address: String,
    /// The DIGEST of each mount token a session issued for this endpoint, newest last and at
    /// most [`ADMITTED_TOKENS_PER_ENDPOINT`] of them — the credentials a mount of this
    /// endpoint is admitted by, with no token itself kept.
    admitted: VecDeque<[u8; 32]>,
}

impl SessionEndpoint {
    /// Whether this endpoint admits a mount that presents `token`: one of the mount tokens a
    /// session of it issued, compared by digest.
    #[must_use]
    pub fn admits(&self, token: &str) -> bool {
        let presented = token_digest(token);
        self.admitted.contains(&presented)
    }

    /// The digests this endpoint admits, for the data plane that decides a mount from a
    /// snapshot of this store rather than under its guard.
    #[must_use]
    pub fn admitted_digests(&self) -> Vec<[u8; 32]> {
        self.admitted.iter().copied().collect()
    }

    /// Admit the mount token `token` on this endpoint, dropping the oldest once
    /// [`ADMITTED_TOKENS_PER_ENDPOINT`] are held.
    fn admit(&mut self, token: &str) {
        let digest = token_digest(token);
        if self.admitted.contains(&digest) {
            return;
        }
        while self.admitted.len() >= ADMITTED_TOKENS_PER_ENDPOINT {
            self.admitted.pop_front();
        }
        self.admitted.push_back(digest);
    }
}

/// The digest a mount token is held and compared by — SHA-256 of its bytes, so this store
/// holds nothing a reader of it could present at an endpoint.
///
/// The one derivation of it, so what a session admits and what a mount presents cannot be
/// compared two ways.
#[must_use]
pub fn token_digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// The first address a mount-session endpoint is served at: `127.1.0.0`, inside the block
/// reserved for the loopback interface this process answers on, and away from the
/// `127.0.0.1` an operator reaches the emulator's own API at.
const FIRST_SESSION_ADDRESS: u32 = 0x7F01_0000;

/// How many endpoint addresses this store mints before it runs out of the block above —
/// `127.1.0.0` through `127.255.255.255`, far past what any run reaches.
const SESSION_ADDRESS_SPAN: u32 = LAST_LOOPBACK_ADDRESS - FIRST_SESSION_ADDRESS;

/// The last address of the block reserved for the loopback interface, `127.255.255.255`: the
/// span above is counted up TO it, so every address this store mints names this process's own
/// interface and never a host off the machine.
const LAST_LOOPBACK_ADDRESS: u32 = 0x7FFF_FFFF;

impl ComAmazonawsEfsMagnolioapiserviceV20150201State {
    /// The endpoints a mount session of `file_system_id` reports, minting the ones that file
    /// system does not have yet.
    ///
    /// `zones` are the Availability Zones of the file system's Region as Amazon EC2 — the
    /// owner of zones — reports them, in the order it lists them, and at most one endpoint is
    /// minted per zone however many times a zone is named. A file system served in ONE zone
    /// gets an endpoint in that zone alone; a regional one gets an endpoint per zone of its
    /// Region. An endpoint already held for a zone is reported as it stands, so the address a
    /// client was handed once keeps naming the same endpoint.
    ///
    /// The file system's LIFECYCLE STATE is not read here: "to create a mount session, the
    /// file system's lifecycle state must be available" is the calling operation's own
    /// precondition, refused there before this is reached, and this is called from nowhere
    /// else.
    ///
    /// Empty for a file system this store no longer holds, and for a Region whose zones could
    /// not be read: an endpoint is an address, and there is none to report for a zone nothing
    /// named.
    pub fn mount_session_endpoints(
        &mut self,
        file_system_id: &str,
        zones: &[AvailabilityZonePlacement],
    ) -> Vec<SessionEndpoint> {
        let Some(file_system) = self.file_systems.get(file_system_id) else {
            return Vec::new();
        };
        // "The Availability Zone in which the file system's One Zone storage classes exist":
        // a file system that names one is served in that zone and nowhere else.
        let one_zone = file_system.availability_zone_name.clone();
        let already_served: Vec<String> = file_system
            .session_endpoints
            .iter()
            .map(|endpoint| endpoint.availability_zone_name.clone())
            .collect();
        let mut served_in: Vec<AvailabilityZonePlacement> = Vec::with_capacity(zones.len());
        for zone in zones {
            // A file system served in ONE zone is served in no other.
            if one_zone
                .as_deref()
                .is_some_and(|name| name != zone.zone_name)
            {
                continue;
            }
            // One endpoint per ZONE: a zone named twice is one zone, so a repeated name mints
            // nothing a second time and consumes no second address.
            if served_in
                .iter()
                .any(|held| held.zone_name == zone.zone_name)
            {
                continue;
            }
            served_in.push(zone.clone());
        }
        // One endpoint minted per zone this file system has none in yet, each at an address
        // of its own.
        let minted: Vec<SessionEndpoint> = served_in
            .iter()
            .filter(|zone| !already_served.contains(&zone.zone_name))
            .map(|zone| {
                let (ipv4_address, ipv6_address) = self.next_session_endpoint_address();
                SessionEndpoint {
                    availability_zone_id: zone.zone_id.clone(),
                    availability_zone_name: zone.zone_name.clone(),
                    ipv4_address,
                    ipv6_address,
                    // A minted endpoint admits nothing until a session issues a token for it.
                    admitted: VecDeque::new(),
                }
            })
            .collect();
        let Some(file_system) = self.file_systems.get_mut(file_system_id) else {
            return Vec::new();
        };
        file_system.session_endpoints.extend(minted);
        // Reported in the order the owner of zones lists them, so two sessions of one file
        // system report its endpoints alike.
        served_in
            .iter()
            .filter_map(|zone| {
                file_system
                    .session_endpoints
                    .iter()
                    .find(|endpoint| endpoint.availability_zone_name == zone.zone_name)
                    .cloned()
            })
            .collect()
    }

    /// Admit the mount token a session issued for one of `file_system_id`'s endpoints, so a
    /// mount of that endpoint presenting it is served.
    ///
    /// Keyed by the zone the endpoint is in, which is what one endpoint of a file system is
    /// identified by here. Does nothing for a file system or a zone this store holds no
    /// endpoint of — there is nothing to admit a token on.
    pub fn admit_mount_token(
        &mut self,
        file_system_id: &str,
        availability_zone_name: &str,
        token: &str,
    ) {
        let Some(file_system) = self.file_systems.get_mut(file_system_id) else {
            return;
        };
        if let Some(endpoint) = file_system
            .session_endpoints
            .iter_mut()
            .find(|endpoint| endpoint.availability_zone_name == availability_zone_name)
        {
            endpoint.admit(token);
        }
    }

    /// The next endpoint address this store has to serve, as its IPv4 spelling and the
    /// IPv4-mapped IPv6 spelling of the same address.
    ///
    /// Counted inside [`FIRST_SESSION_ADDRESS`]'s block, so two endpoints never share an
    /// address, and wrapped inside that block rather than past it, so an address is always one
    /// of this process's own interface.
    fn next_session_endpoint_address(&mut self) -> (String, String) {
        let counted = self.next_session_endpoint % SESSION_ADDRESS_SPAN;
        self.next_session_endpoint = self.next_session_endpoint.wrapping_add(1);
        let address = Ipv4Addr::from(FIRST_SESSION_ADDRESS.saturating_add(counted));
        (
            address.to_string(),
            Ipv6Addr::from(address.to_ipv6_mapped().octets()).to_string(),
        )
    }
}

/// The endpoints of `held` a session reports for a request that prefers `preferred`: the one
/// zone's endpoint where that zone has one, and every endpoint otherwise.
///
/// "This preference is best effort: if Amazon EFS can't provide an endpoint in the preferred
/// Availability Zone, it returns endpoints in another Availability Zone instead of failing
/// the request. If you don't specify a value, Amazon EFS returns endpoints without an
/// Availability Zone preference."
#[must_use]
pub fn preferred_session_endpoints(
    held: &[SessionEndpoint],
    preferred: Option<&str>,
) -> Vec<SessionEndpoint> {
    let mut reported: Vec<SessionEndpoint> = held.to_vec();
    if let Some(preferred) = preferred {
        if reported
            .iter()
            .any(|endpoint| endpoint.availability_zone_id == preferred)
        {
            reported.retain(|endpoint| endpoint.availability_zone_id == preferred);
        }
    }
    reported
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every address this store can mint for an endpoint names the LOOPBACK interface
    /// this process answers on — the first, the last and the one past the last the counter
    /// reaches, so the documented block and the arithmetic cannot drift apart.
    #[test]
    fn every_minted_endpoint_address_is_of_this_process_own_interface() {
        // (case, the counter's value)
        let cases: &[(&str, u32)] = &[
            ("the first address", 0),
            ("the second", 1),
            ("the last of the block", SESSION_ADDRESS_SPAN - 1),
            ("one past the last, which wraps to the first", SESSION_ADDRESS_SPAN),
            ("the counter's own ceiling", u32::MAX),
        ];
        for (case, counted) in cases {
            let mut store = ComAmazonawsEfsMagnolioapiserviceV20150201State {
                next_session_endpoint: *counted,
                ..Default::default()
            };
            let (ipv4, ipv6) = store.next_session_endpoint_address();
            let address: Ipv4Addr = ipv4.parse().expect("a minted address is an IPv4 address");
            assert!(
                address.is_loopback(),
                "case {case:?}: expected an address of this process's own interface, got \
                 {address:?}"
            );
            assert_eq!(
                ipv6,
                Ipv6Addr::from(address.to_ipv6_mapped().octets()).to_string(),
                "case {case:?}: the IPv6 spelling names the same address as {address:?}"
            );
        }
    }

    /// RULE: an endpoint admits the mount tokens its own sessions issued and nothing else, and
    /// it goes on admitting at most the last [`ADMITTED_TOKENS_PER_ENDPOINT`] of them.
    #[test]
    fn an_endpoint_admits_the_tokens_its_sessions_issued() {
        let mut endpoint = SessionEndpoint {
            availability_zone_id: "use1-az1".to_string(),
            availability_zone_name: "us-east-1a".to_string(),
            ipv4_address: "127.1.0.0".to_string(),
            ipv6_address: "::ffff:127.1.0.0".to_string(),
            admitted: VecDeque::new(),
        };
        assert!(
            !endpoint.admits("a token no session issued"),
            "an endpoint no session has been created for admits nothing"
        );
        // One token per session, more than the endpoint goes on admitting.
        let issued: Vec<String> = (0..ADMITTED_TOKENS_PER_ENDPOINT + 3)
            .map(|session| format!("token-of-session-{session}"))
            .collect();
        for token in &issued {
            endpoint.admit(token);
        }
        for (session, token) in issued.iter().enumerate() {
            let kept = session >= issued.len() - ADMITTED_TOKENS_PER_ENDPOINT;
            assert_eq!(
                endpoint.admits(token),
                kept,
                "session {session}: expected admits({token:?}) to be {kept}"
            );
        }
        assert!(
            !endpoint.admits(""),
            "an endpoint admits no mount that presents no token at all"
        );
        assert_eq!(
            endpoint.admitted_digests().len(),
            ADMITTED_TOKENS_PER_ENDPOINT,
            "an endpoint holds at most the bounded number of tokens"
        );
    }
}
