// SPDX-License-Identifier: CC0-1.0

//! The discovery configuration: the singleton `PutDiscoveryConfiguration` writes and
//! `GetDiscoveryConfiguration` reads, together with the run state of each source it names
//! — what `StartDiscovery` and `StopDiscovery` move and `ListDiscoveryStatuses` reports.
//!
//! `GetDiscoveryConfiguration` "retrieves the discovery configuration for the account and
//! region" (`smithy_query(query="doc", shape="GetDiscoveryConfiguration")`), and
//! `DiscoveryConfigurationData` is "an account-level discovery configuration"
//! (`smithy_query(query="doc", shape="DiscoveryConfigurationData")`), so there is at most
//! ONE of them in this store: the ARN carries no id segment
//! (`...:discoveryconfiguration`), nothing mints one, and the configuration exists only
//! from the first put onward. Every answer about it — the data a read reports, the status
//! it carries, the refusal when none was ever written — is computed from the one record
//! this module defines.

use std::collections::{BTreeMap, HashMap};

use crate::ops::types::{DiscoveryConfigurationData, DiscoveryStatus};

/// The `ResourceNotFoundException` message for an account whose discovery configuration
/// was never written.
///
/// The whole sentence is fixed text: the configuration is a singleton of the account the
/// request was signed for, so there is no id or name to name in it. The shape's own
/// documentation ("The requested resource does not exist, or you do not have access to
/// it.") describes the error CLASS and is not the wire message.
pub const DISCOVERY_CONFIGURATION_NOT_FOUND_MESSAGE: &str =
    "No discovery configuration exists for account.";

/// `ENABLED` — the status of a configuration that has at least one discovery source, so
/// discovery runs for it.
///
/// `DiscoveryConfigurationStatus` is `DISABLED | ENABLED | UPDATING`
/// (`smithy_query(query="shape", shape="DiscoveryConfigurationStatus")`) and
/// `discoverySources` is documented as "the sources to discover APIs from. Omitting it
/// removes all sources, which stops discovery for this configuration."
/// (`smithy_query(query="doc", shape="PutDiscoveryConfigurationRequest",
/// member="discoverySources")`), so whether the configuration has a source is exactly
/// what decides between running and stopped.
pub const DISCOVERY_CONFIGURATION_STATUS_ENABLED: &str = "ENABLED";

/// `DISABLED` — the status of a configuration with no discovery source, per the same
/// documented sentence: with every source removed, discovery is stopped for it.
pub const DISCOVERY_CONFIGURATION_STATUS_DISABLED: &str = "DISABLED";

/// `STOPPED` — the `DiscoveryStatusValue` of a source discovery is not running for:
/// one no start has reached yet, and one a stop has since halted.
///
/// `DiscoveryStatusValue` is `STOPPED | PROVISIONING | RUNNING | FAILED`
/// (`smithy_query(query="shape", shape="DiscoveryStatusValue")`), and a configured source
/// is "the state of API discovery for one discovery source"
/// (`smithy_query(query="doc", shape="DiscoveryStatus")`), so every source the
/// configuration names has one of those states from the moment it is configured.
pub const DISCOVERY_STATUS_STOPPED: &str = "STOPPED";

/// `PROVISIONING` — the non-terminal state a source a start has just accepted reports
/// until discovery is running for it.
pub const DISCOVERY_STATUS_PROVISIONING: &str = "PROVISIONING";

/// `RUNNING` — the state of a source discovery is crawling.
pub const DISCOVERY_STATUS_RUNNING: &str = "RUNNING";

/// How long after a start the transition out of [`DISCOVERY_STATUS_PROVISIONING`] falls
/// due, i.e. how long a started source stays non-terminal.
///
/// `DiscoveryStatusValue` gives a source the non-terminal `PROVISIONING` state, so a
/// caller listing the statuses straight after a start must be able to observe it. No AWS
/// document fixes the span, so this is a CHOSEN value; it is never zero.
pub const DISCOVERY_PROVISIONING_MILLIS: i64 = 3_000;

