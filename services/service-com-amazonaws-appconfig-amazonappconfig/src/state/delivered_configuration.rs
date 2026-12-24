// SPDX-License-Identifier: CC0-1.0

//! What a deployment DELIVERED: the configuration content it put in service, captured as
//! its rollout started.
//!
//! A deployment is what puts a configuration in service in an environment, and what it puts
//! there is the content of the version it names AS THAT VERSION STOOD when the rollout
//! started. So the content travels with the DEPLOYMENT rather than being looked up again
//! every time a consumer is served: the store the version was read out of is the SOURCE the
//! delivery was taken from, not the thing being served, and a caller pruning that store
//! afterwards — `DeleteHostedConfigurationVersion`, which AppConfig admits for a version a
//! completed deployment named — takes the version out of the hosted store's own readers and
//! listings while leaving in service what was already delivered.
//!
//! Only AppConfig's OWN hosted configuration store is captured here. A profile whose
//! `LocationUri` points at another store has its deployed content AT that source
//! ([`super::configuration_sources`]), where the version the deployment's selector resolves
//! to is a question each read asks that source again — a selector the source lets a caller
//! move puts other content in service with no deployment of its own — so such a deployment
//! delivers no content of this service's to capture.
//!
//! What one capture can hold is what one hosted version can hold
//! ([`super::MAX_HOSTED_CONFIGURATION_BYTES`], which the write that stored it was charged
//! against), and an environment keeps at most
//! [`super::MAX_RETAINED_DEPLOYMENTS_PER_ENVIRONMENT`] deployment records, so the captures a
//! caller can accumulate are bounded by the same two bounds the records themselves are.

use super::*;

/// The configuration content one deployment delivered out of AppConfig's hosted
/// configuration store: the version's stored bytes and the media type that version declares
/// them by.
///
/// WHICH version was delivered the deployment already records
/// ([`Deployment::configuration_version`], the version's number, and
/// [`Deployment::version_label`], the label it carried), so this carries only what the
/// deployment did not: the content itself. The bytes are the version's STORED bytes, because
/// what they mean to a consumer is the configuration profile's `Type` and that projection
/// belongs to the read that serves them ([`super::content_projection`]) — the same
/// projection a reader of the hosted version itself applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveredConfiguration {
    /// The configuration version's stored bytes, byte for byte as the version held them.
    pub content: Vec<u8>,
    /// The media type that version declares its content by, which is what a reader serving
    /// this content reports as its content type.
    pub content_type: String,
}

impl DeliveredConfiguration {
    /// What a deployment of `version` delivers: that hosted configuration version's content
    /// as it stands at the instant the deployment is being started.
    pub fn captured(version: &HostedConfigurationVersion) -> Self {
        Self {
            content: version.content.clone(),
            content_type: version.content_type.clone(),
        }
    }
}

impl Deployment {
    /// Record what this deployment delivers, as the call that starts it reads the version it
    /// names out of the store that version lives in.
    pub fn deliver(&mut self, delivered: DeliveredConfiguration) {
        self.delivered = Some(delivered);
    }

    /// The configuration content this deployment delivered, and `None` for a deployment that
    /// delivered none of AppConfig's own hosted content — one of a profile whose
    /// configuration lives at another source, whose content that source is asked for.
    ///
    /// This is what every reader of a DEPLOYED configuration serves, so no two of them can
    /// disagree about what one deployment put in service, and none of them re-reads the
    /// hosted store entry the delivery was taken from.
    pub fn delivered_configuration(&self) -> Option<&DeliveredConfiguration> {
        self.delivered.as_ref()
    }
}
