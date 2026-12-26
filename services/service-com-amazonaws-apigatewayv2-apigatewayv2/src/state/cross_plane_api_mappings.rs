// SPDX-License-Identifier: CC0-1.0

//! WHERE a custom domain name's API MAPPINGS live — this service's own store, or the store of
//! the API Gateway control plane that created the domain name.
//!
//! A custom domain name is ONE resource of the account. API Gateway has two control planes over
//! it — the older one that owns REST APIs (`apigateway:CreateDomainName`, `POST /domainnames`)
//! and this one (`CreateDomainName`, `POST /v2/domainnames`) — and a name created through
//! either is the account's one custom domain name of that name, served on one endpoint. So
//! "does the account hold the domain name this path addresses" is a question asked of EVERY
//! store those records live in, exactly as it is asked for a routing rule
//! ([`super::cross_plane_routing_rules`]), and the name resolves when either holds it.
//!
//! The mapping a domain name's base path carries is ONE resource too. This service addresses it
//! by an identifier it assigns (`/v2/domainnames/{DomainName}/apimappings/{ApiMappingId}`) and
//! the other plane addresses the same mapping of the same domain name by the base path it
//! answers to (`/domainnames/{domainName}/basepathmappings/{basePath}`) — one base path of one
//! domain name routes to one api stage, whichever plane wrote it, and it is the record the
//! front door in front of that domain name routes a request by. A mapping created here on a
//! domain name the other plane holds therefore goes INTO that plane's own collection
//! (`rest::DomainNameEntry::base_path_mappings`, keyed there by base path and carrying the
//! identifier this plane addresses it by) rather than into a second collection beside it: two
//! collections would let one base path of one domain name claim two api stages, and only one of
//! them would ever serve a request.
//!
//! [`ApiMappingHome`] is what the operations are written against: each resolves the domain name
//! its path names, and then applies its one reading to the collection it found, whichever store
//! that collection came out of. A name BOTH planes hold resolves to this service's own record —
//! the store the handler is in — and only a name neither holds is the missing resource
//! `NotFoundException` reports.
//!
//! Another service's store is reached through its own `state` accessor on the SHARED engine,
//! under the lock order [`super::cross_plane_routing_rules`] states: a handler holds no store
//! lock of its own while this is asked, so nothing holds one store while taking another.

use super::*;

use ::service_com_amazonaws_apigateway_backplanecontrolservice::state as rest;

/// The api mappings of ONE custom domain name of the account, and the writes an api-mapping
/// operation applies to them.
///
/// Implemented by the record that HOLDS such a collection in either control plane's store, so an
/// api-mapping operation states its reading once and applies it to whichever home the name it
/// addresses resolved to. The collection is reported as this service's OWN records, which is
/// the form every reader here projects onto the modelled `ApiMapping` shape.
pub trait ApiMappingHome {
    /// The mappings this domain name holds, keyed by `ApiMappingId`.
    fn api_mappings(&self) -> BTreeMap<String, ApiMapping>;

    /// The `RoutingMode` this domain name's record states, in the spelling the plane that holds
    /// it gives the mode, or `None` for a record that states none.
    ///
    /// Which of a record's statements answer a request is the mode's to decide, and so is which
    /// apis may be associated with the record at all
    /// ([`super::custom_domain_api_protocol::uses_routing_rules`]) — so a mapping operation reads
    /// it off the home rather than off whichever store the record happened to be created in.
    fn routing_mode(&self) -> Option<String>;

    /// Store one mapping of this domain name under a fresh identifier, minted by the plane
    /// that holds the record, and report the STORED mapping.
    ///
    /// `None` only where the domain name is no longer there, which the resolver that handed
    /// this home out has already ruled out.
    fn create_api_mapping(
        &mut self,
        api_id: String,
        api_mapping_key: Option<String>,
        stage: String,
    ) -> Option<ApiMapping>;

    /// Rewrite the mapping `api_mapping_id` in place — an update moves no mapping to a new
    /// identifier — and report the stored record, or `None` when this domain name holds no
    /// mapping under that identifier.
    fn rewrite_api_mapping(
        &mut self,
        api_mapping_id: &str,
        api_id: String,
        api_mapping_key: Option<String>,
        stage: String,
    ) -> Option<ApiMapping>;

