// SPDX-License-Identifier: CC0-1.0

//! The segment definitions the SERVICE provisions in every domain: the definitions
//! `ListSegmentDefinitions` reports beside the ones a caller created, and
//! `GetSegmentDefinition` serves for one of them.
//!
//! RULE: a segment definition the SERVICE provisions exists in a domain from the moment the
//! domain is created, so the definition readers report it without any caller having created
//! one. These definitions are not created by a caller, which is why the catalog below is a
//! constant of this crate and the store seeds a new domain's definition map from it
//! ([`seeded_segment_definitions`], called where a domain is stored into its Region): every
//! domain holds the same set, under the same names, and a caller discovers them exactly as
//! it discovers its own. They are definitions like any other once they exist — the name is
//! taken, so a create of it is refused, and a delete of one removes it from the domain that
//! holds it.
//!
//! RULE, the display metadata: a provisioned definition carries the service's OWN label and
//! the service's OWN sentence for it — both fixed text of this catalog — so every projection
//! of one reports a `DisplayName` a person reads (not the definition's internal
//! `SegmentDefinitionName`) and a `Description` saying which customers it selects. The
//! `DisplayName` a create supplies is the caller's own
//! ([`super::StoredSegmentDefinition::display_name`]); a provisioned definition never takes
//! one from a request, because the service has a label of its own for each.
//!
//! WHAT THIS CATALOG IS, AND WHAT IT IS NOT. The service's own set is neither in the Smithy
//! model nor derivable from it, so the only thing that establishes an entry is an
//! observation of the service: an entry is in the table below only where that observation
//! states its name, and it carries the label and the sentence that observation states for
//! it. Both are established that way — the service writes a definition's label as the prose
//! its own name reads as, and its sentence as the selection rule that definition applies,
//! stated for each name the service provisions. Neither is text this emulator may author:
//! they are text no rule derives from an entry's name or from another entry's, so an entry
//! belongs in the table only once the service's own label AND sentence for it are known,
//! and every entry present therefore reports both.
//!
//! A provisioned definition's CRITERIA are not published at all — neither the segment-group
//! structure nor a query is observable through any read of one — so none are stored for it,
//! and a membership read of a provisioned definition reports that it cannot be read off the
//! stored profile rather than answering with criteria this emulator made up
//! ([`super::segment_membership`]). Carrying no SQL query is what makes it one of the
//! `CLASSIC` kind ([`super::StoredSegmentDefinition::segment_type`]), which is the kind the
//! service reports for every entry here, and it carries no tags of its own — the empty tag
//! map every segment-definition projection reports.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::segment_definitions::{segment_definition_arn, StoredSegmentDefinition};

/// One catalog entry, as the table below states it.
struct ServiceSegmentSpec {
    /// `SegmentDefinitionName`: the name every domain holds this definition under.
    name: &'static str,
    /// `DisplayName`: the service's own label for this definition, the text a listing or a
    /// read of it reports.
    display_name: &'static str,
    /// `Description`: the service's own sentence saying which customers this definition
    /// selects — fixed text of the service, carried for every entry the catalog holds.
    description: &'static str,
}

/// Every definition the service provisions in a domain, keyed by `SegmentDefinitionName` —
/// the map a domain's definitions start from.
///
/// `region` and `domain_name` are the Region the domain is stored in and the domain's own
/// name: a definition's `SegmentDefinitionArn` is the domain-scoped resource path it is
/// addressed by, so a provisioned definition's ARN is minted exactly as a created one's is
/// ([`segment_definition_arn`]). `now` is the instant the domain was created: a definition
/// the service provisions exists from then on, so that is its `CreatedAt`.
pub fn seeded_segment_definitions(
    region: &str,
    domain_name: &str,
    now: SystemTime,
) -> BTreeMap<String, StoredSegmentDefinition> {
    SERVICE_CATALOG
        .iter()
        .map(|spec| (spec.name.to_string(), stored(spec, region, domain_name, now)))
        .collect()
}

/// Whether `name` is one of the definitions the service provisions itself, rather than one
/// a caller created.
pub fn is_service_segment_definition(name: &str) -> bool {
    SERVICE_CATALOG.iter().any(|spec| spec.name == name)
}

/// Every provisioned definition's `SegmentDefinitionName`, in catalog order.
pub fn service_segment_definition_names() -> Vec<&'static str> {
    SERVICE_CATALOG.iter().map(|spec| spec.name).collect()
}

