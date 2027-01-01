// SPDX-License-Identifier: CC0-1.0

//! How this service states a request value one of the rules its request schema declares
//! refused, before any handler ran.
//!
//! # The rule
//!
//! This service validates a request against the operation's modelled input as a SCHEMA and
//! reports what that validation found as the validator's own REPORT — a bracketed,
//! comma-separated list of findings — rather than as the AWS-wide
//! `N validation error(s) detected: Value '…' at '…' failed to satisfy constraint: …`
//! sentence. Each finding is worded for the CLASS of rule the value broke: a string outside
//! its length bounds quotes itself, its length and the bound; an array outside its element
//! bounds states the bound and the count it carried; a number outside its range states the
//! bound and the value; a value outside a regular expression or an enumerated set states the
//! expression or the set. The bound, the expression and the value set come from the MODEL and
//! the value from the request, so the report is built from the two things a caller can act on.
//! The report names NO member path: it is a list of what the validation found, not a clause
//! per member.
//!
//! One finding is about the VALIDATOR rather than about a value: a numeric property whose
//! declared type carries a JSON Schema `format` attribute the validator implements no check
//! for is reported with that attribute beside the finding about its value, so a refusal of a
//! numeric property reads as the two findings its schema produced. Which attribute a property
//! owes follows the MODEL — the type the member is declared with ([`numeric_format`]) — rather
//! than a list of member names.
//!
//! The status (400) and the code (`ValidationException`, which this service's model declares
//! for every one of its operations) stay the framework's: only the words are this layer's, so
//! a client branching on the code reads the same code as before.
//!
//! Every sentence in the list, the dispatch from a violation class to the sentence that states
//! it, and the walk that lists them are the SHARED ones that layer uses
//! ([`::service_common::validation_message::schema_constraint_report`]), which the V2 endpoint
//! of this same service reports through too, so the two cannot word one finding differently.
//! What this module owns is what is this service's: which `format` attribute each of its
//! numeric members owes.
//!
//! # What this does NOT word
//!
//! A refusal a HANDLER words — an ARN naming nothing stored, a name a live application already
//! holds, a failure type a disruption policy leaves out, an Application Component type this
//! service does not publish — is not a schema finding: the request satisfied every rule the
//! schema declares and was refused on this service's own state.
//!
//! ALL OR NOTHING. A refusal carrying one violation that layer states no finding for keeps the
//! framework's whole envelope rather than being reported half in one voice and half in the
//! other. Two violations of this service's requests are such a class: a `@required` member the
//! request left out, which a JSON Schema states about the OBJECT as the properties it is
//! missing — named as the SCHEMA spells them, which the refusal seam, handed the violations
//! alone without the operation whose input schema spells them, cannot build — and a value the
//! boundary WITHHELD, which this layer neither discloses nor invents (this service marks its
//! `tags` maps `@sensitive`).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::constraints::path;
use ::service_common::validation_message::{self as message, FormatPosition};
use ::smithy_server_runtime::{Violation, ViolationKind};

/// The attribute a 32-bit integer property is declared with. A Smithy `byte`, `short` and
/// `integer` are all 32-bit integers in a JSON Schema's vocabulary, which has one integral
/// format per width.
const INT32: &str = "int32";

/// The attribute a 64-bit integer property is declared with.
const INT64: &str = "int64";

/// The `format` attribute a property is declared with and the validator implements no check
/// for, and where the finding about it sits among the findings about that property.
type UncheckedFormat = (&'static str, FormatPosition);

/// The whole report `violations` is stated as, or `None` to leave the refusal to the
/// framework's own envelope.
pub(super) fn constraint_report(violations: &[Violation]) -> Option<String> {
    message::schema_constraint_report(violations, &unchecked_format)
}

/// The `format` attribute the schema of the member `violation` is about declares and the
/// validator implements no check for, and where that finding sits among the findings about
/// that member — or `None` for a member whose declared type carries none.
///
/// Asked only of a violation of the one constraint class a NUMERIC member can break — a value
/// outside the `@range` its type declares — so a member of another type never picks up a
/// numeric attribute from a numeric member that happens to share its name
/// ([`NUMERIC_REQUEST_FORMATS`] is keyed by the member's name alone).
fn unchecked_format(violation: &Violation) -> Option<UncheckedFormat> {
    if !matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    ) {
        return None;
    }
    let member = violation.path.split('.').next_back().unwrap_or_default();
    NUMERIC_REQUEST_FORMATS.get(member).copied()
}

/// The `format` attribute each numeric member a request can carry owes, by the name the
/// validating walk's path names that member by — read off the MODEL, so a numeric member added
/// to one of this service's request shapes appears here without a second list to maintain.
///
/// Keyed by the member's own name rather than by its whole validation path because a member
/// nested inside a collection is reached through a segment the REQUEST chose — a map's key, a
/// list element's position (`policy.<disruption type>.member.rtoInSecs`) — which no table can
/// enumerate.
static NUMERIC_REQUEST_FORMATS: LazyLock<BTreeMap<String, UncheckedFormat>> =
    LazyLock::new(|| numeric_formats(&request_shapes()));