/// The `BadRequestException` message for a discovery lifecycle call whose `id` is not the
/// ARN of a discovery configuration at all.
///
/// `id` is "the identifier of the discovery configuration to start … today this is the
/// configuration ARN" (`smithy_query(query="doc", shape="StartDiscoveryRequest",
/// member="id")`), and `BadRequestException` "identifies the field or value that failed
/// validation" (`smithy_query(query="shape", shape="BadRequestException")`), so the
/// sentence names that field and the form it takes. The value the request carried is part
/// of the request rather than of the sentence, which keeps ONE message for every
/// malformed id.
pub const DISCOVERY_CONFIGURATION_ID_INVALID_MESSAGE: &str =
    "The value of id is not valid: it must be the ARN of a discovery configuration";

/// Whether `id` satisfies `DiscoveryConfigurationArn`:
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]*:[0-9]{12}:discoveryconfiguration$`
/// (`smithy_query(query="shape", shape="DiscoveryConfigurationArn")`).
///
/// A discovery lifecycle call names its configuration by that ARN, so an `id` outside the
/// pattern names no configuration of any account — a malformed value rather than a
/// resource that is missing.
pub fn is_discovery_configuration_arn(id: &str) -> bool {
    super::parse_apiportal_arn(id).is_some_and(|(account, resource)| {
        account.len() == 12
            && account.bytes().all(|byte| byte.is_ascii_digit())
            && resource == "discoveryconfiguration"
    })
}

/// The `arn` of the account's discovery configuration in `region`.
///
/// `DiscoveryConfigurationArn`'s pattern is
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]*:[0-9]{12}:discoveryconfiguration$`
/// (`smithy_query(query="shape", shape="DiscoveryConfigurationArn")`), so the resource
/// portion is the bare collection name with no id segment — the ARN form of a singleton.
pub fn discovery_configuration_arn(region: &str) -> String {
    ::engine::emulator_arn("apiportal", region, "discoveryconfiguration")
}

/// The account's discovery configuration, as the store holds it.
#[derive(Debug, Clone, Default)]
pub struct DiscoveryConfiguration {
    /// The `DiscoveryConfigurationArn`, minted by [`discovery_configuration_arn`] when
    /// the first put created the configuration and unchanged by every later put: the
    /// resource is the same singleton.
    pub arn: String,
    /// The `DiscoverySource` values discovery reads from. A put REPLACES the whole list,
    /// and a put that supplies none leaves it empty, which is what stops discovery.
    pub discovery_sources: Vec<String>,
    /// The `ResourceArn`s "to leave out of discovery", replaced by each put the same way.
    pub excluded_resources: Vec<String>,
    /// The `DiscoveryFeature` values enabled, replaced by each put: "omitting it disables
    /// all of them, as with the other fields".
    pub features: Vec<String>,
    /// When the put that created the configuration ran. A later put updates the
    /// configuration rather than replacing the resource, so this never moves again.
    pub created_at_millis: i64,
    /// When the last put wrote it.
    pub updated_at_millis: i64,
    /// The tags the configuration carries, which the put and the read both report.
    pub tags: BTreeMap<String, String>,
    /// Discovery's run state for each source the configuration names, keyed by that
    /// `DiscoverySource`.
    ///
    /// One entry per configured source and no others: a `DiscoveryStatus` is "the state
    /// of API discovery for one discovery source", so a source the configuration stops
    /// naming has no state left to report and a source a put adds starts out
    /// [`DISCOVERY_STATUS_STOPPED`] — discovery for it runs from the start that reaches
    /// it onward. A `BTreeMap` keeps one deterministic order for every caller, so
    /// `ListDiscoveryStatuses` pages reproducibly.
    pub runs: BTreeMap<String, DiscoveryRun>,
}

/// Discovery's run state for ONE of the configuration's sources.
#[derive(Debug, Clone)]
pub struct DiscoveryRun {
    /// The `DiscoveryStatusValue` this source reports.
    pub status: String,
    /// The instant a [`DISCOVERY_STATUS_PROVISIONING`] source is
    /// [`DISCOVERY_STATUS_RUNNING`] from, which [`DiscoveryRun::settle`] materialises.
    pub running_due_millis: i64,
}

