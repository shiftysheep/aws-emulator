// SPDX-License-Identifier: CC0-1.0

//! The Amazon AppIntegrations DATA INTEGRATION an external knowledge base ingests from:
//! the resource `sourceConfiguration.appIntegrations.appIntegrationArn` names, resolved
//! with the service that owns it before this service stores a reference to it.
//!
//! # The rule this module implements
//!
//! That member is documented as "the Amazon Resource Name (ARN) of the AppIntegrations
//! DataIntegration to use for ingesting content"
//! (`smithy_query(query="doc",shape="AppIntegrationsConfiguration",
//! member="appIntegrationArn")`): the whole point of the `appIntegrations` source is that
//! the referenced DataIntegration exists and can be ingested from. A reference to a
//! resource of another service is only a reference — the service that OWNS the resource is
//! the one that knows whether it holds it — so a create carrying one resolves it there
//! first, and a create naming a DataIntegration Amazon AppIntegrations holds none of is
//! refused with the modelled `ValidationException` (HTTP 400) rather than committing a
//! knowledge base whose source is nothing.
//!
//! The other source this model declares names no resource of another service: a web
//! crawler's `urlConfiguration` carries the seed URLs the crawl starts from
//! (`smithy_query(query="shape",shape="ManagedSourceConfiguration")`), so there is nothing
//! to resolve for it.
//!
//! The ARN is resolved the way AppIntegrations resolves every identifier of a data
//! integration — through its own seam
//! ([`appintegrations::state::client_data_integrations`]), which READS and writes nothing
//! — so an ARN of another account, Region, partition, vendor or resource type names no
//! data integration here either, and a data integration deleted since is one this service
//! will no longer accept a reference to.
//!
//! An answer of NOTHING (no AppIntegrations store reachable at all) is evidence of
//! nothing, so nothing is refused for it and the reference is stored as it stands.
//!
//! LOCK ORDER: resolving takes the OTHER service's store, so it is done with NO guard of
//! this service's own store held — the one-directional order a cross-service read keeps.

use ::service_com_amazonaws_appintegrations_amazonappintegrationservice as appintegrations;

use appintegrations::state::client_data_integrations::{
    lookup_data_integration, DataIntegrationLookup,
};

use crate::ops::types::SourceConfiguration;

/// How this endpoint words a create whose `appIntegrationArn` is well formed but names a
/// DataIntegration Amazon AppIntegrations does not hold.
///
/// Fixed text with no variable parts: the ARN the request carried is not part of the
/// sentence. (Amazon Connect Wisdom, the legacy view of this same endpoint, answers the
/// same sentence for the same reference — see that crate's module of this name.)
pub const MESSAGE_DATA_INTEGRATION_DOES_NOT_EXIST: &str = "DataIntegration does not exist.";

/// The AppIntegrations DataIntegration ARN `source` names, or `None` when the source names
/// a resource of some other kind.
///
/// Read off the SOURCE the caller chose rather than off the knowledge base's type: it is
/// the branch of the union that decides what resolving the source takes
/// (`smithy_query(query="shape",shape="SourceConfiguration")`).
#[must_use]
pub fn app_integration_arn(source: Option<&SourceConfiguration>) -> Option<&str> {
    match source? {
        SourceConfiguration::appIntegrations(configuration) => {
            Some(configuration.app_integration_arn.as_str())
        }
        SourceConfiguration::managedSourceConfiguration(_) => None,
    }
}