/// The numeric members of `shapes`, each with the `format` attribute its declared type carries,
/// keyed by the name the validation path names it by.
fn numeric_formats(shapes: &[&'static Schema]) -> BTreeMap<String, UncheckedFormat> {
    let mut formats = BTreeMap::new();
    for shape in shapes {
        for member in shape.members() {
            let Some(name) = member.member_name() else {
                continue;
            };
            let Some(format) = numeric_format(member.shape_type()) else {
                continue;
            };
            // The casing of a validation path segment belongs to the path, not to the model,
            // so it is spelled by the framework module that owns that spelling.
            formats.insert(path::member(name), format);
        }
    }
    formats
}

/// The `format` attribute a member declared with `shape_type` carries, or `None` for a type
/// that carries none.
///
/// Only the integral widths are stated. The position of an integral property's finding — after
/// the finding about its value — is what this service's recorded reports show, and no request
/// of this model carries a fractional member at all (`every_numeric_request_member_owes_a_format`
/// pins that), so no position is claimed for one.
fn numeric_format(shape_type: ShapeType) -> Option<UncheckedFormat> {
    match shape_type {
        ShapeType::Byte | ShapeType::Short | ShapeType::Integer => {
            Some((INT32, FormatPosition::Trailing))
        }
        ShapeType::Long => Some((INT64, FormatPosition::Trailing)),
        _ => None,
    }
}

/// Every shape whose members a request of this service carries: each operation's own input,
/// and the nested structure those inputs reach that declares members of its own.
///
/// Codegen emits a member schema WITHOUT its target's own members, so a nested shape cannot be
/// walked from the member that binds it and is named here instead. `FailurePolicy` is the only
/// one a request reaches that declares a numeric member
/// (`smithy_query(query="shape",shape="DisruptionPolicy,FailurePolicy",model_path="services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json")`
/// — a map of `DisruptionType` to `FailurePolicy`, whose `rtoInSecs` and `rpoInSecs` are
/// integers bounded by `@range(min: 0)`), bound at `policy` by `CreateResiliencyPolicy` and
/// `UpdateResiliencyPolicy`.
fn request_shapes() -> Vec<&'static Schema> {
    use crate::ops::types;
    vec![
        types::ACCEPT_RESOURCE_GROUPING_RECOMMENDATIONS_INPUT_SCHEMA,
        types::ADD_DRAFT_APP_VERSION_RESOURCE_MAPPINGS_INPUT_SCHEMA,
        types::BATCH_UPDATE_RECOMMENDATION_STATUS_INPUT_SCHEMA,
        types::CREATE_APP_INPUT_SCHEMA,
        types::CREATE_APP_VERSION_APP_COMPONENT_INPUT_SCHEMA,
        types::CREATE_APP_VERSION_RESOURCE_INPUT_SCHEMA,
        types::CREATE_RECOMMENDATION_TEMPLATE_INPUT_SCHEMA,
        types::CREATE_RESILIENCY_POLICY_INPUT_SCHEMA,
        types::DELETE_APP_ASSESSMENT_INPUT_SCHEMA,
        types::DELETE_APP_INPUT_SCHEMA,
        types::DELETE_APP_INPUT_SOURCE_INPUT_SCHEMA,
        types::DELETE_APP_VERSION_APP_COMPONENT_INPUT_SCHEMA,
        types::DELETE_APP_VERSION_RESOURCE_INPUT_SCHEMA,
        types::DELETE_RECOMMENDATION_TEMPLATE_INPUT_SCHEMA,
        types::DELETE_RESILIENCY_POLICY_INPUT_SCHEMA,
        types::DESCRIBE_APP_ASSESSMENT_INPUT_SCHEMA,
        types::DESCRIBE_APP_INPUT_SCHEMA,
        types::DESCRIBE_APP_VERSION_APP_COMPONENT_INPUT_SCHEMA,
        types::DESCRIBE_APP_VERSION_INPUT_SCHEMA,
        types::DESCRIBE_APP_VERSION_RESOURCE_INPUT_SCHEMA,
        types::DESCRIBE_APP_VERSION_RESOURCES_RESOLUTION_STATUS_INPUT_SCHEMA,
        types::DESCRIBE_APP_VERSION_TEMPLATE_INPUT_SCHEMA,
        types::DESCRIBE_DRAFT_APP_VERSION_RESOURCES_IMPORT_STATUS_INPUT_SCHEMA,
        types::DESCRIBE_METRICS_EXPORT_INPUT_SCHEMA,
        types::DESCRIBE_RESILIENCY_POLICY_INPUT_SCHEMA,
        types::DESCRIBE_RESOURCE_GROUPING_RECOMMENDATION_TASK_INPUT_SCHEMA,
        types::IMPORT_RESOURCES_TO_DRAFT_APP_VERSION_INPUT_SCHEMA,
        types::LIST_ALARM_RECOMMENDATIONS_INPUT_SCHEMA,
        types::LIST_APP_ASSESSMENT_COMPLIANCE_DRIFTS_INPUT_SCHEMA,
        types::LIST_APP_ASSESSMENT_RESOURCE_DRIFTS_INPUT_SCHEMA,
        types::LIST_APP_ASSESSMENTS_INPUT_SCHEMA,
        types::LIST_APP_COMPONENT_COMPLIANCES_INPUT_SCHEMA,
        types::LIST_APP_COMPONENT_RECOMMENDATIONS_INPUT_SCHEMA,
        types::LIST_APP_INPUT_SOURCES_INPUT_SCHEMA,
        types::LIST_APP_VERSION_APP_COMPONENTS_INPUT_SCHEMA,
        types::LIST_APP_VERSION_RESOURCE_MAPPINGS_INPUT_SCHEMA,
        types::LIST_APP_VERSION_RESOURCES_INPUT_SCHEMA,
        types::LIST_APP_VERSIONS_INPUT_SCHEMA,
        types::LIST_APPS_INPUT_SCHEMA,
        types::LIST_METRICS_INPUT_SCHEMA,
        types::LIST_RECOMMENDATION_TEMPLATES_INPUT_SCHEMA,
        types::LIST_RESILIENCY_POLICIES_INPUT_SCHEMA,
        types::LIST_RESOURCE_GROUPING_RECOMMENDATIONS_INPUT_SCHEMA,
        types::LIST_SOP_RECOMMENDATIONS_INPUT_SCHEMA,
        types::LIST_SUGGESTED_RESILIENCY_POLICIES_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::LIST_TEST_RECOMMENDATIONS_INPUT_SCHEMA,
        types::LIST_UNSUPPORTED_APP_VERSION_RESOURCES_INPUT_SCHEMA,
        types::PUBLISH_APP_VERSION_INPUT_SCHEMA,
        types::PUT_DRAFT_APP_VERSION_TEMPLATE_INPUT_SCHEMA,
        types::REJECT_RESOURCE_GROUPING_RECOMMENDATIONS_INPUT_SCHEMA,
        types::REMOVE_DRAFT_APP_VERSION_RESOURCE_MAPPINGS_INPUT_SCHEMA,
        types::RESOLVE_APP_VERSION_RESOURCES_INPUT_SCHEMA,
        types::START_APP_ASSESSMENT_INPUT_SCHEMA,
        types::START_METRICS_EXPORT_INPUT_SCHEMA,
        types::START_RESOURCE_GROUPING_RECOMMENDATION_TASK_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_APP_INPUT_SCHEMA,
        types::UPDATE_APP_VERSION_APP_COMPONENT_INPUT_SCHEMA,
        types::UPDATE_APP_VERSION_INPUT_SCHEMA,
        types::UPDATE_APP_VERSION_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_RESILIENCY_POLICY_INPUT_SCHEMA,
        &crate::ops::types::FailurePolicy::SCHEMA,
    ]
}

