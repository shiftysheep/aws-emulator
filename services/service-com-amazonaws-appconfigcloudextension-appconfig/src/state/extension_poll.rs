// SPDX-License-Identifier: CC0-1.0

//! The POLL that fills the Extension's local cache: what the Extension reads out of AWS
//! AppConfig, and when.
//!
//! `GetConfiguration` is documented as "Returns the latest deployed configuration for an
//! application, environment, and configuration profile, served from the Extension's local
//! cache. The Extension keeps the cache current by polling AWS AppConfig in the background, so
//! repeated calls don't call AWS AppConfig" — so a read answers from the cache
//! ([`crate::state`]) and this module is the only thing that FILLS it.
//!
//! # What it reads, and from where
//!
//! Nothing here is synthesised: the Extension reads the AppConfig DATA PLANE, which is the
//! capability a deployer approves for it — the `aws:appconfig` extension's own configuration
//! schema declares the `appconfigdata` capability over `StartConfigurationSession` and
//! `GetLatestConfiguration`
//! (`services/service-com-amazonaws-cloudextensions-controlplane`'s extension catalog) — so
//! what lands in the cache is exactly what that data plane serves for the triple: the content
//! the in-force deployment put in service, its media type and the deployed version's label,
//! resolved through that service's own reading of what is deployed
//! (`::service_com_amazonaws_appconfigdata_appconfigdata::state::resolve_deployed_triple`). A
//! triple nothing is deployed for therefore puts nothing in the cache, and both reads of this
//! service answer for a cache that holds nothing for it.
//!
//! # When it runs
//!
//! The poll is the EXTENSION's own, on the interval its configuration schema declares
//! ([`POLL_INTERVAL`]), so it is owed by the CLOCK rather than by any request: a read brings
//! the cache up to whatever the clock has already made due — the first poll of a triple a read
//! names, and the next one once the interval has passed — which was owed at that same instant
//! even if nobody had called. A poll that finds nothing deployed leaves the store exactly as it
//! was: the entry is a CACHE, and what the Extension last served stays served until a poll finds
//! something else (the extension's own `backupDirectory` setting exists for exactly that reason),
//! while a triple nothing is deployed for leaves nothing behind at all — which is what keeps the
//! store bounded by what AWS AppConfig holds rather than by the triples callers name
//! ([`crate::state::ComAmazonawsAppconfigcloudextensionAppconfigState::record_poll`]).
//!
//! # What a read it fills nothing for is told
//!
//! Both reads go through [`served`], so a triple the Extension can serve nothing for is
//! refused with what AWS AppConfig answered ([`Unserved`]): the resource that data plane
//! reports it does not hold, and the wording of its own refusal. The Extension is a cache in
//! front of AppConfig, so it reports what AppConfig reports — that nothing has been deployed
//! into the environment, say — rather than a claim about the identifiers the request carried.

use std::time::{Duration, SystemTime};

use ::service_com_amazonaws_appconfig_amazonappconfig::state::{
    no_deployed_configuration, ComAmazonawsAppconfigAmazonappconfigState as AppConfigState,
    FEATURE_FLAGS_PROFILE_TYPE, RolloutBucket,
};
use ::service_com_amazonaws_appconfigdata_appconfigdata::state::{
    resolve_deployed_triple, NameBindings, ResolvedTriple, ServedConfiguration,
    UnresolvedResource, RESOURCE_TYPE_CONFIGURATION,
};

use super::authored_flags::authored_flags;
use super::{CacheKey, CachedConfiguration};

/// How often the Extension polls AWS AppConfig for a new deployed configuration.
///
/// The default its own configuration schema declares — the `pollIntervalSeconds` setting of
/// every released `aws:appconfig` version, whose default is 45
/// (`services/service-com-amazonaws-cloudextensions-controlplane`'s extension catalog) — so the
/// interval this emulator polls on is the one a deployer reads off the extension rather than a
/// number chosen here.
pub const POLL_INTERVAL: Duration = Duration::from_secs(45);

/// Why the Extension can serve nothing for a triple: what AWS AppConfig answered the poll
/// that was to fill the cache entry.
///
/// The Extension is a cache in front of that service, so what it reports for a triple it
/// holds nothing for is what that service reports — the RESOURCE AppConfig does not hold,
/// and the wording of its own refusal — rather than a reading of the request's members.
#[derive(Debug, Clone)]
pub enum Unserved {
    /// AWS AppConfig holds no such resource for the triple: the `ResourceType` it names —
    /// a level of the hierarchy, the deployment that would have put a configuration into
    /// the environment, or the configuration itself — and that refusal's message.
    Missing {
        /// The `ResourceType` the data plane names, which is what the refusal reports as
        /// the item the problem concerns.
        resource: &'static str,
        /// What the data plane's own refusal says.
        message: String,
    },
    /// AWS AppConfig cannot be read at all, so nothing is known about the triple — this
    /// service's own store being unreachable is the same failure.
    Unreachable,
}

