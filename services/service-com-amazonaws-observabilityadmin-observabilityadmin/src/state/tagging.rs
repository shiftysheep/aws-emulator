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
//! that record's own tag map, and a tag WRITE resolves it exactly the same way and
//! changes that same map — which is what makes the tag set a write left the tag set the
//! next read reports. The resolution is the one each resource kind's own read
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
//! An ARN no record answers is the modelled `ResourceNotFoundException`, and WHICH
//! sentence it carries follows what the call was doing. A tag LISTING is a read of the
//! resource the ARN names, so it reports the resource as absent in the same sentence that
//! resource kind's own Get does ([`TaggedResourceKind::not_found`]), rather than in a
//! second sentence about the same resource. A tag WRITE is a MUTATION of that resource, so
//! it names the resource it would have changed by the ARN the request carried
//! ([`tagged_resource_write_not_found`]) — the sentence a telemetry rule's own update and
//! delete report ([`crate::state::resource_does_not_exist_message`]) — and it does so for
//! every kind an ARN can address, in ONE voice: the write takes a `ResourceARN` and nothing
//! else, so there is no per-kind identifier for a refusal of it to be worded around. An ARN
//! that addresses no resource kind of this service at all carries that same ARN-naming
//! sentence on either path, there being no resource kind to name.
//!
//! Single-homed here because this service's three tagging operations address the same
//! ARNs against the same records: three copies of that resolution are three readings
//! waiting to drift.

use std::collections::{BTreeMap, HashMap};

