// SPDX-License-Identifier: CC0-1.0

//! The mount-session slice of this service's state: the endpoints the SERVICE provisioned for
//! a file system, and how one of them is reported.
//!
//! # The rule this module implements
//!
//! `CreateMountSession` "creates a mount session for an S3 File System and returns a set of
//! endpoints that you can use to mount the file system", each with "the network address,
//! port, and mount token for the connection". Those endpoints are the SERVICE's own: a file
//! system is provisioned with them as it is brought to [`super::STATUS_AVAILABLE`], which is
//! the state the model documents as "the file system is available for use", so a caller that
//! followed the documented flow — create the file system, wait for it to be available, create
//! a mount session — is handed endpoints without creating anything else first.
//!
//! `CreateMountSessionResponse$preferredAvailabilityZoneId` states where they stand: one
//! endpoint per Availability Zone of the file system's Region, since the preference is "best
//! effort: if an endpoint in the preferred Availability Zone isn't available, endpoints in
//! another Availability Zone are returned instead of failing the request", and "the
//! Availability Zone of an individual endpoint can differ from this value". So the preference
//! ORDERS the endpoints the file system has, never removes one and never refuses the request.
//!
//! A MOUNT TARGET is a different thing and no precondition of a session: it is the endpoint
//! "for mounting the S3 File System from compute resources in a specific Availability Zone and
//! VPC", i.e. the attachment that gives a client's own VPC a network path to the file system
//! ([`super::nfs_data_plane`]). A file system that has none is still mountable as far as the
//! control plane is concerned, so the modelled 409 is reserved for the one state the service
//! cannot issue a session in: a file system it is still configuring
//! ([`file_system_still_configuring`]).
//!
//! Nothing here mints a secret: the `mountToken` an endpoint carries is "an opaque token that
//! the client presents when it connects to this endpoint", which is a credential handed to the
//! caller, so it comes from the one component that generates secrets ([`mint_mount_token`]).

use std::net::Ipv4Addr;
use std::time::SystemTime;

use super::{ComAmazonawsS3filesS3filesState, STATUS_AVAILABLE};
use crate::ops::types::{ConflictException, InternalServerException, MountSessionEndpoint};

/// The `NetworkOrigin` value a client inside the Amazon Web Services Cloud connects with,
/// from the enum's own value list (`NetworkOrigin`: `AWS_NETWORK | EXTERNAL_NETWORK`). It is
/// the origin this service serves, and the one a request that named none is answered for:
/// every endpoint reported below is a private address of the service's own network.
pub const NETWORK_ORIGIN_AWS_NETWORK: &str = "AWS_NETWORK";

/// The `NetworkOrigin` value for a client outside it.
pub const NETWORK_ORIGIN_EXTERNAL_NETWORK: &str = "EXTERNAL_NETWORK";

/// The `message` the modelled `ValidationException` reports for a request asking for an
/// endpoint reachable from outside the Amazon Web Services Cloud.
///
/// `CreateMountSessionRequest$networkOrigin` states it: "Indicates whether the client
/// connects to the file system from within the Amazon Web Services Cloud (`AWS_NETWORK`).
/// External network (`EXTERNAL_NETWORK`) connections are not supported." The value is
/// modelled, so it deserializes; what the service does not support is the connection it asks
/// for, which is the input being invalid rather than the operation being unwritten.
pub const EXTERNAL_NETWORK_UNSUPPORTED_MESSAGE: &str =
    "networkOrigin EXTERNAL_NETWORK is not supported. Connect to the file system from within \
     the Amazon Web Services Cloud (AWS_NETWORK), and then try again.";

/// The `message` the modelled `ValidationException` reports for a `networkOrigin` the enum
/// does not declare.
///
/// `NetworkOrigin`'s value list is its whole value list, so a value outside it names no origin
/// at all: the sentence names the value the request carried and the values there are, taken
/// from the enum rather than written out as prose.
pub fn undeclared_network_origin(value: &str) -> String {
    format!(
        "networkOrigin must be one of {NETWORK_ORIGIN_AWS_NETWORK}, \
         {NETWORK_ORIGIN_EXTERNAL_NETWORK}, got {value:?}"
    )
}