impl Unserved {
    /// The resource AWS AppConfig reports it does not hold, as its refusal words it.
    fn missing(unresolved: &UnresolvedResource) -> Self {
        Self::Missing {
            resource: unresolved.resource_type,
            message: unresolved.message.clone(),
        }
    }
}

/// What the Extension serves for `key` at `now`: the configuration its cache holds once the
/// poll the clock has already made due has run, or why AWS AppConfig has nothing for that
/// triple.
///
/// Called by both reads before they answer, so neither decides for itself when a poll is due
/// or how a triple nothing is deployed for is refused. It takes this service's store, then
/// the AppConfig store, then this one again, never two at once: the poll reads the other
/// service's records with no guard of this one held.
///
/// A poll that found nothing deployed leaves the store exactly as it was: the entry is a
/// CACHE, so what the Extension last served stays served until a poll finds something else,
/// and only a triple the cache holds nothing for is refused.
pub fn served<Eng: Send + Sync + 'static>(
    engine: &Eng,
    key: &CacheKey,
    region: &str,
    now: SystemTime,
) -> Result<CachedConfiguration, Unserved> {
    let Some(state) = crate::state::service_state(engine) else {
        return Err(Unserved::Unreachable);
    };
    // Inside the interval the entry the last poll left is what a read answers from, which is
    // what "repeated calls don't call AWS AppConfig" means. A triple the cache holds nothing
    // for has no poll recorded against it
    // ([`ComAmazonawsAppconfigcloudextensionAppconfigState::record_poll`]), so such a read
    // always asks AppConfig — both for the configuration and, failing that, for the reason.
    if !state.lock().poll_is_due(key, now) {
        if let Some(held) = state.lock().configuration(key).cloned() {
            return Ok(held);
        }
    }
    let polled = deployed_configuration(engine, key, region, now);
    let mut store = state.lock();
    match polled {
        // The entry first, then the poll that found it: the register of poll instants holds
        // one only for a triple the cache holds a configuration for, which is what bounds it
        // — so no number of reads naming triples nothing is deployed for grows it.
        Ok(configuration) => {
            store.put_configuration(key.clone(), configuration.clone());
            store.record_poll(key.clone(), now);
            Ok(configuration)
        }
        Err(unserved) => {
            store.record_poll(key.clone(), now);
            store.configuration(key).cloned().ok_or(unserved)
        }
    }
}

/// What AWS AppConfig has deployed for `key`, as the Extension caches it, or why that data
/// plane serves nothing for the triple — because no such application, environment or profile
/// exists, because nothing is deployed to it, or because the content in force cannot be read.
///
/// WHICH position in a gradual rollout the Extension stands at is its own, and a fixed one: a
/// rollout reaches a target once it has passed that target's position, and the Extension is ONE
/// target, so its position is derived from the triple it polls
/// (`RolloutBucket::of_key`) and does not move between two polls of the same configuration.
fn deployed_configuration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    key: &CacheKey,
    region: &str,
    now: SystemTime,
) -> Result<CachedConfiguration, Unserved> {
    let target = RolloutBucket::of_key(&format!(
        "{}/{}/{}",
        key.application, key.environment, key.configuration
    ));
    let resolution = resolve_deployed_triple(
        engine,
        &NameBindings::default(),
        region,
        &key.application,
        &key.environment,
        &key.configuration,
        target,
        now,
    )
    .ok_or(Unserved::Unreachable)?;
    let binding = resolution.map_err(|unresolved| Unserved::missing(&unresolved))?;
    let Some(served) = binding.configuration.as_deref() else {
        // The deployment stands and its rollout has not reached the Extension yet, so
        // nothing is in force HERE: the data plane's own answer for a triple with no
        // configuration in force for the position reading it.
        return Err(Unserved::Missing {
            resource: RESOURCE_TYPE_CONFIGURATION,
            message: no_deployed_configuration(
                &key.application,
                &key.environment,
                &key.configuration,
            ),
        });
    };
    let authored = authored_document(engine, &binding.resolved, target);
    Ok(cached(served, authored.as_deref()))
}