use super::*;
use crate::ops::types::{
    ResourceNotFoundException, ServiceQuotaExceededException, ValidationException,
};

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

    /// The resource's own API name, the word every modelled refusal about a resource of
    /// this kind reports as `ResourceType` — one reading of that name, so a refusal this
    /// surface words and that kind's own operations word name the same resource.
    pub fn resource_type(self) -> &'static str {
        match self {
            Self::TelemetryRule => RULE_RESOURCE_TYPE,
            Self::TelemetryPipeline => PIPELINE_RESOURCE_TYPE,
            Self::CentralizationRule => CENTRALIZATION_RULE_RESOURCE_TYPE,
            Self::S3TableIntegration => S3_TABLE_INTEGRATION_RESOURCE_TYPE,
            Self::DatasetIntegration => DATASET_INTEGRATION_RESOURCE_TYPE,
            Self::Connector => CONNECTOR_RESOURCE_TYPE,
            Self::ThirdPartyEnrichment => ENRICHMENT_RESOURCE_TYPE,
        }
    }

    /// What a READ of a resource of this kind that nothing answers is refused with: the
    /// fixed sentence that kind's own Get reports, the requested ARN as `ResourceId` —
    /// the member modelled for it — and the resource's own API name as `ResourceType`.
    pub fn not_found(self, region: &str, arn: &str) -> ResourceNotFoundException {
        match self {
            Self::TelemetryRule => ResourceNotFoundException {
                message: Some(RULE_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(self.resource_type().to_string()),
            },
            Self::TelemetryPipeline => ResourceNotFoundException {
                message: Some(PIPELINE_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(self.resource_type().to_string()),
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
                resource_type: Some(self.resource_type().to_string()),
            },
            Self::S3TableIntegration => ResourceNotFoundException {
                message: Some(INTEGRATION_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(self.resource_type().to_string()),
            },
            Self::DatasetIntegration => dataset_integration_not_found(arn.to_string()),
            Self::Connector => ResourceNotFoundException {
                message: Some(CONNECTOR_NOT_FOUND_MESSAGE.to_string()),
                resource_id: Some(arn.to_string()),
                resource_type: Some(self.resource_type().to_string()),
            },
            Self::ThirdPartyEnrichment => third_party_enrichment_not_found(arn.to_string()),
        }
    }
}

/// What a tag READ answers for an ARN that addresses no resource this store holds.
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

/// What a tag WRITE answers for an ARN that addresses no resource this store holds.
///
/// A tagging write MUTATES the resource its `ResourceARN` addresses, so it reports the
/// resource it would have changed by that ARN: [`resource_does_not_exist_message`], the
/// sentence a telemetry rule's own update and delete report for a resource nothing answers,
/// whose one variable part is the ARN the request itself carried. One wording for every
/// kind, because the write addresses every kind the same way — by `ResourceARN` alone. The
/// same ARN is reported as `ResourceId`, the member modelled for the resource that was
/// asked about, and `ResourceType` names the addressed resource kind in the API's own words
/// whenever the ARN addresses one of this service's kinds at all.
fn tagged_resource_write_not_found(
    kind: Option<TaggedResourceKind>,
    arn: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(resource_does_not_exist_message(arn)),
        resource_id: Some(arn.to_string()),
        resource_type: kind.map(|kind| kind.resource_type().to_string()),
    }
}

/// The tag-key prefix that belongs to the tags Amazon Web Services sets itself.
///
/// A tag key under this prefix names a system tag: it is not a caller's to set, to change
/// or to remove on any taggable resource, so EVERY caller-facing tag write that carries one
/// is refused whole. The keys AWS itself puts there are ordinary tags of the resource once
/// set, which is why nothing on the READ path filters them
/// ([`reported_tag_map`]) — the rule is about WHO may write such a key, not about which keys
/// a resource may hold or a read may report.
///
/// `TagKey`'s own `@pattern` (`^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`,
/// `smithy_query(query="shape",shape="TagKey")`) admits `:` at any position, so such a key
/// is syntactically well formed and the modelled constraints cannot refuse it: the refusal
/// is this rule, applied by the handler before anything is stored.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// Whether `key` lies in the namespace [`RESERVED_TAG_KEY_PREFIX`] reserves.
///
/// Compared without regard to case: the namespace is AWS's however a caller spells it, so a
/// key opening with `AWS:` names it exactly as one opening with `aws:` does. A key whose
/// first bytes are not a prefix boundary (a shorter key, or one whose leading character is
/// multi-byte) is outside the namespace.
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

/// The sentence a tag write carrying a reserved key is refused with.
///
/// Entirely fixed text: it names the reserved prefix and nothing of the request, so the
/// refusal reports neither the offending key nor the resource it was aimed at.
pub fn reserved_tag_key_message() -> String {
    format!("Tags starting with '{RESERVED_TAG_KEY_PREFIX}' are reserved for AWS use")
}

/// The modelled refusal a caller-facing tag write takes when ANY key it submits lies in the
/// reserved namespace, and `None` when every submitted key is the caller's own to write.
///
/// Asked BEFORE the store is touched, and over the whole submitted key set, so a request
/// carrying one such key applies none of its tags.
pub fn reserved_tag_key_rejection(
    keys: &mut dyn Iterator<Item = &str>,
) -> Option<ValidationException> {
    for key in keys {
        if is_reserved_tag_key(key) {
            return Some(ValidationException {
                message: Some(reserved_tag_key_message()),
                ..Default::default()
            });
        }
    }
    None
}

/// [`reserved_tag_key_rejection`] over the `Tags` map an operation submits — a create's own
/// map as much as a tag write's, both being tags a CALLER asks this service to set.
pub fn reserved_tag_map_rejection(
    tags: &HashMap<String, String>,
) -> Option<ValidationException> {
    reserved_tag_key_rejection(&mut tags.keys().map(String::as_str))
}

/// The most tags one resource of this service holds.
///
/// `TagMapInput`'s own `@length` admits at most 50 tags in ONE write
/// (`smithy_query(query="shape",shape="TagMapInput")`), which is the bound a create's
/// `Tags` map is refused outside; the tag set a resource accumulates over several writes
/// keeps the same bound, so no sequence of writes grows one record's tag map without end.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// Why a tagging WRITE was refused.
///
/// The two refusals the write surface can report: the ARN names no resource this store
/// holds in the caller's own region, which a write words by naming that ARN
/// ([`tagged_resource_write_not_found`]), or the write would take the addressed resource
/// past [`MAX_TAGS_PER_RESOURCE`]. Each operation lifts these into the error its own
/// model declares for them.
#[derive(Debug)]
pub enum TagWriteRefusal {
    /// No resource of the caller's own region answers the requested ARN.
    NotFound(ResourceNotFoundException),
    /// The resource is there, and the tags the write would add do not fit on it. Boxed:
    /// the modelled quota shape is the larger of the two by some way, and a refusal is
    /// the rare answer, so the common `Ok` path does not carry its width.
    QuotaExceeded(Box<ServiceQuotaExceededException>),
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

    /// The tag map of the resource `arn` names in `region` at `now_ms`, for a caller
    /// that is about to CHANGE it.
    ///
    /// It resolves exactly as [`Self::resource_tags`] does — the same ARN reading and the
    /// same per-kind lookup — so a write and a read of one ARN reach the same record's
    /// one tag map, or neither reaches a record at all.
    fn resource_tags_mut(
        &mut self,
        region: &str,
        arn: &str,
        now_ms: i64,
    ) -> Option<&mut BTreeMap<String, String>> {
        match TaggedResourceKind::of_arn(arn)? {
            TaggedResourceKind::TelemetryRule => {
                let key = self.resolve_key(region, arn)?;
                self.telemetry_rules
                    .get_mut(&key)
                    .filter(|record| record.exists_at(now_ms))
                    .map(|record| &mut record.tags)
            }
            TaggedResourceKind::TelemetryPipeline => {
                let key = self.resolve_pipeline_key(region, arn)?;
                self.telemetry_pipelines
                    .get_mut(&key)
                    .map(|record| &mut record.tags)
            }
            TaggedResourceKind::CentralizationRule => {
                let key = self.resolve_centralization_key(region, arn)?;
                self.centralization_rules
                    .get_mut(&key)
                    .map(|record| &mut record.tags)
            }
            TaggedResourceKind::S3TableIntegration => {
                let key = self.resolve_s3_table_integration_key(region, arn)?;
                self.s3_table_integrations
                    .get_mut(&key)
                    .map(|record| &mut record.tags)
            }
            TaggedResourceKind::DatasetIntegration => self
                .dataset_integration_mut(region, arn)
                .map(|record| &mut record.tags),
            TaggedResourceKind::Connector => {
                let key = self.resolve_connector_key(region, arn)?;
                self.connectors.get_mut(&key).map(|record| &mut record.tags)
            }
            TaggedResourceKind::ThirdPartyEnrichment => {
                let key = self.resolve_third_party_enrichment_key(region, arn)?;
                self.third_party_enrichments
                    .get_mut(&key)
                    .map(|record| &mut record.tags)
            }
        }
    }

    /// Attach `tags` to the resource `arn` names in `region` at `now_ms`: a key the
    /// resource does not carry is added, a key it already carries takes the submitted
    /// value, and every other key it holds is left exactly where it was.
    ///
    /// Refused when no resource of the caller's own region answers the ARN, and when the
    /// keys the write would ADD would take the resource past
    /// [`MAX_TAGS_PER_RESOURCE`] — in which case nothing is written, so a refused write
    /// leaves the tag set a later read reports untouched.
    pub fn tag_resource(
        &mut self,
        region: &str,
        arn: &str,
        tags: &HashMap<String, String>,
        now_ms: i64,
    ) -> Result<(), TagWriteRefusal> {
        let kind = TaggedResourceKind::of_arn(arn);
        let Some(held) = self.resource_tags_mut(region, arn, now_ms) else {
            return Err(TagWriteRefusal::NotFound(tagged_resource_write_not_found(
                kind, arn,
            )));
        };
        // Only a key the resource does not already carry grows its tag set, so a write
        // that re-values keys it already holds fits however full the resource is. The
        // count is taken BEFORE anything is stored: a refused write changes nothing.
        let added = tags.keys().filter(|key| !held.contains_key(*key)).count();
        if held.len().saturating_add(added) > MAX_TAGS_PER_RESOURCE {
            return Err(TagWriteRefusal::QuotaExceeded(Box::new(
                ServiceQuotaExceededException {
                    message: Some(format!(
                        "this resource already holds {} tags, and {added} more would take it \
                         past the maximum of {MAX_TAGS_PER_RESOURCE} tags per resource",
                        held.len()
                    )),
                    resource_id: Some(arn.to_string()),
                    resource_type: kind.map(|kind| kind.resource_type().to_string()),
                    service_code: Some(ARN_SERVICE.to_string()),
                    ..Default::default()
                },
            )));
        }
        for (key, value) in tags {
            held.insert(key.clone(), value.clone());
        }
        Ok(())
    }

    /// Remove the tags `keys` names from the resource `arn` names in `region` at
    /// `now_ms`: a key the resource carries is dropped, a key it does not carry is
    /// already absent, and every other key it holds is left exactly where it was.
    ///
    /// Refused only when no resource of the caller's own region answers the ARN.
    pub fn untag_resource(
        &mut self,
        region: &str,
        arn: &str,
        keys: &[String],
        now_ms: i64,
    ) -> Result<(), ResourceNotFoundException> {
        let kind = TaggedResourceKind::of_arn(arn);
        let Some(held) = self.resource_tags_mut(region, arn, now_ms) else {
            return Err(tagged_resource_write_not_found(kind, arn));
        };
        for key in keys {
            held.remove(key);
        }
        Ok(())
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

    /// RULE: a tagging WRITE of an ARN no record answers reports the resource it would
    /// have changed by that ARN — the absent-resource sentence a telemetry rule's own
    /// mutations report ([`resource_does_not_exist_message`]) — with the requested ARN as
    /// `ResourceId` and the addressed kind's own API name as `ResourceType`, whatever kind
    /// the ARN addresses and whether it addresses one at all.
    ///
    /// The rows span what the rule generalises over: every resource kind this service
    /// tags, an ARN of a resource type it does not tag, and another vendor's ARN — each
    /// driven through BOTH tagging writes, which refuse in one voice. The same rule over
    /// the wire, including an ARN naming a resource that IS stored at another endpoint, is
    /// `tests/all/success_response_projection.rs`.
    #[test]
    fn a_tagging_write_of_an_unheld_resource_names_the_requested_arn() {
        let mut store = ComAmazonawsObservabilityadminObservabilityadminState::default();

        let rows: [(&str, String, Option<&str>); 9] = [
            (
                "a telemetry rule",
                rule_arn("us-west-2", "audit-logs"),
                Some("Rule"),
            ),
            (
                "a telemetry pipeline",
                pipeline_arn("us-west-2", "0123456789abcdef0123456789abcdef"),
                Some("Pipeline"),
            ),
            (
                "an organization centralization rule",
                centralization_rule_arn("us-west-2", "central"),
                Some(CENTRALIZATION_RULE_RESOURCE_TYPE),
            ),
            (
                "an S3 Table integration",
                s3_table_integration_arn("us-west-2", "0123456789abcdef0123456789abcdef"),
                Some("Integration"),
            ),
            (
                "the account's dataset integration",
                singleton_dataset_integration_arn("us-west-2"),
                Some(DATASET_INTEGRATION_RESOURCE_TYPE),
            ),
            (
                "a connector",
                arn("us-west-2", "connector/azure/abc123"),
                Some(CONNECTOR_RESOURCE_TYPE),
            ),
            (
                "a third-party telemetry enrichment",
                arn("us-west-2", "telemetry-enrichments/e0123456"),
                Some(ENRICHMENT_RESOURCE_TYPE),
            ),
            (
                "a resource type this service does not tag",
                arn("us-west-2", "managed-view/abc123"),
                None,
            ),
            (
                "another vendor's ARN",
                "arn:aws:logs:us-west-2:000000000000:log-group:/aws/telemetry".to_string(),
                None,
            ),
        ];

        for (case, value, resource_type) in rows {
            let expected = format!("Resource {value} does not exist.");
            let attached: HashMap<String, String> =
                [("env".to_string(), "prod".to_string())].into_iter().collect();
            let refusals = [
                (
                    "TagResource",
                    match store.tag_resource("us-west-2", &value, &attached, 0) {
                        Err(TagWriteRefusal::NotFound(refused)) => refused,
                        other => panic!("case {case:?}: expected a not-found refusal, got {other:?}"),
                    },
                ),
                (
                    "UntagResource",
                    store
                        .untag_resource("us-west-2", &value, &["env".to_string()], 0)
                        .expect_err("no record of this endpoint answers the ARN"),
                ),
            ];
            for (operation, refused) in refusals {
                let case = format!("{operation} of {case}");
                assert_eq!(
                    refused.message.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the message {expected:?}, got {:?}",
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

    /// RULE: a tag key lies in the namespace reserved for the tags AWS sets itself exactly
    /// when it OPENS with that prefix, in any letter case, and a caller-facing tag write
    /// carrying such a key anywhere in its key set is refused whole with the fixed sentence
    /// that names the prefix.
    ///
    /// The rows span what the rule generalises over: the prefix alone, a key under it, its
    /// spellings in other letter cases, keys that stop short of it or only resemble it, a
    /// key carrying the prefix somewhere other than at the start, and a key whose leading
    /// character is multi-byte, so the prefix read is a boundary read rather than a byte
    /// slice.
    #[test]
    fn a_tag_key_is_reserved_exactly_when_it_opens_with_the_reserved_prefix() {
        let rows: [(&str, &str, bool); 13] = [
            ("the reserved prefix alone", RESERVED_TAG_KEY_PREFIX, true),
            ("a key under the reserved prefix", "aws:owner", true),
            ("a deeper key under it", "aws:tag:domain", true),
            ("the prefix in upper case", "AWS:owner", true),
            ("the prefix in mixed case", "Aws:Owner", true),
            ("a key one character short of the prefix", "aws", false),
            ("the prefix's letters with other punctuation", "aws-owner", false),
            ("a longer word opening with the prefix's letters", "awsome:owner", false),
            ("the prefix after another segment", "team:aws:owner", false),
            ("the prefix behind a leading space", " aws:owner", false),
            ("a plain key", "env", false),
            ("a key with colons but no reserved head", "a:b:c", false),
            ("a key whose leading character is multi-byte", "équipe:coût", false),
        ];

        for (case, key, reserved) in rows {
            assert_eq!(
                is_reserved_tag_key(key),
                reserved,
                "case {case:?} ({key:?}): expected reserved={reserved}, got {}",
                is_reserved_tag_key(key)
            );

            // One submitted key set per row, with the row's key among keys that are the
            // caller's own: one reserved key anywhere refuses the whole write.
            let submitted: HashMap<String, String> = [
                (key.to_string(), "written".to_string()),
                ("env".to_string(), "prod".to_string()),
            ]
            .into_iter()
            .collect();
            let refusal = reserved_tag_map_rejection(&submitted);
            assert_eq!(
                refusal.is_some(),
                reserved,
                "case {case:?} ({key:?}): expected a refusal={reserved}, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                let expected = reserved_tag_key_message();
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?} ({key:?}): expected the message {expected:?}, got {:?}",
                    refusal.message
                );
            }

            // The removal path reads the same rule off the same key.
            let keys = [key.to_string()];
            let refusal = reserved_tag_key_rejection(&mut keys.iter().map(String::as_str));
            assert_eq!(
                refusal.is_some(),
                reserved,
                "case {case:?} ({key:?}) as a removal: expected a refusal={reserved}, got \
                 {refusal:?}"
            );
        }
    }

    /// RULE: a tag READ reports every key the addressed resource holds verbatim — a key in
    /// the reserved namespace included, that namespace being closed to a caller's WRITES
    /// and not to what a resource may hold or a read may report.
    #[test]
    fn a_read_reports_a_key_of_the_reserved_namespace_the_resource_holds() {
        let held: BTreeMap<String, String> = [
            ("aws:tag:domain".to_string(), "prod".to_string()),
            (RESERVED_TAG_KEY_PREFIX.to_string(), "bare".to_string()),
            ("env".to_string(), "probe".to_string()),
        ]
        .into_iter()
        .collect();

        let reported = reported_tag_map(&held);
        for (key, value) in &held {
            assert_eq!(
                reported.get(key),
                Some(value),
                "case {key:?}: expected the read to report {value:?}, got {:?}",
                reported.get(key)
            );
        }
        assert_eq!(
            reported.len(),
            held.len(),
            "expected every held tag reported and nothing else, got {reported:?}"
        );
    }
}