/// The sentence a create carrying `source` must be refused with, or `None` when there is
/// nothing to refuse: a source naming no other service's resource, one whose resource that
/// service holds, and one it said nothing about.
///
/// Call it with NO guard of this service's store held (see the module's LOCK ORDER note).
#[must_use]
pub fn unresolved_source<Eng: Send + Sync + 'static>(
    engine: &Eng,
    source: Option<&SourceConfiguration>,
) -> Option<&'static str> {
    let arn = app_integration_arn(source)?;
    match lookup_data_integration(engine, arn) {
        DataIntegrationLookup::Held(_) => None,
        DataIntegrationLookup::NoSuchDataIntegration(stated) => {
            // The client is told this endpoint's own fixed sentence; what the owning
            // service stated about the identifier is worth a line to an operator. The
            // caller's own value is rendered in its escaped `Debug` form, so an ARN
            // carrying a newline cannot forge a log line.
            ::tracing::debug!(
                named = ?arn,
                stated = ?stated,
                "the appIntegrations source names a DataIntegration AppIntegrations does \
                 not hold"
            );
            Some(MESSAGE_DATA_INTEGRATION_DOES_NOT_EXIST)
        }
        DataIntegrationLookup::Unanswered => {
            // Worth a line to an operator: a deployment with no reachable AppIntegrations
            // store is one where this half of the create does not run.
            ::tracing::warn!(
                named = ?arn,
                "no AppIntegrations store answered about this knowledge base's source"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        AppIntegrationsConfiguration, ManagedSourceConfiguration, SeedUrl, UrlConfiguration,
        WebCrawlerConfiguration,
    };

    /// The appIntegrations source naming `arn`, as a create carries it.
    fn app_integrations_source(arn: &str) -> SourceConfiguration {
        SourceConfiguration::appIntegrations(AppIntegrationsConfiguration {
            app_integration_arn: arn.to_string(),
            object_fields: None,
        })
    }

    /// The managed source a web crawler is configured with, which names no resource of
    /// another service.
    fn managed_source() -> SourceConfiguration {
        SourceConfiguration::managedSourceConfiguration(
            ManagedSourceConfiguration::webCrawlerConfiguration(WebCrawlerConfiguration {
                url_configuration: UrlConfiguration {
                    seed_urls: Some(vec![SeedUrl {
                        url: Some("https://example.test/docs".to_string()),
                    }]),
                },
                ..WebCrawlerConfiguration::default()
            }),
        )
    }

    /// RULE: the ARN a source names is read off the union branch the caller chose; a
    /// source that names no other service's resource, and a create carrying no source at
    /// all, name nothing to resolve.
    #[test]
    fn the_resolved_reference_is_the_arn_the_source_names() {
        let cases = [
            "arn:aws:app-integrations:us-east-1:000000000000:data-integration/11111111-2222-3333-4444-555555555555",
            "arn:aws:app-integrations:eu-west-2:123456789012:data-integration/abcdef01-2345-6789-abcd-ef0123456789",
            "arn:aws-us-gov:app-integrations:us-gov-west-1:000000000000:data-integration/x",
        ];
        for arn in cases {
            let configured = app_integrations_source(arn);
            let actual = app_integration_arn(Some(&configured));
            assert_eq!(
                actual,
                Some(arn),
                "case {arn:?}: expected the ARN the source names, got {actual:?}"
            );
        }
        for (case, source) in [
            ("a managed web-crawler source", Some(managed_source())),
            ("a create carrying no sourceConfiguration", None),
        ] {
            let actual = app_integration_arn(source.as_ref());
            assert_eq!(
                actual, None,
                "case {case:?}: expected no reference to resolve, got {actual:?}"
            );
        }
    }

    /// RULE: a source whose DataIntegration the owning service does not hold is refused
    /// with this endpoint's fixed sentence, whatever the ARN; a source that names no such
    /// resource is refused nothing.
    #[test]
    fn a_dangling_reference_is_refused_and_an_absent_one_is_not() {
        let engine = ::std::sync::Arc::new(::engine::InMemoryEngine::new());
        let cases = [
            ("an id no create minted", "arn:aws:app-integrations:us-east-1:000000000000:data-integration/11111111-2222-3333-4444-555555555555"),
            ("another account's integration", "arn:aws:app-integrations:us-east-1:123456789012:data-integration/kb-source"),
            ("another vendor's resource", "arn:aws:wisdom:us-east-1:000000000000:data-integration/kb-source"),
        ];
        for (case, arn) in cases {
            let configured = app_integrations_source(arn);
            let actual = unresolved_source(&*engine, Some(&configured));
            assert_eq!(
                actual,
                Some(MESSAGE_DATA_INTEGRATION_DOES_NOT_EXIST),
                "case {case:?}: expected the fixed refusal sentence, got {actual:?}"
            );
        }
        for (case, source) in [
            ("a managed web-crawler source", Some(managed_source())),
            ("a create carrying no sourceConfiguration", None),
        ] {
            let actual = unresolved_source(&*engine, source.as_ref());
            assert_eq!(
                actual, None,
                "case {case:?}: expected nothing to refuse, got {actual:?}"
            );
        }
    }
}