impl Default for DiscoveryRun {
    /// A source nothing has started: discovery is not running for it.
    fn default() -> Self {
        Self {
            status: DISCOVERY_STATUS_STOPPED.to_string(),
            running_due_millis: 0,
        }
    }
}

impl DiscoveryRun {
    /// Whether discovery is under way for this source — provisioning or already running.
    pub fn is_under_way(&self) -> bool {
        self.status == DISCOVERY_STATUS_PROVISIONING || self.status == DISCOVERY_STATUS_RUNNING
    }

    /// Start discovery for this source: it provisions first and is running once
    /// [`DISCOVERY_PROVISIONING_MILLIS`] have passed. A source discovery is already
    /// under way for keeps the run it has, so a repeated start neither restarts it nor
    /// moves it back to provisioning.
    pub fn start(&mut self, now_millis: i64) {
        if self.is_under_way() {
            return;
        }
        self.status = DISCOVERY_STATUS_PROVISIONING.to_string();
        self.running_due_millis = now_millis + DISCOVERY_PROVISIONING_MILLIS;
    }

    /// Stop discovery for this source, whatever state it was in.
    pub fn stop(&mut self) {
        self.status = DISCOVERY_STATUS_STOPPED.to_string();
        self.running_due_millis = 0;
    }

    /// Materialise the transition the clock has already made due at `now_millis`: a
    /// source whose provisioning came due is running from that instant onward whether or
    /// not anybody listed the statuses.
    pub fn settle(&mut self, now_millis: i64) {
        if self.status == DISCOVERY_STATUS_PROVISIONING && self.running_due_millis <= now_millis {
            self.status = DISCOVERY_STATUS_RUNNING.to_string();
        }
    }
}

impl DiscoveryConfiguration {
    /// The configuration as the first put creates it: no sources, no exclusions, no
    /// features and no tags until that same put applies the ones it carried.
    pub fn new(arn: String, now_millis: i64) -> Self {
        Self {
            arn,
            discovery_sources: Vec::new(),
            excluded_resources: Vec::new(),
            features: Vec::new(),
            created_at_millis: now_millis,
            updated_at_millis: now_millis,
            tags: BTreeMap::new(),
            runs: BTreeMap::new(),
        }
    }

    /// Replace the members a put supplied, dropping every one it omitted, and bump
    /// `updatedAt`.
    ///
    /// A put "creates or updates the discovery configuration"
    /// (`smithy_query(query="doc", shape="PutDiscoveryConfiguration")`) and each of its
    /// collection members is documented as removed by omission, so the configuration a
    /// put leaves behind is exactly the one it described — repeating the same put stores
    /// the same configuration. Tags are not one of those members: removing a tag is
    /// `UntagResource`'s job, so they are merged by the caller.
    pub fn apply_put(
        &mut self,
        discovery_sources: Vec<String>,
        excluded_resources: Vec<String>,
        features: Vec<String>,
        now_millis: i64,
    ) {
        self.discovery_sources = discovery_sources;
        self.excluded_resources = excluded_resources;
        self.features = features;
        self.updated_at_millis = now_millis;
        // The sources the put left behind are the ones with a run state: a source it
        // dropped is no longer discovered, and one it keeps carries on in the state it
        // was in, so a put is not a way to start or stop discovery.
        let mut previous = std::mem::take(&mut self.runs);
        self.runs = self
            .discovery_sources
            .iter()
            .map(|source| {
                let run = previous.remove(source).unwrap_or_default();
                (source.clone(), run)
            })
            .collect();
    }

    /// Start discovery for every source this configuration names.
    ///
    /// `StartDiscovery` "starts the API discovery process"
    /// (`smithy_query(query="doc", shape="StartDiscovery")`) for the configuration its
    /// `id` names, and the sources that configuration names are what discovery crawls, so
    /// the start reaches each of them and nothing else. A configuration naming none has
    /// no source to crawl — the documented state of a configuration every source was
    /// removed from — so the start leaves it stopped.
    pub fn start_discovery(&mut self, now_millis: i64) {
        for run in self.runs.values_mut() {
            run.start(now_millis);
        }
    }