/// The port a mount-session endpoint answers on.
///
/// A client mounts an S3 File System over NFS version 4.1
/// ([`super::MOUNTED_FILE_SYSTEM_TYPE`]), and an NFS version 4 server answers on TCP port
/// 2049 — the port IANA registers for `nfs` and the one RFC 8881 (NFSv4.1) requires a server
/// to listen on. So this is the protocol's port, not a number chosen here.
pub const MOUNT_SESSION_PORT: i32 = 2049;

/// The network the addresses of this service's own mount endpoints are taken out of.
///
/// An endpoint of a mount session is not a resource of the caller's network: it stands in the
/// service's own, which is why a mount session is issued for a file system that has no mount
/// target in any subnet of the account. `198.18.0.0/15` is reserved for device benchmarking
/// (RFC 2544), so it is routed nowhere on the public internet and is not a range a VPC is
/// built out of: an address taken from it can never collide with one of the caller's own
/// subnets. Which `/16` of it this emulator uses is its own choice, the same way the hex
/// suffix of a minted id is.
const MOUNT_ENDPOINT_NETWORK: Ipv4Addr = Ipv4Addr::new(198, 19, 0, 0);

/// How many addresses [`MOUNT_ENDPOINT_NETWORK`] holds: a `/16`, so every allocation below
/// stays inside that network.
const MOUNT_ENDPOINT_NETWORK_HOSTS: u32 = 1 << 16;

/// ONE endpoint the service provisioned for a file system: where it stands, and the address
/// it answers at.
///
/// Both values are stored on the file system's own record, so every session issued over it
/// reports the same endpoints and no two endpoints of this store share an address.
#[derive(Debug, Clone)]
pub struct MountEndpoint {
    /// The Availability Zone ID the endpoint is located in — one of the file system's own
    /// Region's zones.
    pub availability_zone_id: String,
    /// The endpoint's IPv4 address, out of [`MOUNT_ENDPOINT_NETWORK`].
    pub ipv4_address: String,
}

/// The Availability Zone IDs of `region` — the zones an endpoint of a file system in that
/// Region can stand in.
///
/// A zone id is "the ID of the Availability Zone (for example, use1-az1)": the Region's
/// zone-id prefix and the zone's own number. A Region publishes one zone per published zone
/// letter, and both the prefix and that count are read off the ONE table this workspace keeps
/// a Region's zones in (`service_common::aws_availability_zones`) — the same table the service
/// that owns the account's zone inventory answers `DescribeAvailabilityZones` from — so no
/// endpoint can stand in a zone that Region does not have.
fn region_availability_zone_ids(region: &str) -> Vec<String> {
    let prefix = ::service_common::aws_availability_zones::zone_id_prefix(region);
    let zones = ::service_common::aws_availability_zones::zone_letters(region).len();
    (1..=zones)
        .map(|number| format!("{prefix}-az{number}"))
        .collect()
}

impl ComAmazonawsS3filesS3filesState {
    /// The next free address of [`MOUNT_ENDPOINT_NETWORK`].
    ///
    /// The counter only ever advances, so an address is handed to at most one endpoint: this
    /// store holds at most [`super::MAX_FILE_SYSTEMS`] file systems with one endpoint per
    /// zone of a Region, far fewer than the network's own addresses.
    fn mint_mount_endpoint_address(&mut self) -> String {
        let ordinal = self.provisioned_mount_endpoints;
        self.provisioned_mount_endpoints = ordinal.wrapping_add(1);
        // Host 0 is the network itself, so the first allocation is its first host address.
        let host = 1 + ordinal % (MOUNT_ENDPOINT_NETWORK_HOSTS - 1);
        Ipv4Addr::from(u32::from(MOUNT_ENDPOINT_NETWORK) + host).to_string()
    }

    /// The endpoints a file system of `region` is provisioned with: one per Availability Zone
    /// of that Region, each at an address of this service's own network.
    ///
    /// Called where the lifecycle brings a file system to [`STATUS_AVAILABLE`]
    /// ([`Self::settle`]) — the endpoints are provisioned as part of making the file system
    /// usable, which is what lets a mount session be issued for it without the caller
    /// creating anything else.
    pub fn provision_mount_endpoints(&mut self, region: &str) -> Vec<MountEndpoint> {
        region_availability_zone_ids(region)
            .into_iter()
            .map(|availability_zone_id| MountEndpoint {
                availability_zone_id,
                ipv4_address: self.mint_mount_endpoint_address(),
            })
            .collect()
    }