/// The service's own label and sentence for the definition `name`, or `None` for a name the
/// service provisions no definition under. A definition the service provisions always
/// carries both, so a name the catalog holds answers with a label and a sentence.
pub fn service_segment_definition_metadata(name: &str) -> Option<(&'static str, &'static str)> {
    SERVICE_CATALOG
        .iter()
        .find(|spec| spec.name == name)
        .map(|spec| (spec.display_name, spec.description))
}

/// One catalog entry as a stored definition: the same record type a created definition is
/// held in, so every reader serves a provisioned definition through exactly the projection
/// it serves a created one through.
fn stored(
    spec: &ServiceSegmentSpec,
    region: &str,
    domain_name: &str,
    now: SystemTime,
) -> StoredSegmentDefinition {
    StoredSegmentDefinition {
        name: spec.name.to_string(),
        arn: segment_definition_arn(region, domain_name, spec.name),
        // The service's own label and sentence, which is what a provisioned definition is
        // labelled and described with.
        display_name: spec.display_name.to_string(),
        description: Some(spec.description.to_string()),
        // The criteria of a provisioned definition are not published, so none are stored and
        // nothing is guessed for them; carrying no query is what makes it one of the CLASSIC
        // kind, the kind the service reports for every entry here.
        segment_groups: None,
        segment_sql_query: None,
        segment_sort: None,
        tags: None,
        created_at: now,
        // Nothing has computed this segment's membership over the domain's profiles, exactly
        // as nothing has for a definition a create just stored.
        last_membership_computed_at: None,
    }
}

