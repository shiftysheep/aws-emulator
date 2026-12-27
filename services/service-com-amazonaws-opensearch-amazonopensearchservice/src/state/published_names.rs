// SPDX-License-Identifier: CC0-1.0

//! The DNS names and addresses a DOMAIN's endpoints resolve to, as the resolvers of this
//! emulator ask for them.
//!
//! `DomainStatus$Endpoint` is the "domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain", `DomainStatus$EndpointV2` the version 2 endpoint
//! provisioned beside it ("if `IPAddressType` [is] set to `dualstack`, a version 2 domain
//! endpoint is provisioned. This endpoint functions like a normal endpoint, except that it works
//! with both IPv4 and IPv6 IP addresses") and `DomainStatus$Endpoints` the endpoints of a domain
//! reached inside a VPC. Every one of those values is handed to a client that then RESOLVES it,
//! and WHICH addresses each endpoint of a domain answers at is this service's own fact and
//! nobody else's: the endpoint is this service's record.
//!
//! So this module is that one fact, answered through the register the owning service records
//! itself in ([`::service_common::published_resource_names`]), which is what every resolver of
//! this emulator asks: the service is recorded when it is mounted
//! ([`register_published_names`]) and each question is answered out of this service's live
//! store, so a domain whose address type has changed or that has been deleted is answered out of
//! what the store holds NOW.
//!
//! What a name stands for follows from ONE rule, the one the model states for the endpoints
//! themselves:
//!
//! * an endpoint reached over IPv4 resolves to the IPv4 address this emulator answers it at;
//! * the VERSION 2 endpoint of a `dualstack` domain — `EndpointV2` for a public domain, the
//!   `vpcv2` entry for one inside a VPC — "works with both IPv4 and IPv6 IP addresses", so it
//!   resolves to the addresses of BOTH families the interface it is served on holds: that same
//!   IPv4 address and the IPv6 address of the same interface, which is what makes a client
//!   configured with the version 2 endpoint able to reach it over either family.
//!
//! BOTH spellings of each endpoint are answered, because both are values a client was handed and
//! then resolves: the value the control plane PUBLISHES for it ([`Domain::published_endpoint`]
//! and its siblings, which is an address this emulator answers that endpoint at) and the host
//! AWS NAMES it by, which this service announces beside it and the data plane serves host-style
//! ([`crate::service::domain_rest`]). A value made OUT of one of those — it stripped of its port,
//! or a label put in front of it — is no value this service published and is answered by nothing
//! here.
//!
//! The ADDRESSES themselves are read off the endpoint this emulator really answers at: the host
//! of the listener it opened for the domain ([`crate::state::domain_plane`]), and the interface
//! the core binds its listeners on where a record names no address of its own. The version 2
//! endpoint's second address is the SAME interface's address in the other family
//! ([`other_family_address`]), and that address is one this emulator answers THAT domain at: the
//! plane records both spellings of the address it is served at as answered by this service
//! ([`crate::state::domain_plane`]) and the data plane resolves both to the domain
//! ([`crate::service::domain_rest`]), so a client that resolves the version 2 endpoint to its IPv6
//! address and sends there reaches the domain. Nothing is minted for a name: an address this
//! emulator does not answer that endpoint at would report a resolution that never happened.
//!
//! LOCK ORDER: this service's own store is the only one taken here, and the register releases its
//! own record before asking, so no resolution path holds two guards.

use ::std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use ::std::sync::Arc;

use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames,
};

use super::ComAmazonawsOpensearchAmazonopensearchserviceState as ServiceState;
use super::Domain;

/// Record this service as the publisher of its domains' endpoint names on `engine`, so every
/// resolver of this emulator answers them out of this service's own store.
///
/// Called when the service is mounted; mounting it again records the same reading over the same
/// store. Nothing is recorded on an engine that vends no register, where a published name simply
/// resolves to nothing, as it did before one existed.
pub fn register_published_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(register) = PublishedResourceNameRegister::of(engine) else {
        return;
    };
    let Some(state) = super::service_state(engine) else {
        return;
    };
    register.registering(super::ARN_NAMESPACE, Arc::new(PublishedDomainNames { state }));
}

/// The endpoint names this service publishes, read off the store that holds the domains.
struct PublishedDomainNames {
    /// The ONE shared store the control plane writes, so a name is answered out of the domain a
    /// create, an update or a delete has just persisted.
    state: ::engine::ServiceState<ServiceState>,
}

impl PublishedResourceNames for PublishedDomainNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = compared(name);
        if asked.is_empty() {
            return None;
        }
        let store = self.state.lock();
        store
            .domains
            .values()
            .find_map(|domain| endpoint_addresses(domain, &asked))
            .map(PublishedNameAnswer::Addresses)
    }
}

/// The addresses ONE domain answers `asked` at, and `None` for a value that is no spelling of an
/// endpoint of that domain.
///
/// Every spelling of each endpoint is held against the value asked about ([`endpoint_spellings`]),
/// and the answer is the addresses of THAT endpoint ([`endpoint_family_addresses`]): the address
/// of the interface this emulator answers the domain at, and — for the version 2 endpoint, which
/// works over both families — that same interface's address in the other family beside it.
fn endpoint_addresses(domain: &Domain, asked: &str) -> Option<Vec<IpAddr>> {
    endpoint_spellings(domain)
        .into_iter()
        .find(|(spelling, _both_families)| compared(spelling) == asked)
        .map(|(_spelling, both_families)| {
            endpoint_family_addresses(served_address(domain), both_families)
        })
}