/// The AUTHORING document of the configuration in force for `resolved`, for a FEATURE FLAG
/// profile, and `None` for every other profile — whose configuration IS the bytes the data plane
/// serves.
///
/// A feature flag profile's variants and their rules are part of the flag DEFINITIONS, which the
/// document a consumer receives does not carry ([`super::authored_flags`]), so the Extension
/// reads the document the deployment in force for its own position delivered. A profile whose
/// configuration lives at another store delivered no document of AppConfig's own, and is cached
/// as the bytes that store serves.
fn authored_document<Eng: Send + Sync + 'static>(
    engine: &Eng,
    resolved: &ResolvedTriple,
    target: RolloutBucket,
) -> Option<Vec<u8>> {
    let state: ::engine::ServiceState<AppConfigState> =
        ::service_com_amazonaws_appconfig_amazonappconfig::state::service_state(engine)?;
    let store = state.lock();
    let application = store.application(&resolved.application_id)?;
    let profile = application.profiles.get(&resolved.configuration_profile_id)?;
    if profile.profile_type != FEATURE_FLAGS_PROFILE_TYPE {
        return None;
    }
    Some(
        application
            .environments
            .get(&resolved.environment_id)?
            .in_force_deployment(&resolved.configuration_profile_id, target)?
            .delivered_configuration()?
            .content
            .clone(),
    )
}

/// The cache entry for a configuration the data plane serves.
///
/// A FEATURE FLAG profile is cached as the FLAGS its deployed document configures
/// ([`super::authored_flags`]) — their switches, their attribute values and the variants whose
/// rules `GetFlag` evaluates against a request context — and `GetConfiguration` renders the
/// document back out of them, which is what makes the two reads two views of one profile. Every
/// other profile's configuration IS its bytes, cached unchanged under the media type the
/// deployed version declares.
fn cached(served: &ServedConfiguration, authored: Option<&[u8]>) -> CachedConfiguration {
    let entry = match authored.and_then(authored_flags) {
        Some(flags) => CachedConfiguration::feature_flags(flags),
        // A profile whose deployed document configures no flags at all carries none to cache, so
        // its bytes are cached as they are rather than as an empty flag set, which would report
        // every flag of it as one nothing configures.
        None => CachedConfiguration::freeform(&served.content_type, served.content.clone()),
    };
    match &served.version_label {
        Some(label) => entry.with_version_label(label),
        None => entry,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{service_state, CacheKey};

    /// RULE: a poll leaves a record behind only for a triple the cache HOLDS a configuration for,
    /// so no number of reads naming triples nothing is deployed for grows the store — and a
    /// triple that IS held is re-polled only once the interval has passed.
    ///
    /// The rows differ along what the rule generalises over: how many distinct triples are read,
    /// whether the cache holds a configuration for them, and whether the interval has passed.
    #[test]
    fn a_poll_records_nothing_for_a_triple_nothing_is_deployed_for() {
        let engine = ::std::sync::Arc::new(::engine::InMemoryEngine::new());
        let state = service_state(&*engine).expect("this service's store");
        let started = SystemTime::UNIX_EPOCH;

        // A hundred distinct triples nothing is deployed for, each read twice: the store holds
        // nothing for any of them, so each read polls again and nothing accumulates.
        for round in 0..2 {
            for entry in 0..100 {
                let key = CacheKey::new("app", "env", format!("profile-{entry}"));
                let answer = served(&*engine, &key, "us-east-1", started);
                assert!(
                    matches!(answer, Err(Unserved::Missing { .. })),
                    "round {round}, entry {entry}: a triple nothing is deployed for must be \
                     told which resource AppConfig does not hold, got {answer:?}"
                );
                assert!(
                    state.lock().poll_is_due(&key, started),
                    "round {round}, entry {entry}: a triple nothing is deployed for must leave \
                     no poll behind"
                );
            }
        }
        assert_eq!(
            state.lock().cached_triples().count(),
            0,
            "a poll that found nothing deployed must leave the cache empty"
        );

        // A triple the cache HOLDS: the poll of it is recorded, so the next read inside the
        // interval does not poll again, and one past it does.
        let held = CacheKey::new("app", "env", "held");
        state.lock().put_configuration(
            held.clone(),
            CachedConfiguration::freeform("text/plain", b"limit = 7\n".to_vec()),
        );
        let answer = served(&*engine, &held, "us-east-1", started);
        assert!(
            answer.is_ok(),
            "a held triple is served what the cache holds, got {answer:?}"
        );
        assert!(
            !state.lock().poll_is_due(&held, started),
            "the poll of a held triple is recorded, so the next read inside the interval does \
             not poll again"
        );
        assert!(
            state
                .lock()
                .poll_is_due(&held, started + POLL_INTERVAL),
            "once the interval has passed, the next poll of a held triple is due"
        );
    }
}


