// SPDX-License-Identifier: CC0-1.0

//! The published DNS name of a proxy, as the resolvers of this emulator answer it.
//!
//! A proxy publishes a NAME as its `dnsName` (`published_dns_name`), which a client hands to its
//! own resolver before it dials anything. WHICH address that name stands for is this service's
//! own fact: the proxy is this service's record, and the one address this emulator answers at is
//! where it is reached here.
//!
//! So this module is that one fact, answered through the register the owning service records
//! itself in ([`::service_common::published_resource_names`]), which is what every resolver of
//! this emulator asks: the service is recorded when it is mounted
//! ([`register_published_names`]) and each question is answered out of this service's live store,
//! so a proxy that has just been created is answered and one that has been deleted is answered by
//! nothing.
//!
//! What a name stands for follows from one rule: the value a proxy PUBLISHES resolves to the
//! address this emulator is served at ([`addressing::SERVED_LOOPBACK_ADDRESS`], the interface the
//! core binds its listeners on), because that is the one address of this deployment a client
//! holds. Nothing else is answered — a value made OUT of a published name, a label somebody put
//! in front of it, is no name this service published, and the zone such a name would sit in is
//! the OPERATOR's rather than this service's to decide, so a name this service did not publish is
//! left to the resolver that asked.
//!
//! Nothing is minted for a name: an address this emulator does not answer at would report a
//! resolution that never happened.
//!
//! LOCK ORDER: this service's own store is the only one taken here, and the register releases its
//! own record before asking, so no resolution path holds two guards.

use ::std::net::IpAddr;
use ::std::sync::Arc;

use ::service_common::data_plane_addressing as addressing;
use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames,
};

use super::ComAmazonawsElbproxyElbproxyState as ServiceState;

/// The key this service's reading is recorded in the register under.
///
/// The register holds ONE reading per key, and this service SHARES its signing name
/// ([`super::ARN_NAMESPACE`]) with both Elastic Load Balancing surfaces, which record their own
/// load balancers' names there as well: so this surface records its reading under a key of its
/// own — its own endpoint prefix, from the model's `aws.api#service` trait
/// (`smithy_query(query="service_info")`: `endpointPrefix` `elb-proxy`) — and a name is answered
/// by whichever surface publishes it rather than by one surface replacing another.
const REGISTER_KEY: &str = "elb-proxy";

/// Record this service as the publisher of its proxies' DNS names on `engine`, so every resolver
/// of this emulator answers them out of this service's own store.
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
    register.registering(REGISTER_KEY, Arc::new(PublishedProxyNames { state }));
}

/// The names this service publishes, read off the store that holds the proxies.
struct PublishedProxyNames {
    /// The ONE shared store the control plane writes, so a name is answered out of the proxy a
    /// create or a delete has just persisted.
    state: ::engine::ServiceState<ServiceState>,
}

impl PublishedResourceNames for PublishedProxyNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = compared(name);
        if asked.is_empty() {
            return None;
        }
        let store = self.state.lock();
        store
            .proxies
            .values()
            .any(|proxy| {
                let published = compared(&proxy.published_host);
                !published.is_empty() && published == asked
            })
            .then(|| {
                PublishedNameAnswer::Addresses(vec![IpAddr::V4(addressing::SERVED_LOOPBACK_ADDRESS)])
            })
    }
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
