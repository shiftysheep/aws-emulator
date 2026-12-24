// SPDX-License-Identifier: CC0-1.0

//! Which resource of this service a caller-supplied ARN addresses for the TAGGING
//! surface, and the tags that resource holds.
//!
//! Every resource this service stores carries the `Tags` its create was given on the
//! record itself ([`StoredTelemetryRule::tags`], [`StoredTelemetryPipeline::tags`],
//! [`StoredCentralizationRule::tags`], [`StoredS3TableIntegration::tags`],
//! [`StoredDatasetIntegration::tags`], [`StoredConnector::tags`],
//! [`StoredThirdPartyEnrichment::tags`]) — one copy per resource, which is what makes a
//! tag a create carried a tag a tag listing reports, and a tag listing's answer die with
//! the resource its delete retires.
//!
//! So a tag read resolves the ARN it is handed to the RECORD that ARN names and answers
//! that record's own tag map. The resolution is the one each resource kind's own read
//! already does — the ARN must match a stored ARN in every field and name a resource in
//! the region the request was signed for, so an ARN of another partition, region or
//! account resolves to nothing rather than to the resource that shares its identifier —
//! reached here through the same lookups ([`ComAmazonawsObservabilityadminObservabilityadminState::rule`]
//! and its siblings) rather than through a second index beside them.
//!
//! Which KIND of resource an ARN addresses is read off the ARN itself: the resource field
//! of an ARN this service mints opens with that resource kind's own prefix
//! ([`TaggedResourceKind::arn_resource_prefix`]), and the vendor field names this service
//! ([`ARN_SERVICE`]). The parse is [`::service_common::arn::parse_of`], this tree's one
//! reading of a caller-supplied ARN, so this service and its siblings agree on what an
//! ARN's fields are.
//!
//! An ARN no record answers is the modelled `ResourceNotFoundException`, worded as the
//! READ of that resource kind words it ([`TaggedResourceKind::not_found`]): a tag listing
//! is a read of the resource the ARN names, so it reports the resource as absent in the
//! same sentence that resource's own Get does, rather than in a second sentence about the
//! same resource. An ARN that addresses no resource kind of this service at all is the
//! absent-resource sentence that names the ARN itself
//! ([`resource_does_not_exist_message`]), there being no resource kind to name.
//!
//! Single-homed here because this service's three tagging operations address the same
//! ARNs against the same records: three copies of that resolution are three readings
//! waiting to drift.

use std::collections::{BTreeMap, HashMap};

use super::*;
use crate::ops::types::ResourceNotFoundException;

/// The `ResourceType` a modelled refusal names an organization centralization rule by:
/// the hyphen-separated token its ARN carries
/// ([`CENTRALIZATION_RULE_ARN_RESOURCE_PREFIX`]), which is the word this service's own
/// centralization-rule refusals already name the resource by.
pub const CENTRALIZATION_RULE_RESOURCE_TYPE: &str = "centralization-rule";

/// One kind of resource this service holds tags on.
///
/// The kinds are the resources this store keeps a `Tags` map on, which is the whole of
/// what a tag listing can answer out of. `ListTagsForResource` documents "telemetry rule
/// resources and telemetry pipeline resources" by name, and the rule it states is about a
/// resource's tags rather than about those two kinds: every resource this service tags
/// carries its tags the same way and answers them the same way, so each kind is resolved
/// here instead of two being served and the rest refused as if they were nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedResourceKind {
    /// A telemetry rule, by the ARN [`rule_arn`] mints.
    TelemetryRule,
    /// A telemetry pipeline, by the ARN [`pipeline_arn`] mints.
    TelemetryPipeline,
    /// An organization centralization rule, by the ARN [`centralization_rule_arn`] mints.
    CentralizationRule,
    /// An S3 Table integration, by the ARN [`s3_table_integration_arn`] mints.
    S3TableIntegration,
    /// A dataset integration, by the ARN [`dataset_integration_arn`] mints.
    DatasetIntegration,
    /// A connector to a third-party cloud provider, by the ARN its create mints.
    Connector,
    /// A third-party telemetry enrichment, by the ARN its start mints.
    ThirdPartyEnrichment,
}