    /// Remove the mapping `api_mapping_id`, reporting whether this domain name held one.
    fn remove_api_mapping(&mut self, api_mapping_id: &str) -> bool;

    /// The mapping this domain name holds under `api_mapping_id`, if it holds one.
    fn api_mapping(&self, api_mapping_id: &str) -> Option<ApiMapping> {
        self.api_mappings().remove(api_mapping_id)
    }

    /// This domain name's mapping whose base path is `key`, if it holds one — the question a
    /// write asks before it claims a base path, since one base path of one domain name routes
    /// to exactly one api stage. `other_than` is the mapping the request ADDRESSES, which is
    /// never a second claim on its own base path; see [`DomainName::api_mapping_for_key`].
    fn api_mapping_for_key(&self, key: &str, other_than: Option<&str>) -> Option<ApiMapping> {
        self.api_mappings().into_values().find(|mapping| {
            other_than.is_none_or(|addressed| mapping.api_mapping_id != addressed)
                && mapping.base_path() == key
        })
    }
}

impl ApiMappingHome for DomainName {
    fn api_mappings(&self) -> BTreeMap<String, ApiMapping> {
        self.api_mappings.clone()
    }

    fn routing_mode(&self) -> Option<String> {
        Some(self.routing_mode.clone())
    }

    fn create_api_mapping(
        &mut self,
        api_id: String,
        api_mapping_key: Option<String>,
        stage: String,
    ) -> Option<ApiMapping> {
        let api_mapping_id = DomainName::mint_api_mapping_id(self);
        let record = ApiMapping {
            api_mapping_id: api_mapping_id.clone(),
            api_id,
            api_mapping_key,
            stage,
        };
        Some(
            self.api_mappings
                .entry(api_mapping_id)
                .or_insert(record)
                .clone(),
        )
    }

    fn rewrite_api_mapping(
        &mut self,
        api_mapping_id: &str,
        api_id: String,
        api_mapping_key: Option<String>,
        stage: String,
    ) -> Option<ApiMapping> {
        let record = self.api_mappings.get_mut(api_mapping_id)?;
        record.api_id = api_id;
        record.api_mapping_key = api_mapping_key;
        record.stage = stage;
        Some(record.clone())
    }

    fn remove_api_mapping(&mut self, api_mapping_id: &str) -> bool {
        self.api_mappings.remove(api_mapping_id).is_some()
    }
}

/// The api mappings of a custom domain name the REST control plane holds: that plane's own
/// collection, read and written in place.
///
/// The store is held by exclusive borrow rather than copied out, because the entries carry more
/// than this service's own records do — the creation rank that plane's listing orders them by,
/// and the base path it addresses them under — and because the identifier a mapping created here
/// is addressed by is minted by that store, in the form it mints every identifier of a record
/// held under one of its resources.
pub struct RestPlaneApiMappings<'store> {
    store: &'store mut rest::ComAmazonawsApigatewayBackplanecontrolserviceState,
    /// The key the domain name's record is held under in that store ([`rest::domain_name_key`]).
    key: String,
}

impl RestPlaneApiMappings<'_> {
    /// The domain name's record, which the resolver that built this home found.
    fn record(&self) -> Option<&rest::DomainNameEntry> {
        self.store.domain_names.get(&self.key)
    }

    /// The base path the mapping `api_mapping_id` answers to in that plane's collection — the
    /// key it is held under there, which is how a mapping addressed by this plane's identifier
    /// is found in it.
    fn base_path_of(&self, api_mapping_id: &str) -> Option<String> {
        self.record()?
            .base_path_mappings
            .values()
            .find(|mapping| mapping.api_mapping_id == api_mapping_id)
            .map(|mapping| mapping.base_path.clone())
    }
}