    /// The endpoints a mount session of `file_system_id` is issued over, in the order they
    /// are reported — empty when this store holds no such file system, or holds one it has
    /// not finished configuring.
    ///
    /// The set is the file system's OWN provisioned endpoints, so a session reports where the
    /// service made the file system reachable rather than anything this read composes. The
    /// preference, when the request named one, orders that set so the preferred zone's
    /// endpoints come first and leaves every other endpoint reported after them; the sort is
    /// stable, so the endpoints within one group keep the order they were provisioned in.
    ///
    /// Call [`Self::settle`] first: whether a file system is `available` — and therefore
    /// whether it holds endpoints at all — is a transition the clock owes, not something this
    /// read decides.
    pub fn mount_session_endpoints(
        &self,
        file_system_id: &str,
        preferred_availability_zone_id: Option<&str>,
    ) -> Vec<MountEndpoint> {
        let Some(file_system) = self.file_systems.get(file_system_id) else {
            return Vec::new();
        };
        if file_system.status != STATUS_AVAILABLE {
            return Vec::new();
        }
        let mut endpoints = file_system.mount_endpoints.clone();
        if let Some(preferred) = preferred_availability_zone_id {
            endpoints.sort_by_key(|endpoint| endpoint.availability_zone_id != preferred);
        }
        endpoints
    }
}

/// One endpoint of a mount session's response, built from the endpoint it is issued over.
///
/// `issuedAt` is "the time at which this endpoint was issued", reported by the same rule as
/// every other timestamp of this service ([`super::reported_creation_time`]): the whole epoch
/// second it falls in, which is what this service's protocol round-trips.
pub fn mount_session_endpoint(
    endpoint: &MountEndpoint,
    mount_token: String,
    issued_at: SystemTime,
) -> MountSessionEndpoint {
    MountSessionEndpoint {
        availability_zone_id: (!endpoint.availability_zone_id.is_empty())
            .then(|| endpoint.availability_zone_id.clone()),
        ipv4_address: Some(endpoint.ipv4_address.clone()),
        // The service provisions each endpoint with one address, so no IPv6 address is
        // reported for it; `ipv6Address` is an optional member describing the endpoint.
        ipv6_address: None,
        port: Some(MOUNT_SESSION_PORT),
        mount_token: Some(mount_token),
        issued_at: Some(super::reported_creation_time(issued_at)),
    }
}

/// The `mountToken` one endpoint reports: "an opaque token that the client presents when it
/// connects to this endpoint to mount the file system".
///
/// The token is a secret handed to the caller, but it is NOT a credential of this emulator
/// and must never be accepted as one, so it is minted by the single component that generates
/// secrets — the emulator's credential store — and removed from that store again. Nothing
/// here constructs a secret.
///
/// `None` when the store minted nothing, which leaves the operation to refuse rather than
/// report an endpoint with a token it made up.
pub fn mint_mount_token(credentials: &::emulator_server::CredentialStore) -> Option<String> {
    let minted = credentials.create(&::emulator_server::aws_credentials::AWS_SESSION);
    let token = minted
        .secret(::emulator_server::aws_credentials::SESSION_TOKEN)
        .unwrap_or_default()
        .to_string();
    // The mount token is not a credential of this emulator; see above.
    let _ = credentials.delete(&minted.id);
    (!token.is_empty()).then_some(token)
}

/// The modelled 409 for a mount session on a file system the service has not finished
/// configuring.
///
/// A file system's endpoints are provisioned as it is brought to [`STATUS_AVAILABLE`], so
/// while it is still being configured there is no session to issue yet: that is the request
/// conflicting with the current state of the resource, and it clears on its own, which is why
/// the sentence tells the caller to try again rather than to do something first. This is the
/// sentence S3 Files answers with.
pub fn file_system_still_configuring(file_system_id: &str) -> ConflictException {
    super::conflict(
        file_system_id,
        super::RESOURCE_TYPE_FILE_SYSTEM,
        "The file system is still being configured. Please try again later.",
    )
}

