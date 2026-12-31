// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-appconfigcloudextension-appconfig service.
//!
//! AWS Cloud Extensions serves AppConfig's two reads out of the Extension's own LOCAL
//! CACHE — "The Extension keeps the cache current by polling AWS AppConfig in the
//! background, so repeated calls don't call AWS AppConfig" (`GetConfiguration`) — so
//! what this service owns is that cache:
//! [`ComAmazonawsAppconfigcloudextensionAppconfigState::cache`], one
//! [`CachedConfiguration`] per [`CacheKey`], the (application, environment,
//! configuration profile) triple every operation of this service is addressed by.
//!
//! Neither operation writes a configuration of its own: both are `@readonly`, and what fills
//! the cache is the Extension's background poll of AppConfig ([`extension_poll`]) rather than
//! anything a request carries. That poll has no operation of its own in this service's model,
//! so it writes the cache through this state API
//! ([`ComAmazonawsAppconfigcloudextensionAppconfigState::put_configuration`]) and both handlers
//! read it through
//! [`ComAmazonawsAppconfigcloudextensionAppconfigState::configuration`].
//!
//! ONE stored profile answers both reads. A feature flag profile stores its flags
//! ([`CachedProfile::FeatureFlags`]), and the document `GetConfiguration` serves is
//! RENDERED from them — "For a feature flag profile, the flags rendered as JSON without
//! request context" — by the same evaluation `GetFlag` answers one flag with
//! ([`CachedFlag::resolve`]). So the two reads cannot disagree about a flag, and
//! `revision` cannot disagree with the content it describes: it is derived from the
//! served bytes on every read ([`CachedConfiguration::revision`]).

/// The cached configuration a read serves, and the revision and document derived from it.
pub mod cache;
/// The AUTHORING document of a feature flag profile, read into the flags the cache holds.
pub mod authored_flags;
/// The Extension's background poll of AWS AppConfig, which is what FILLS that cache.
pub mod extension_poll;
/// A cached feature flag, its variant rules, and what they resolve to for a request context.
pub mod flags;

pub use cache::{CachedConfiguration, CachedProfile, JSON_CONTENT_TYPE};
pub use extension_poll::{Unserved, POLL_INTERVAL};
pub use flags::{
    CachedFlag, CachedVariant, Relation, ResolvedFlag, VariantRule, MAX_RULE_DEPTH,
};

use std::collections::HashMap;
use std::time::SystemTime;

/// Per-service state for com-amazonaws-appconfigcloudextension-appconfig. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsAppconfigcloudextensionAppconfigState {
    /// The Extension's local cache: the configuration it currently holds for each
    /// (application, environment, configuration profile) triple.
    cache: HashMap<CacheKey, CachedConfiguration>,
    /// When the Extension last POLLED AWS AppConfig for each triple, which is what decides
    /// whether the next poll of it has fallen due ([`extension_poll`]).
    ///
    /// Bookkeeping of the poll rather than a second copy of a configuration, and bounded BY
    /// [`Self::cache`]: an instant is recorded only for a triple that cache HOLDS a
    /// configuration for ([`Self::record_poll`]), so this map can never hold more entries than
    /// that one, and a triple nothing is deployed for leaves nothing behind however many of them
    /// a caller names. A triple nothing has polled yet is absent from here, which is what makes
    /// the first read of it poll.
    polled: HashMap<CacheKey, SystemTime>,
}

/// What a cache entry is keyed by: the three identifiers every operation of this service
/// takes, as the request supplies them.
///
/// AppConfig identifiers are "the name or ID" of their level, and the Extension is
/// configured with the ones it polls, so a cache entry is keyed by exactly the triple a
/// read names rather than by a resolution of it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CacheKey {
    /// The AWS AppConfig application the configuration belongs to.
    pub application: String,
    /// The AWS AppConfig environment the configuration is deployed to.
    pub environment: String,
    /// The AWS AppConfig configuration profile the configuration is of.
    pub configuration: String,
}

impl CacheKey {
    /// The key of the triple `application` / `environment` / `configuration`.
    pub fn new(
        application: impl Into<String>,
        environment: impl Into<String>,
        configuration: impl Into<String>,
    ) -> Self {
        Self {
            application: application.into(),
            environment: environment.into(),
            configuration: configuration.into(),
        }
    }
}

impl ComAmazonawsAppconfigcloudextensionAppconfigState {
    /// Put `configuration` into the cache under `key`, replacing whatever the Extension
    /// held for that triple, and hand back the entry it replaced.
    ///
    /// This is what the Extension's background poll of AWS AppConfig does ([`extension_poll`]):
    /// it is the only way the cache changes, because both modelled operations are reads. A
    /// re-poll that found different content therefore changes what `GetConfiguration`
    /// serves AND the `revision` derived from it, with nothing to keep in step by hand.
    pub fn put_configuration(
        &mut self,
        key: CacheKey,
        configuration: CachedConfiguration,
    ) -> Option<CachedConfiguration> {
        self.cache.insert(key, configuration)
    }

    /// The configuration the Extension currently holds for `key`, or `None` when it
    /// holds none — which is what both reads refuse a request for.
    pub fn configuration(&self, key: &CacheKey) -> Option<&CachedConfiguration> {
        self.cache.get(key)
    }

    /// Whether the Extension's next poll of `key` has fallen due at `now`: it has when the
    /// Extension has never polled that triple, and again once [`POLL_INTERVAL`] has passed
    /// since the poll it last made.
    ///
    /// The instants are COMPARED rather than subtracted, so nothing here can overflow a
    /// `SystemTime` however long a store has been around.
    pub fn poll_is_due(&self, key: &CacheKey, now: SystemTime) -> bool {
        self.polled
            .get(key)
            .and_then(|polled| polled.checked_add(POLL_INTERVAL))
            .is_none_or(|due| now >= due)
    }

    /// Record that the Extension polled `key` at `now` — for a triple the cache HOLDS a
    /// configuration for, and for no other.
    ///
    /// That is the bound on this register (see [`Self::polled`]): what a poll found is what holds
    /// the next poll of it off until the interval has passed, while a triple nothing is deployed
    /// for records nothing at all, so no number of reads naming triples that do not exist grows
    /// the store. Such a read polls again, which costs one resolution against the AppConfig store
    /// and leaves this one as it was.
    pub fn record_poll(&mut self, key: CacheKey, now: SystemTime) {
        if self.cache.contains_key(&key) {
            self.polled.insert(key, now);
        }
    }

    /// Every triple the cache currently holds a configuration for.
    ///
    /// The cache is a map, so the order is not meaningful; callers that need one sort.
    pub fn cached_triples(&self) -> impl Iterator<Item = &CacheKey> {
        self.cache.keys()
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsAppconfigcloudextensionAppconfigState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsAppconfigcloudextensionAppconfigState>)
}