/// The addresses ONE endpoint of a domain answers at, in the order a resolver answers them (IPv4
/// first, as a resolver that prefers it does).
///
/// `served` is the address of the interface this emulator answers that domain at
/// ([`served_address`]). An endpoint reached over ONE family answers at that address alone. The
/// version 2 endpoint "works with both IPv4 and IPv6 IP addresses" (`DomainStatus$EndpointV2`),
/// so it answers at the address of EACH family the same interface holds
/// ([`other_family_address`]) — and, where this service can read only the one it is served at,
/// at that address alone rather than at an address nothing answers.
fn endpoint_family_addresses(served: IpAddr, both_families: bool) -> Vec<IpAddr> {
    let mut addresses = vec![served];
    if both_families {
        addresses.extend(other_family_address(served));
    }
    addresses.sort_by_key(IpAddr::is_ipv6);
    addresses
}

/// The address of the SAME interface in the other address family, and `None` where this service
/// cannot read one.
///
/// The interface everything this emulator serves is answered on is this machine's LOOPBACK
/// interface (`service_common::data_plane_addressing::SERVED_LOOPBACK_ADDRESS`, and the core's own
/// default bind address behind it), and that one interface holds an address in each family: the
/// `127.0.0.0/8` address RFC 1122 §3.2.1.3 reserves for it, and `::1`, "the loopback address" RFC
/// 4291 §2.5.3 assigns to it. So for an endpoint served there, the address the SAME endpoint is
/// reached at over the other family follows from the address it is served at.
///
/// For an interface this emulator may be bound on that is NOT the loopback one, the other
/// family's address of that interface is not something this service holds, so there is none to
/// answer: an endpoint then reports only the address it is really served at.
pub(crate) fn other_family_address(served: IpAddr) -> Option<IpAddr> {
    if !served.is_loopback() {
        return None;
    }
    match served {
        IpAddr::V4(_) => Some(IpAddr::V6(Ipv6Addr::LOCALHOST)),
        IpAddr::V6(_) => Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
    }
}

/// The SAME socket address written at the other address family of its own interface — the
/// `host:port` a client that resolved an endpoint of this emulator to that address dials — and
/// `None` for an authority whose interface holds no other address this service can read
/// ([`other_family_address`]) and for a value that is no `host:port` at all.
///
/// An IPv6 host is written in brackets, which is how an authority carries an address whose own
/// notation holds colons (RFC 3986 §3.2.2) and how the core writes the authority of a listener
/// bound on one.
pub(crate) fn other_family_authority(authority: &str) -> Option<String> {
    use ::service_common::data_plane_addressing::{addressed_port, host_only};

    let host = host_only(authority);
    let served: IpAddr = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()?;
    let port = u16::try_from(addressed_port(Some(authority))?).ok()?;
    Some(::std::net::SocketAddr::new(other_family_address(served)?, port).to_string())
}

/// Every value a client may have been handed for an endpoint of `domain`, as
/// `(the value, whether that endpoint works over BOTH address families)`.
///
/// Each endpoint contributes two: the value the control plane publishes for it — an address this
/// emulator answers that endpoint at — and the host AWS names it by, which this service announces
/// beside the address and the data plane serves host-style. Which endpoints a domain HAS is the
/// model's: the public endpoint and, for a `dualstack` one, the version 2 endpoint beside it, or
/// the VPC-access endpoints of a domain reached inside a VPC, whose `vpcv2` entry is the
/// dual-stack one.
fn endpoint_spellings(domain: &Domain) -> Vec<(String, bool)> {
    // The access mode decides which endpoints a domain HAS, and it is ONE fact: a domain holds
    // the VPC-access endpoints exactly when it holds the hosts AWS names them by, so the hosts
    // are what the mode is read off and the addresses are the values published under the same
    // keys ([`super::Domain::vpc_access_endpoints`]).
    let Some(hosts) = domain.vpc_access_hosts() else {
        let mut spellings = vec![
            (domain.published_endpoint(), false),
            (domain.announced_host(), false),
            (domain.endpoint.clone(), false),
        ];
        if let Some(published) = domain.public_endpoint_v2() {
            spellings.push((published, true));
        }
        if let Some(host) = domain.endpoint_v2_host() {
            spellings.push((host, true));
        }
        return spellings;
    };
    let addresses = domain.vpc_access_endpoints().unwrap_or_default();
    hosts
        .into_iter()
        .chain(addresses)
        .map(|(key, spelling)| {
            let dual_stack = key == super::ENDPOINTS_KEY_VPC_DUALSTACK;
            (spelling, dual_stack)
        })
        .collect()
}

/// The address this emulator answers `domain`'s data plane at: the host of the listener it opened
/// for the domain ([`crate::state::domain_plane`]), read off the authority that listener was
/// published under, and the interface the core binds its listeners on
/// (`emulator_server::DEFAULT_BIND_ADDRESS`, as the core itself states it) for a domain whose
/// record names no address of its own — which is where everything this emulator serves is
/// answered.
///
/// An IPv6 host is written in brackets inside an authority (RFC 3986 §3.2.2), which the address
/// inside it does not carry.
fn served_address(domain: &Domain) -> IpAddr {
    domain
        .plane_authority
        .as_deref()
        .map(::service_common::data_plane_addressing::host_only)
        .and_then(|host| {
            host.trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<IpAddr>()
                .ok()
        })
        .unwrap_or(::emulator_server::DEFAULT_BIND_ADDRESS)
}

/// `name` as names are compared: without the trailing dot that spells the root explicitly, and
/// case-folded — a name is compared without regard to case (RFC 4343).
fn compared(name: &str) -> String {
    let named = name.trim();
    named
        .strip_suffix('.')
        .unwrap_or(named)
        .to_ascii_lowercase()
}