/// The modelled 500 for an endpoint whose mount token the emulator's credential store did not
/// mint.
///
/// The token is what a client presents to connect, so an endpoint without one is not an
/// endpoint: this emulator failing to issue the session is a server-side failure, which is
/// what the modelled server error says.
pub fn mount_token_not_issued() -> InternalServerException {
    InternalServerException {
        error_code: "InternalServerException".to_string(),
        message: Some(
            "The mount session's mount token could not be issued. Retry your request."
                .to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Region's endpoints stand in that Region's own zones: one zone id per published zone,
    /// written with the Region's zone-id prefix.
    ///
    /// The rows differ along what the rule generalises over: a Region with the default three
    /// zones, one with more, one whose published letters skip a letter, and a Region in
    /// another partition — the zone counts and prefixes are the shared table's
    /// (`service_common::aws_availability_zones`), not a list written out here.
    #[test]
    fn an_endpoint_stands_in_a_zone_of_its_own_region() {
        for region in ["eu-west-1", "us-east-1", "ap-northeast-1", "us-gov-west-1"] {
            let published = ::service_common::aws_availability_zones::zone_letters(region).len();
            let prefix = ::service_common::aws_availability_zones::zone_id_prefix(region);
            let zones = region_availability_zone_ids(region);
            assert_eq!(
                zones.len(),
                published,
                "case {region:?}: expected one zone id per published zone ({published}), got \
                 {zones:?}"
            );
            for (index, zone) in zones.iter().enumerate() {
                let expected = format!("{prefix}-az{}", index + 1);
                assert_eq!(
                    *zone, expected,
                    "case {region:?}: expected the zone id {expected:?}, got {zone:?}"
                );
            }
        }
    }

    /// Every provisioned address is one of the service's own network, and no two endpoints of
    /// one store are given the same address.
    #[test]
    fn provisioned_addresses_are_distinct_addresses_of_the_services_network() {
        let network: ::ipnet::Ipv4Net = "198.19.0.0/16".parse().expect("the network must parse");
        let mut store = ComAmazonawsS3filesS3filesState::default();
        let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        // The rows differ along the Region a file system is provisioned in — a Region with
        // three zones and one with six — so the addresses are allocated across several file
        // systems of different sizes.
        for region in ["eu-west-2", "us-east-1", "eu-west-2"] {
            let provisioned = store.provision_mount_endpoints(region);
            assert_eq!(
                provisioned.len(),
                region_availability_zone_ids(region).len(),
                "case {region:?}: expected one endpoint per zone of the Region, got \
                 {provisioned:?}"
            );
            for endpoint in provisioned {
                let address: Ipv4Addr = endpoint
                    .ipv4_address
                    .parse()
                    .unwrap_or_else(|error| panic!("case {region:?}: {endpoint:?} must carry an address: {error}"));
                assert!(
                    network.contains(&address),
                    "case {region:?}: expected {endpoint:?} inside {network}, got {address}"
                );
                assert!(
                    seen.insert(endpoint.ipv4_address.clone()),
                    "case {region:?}: {endpoint:?} was given an address another endpoint \
                     already holds"
                );
            }
        }
    }

    /// Every endpoint reports the protocol's port and its own address, and reports an
    /// Availability Zone only where the file system was provisioned in one.
    #[test]
    fn an_endpoint_reports_the_placement_it_was_issued_over() {
        // (case, the zone the endpoint stands in, what the response reports)
        let rows = [
            ("a zone of the Region", "use1-az4", Some("use1-az4")),
            ("no zone at all", "", None),
        ];
        for (case, zone, expected) in rows {
            let endpoint = MountEndpoint {
                availability_zone_id: zone.to_string(),
                ipv4_address: "198.19.0.9".to_string(),
            };
            let reported =
                mount_session_endpoint(&endpoint, "a-token".to_string(), SystemTime::UNIX_EPOCH);
            assert_eq!(
                reported.availability_zone_id.as_deref(),
                expected,
                "case {case:?}: expected availabilityZoneId {expected:?}, got {:?}",
                reported.availability_zone_id
            );
            assert_eq!(
                reported.port,
                Some(MOUNT_SESSION_PORT),
                "case {case:?}: expected the NFS port, got {:?}",
                reported.port
            );
            assert_eq!(
                reported.ipv4_address.as_deref(),
                Some("198.19.0.9"),
                "case {case:?}: expected the endpoint's own address, got {:?}",
                reported.ipv4_address
            );
        }
    }
}