    /// Stop discovery for every source this configuration names, the counterpart of
    /// [`Self::start_discovery`].
    pub fn stop_discovery(&mut self) {
        for run in self.runs.values_mut() {
            run.stop();
        }
    }

    /// Materialise every transition the clock has already made due for this
    /// configuration's sources.
    pub fn settle(&mut self, now_millis: i64) {
        for run in self.runs.values_mut() {
            run.settle(now_millis);
        }
    }

    /// The `DiscoveryStatus` of each source this configuration names, in one
    /// deterministic order.
    ///
    /// `accountId` is "the AWS account ID the status applies to"
    /// (`smithy_query(query="doc", shape="DiscoveryStatus", member="accountId")`), which
    /// is the one account this emulator presents. `failureReason` is "present only when
    /// `status` is `FAILED`", and nothing here fails discovery, so no status carries one.
    pub fn discovery_statuses(&self) -> Vec<DiscoveryStatus> {
        self.runs
            .iter()
            .map(|(source, run)| DiscoveryStatus {
                account_id: Some(::engine::emulator_account_id().to_string()),
                discovery_source: source.clone(),
                status: run.status.clone(),
                failure_reason: None,
            })
            .collect()
    }

    /// The sources discovery is CRAWLING for this configuration: each source it names whose
    /// run has reached [`DISCOVERY_STATUS_RUNNING`].
    ///
    /// `StartDiscovery` "starts the API discovery process"
    /// (`smithy_query(query="doc", shape="StartDiscovery")`) and a source's
    /// `DiscoveryStatusValue` is the state of that process for it, so a source nothing has
    /// started, one still provisioning and one a stop has halted are sources nothing is
    /// crawling — and an API is in the inventory because discovery FOUND it
    /// (`smithy_query(query="doc", shape="ApiInventoryItemDetail")`).
    pub fn crawled_sources(&self) -> std::collections::BTreeSet<String> {
        self.runs
            .iter()
            .filter(|(_, run)| run.status == DISCOVERY_STATUS_RUNNING)
            .map(|(source, _)| source.clone())
            .collect()
    }

    /// The `ResourceArn`s this configuration leaves "out of discovery", as a set: a resource
    /// it excludes contributes no inventory item however many APIs it serves.
    pub fn excluded_resource_set(&self) -> std::collections::BTreeSet<String> {
        self.excluded_resources.iter().cloned().collect()
    }

    /// The `DiscoveryConfigurationStatus` this configuration reports: see
    /// [`DISCOVERY_CONFIGURATION_STATUS_ENABLED`] and its `DISABLED` counterpart.
    pub fn status(&self) -> String {
        if self.discovery_sources.is_empty() {
            DISCOVERY_CONFIGURATION_STATUS_DISABLED.to_string()
        } else {
            DISCOVERY_CONFIGURATION_STATUS_ENABLED.to_string()
        }
    }

    /// This configuration as the `discoveryConfiguration` member of a response.
    ///
    /// `DiscoverySourceList`, `ResourceArnList` and `DiscoveryFeatureList` all admit the
    /// empty list (`ResourceArnList` carries `@length(min: 0, max: 50)` and the other two
    /// carry no bound at all), so "nothing configured" is reported as `[]` — a member
    /// that is present and empty — and a client walking any of them reads a list either
    /// way.
    pub fn data(&self) -> DiscoveryConfigurationData {
        DiscoveryConfigurationData {
            arn: self.arn.clone(),
            status: Some(self.status()),
            discovery_sources: Some(self.discovery_sources.clone()),
            excluded_resources: Some(self.excluded_resources.clone()),
            features: Some(self.features.clone()),
            created_at: Some(::aws_smithy_types::DateTime::from_millis(
                self.created_at_millis,
            )),
            updated_at: Some(::aws_smithy_types::DateTime::from_millis(
                self.updated_at_millis,
            )),
        }
    }

    /// `tags` as a response reports them ([`super::reported_tags`]): the tag set this
    /// configuration carries, the empty map included.
    pub fn tags(&self) -> Option<HashMap<String, String>> {
        super::reported_tags(&self.tags)
    }
}