impl TaggedResourceKind {
    /// Every kind, in the order [`Self::of_arn`] reads an ARN against. The ARN prefixes
    /// are distinct, so the order decides nothing but is fixed so a reader can follow it.
    pub const ALL: [Self; 7] = [
        Self::TelemetryRule,
        Self::TelemetryPipeline,
        Self::CentralizationRule,
        Self::S3TableIntegration,
        Self::DatasetIntegration,
        Self::Connector,
        Self::ThirdPartyEnrichment,
    ];

    /// The resource portion an ARN of this kind opens with, before the resource's own
    /// identifier — the same constant the ARN this service mints for that kind is built
    /// from, so a handle a caller got back from a create is read here as the kind that
    /// minted it.
    pub fn arn_resource_prefix(self) -> &'static str {
        match self {
            Self::TelemetryRule => RULE_ARN_RESOURCE_PREFIX,
            Self::TelemetryPipeline => PIPELINE_ARN_RESOURCE_PREFIX,
            Self::CentralizationRule => CENTRALIZATION_RULE_ARN_RESOURCE_PREFIX,
            Self::S3TableIntegration => S3_TABLE_INTEGRATION_ARN_RESOURCE_PREFIX,
            Self::DatasetIntegration => DATASET_INTEGRATION_ARN_RESOURCE_PREFIX,
            Self::Connector => CONNECTOR_ARN_RESOURCE_PREFIX,
            Self::ThirdPartyEnrichment => ENRICHMENT_ARN_RESOURCE_PREFIX,
        }
    }

    /// The kind the ARN `arn` addresses: an ARN of this service's own namespace whose
    /// resource field opens with one kind's prefix and carries an identifier after it.
    ///
    /// `None` for anything else — another vendor's ARN, a value that is no ARN, an ARN of
    /// a resource type this service does not tag, and one whose identifier is empty —
    /// none of which addresses a resource this store could hold.
    pub fn of_arn(arn: &str) -> Option<Self> {
        let parsed = ::service_common::arn::parse_of(arn, ARN_SERVICE)?;
        Self::ALL.into_iter().find(|kind| {
            parsed
                .resource
                .strip_prefix(kind.arn_resource_prefix())
                .is_some_and(|identifier| !identifier.is_empty())
        })
    }

    /// What a READ of a resource of this kind that nothing answers is refused with: the
    /// fixed sentence that kind's own Get reports, the requested ARN as `ResourceId` —
    /// the member modelled for it — and the resource's own API name as `ResourceType`.
    pub fn not_found(self, region: &str, arn: &str) -> ResourceNotFoundException {
        match self {
            Self::TelemetryRule => ResourceNotFoundException {
                message: Some(RULE_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(RULE_RESOURCE_TYPE.to_string()),
            },
            Self::TelemetryPipeline => ResourceNotFoundException {
                message: Some(PIPELINE_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(PIPELINE_RESOURCE_TYPE.to_string()),
            },
            // The centralization rule's read names the rule and the region it was looked
            // for in, the two variable parts of that resource's own not-found sentence
            // (`GetCentralizationRuleForOrganization`); the rule here is named by the
            // identifier its ARN carries ([`arn_resource_id`]).
            Self::CentralizationRule => ResourceNotFoundException {
                message: Some(format!(
                    "no centralization rule '{}' in {region}",
                    arn_resource_id(arn)
                )),
                resource_id: Some(arn.to_string()),
                resource_type: Some(CENTRALIZATION_RULE_RESOURCE_TYPE.to_string()),
            },
            Self::S3TableIntegration => ResourceNotFoundException {
                message: Some(INTEGRATION_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(S3_TABLE_INTEGRATION_RESOURCE_TYPE.to_string()),
            },
            Self::DatasetIntegration => dataset_integration_not_found(arn.to_string()),
            Self::Connector => ResourceNotFoundException {
                message: Some(CONNECTOR_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(CONNECTOR_RESOURCE_TYPE.to_string()),
            },
            Self::ThirdPartyEnrichment => ResourceNotFoundException {
                message: Some(ENRICHMENT_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(ENRICHMENT_RESOURCE_TYPE.to_string()),
            },
        }
    }
}

/// What a tag read answers for an ARN that addresses no resource this store holds.
///
/// The ARN is reported as `ResourceId` — the member modelled for the resource that was
/// asked about — and the sentence is the one the kind the ARN addresses words its absent
/// resource with ([`TaggedResourceKind::not_found`]). An ARN addressing no resource kind
/// of this service names no kind to report, so it answers the sentence that names the ARN
/// itself and reports no `ResourceType`.
fn tagged_resource_not_found(
    kind: Option<TaggedResourceKind>,
    region: &str,
    arn: &str,
) -> ResourceNotFoundException {
    match kind {
        Some(kind) => kind.not_found(region, arn),
        None => ResourceNotFoundException {
            message: Some(resource_does_not_exist_message(arn)),
            resource_id: Some(arn.to_string()),
            resource_type: None,
        },
    }
}

/// The tags a record holds, as the modelled `TagMapOutput` a read reports.
///
/// Always a map, EMPTY when nothing tagged the resource: the member reports the
/// resource's tag set, and an untagged resource has an empty one — a different
/// observation from a member a response never carried.
pub fn reported_tag_map(tags: &BTreeMap<String, String>) -> HashMap<String, String> {
    tags.iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

impl ComAmazonawsObservabilityadminObservabilityadminState {
    /// The tags the resource `arn` names in `region` holds at `now_ms`, or the modelled
    /// refusal when this store holds no such resource there.
    ///
    /// A READ: nothing here writes, so what the next caller sees is what it saw before.
    /// Each kind is resolved through the SAME lookup the operations addressed at that
    /// resource take, so an ARN those report as absent is absent here too — a telemetry
    /// rule replica whose fan-out has not come due included, since it does not exist yet
    /// for any reader.
    pub fn resource_tags(
        &self,
        region: &str,
        arn: &str,
        now_ms: i64,
    ) -> Result<HashMap<String, String>, ResourceNotFoundException> {
        let kind = TaggedResourceKind::of_arn(arn);
        let tags = match kind {
            Some(TaggedResourceKind::TelemetryRule) => {
                self.rule(region, arn, now_ms).map(|record| &record.tags)
            }
            Some(TaggedResourceKind::TelemetryPipeline) => {
                self.pipeline(region, arn).map(|record| &record.tags)
            }
            Some(TaggedResourceKind::CentralizationRule) => {
                self.centralization_rule(region, arn).map(|record| &record.tags)
            }
            Some(TaggedResourceKind::S3TableIntegration) => self
                .s3_table_integration(region, arn)
                .map(|record| &record.tags),
            Some(TaggedResourceKind::DatasetIntegration) => self
                .dataset_integration(region, arn)
                .map(|record| &record.tags),
            Some(TaggedResourceKind::Connector) => {
                self.connector(region, arn).map(|record| &record.tags)
            }
            Some(TaggedResourceKind::ThirdPartyEnrichment) => self
                .third_party_enrichment(region, arn)
                .map(|record| &record.tags),
            None => None,
        };
        tags.map(reported_tag_map)
            .ok_or_else(|| tagged_resource_not_found(kind, region, arn))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ARN of this service in `region` whose resource field is `resource`.
    fn arn(region: &str, resource: &str) -> String {
        ::engine::emulator_arn(ARN_SERVICE, region, resource)
    }

    /// RULE: the kind an ARN addresses is the resource kind whose own prefix its resource
    /// field opens with, in this service's own namespace, with an identifier after it.
    ///
    /// The rows span what the rule generalises over: every kind this service tags, a
    /// prefix carrying no identifier, a resource type this service does not tag, another
    /// vendor's ARN carrying one of these prefixes, and a value that is no ARN.
    #[test]
    fn an_arn_addresses_the_resource_kind_its_prefix_names() {
        let rows: [(&str, String, Option<TaggedResourceKind>); 12] = [
            (
                "a telemetry rule",
                rule_arn("us-west-2", "audit-logs"),
                Some(TaggedResourceKind::TelemetryRule),
            ),
            (
                "a telemetry pipeline",
                pipeline_arn("eu-west-1", "0123456789abcdef0123456789abcdef"),
                Some(TaggedResourceKind::TelemetryPipeline),
            ),
            (
                "an organization centralization rule",
                centralization_rule_arn("us-east-1", "central"),
                Some(TaggedResourceKind::CentralizationRule),
            ),
            (
                "an S3 Table integration",
                s3_table_integration_arn("us-west-2", "0123456789abcdef0123456789abcdef"),
                Some(TaggedResourceKind::S3TableIntegration),
            ),
            (
                "the account's dataset integration",
                singleton_dataset_integration_arn("us-west-2"),
                Some(TaggedResourceKind::DatasetIntegration),
            ),
            (
                "a connector, whose ARN carries its provider too",
                arn("us-west-2", "connector/azure/abc123"),
                Some(TaggedResourceKind::Connector),
            ),
            (
                "a third-party telemetry enrichment",
                arn("us-west-2", "telemetry-enrichments/e0123456"),
                Some(TaggedResourceKind::ThirdPartyEnrichment),
            ),
            (
                "a rule prefix carrying no rule name",
                arn("us-west-2", RULE_ARN_RESOURCE_PREFIX),
                None,
            ),
            (
                "a resource type this service does not tag",
                arn("us-west-2", "managed-view/abc123"),
                None,
            ),
            (
                "another vendor's ARN carrying a prefix of this service",
                "arn:aws:logs:us-west-2:000000000000:telemetry-rule/audit-logs".to_string(),
                None,
            ),
            ("a bare resource name", "audit-logs".to_string(), None),
            (
                "an ARN with no resource field at all",
                "arn:aws:observabilityadmin:us-west-2:000000000000:".to_string(),
                None,
            ),
        ];
        for (case, value, expected) in rows {
            let actual = TaggedResourceKind::of_arn(&value);
            assert_eq!(
                actual, expected,
                "case {case:?} ({value}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an ARN no record answers is refused with the sentence the addressed resource
    /// kind's own read words it in, the requested ARN as `ResourceId` and that kind's own
    /// API name as `ResourceType`; an ARN addressing no kind of this service names the
    /// ARN itself and reports no `ResourceType`.
    #[test]
    fn the_refusal_words_itself_as_the_addressed_kinds_read_does() {
        let store = ComAmazonawsObservabilityadminObservabilityadminState::default();
        let rows: [(&str, String, &str, Option<&str>); 4] = [
            (
                "a telemetry rule",
                rule_arn("us-west-2", "audit-logs"),
                "Rule not found.",
                Some("Rule"),
            ),
            (
                "a telemetry pipeline",
                pipeline_arn("us-west-2", "0123456789abcdef0123456789abcdef"),
                "Pipeline not found",
                Some("Pipeline"),
            ),
            (
                "an S3 Table integration",
                s3_table_integration_arn("us-west-2", "0123456789abcdef0123456789abcdef"),
                "Integration not found",
                Some("Integration"),
            ),
            (
                "an ARN addressing no resource kind of this service",
                "arn:aws:logs:us-west-2:000000000000:log-group:/aws/telemetry".to_string(),
                "Resource arn:aws:logs:us-west-2:000000000000:log-group:/aws/telemetry \
                 does not exist.",
                None,
            ),
        ];
        for (case, value, message, resource_type) in rows {
            let refused = store
                .resource_tags("us-west-2", &value, 0)
                .expect_err("an empty store answers no resource");
            assert_eq!(
                refused.message.as_deref(),
                Some(message),
                "case {case:?}: expected the message {message:?}, got {:?}",
                refused.message
            );
            assert_eq!(
                refused.resource_id.as_deref(),
                Some(value.as_str()),
                "case {case:?}: expected the requested ARN as ResourceId, got {:?}",
                refused.resource_id
            );
            assert_eq!(
                refused.resource_type.as_deref(),
                resource_type,
                "case {case:?}: expected the ResourceType {resource_type:?}, got {:?}",
                refused.resource_type
            );
        }
    }
}