/// The definitions the service provisions, in `SegmentDefinitionName` order — the order a
/// listing walks the definitions in, so one page's cursor resumes the next.
///
/// Every entry's label is the prose the service writes that definition's own name as, and
/// every entry's sentence is the selection rule the service states for it. See the module
/// docs for what establishes an entry.
const SERVICE_CATALOG: &[ServiceSegmentSpec] = &[
    ServiceSegmentSpec {
        name: "_default_lifetime_value_high",
        display_name: "High lifetime value",
        description: "Customers whose total order value meets or exceeds the high lifetime \
                      value threshold.",
    },
    ServiceSegmentSpec {
        name: "_default_lifetime_value_low",
        display_name: "Low lifetime value",
        description: "Customers whose total order value is at or below the low lifetime value \
                      threshold.",
    },
    ServiceSegmentSpec {
        name: "_default_lifetime_value_medium",
        display_name: "Medium lifetime value",
        description: "Customers whose total order value falls between the high and low \
                      lifetime value thresholds.",
    },
    ServiceSegmentSpec {
        name: "_default_repeat_caller",
        display_name: "Repeat caller",
        description: "Customers who have called multiple times.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry is named once, in name order — the order a listing walks the definitions
    /// in — and the catalog resolves exactly its own names.
    #[test]
    fn the_catalog_is_ordered_and_names_each_definition_once() {
        let names = service_segment_definition_names();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            names, sorted,
            "case \"catalog order\": expected each provisioned definition once, in name \
             order, got {names:?}"
        );

        for spec in SERVICE_CATALOG {
            let case = spec.name;
            assert!(
                is_service_segment_definition(spec.name),
                "case {case:?}: expected the catalog to resolve its own name"
            );
            // `SegmentDefinitionName` is @length(min: 1, max: 64) with
            // @pattern ^[a-zA-Z0-9_-]+$ (`GetSegmentDefinitionRequest$SegmentDefinitionName`),
            // so every provisioned name is one a caller could address at all.
            assert!(
                (1..=64).contains(&case.len())
                    && case
                        .chars()
                        .all(|character| character.is_ascii_alphanumeric()
                            || character == '_'
                            || character == '-'),
                "case {case:?}: expected a name of the modelled form"
            );
        }
        assert!(
            !is_service_segment_definition("_default_of_my_own"),
            "case \"a name the catalog does not hold\": the leading prefix is not the test"
        );
        assert_eq!(
            service_segment_definition_metadata("_default_of_my_own"),
            None,
            "case \"a name the catalog does not hold\": the service has no label for it"
        );
    }

    /// RULE: every provisioned definition carries the service's own label AND the service's
    /// own sentence, both within the bounds the listing item models for them, and the label
    /// is never the definition's internal name.
    #[test]
    fn a_seeded_definition_carries_the_label_and_sentence_the_service_states() {
        let now = SystemTime::now();
        let seeded = seeded_segment_definitions("us-east-1", "seeddom", now);
        assert_eq!(
            seeded.len(),
            SERVICE_CATALOG.len(),
            "case \"seeded count\": expected one definition per catalog entry, got {}",
            seeded.len()
        );

        for spec in SERVICE_CATALOG {
            let case = spec.name;
            let definition = seeded
                .get(spec.name)
                .unwrap_or_else(|| panic!("case {case:?}: expected the definition seeded"));
            assert_eq!(
                definition.display_name, spec.display_name,
                "case {case:?}: expected the service's own label, got {:?}",
                definition.display_name
            );
            assert_eq!(
                definition.description.as_deref(),
                Some(spec.description),
                "case {case:?}: expected the service's own sentence, got {:?}",
                definition.description
            );
            assert_ne!(
                definition.display_name, spec.name,
                "case {case:?}: a provisioned definition is never labelled by its own name"
            );
            // `SegmentDefinitionItem$DisplayName` is @length 1-255 and `$Description`
            // targets sensitiveString1To4000 (@length 1-4000), so the catalog's text stays
            // inside both.
            assert!(
                (1..=255).contains(&definition.display_name.chars().count()),
                "case {case:?}: expected a label of the modelled length, got {:?}",
                definition.display_name
            );
            assert!(
                (1..=4000).contains(&spec.description.chars().count()),
                "case {case:?}: expected a sentence of the modelled length, got {:?}",
                spec.description
            );
        }

        // The label and the sentence of each entry, spelled out: this is the service's own
        // fixed text, so a row here is the text itself, not a shape.
        for (name, label, sentence) in [
            (
                "_default_lifetime_value_high",
                "High lifetime value",
                "Customers whose total order value meets or exceeds the high lifetime value \
                 threshold.",
            ),
            (
                "_default_lifetime_value_low",
                "Low lifetime value",
                "Customers whose total order value is at or below the low lifetime value \
                 threshold.",
            ),
            (
                "_default_lifetime_value_medium",
                "Medium lifetime value",
                "Customers whose total order value falls between the high and low lifetime \
                 value thresholds.",
            ),
            (
                "_default_repeat_caller",
                "Repeat caller",
                "Customers who have called multiple times.",
            ),
        ] {
            assert_eq!(
                service_segment_definition_metadata(name),
                Some((label, sentence)),
                "case {name:?}: expected the service's own label and sentence, got {:?}",
                service_segment_definition_metadata(name)
            );
        }
    }

    /// RULE: a provisioned definition is stored like a created one — its ARN is the
    /// domain-scoped resource path it is addressed by, in the Region the domain is stored
    /// in; it carries the domain's creation instant, the empty tag map, no criteria of its
    /// own, and is therefore of the `CLASSIC` kind. Asserted over Regions and domains, so
    /// nothing about the record is fixed to one of either.
    #[test]
    fn a_seeded_definition_is_stored_as_a_created_one_is() {
        let now = SystemTime::now();
        for (region, domain_name) in [
            ("us-east-1", "firstdom"),
            ("eu-west-2", "second-dom"),
            ("ap-southeast-1", "d"),
        ] {
            let seeded = seeded_segment_definitions(region, domain_name, now);
            for spec in SERVICE_CATALOG {
                let case = spec.name;
                let definition = seeded
                    .get(spec.name)
                    .unwrap_or_else(|| panic!("case {case:?}: expected the definition seeded"));
                assert_eq!(
                    definition.arn,
                    segment_definition_arn(region, domain_name, spec.name),
                    "case {case:?} in {region} {domain_name}: expected the domain-scoped \
                     resource path, got {:?}",
                    definition.arn
                );
                assert!(
                    definition.arn.ends_with(&format!(
                        ":domains/{domain_name}/segment-definitions/{case}"
                    )),
                    "case {case:?} in {region} {domain_name}: expected the definition \
                     addressed under its domain, got {:?}",
                    definition.arn
                );
                assert_eq!(
                    definition.segment_type(),
                    super::super::SEGMENT_TYPE_CLASSIC,
                    "case {case:?}: expected the kind the service reports, got {:?}",
                    definition.segment_type()
                );
                assert_eq!(
                    definition.reported_tags(),
                    Some(std::collections::HashMap::new()),
                    "case {case:?}: expected the empty tag map, got {:?}",
                    definition.reported_tags()
                );
                assert_eq!(
                    definition.created_at, now,
                    "case {case:?}: expected the domain's own creation instant"
                );
                assert!(
                    definition.segment_groups.is_none()
                        && definition.segment_sql_query.is_none()
                        && definition.segment_sort.is_none(),
                    "case {case:?}: the criteria of a provisioned definition are not \
                     published, so none are stored"
                );
                assert_eq!(
                    definition.reported_last_computed_at(),
                    None,
                    "case {case:?}: nothing has computed this segment's membership yet"
                );
            }
        }
    }
}
