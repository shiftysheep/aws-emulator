// SPDX-License-Identifier: CC0-1.0

//! The DNS names an app PUBLISHES for its hosted sites, and the addresses each one resolves to.
//!
//! `App$defaultDomain` is the domain an app's hosting is announced under and
//! `Branch$displayName` "is used as the default domain prefix", so a client that was handed both
//! RESOLVES `<displayName>.<defaultDomain>` before it visits the site. One app therefore
//! publishes a FAMILY of names — one per branch it holds — and what each one stands for follows
//! from one rule:
//!
//! * `<displayName>.<defaultDomain>` resolves to the addresses this emulator publishes for that
//!   app's hosting ([`super::hosting_edge_address::hosting_edge_addresses`], read off the app's
//!   own record — the addresses of its own hosting edge, which carry the class a hosting edge is
//!   published at);
//! * every other name under the app's domain, the domain itself included, resolves to nothing —
//!   which is the name that does not exist a resolver answers `NXDOMAIN` for, carrying the `SOA`
//!   of the app's own domain ([`app_domain_authority`]), so a client can tell a branch that is
//!   published from a label nothing serves.
//!
//! The names are answered through the register the owning service records itself in
//! ([`::service_common::published_resource_names`]), which is what the resolvers of this emulator
//! ask: the service is recorded when it is mounted ([`register_published_names`]) and every
//! question is answered out of this service's own store, so an app whose branch has just been
//! created or deleted is answered out of what it holds NOW and nothing is duplicated anywhere.
//!
//! This is the DNS half of the announced domain; what a request addressed to one of these hosts
//! is answered with is the hosting edge (`crate::service`), and the names themselves are composed
//! by [`super::hosting_address`].
//!
//! LOCK ORDER: only this service's own store is taken, for the one reading, and no other lock is
//! held while it is.

use ::std::sync::Arc;

use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames, ZoneAuthority,
};

use super::{hosted_branch_host, hosted_site_host, ComAmazonawsAmplifyAmplifyState};

/// The signing name this service is recorded in the register under, which is the key one
/// service's own reading of its published names is held at.
const SERVICE_NAMESPACE: &str = "amplify";

/// Record this service as the publisher of its apps' hosting names on `engine`, so every resolver
/// of this emulator answers them out of this service's own store.
///
/// Called when the service is mounted; mounting it again records the same reading over the same
/// store. Nothing is recorded on an engine that vends no register or no store of this service,
/// where such a name simply resolves to nothing, as it did before one existed.
pub fn register_published_names<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
) {
    let Some(register) = PublishedResourceNameRegister::of(engine) else {
        return;
    };
    let Some(state) = super::service_state(engine) else {
        return;
    };
    register.registering(SERVICE_NAMESPACE, Arc::new(PublishedAppNames { state }));
}

/// The names this service publishes, read off the store that holds the apps and their branches.
struct PublishedAppNames {
    /// The ONE shared store the control plane writes, so a name is answered out of the app a
    /// create, a `CreateBranch` or a delete has just persisted.
    state: ::engine::ServiceState<ComAmazonawsAmplifyAmplifyState>,
}

impl PublishedResourceNames for PublishedAppNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = hosted_site_host(name);
        if asked.is_empty() {
            return None;
        }
        let store = self.state.lock();
        for app in store.apps.values() {
            let domain = hosted_site_host(&app.app.default_domain);
            if domain.is_empty() {
                continue;
            }
            // A name under THIS app's domain, or the domain itself: every other name is one this
            // app says nothing about, and an app's domain carries its own id, so no name is under
            // two apps' domains at once.
            if asked != domain
                && !asked
                    .strip_suffix(domain.as_str())
                    .is_some_and(|label| label.ends_with('.'))
            {
                continue;
            }
            let serving = app.branches.values().any(|branch| {
                hosted_branch_host(&branch.branch.display_name, &domain) == asked
            });
            if serving && !app.hosting_addresses.is_empty() {
                return Some(PublishedNameAnswer::Addresses(app.hosting_addresses.clone()));
            }
            // A name under the app's domain that no branch of it is served at — the domain
            // itself, a label naming no branch, and a branch's name once it is deleted — is
            // answered as the name that does not exist the app's own domain says it is.
            return Some(PublishedNameAnswer::Nonexistent(app_domain_authority(
                &domain,
            )));
        }
        None
    }
}

/// The AUTHORITY the domain an app's names sit under states for a name it publishes nothing
/// under: that domain's own `SOA`, which a negative answer carries so a resolver can cache the
/// absence (RFC 2308 §3).
///
/// The PRIMARY NAME SERVER is this machine's own name
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]): the names are answered by the
/// resolvers of this emulator, which run here, and no name-server host is published for the
/// domain — so the record names where the authority really is rather than a host of AWS's own
/// that nothing here answers at. The fields that follow it, and the record's TTL, are the tree's
/// one reading of what the `SOA` of a zone Amazon Web Services operates carries
/// ([`::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL`]), so two negative answers of this
/// emulator cannot state different ones.
fn app_domain_authority(domain: &str) -> ZoneAuthority {
    ZoneAuthority {
        zone: domain.to_string(),
        start_of_authority: format!(
            "{}. {}",
            ::service_common::data_plane_addressing::LOOPBACK_ZONE,
            ::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL
        ),
        ttl: ::service_common::dns_record_wire::ZONE_SOA_TTL,
    }
}