#[cfg(test)]
mod tests {
    //! The two halves of the report no request can drive on its own: which members owe a
    //! `format` finding, and that a class this layer states no finding for declines the whole
    //! report. Every class a request CAN reach is pinned end to end over the wire in
    //! `tests/all/refusal_messages.rs`.

    use super::*;

    /// A violation of `kind` at `path`, carrying the value the walk stored for it.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// One row: why it is here, the validation path of the violated member, the class of rule
    /// it broke, and the format that member owes.
    type Row = (
        &'static str,
        &'static str,
        ViolationKind,
        Option<UncheckedFormat>,
    );

    /// RULE: the `format` attribute a member owes follows the TYPE this model declares it
    /// with, whichever position of a request carried it — and a member whose type carries none
    /// owes none, as does a member refused for a rule no numeric type can break.
    #[test]
    fn the_format_attribute_follows_the_members_declared_type() {
        let below = || ViolationKind::MinValue("0".to_string());
        let rows: [Row; 10] = [
            (
                "the page size, a top-level integer member",
                "maxResults",
                ViolationKind::MaxValue("100".to_string()),
                Some((INT32, FormatPosition::Trailing)),
            ),
            (
                "a recovery time objective, inside a map entry",
                "policy.Software.member.rtoInSecs",
                below(),
                Some((INT32, FormatPosition::Trailing)),
            ),
            (
                "a recovery point objective under another disruption type",
                "policy.AZ.member.rpoInSecs",
                below(),
                Some((INT32, FormatPosition::Trailing)),
            ),
            (
                "the idempotency token, a string member",
                "clientToken",
                ViolationKind::MinLength(1),
                None,
            ),
            (
                "a string member inside a list element",
                "sorts.1.member.field",
                ViolationKind::MaxLength(255),
                None,
            ),
            (
                "a list member",
                "entries",
                ViolationKind::MaxLength(30),
                None,
            ),
            ("a map member", "tags", ViolationKind::MaxLength(50), None),
            (
                "a member no request shape declares",
                "rtoInMinutes",
                below(),
                None,
            ),
            (
                "a string member refused for a rule no number can break",
                "clientToken",
                ViolationKind::Pattern("^[A-Za-z0-9_.-]{0,63}$".to_string()),
                None,
            ),
            (
                "a numeric member refused for a rule no number can break",
                "rtoInSecs",
                ViolationKind::MissingRequiredMember,
                None,
            ),
        ];
        for (case, path, kind, expected) in rows {
            let found = unchecked_format(&violation(path, kind, None));
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?} for {path:?}, got {found:?}"
            );
        }
    }

    /// RULE: every numeric member a request of this model carries owes a `format` attribute
    /// this layer can name, so no numeric refusal is reported with a finding missing from it.
    ///
    /// The guard on [`numeric_format`] stating only the integral widths: a fractional member
    /// added to a request shape fails here rather than silently dropping its finding.
    #[test]
    fn every_numeric_request_member_owes_a_format() {
        for shape in request_shapes() {
            for member in shape.members() {
                let Some(name) = member.member_name() else {
                    continue;
                };
                let numeric = matches!(
                    member.shape_type(),
                    ShapeType::Byte
                        | ShapeType::Short
                        | ShapeType::Integer
                        | ShapeType::Long
                        | ShapeType::Float
                        | ShapeType::Double
                        | ShapeType::BigInteger
                        | ShapeType::BigDecimal
                );
                if !numeric {
                    continue;
                }
                let format = numeric_format(member.shape_type());
                assert!(
                    format.is_some(),
                    "case {name:?}: a numeric request member must owe a format attribute, got \
                     {format:?} for {:?}",
                    member.shape_type()
                );
            }
        }
    }

    /// RULE: a refusal this layer has no finding for is not reported half in its voice —
    /// neither an empty violation set, nor an absent `@required` member, nor a violation whose
    /// value the walk withheld.
    #[test]
    fn what_this_layer_has_no_finding_for_is_left_to_the_framework() {
        let withheld = Violation {
            sensitive: true,
            ..violation("tags", ViolationKind::MaxLength(50), None)
        };
        // (case, the violations of one request)
        let rows: [(&str, Vec<Violation>); 4] = [
            ("a request that broke no rule", Vec::new()),
            (
                "a required member the request left out",
                vec![violation("name", ViolationKind::MissingRequiredMember, None)],
            ),
            ("a violation whose value is withheld", vec![withheld]),
            (
                "one reported class beside one that is not",
                vec![
                    violation(
                        "clientToken",
                        ViolationKind::MinLength(1),
                        Some(""),
                    ),
                    violation("name", ViolationKind::MissingRequiredMember, None),
                ],
            ),
        ];
        for (case, violations) in rows {
            let report = constraint_report(&violations);
            assert!(
                report.is_none(),
                "case {case:?}: expected no report, got {report:?}"
            );
        }
    }

    /// RULE: a numeric member's report holds both findings in the one bracketed list, the
    /// `format` finding after the finding about the value; a member of any other type holds
    /// the one finding.
    #[test]
    fn a_numeric_member_is_reported_as_its_two_findings() {
        // (case, the violation, the whole report)
        let rows: [(&str, Violation, &str); 3] = [
            (
                "an integer below its range",
                violation(
                    "policy.Software.member.rtoInSecs",
                    ViolationKind::MinValue("0".to_string()),
                    Some("-1"),
                ),
                "[numeric instance is lower than the required minimum (minimum: 0, found: \
                 -1), format attribute \"int32\" not supported]",
            ),
            (
                "an integer above its range",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".to_string()),
                    Some("101"),
                ),
                "[numeric instance is greater than the required maximum (maximum: 100, found: \
                 101), format attribute \"int32\" not supported]",
            ),
            (
                "a string under its length minimum",
                violation("clientToken", ViolationKind::MinLength(1), Some("")),
                "[string \"\" is too short (length: 0, required minimum: 1)]",
            ),
        ];
        for (case, violation, expected) in rows {
            let report = constraint_report(&[violation])
                .unwrap_or_else(|| panic!("case {case:?}: must be reported"));
            assert_eq!(
                report, expected,
                "case {case:?}: expected {expected:?}, got {report:?}"
            );
        }
    }
}