impl ApiMappingHome for RestPlaneApiMappings<'_> {
    fn routing_mode(&self) -> Option<String> {
        self.record().and_then(|record| record.routing_mode.clone())
    }

    fn api_mappings(&self) -> BTreeMap<String, ApiMapping> {
        self.record()
            .map(|record| {
                record
                    .base_path_mappings
                    .values()
                    .map(|mapping| (mapping.api_mapping_id.clone(), own_record(mapping)))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn create_api_mapping(
        &mut self,
        api_id: String,
        api_mapping_key: Option<String>,
        stage: String,
    ) -> Option<ApiMapping> {
        // The rank that plane's listing orders its mappings by, and the identifier THIS plane
        // addresses the mapping by, both minted by the store that holds the record.
        let sequence = self.store.next_sequence();
        let api_mapping_id = self.store.mint_sub_resource_id();
        let base_path = rest::base_path_key(api_mapping_key.as_deref());
        let record = self.store.domain_names.get_mut(&self.key)?;
        record.base_path_mappings.insert(
            base_path.clone(),
            rest::BasePathMappingEntry {
                base_path: base_path.clone(),
                api_mapping_id,
                rest_api_id: api_id,
                stage: Some(stage),
                sequence,
            },
        );
        // The record now HOLDS a mapping collection, and goes on holding it once the mappings
        // in it are deleted again — what that plane's own listing reports its page from.
        record.holds_base_path_mapping_collection = true;
        record.base_path_mappings.get(&base_path).map(own_record)
    }

    fn rewrite_api_mapping(
        &mut self,
        api_mapping_id: &str,
        api_id: String,
        api_mapping_key: Option<String>,
        stage: String,
    ) -> Option<ApiMapping> {
        let held_at = self.base_path_of(api_mapping_id)?;
        let moved_to = rest::base_path_key(api_mapping_key.as_deref());
        let record = self.store.domain_names.get_mut(&self.key)?;
        // A rewritten base path is the address the mapping answers to from now on, so the
        // mapping MOVES to its new key rather than being copied to it: the identifier is the
        // mapping's identity and the domain name goes on holding one mapping, not two.
        let mut moved = record.base_path_mappings.remove(&held_at)?;
        moved.base_path = moved_to.clone();
        moved.rest_api_id = api_id;
        moved.stage = Some(stage);
        record.base_path_mappings.insert(moved_to.clone(), moved);
        record.base_path_mappings.get(&moved_to).map(own_record)
    }

    fn remove_api_mapping(&mut self, api_mapping_id: &str) -> bool {
        let Some(held_at) = self.base_path_of(api_mapping_id) else {
            return false;
        };
        self.store
            .domain_names
            .get_mut(&self.key)
            .and_then(|record| record.base_path_mappings.remove(&held_at))
            .is_some()
    }
}

/// Apply `operation` to the api mappings of the custom domain name the account holds under
/// `domain_name`, or answer `None` when NEITHER control plane holds one — which is also the
/// answer where the other plane cannot be asked at all, since an engine carrying no store of
/// that service holds no domain name either.
///
/// This service's own records are resolved first, so a name both planes hold is served from the
/// store the handler is in; whatever `operation` leaves in the collection is persisted with the
/// record before the lock is released, so a mapping it created, rewrote or removed is what the
/// next call reads.
///
/// Call it with NO store lock of this service held — see this module's documentation.
pub fn with_api_mapping_home<Eng: ::std::marker::Send + ::std::marker::Sync + 'static, T>(
    engine: &Eng,
    domain_name: &str,
    operation: impl FnOnce(&mut dyn ApiMappingHome) -> T,
) -> Option<T> {
    if let Some(own) = super::service_state(engine) {
        let mut store = own.lock();
        if let Some(domain) = store.domain_names.get_mut(domain_name) {
            return Some(operation(domain));
        }
    }
    let owner = rest::service_state(engine)?;
    let mut store = owner.lock();
    // The other plane keys a custom domain name by its name, or by name AND id for a private
    // one several of which may carry one name; the api-mapping paths address a domain name by
    // its name alone, which is the public record's own key there.
    let key = rest::domain_name_key(domain_name, None);
    if !store.domain_names.contains_key(&key) {
        return None;
    }
    let mut home = RestPlaneApiMappings {
        store: &mut store,
        key,
    };
    Some(operation(&mut home))
}

/// One mapping the REST plane holds, as THIS service's own record: the same mapping, in the form
/// every reader here projects onto the modelled `ApiMapping` shape.
///
/// The base path "(none)" — "specify '(none)' if you do not want callers to specify any base
/// path name after the domain name" — is how that plane spells the ROOT mapping of a domain
/// name, which this plane spells as a mapping carrying no `ApiMappingKey` at all, so the two
/// spellings of one base path are translated rather than reported across.
fn own_record(held: &rest::BasePathMappingEntry) -> ApiMapping {
    ApiMapping {
        api_mapping_id: held.api_mapping_id.clone(),
        api_id: held.rest_api_id.clone(),
        api_mapping_key: Some(held.base_path.clone())
            .filter(|base_path| base_path != rest::NONE_BASE_PATH),
        // A mapping of that plane may name NO stage — "specify '(none)' if you want callers to
        // explicitly specify the stage name after any base path name" — while `Stage` is
        // required on every mapping written here, so a mapping that names none reports that
        // plane's own spelling of it.
        stage: held
            .stage
            .clone()
            .unwrap_or_else(|| rest::NONE_BASE_PATH.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seed one custom domain name of the REST control plane, in `routing_mode`.
    fn seed_rest_plane_domain_name(
        engine: &::engine::InMemoryEngine,
        domain: &str,
        routing_mode: Option<&str>,
    ) {
        let owner = rest::service_state(engine).expect("the REST control plane's store");
        let mut store = owner.lock();
        let entry = rest::DomainNameEntry {
            domain_name: domain.to_string(),
            routing_mode: routing_mode.map(str::to_string),
            ..rest::DomainNameEntry::default()
        };
        store.domain_names.insert(entry.key(), entry);
    }

    /// RULE: a mapping written on a domain name the OTHER control plane holds is persisted in
    /// that plane's own collection, under the base path it answers to there, and reads back as
    /// the same mapping — so what this plane created is what both planes report.
    #[test]
    fn a_mapping_round_trips_through_the_other_planes_collection() {
        let engine = ::engine::InMemoryEngine::new();
        let domain = "api.example.com";
        seed_rest_plane_domain_name(&engine, domain, Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"));

        // The rows vary what the two forms have to agree about: a one-segment base path, a
        // multi-segment one, and the ROOT mapping, which the two planes spell differently.
        let cases: &[(&str, Option<&str>, &str, &str)] = &[
            ("a one-segment base path", Some("r"), "r", "live"),
            (
                "a multi-segment base path",
                Some("orders/v2"),
                "orders/v2",
                "beta",
            ),
            ("the root mapping", None, rest::NONE_BASE_PATH, "live"),
        ];
        let mut minted: BTreeSet<String> = BTreeSet::new();
        for (case, key, expected_base_path, stage) in cases {
            let created = with_api_mapping_home(&engine, domain, |home| {
                home.create_api_mapping(
                    "abcd123456".to_string(),
                    key.map(str::to_string),
                    (*stage).to_string(),
                )
            })
            .flatten()
            .unwrap_or_else(|| panic!("case {case:?}: expected the domain name to have a home"));
            assert_eq!(
                created.api_mapping_key.as_deref(),
                *key,
                "case {case:?}: expected the created mapping to report the key {key:?}, got \
                 {created:?}"
            );
            assert!(
                minted.insert(created.api_mapping_id.clone()),
                "case {case:?}: every minted identifier must be new, got \
                 {:?} twice",
                created.api_mapping_id
            );

            // It is held in the OTHER plane's collection, under the base path that plane
            // addresses it by — the record its own front door routes a request with.
            let owner = rest::service_state(&engine).expect("the REST control plane's store");
            let store = owner.lock();
            let held = store
                .domain_names
                .get(domain)
                .and_then(|record| record.base_path_mappings.get(*expected_base_path))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a mapping at {expected_base_path:?}")
                });
            assert_eq!(
                (held.api_mapping_id.as_str(), held.stage.as_deref()),
                (created.api_mapping_id.as_str(), Some(*stage)),
                "case {case:?}: expected the stored mapping to carry the identifier and stage \
                 the create reported, got {held:?}"
            );
            drop(store);

            // And a later call reads back exactly the mapping the create reported.
            let read = with_api_mapping_home(&engine, domain, |home| {
                home.api_mapping(&created.api_mapping_id)
            })
            .flatten();
            assert_eq!(
                read.as_ref().map(|mapping| format!("{mapping:?}")),
                Some(format!("{created:?}")),
                "case {case:?}: expected a later read to report {created:?}, got {read:?}"
            );
        }
    }

    /// RULE: a rewrite moves the mapping to the base path it answers to from now on, keeping
    /// its identifier, and a removal takes it out of the collection that holds it.
    #[test]
    fn a_rewrite_and_a_removal_are_persisted_with_the_domain_name() {
        let engine = ::engine::InMemoryEngine::new();
        let domain = "api.example.com";
        seed_rest_plane_domain_name(&engine, domain, None);

        let created = with_api_mapping_home(&engine, domain, |home| {
            home.create_api_mapping("abcd123456".to_string(), Some("r".to_string()), "live".to_string())
        })
        .flatten()
        .expect("the domain name the other plane holds");

        let rewritten = with_api_mapping_home(&engine, domain, |home| {
            home.rewrite_api_mapping(
                &created.api_mapping_id,
                "efgh789012".to_string(),
                Some("orders".to_string()),
                "beta".to_string(),
            )
        })
        .flatten()
        .expect("the mapping the create stored");
        assert_eq!(
            (
                rewritten.api_mapping_id.as_str(),
                rewritten.api_id.as_str(),
                rewritten.api_mapping_key.as_deref(),
                rewritten.stage.as_str()
            ),
            (
                created.api_mapping_id.as_str(),
                "efgh789012",
                Some("orders"),
                "beta"
            ),
            "expected the rewrite to keep the identifier and report the new members, got \
             {rewritten:?}"
        );

        // The base path it used to answer to is free again, and the one it moved to holds it.
        let held = with_api_mapping_home(&engine, domain, |home| {
            (
                home.api_mapping_for_key("r", None).is_some(),
                home.api_mapping_for_key("orders", None)
                    .map(|mapping| mapping.api_mapping_id),
            )
        })
        .expect("the domain name the other plane holds");
        assert_eq!(
            held,
            (false, Some(created.api_mapping_id.clone())),
            "expected the mapping to have MOVED to its new base path, got {held:?}"
        );

        let removed = with_api_mapping_home(&engine, domain, |home| {
            (
                home.remove_api_mapping(&created.api_mapping_id),
                home.remove_api_mapping(&created.api_mapping_id),
            )
        })
        .expect("the domain name the other plane holds");
        assert_eq!(
            removed,
            (true, false),
            "expected the first removal to report the mapping and the second to report none, \
             got {removed:?}"
        );
        let after = with_api_mapping_home(&engine, domain, |home| home.api_mappings().len())
            .expect("the domain name the other plane holds");
        assert_eq!(after, 0, "expected the collection to be empty, got {after}");
    }

    /// RULE: only a name NEITHER control plane holds has no home — a name either plane holds
    /// resolves to the mapping collection of that record, whichever plane created it and
    /// whatever routing mode it carries.
    #[test]
    fn only_a_domain_name_neither_plane_holds_has_no_home() {
        let engine = ::engine::InMemoryEngine::new();
        seed_rest_plane_domain_name(&engine, "rest.example.com", Some("ROUTING_RULE_ONLY"));
        seed_rest_plane_domain_name(&engine, "modeless.example.com", None);

        // (case, the name the request addresses, is there a home for it?)
        let cases: &[(&str, &str, bool)] = &[
            ("a name the other plane holds", "rest.example.com", true),
            (
                "a record of that plane stating no routing mode",
                "modeless.example.com",
                true,
            ),
            ("a name neither plane holds", "nobody.example.com", false),
        ];
        for (case, domain_name, expected) in cases {
            let found =
                with_api_mapping_home(&engine, domain_name, |home| home.api_mappings().len());
            assert_eq!(
                found.is_some(),
                *expected,
                "case {case:?}: expected a home there to be {expected}, got {found:?}"
            );
        }
    }
}
