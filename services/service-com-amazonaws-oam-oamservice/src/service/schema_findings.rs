// SPDX-License-Identifier: CC0-1.0

//! How this service states a refusal of a value the request carries in its BODY.
//!
//! # The rule
//!
//! A request body is validated against the operation's input as a SCHEMA, by the layer in
//! front of this service, and what that validation found is reported as that layer's own
//! findings: the bracketed, comma-separated list
//! ([`crate::state::invalid_request_body_message`]) holding one finding per rule the body
//! broke, worded for the CLASS of rule
//! ([`::service_common::validation_message::schema_finding`]) — a string outside its length
//! bounds quotes itself, its length and the bound; a number outside its range states the
//! bound and the value; a list outside its length states the two counts; a value outside a
//! regular expression or an enumerated set states the expression or the set. The bound, the
//! expression and the value set come from the MODEL and the value from the request, so a
//! caller reads back the two things it can act on.
//!
//! That layer judges the body's SCHEMA rather than a parameter of this service, so its
//! refusal carries its own code ([`BAD_REQUEST_EXCEPTION`], which no operation of this
//! service declares) and not one of the two parameter errors the operations model: those word
//! what a HANDLER found wrong — a sink that is not there, a document this service will not
//! store, a page token it never issued.
//!
//! One finding is about the VALIDATOR rather than about a value: a body property whose
//! declared type carries a JSON Schema `format` attribute the validator implements no check
//! for is reported with that attribute
//! ([`::service_common::validation_message::format_attribute_not_supported`]) after the
//! finding about its value, so a refused page size reads as the two findings its schema
//! produced. Which attribute a property owes follows the MODEL — the type the member is
//! declared with ([`numeric_format`]) — rather than a list of member names.
//!
//! One rule a body can break is NOT a finding of this schema at all: how many TAGS a request
//! carries. The only map any operation of this service binds is a tag map, and the number of
//! tags is judged by the SERVICE against the set the resource would end up holding, which it
//! states in one sentence of its own ([`crate::state::too_many_user_tags`]) — so a request
//! carrying more tags than a resource may hold is answered with that sentence wherever tags
//! are written, rather than as a property count of the body.
//!
//! A required property the body does not carry is stated about the OBJECT that lacks it,
//! naming every property it omitted ([`crate::state::missing_properties_violation_rejection`])
//! — and it is asked FIRST: absence is found while the body is READ, before any value it does
//! carry is judged.
//!
//! Every sentence in the list, and the dispatch from a violation class to the sentence that
//! states it, is the workspace's one home for them
//! ([`::service_common::validation_message`]), so this service cannot word a finding
//! differently from another service handed the same violation.
//!
//! # What this does NOT word
//!
//! A value the request carries OUTSIDE its body — the `@httpLabel` ARN of the tagging
//! operations, `UntagResource`'s `@httpQuery` tag keys — is no property of the body's schema,
//! so a refusal of one is left to the layers behind the door and worded by
//! [`crate::service::EmulatedService::override_refusal`]. So is a body refusal carrying a
//! class this layer states no finding about: ALL OR NOTHING, because a message half in this
//! layer's voice and half in the framework's is worse than one consistent voice.

use ::std::collections::BTreeMap;
use ::std::sync::LazyLock;

use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::constraints::path;
use ::service_common::front_door::{binds_to_body, BAD_REQUEST_EXCEPTION};
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message as message;
use ::smithy_server_runtime::{Refused, Violation, ViolationKind};

/// The `format` attribute a 32-bit integer property is published with.
///
/// A Smithy `integer` is published as `"type": "integer", "format": "int32"` in the request
/// schema this validator checks a body against, and it implements no check for that
/// attribute — so it states that about itself beside whatever else it found.
const INT32: &str = "int32";

/// The `format` attribute a 64-bit integer property is published with, for the width the
/// other integral type takes.
const INT64: &str = "int64";

/// Every input shape of this service whose members a request carries in its BODY, which is
/// where the `format` attributes are read off.
///
/// Every operation is listed, so a numeric member added to any of them owes its attribute
/// with no second list to maintain; which of those members is a BODY property is then read off
/// each member's own HTTP bindings ([`binds_to_body`]). Codegen emits a member schema WITHOUT
/// its target's own members, so a shape nested below a member would have to be named here as
/// well — this service declares no numeric member inside one (`LinkConfiguration`'s filters
/// are strings, `smithy_query(query="shape",shape="LinkConfiguration")`), so there is none to
/// name.
fn body_input_schemas() -> [&'static Schema; 15] {
    use crate::ops::types;
    [
        types::CREATE_LINK_INPUT_SCHEMA,
        types::CREATE_SINK_INPUT_SCHEMA,
        types::DELETE_LINK_INPUT_SCHEMA,
        types::DELETE_SINK_INPUT_SCHEMA,
        types::GET_LINK_INPUT_SCHEMA,
        types::GET_SINK_INPUT_SCHEMA,
        types::GET_SINK_POLICY_INPUT_SCHEMA,
        types::LIST_ATTACHED_LINKS_INPUT_SCHEMA,
        types::LIST_LINKS_INPUT_SCHEMA,
        types::LIST_SINKS_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::PUT_SINK_POLICY_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_LINK_INPUT_SCHEMA,
    ]
}

/// The `format` attribute each numeric BODY member owes, by the validation path the walk
/// names that member at — read off the MODEL, so the list follows the model rather than being
/// a second copy of it.
static NUMERIC_BODY_FORMATS: LazyLock<BTreeMap<String, &'static str>> =
    LazyLock::new(|| numeric_formats(&body_input_schemas()));

/// The numeric BODY members of `schemas`, each with the `format` attribute its declared type
/// carries, keyed by the validation path the walk names it at.
fn numeric_formats(schemas: &[&'static Schema]) -> BTreeMap<String, &'static str> {
    let mut formats = BTreeMap::new();
    for schema in schemas {
        for member in schema.members() {
            let Some(name) = member.member_name() else {
                continue;
            };
            let Some(attribute) = numeric_format(member.shape_type()) else {
                continue;
            };
            // The casing of a validation path segment belongs to the path, not to the model,
            // so it is spelled by the framework module that owns that spelling.
            let segment = path::member(name);
            if !binds_to_body(schema, &segment) {
                continue;
            }
            formats.insert(segment, attribute);
        }
    }
    formats
}

/// The `format` attribute a member declared with `shape_type` carries, or `None` for a type
/// that carries none.
///
/// Only the integral classes are stated: this model declares `integer` members (every
/// operation's `MaxResults`) and no fractional one, so no attribute is invented for a type no
/// request of this service can carry.
fn numeric_format(shape_type: ShapeType) -> Option<&'static str> {
    match shape_type {
        // A Smithy `byte`, `short` and `integer` are all 32-bit integers in a JSON Schema's
        // vocabulary, which has one integral format per width.
        ShapeType::Byte | ShapeType::Short | ShapeType::Integer => Some(INT32),
        ShapeType::Long => Some(INT64),
        _ => None,
    }
}

/// The `format` the schema of the member at `path` declares and the validator implements no
/// check for, or `None` for a member whose type carries none.
fn unchecked_format(path: &str) -> Option<&'static str> {
    NUMERIC_BODY_FORMATS.get(path).copied()
}

/// Whether `violation` is a MAP member carrying more entries than its `@length` maximum
/// admits.
///
/// Read off the violation itself: the class is a `@length` ceiling and the value the walk
/// rendered for it is a map's entry count rather than a string
/// ([`::service_common::validation_message::submitted_collection`]), so nothing here names
/// a member.
fn map_entry_ceiling(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxLength(_))
        && matches!(
            message::submitted_collection(violation),
            Some(message::SubmittedCollection::Map(_))
        )
}

/// How this service's front door words a refused BODY: the schema layer's findings, in the
/// bracketed list that layer renders them in, under its own code.
///
/// The [`BodyWording`](::service_common::front_door::BodyWording) of this service's front
/// door. The echo each finding quotes is the value the CALLER submitted, restored by the
/// collecting walk the door ran — the framework's own echo of a long value is elided, and a
/// finding that quotes a value quotes the bytes the request carried.
///
/// `None` for a refusal carrying a class this layer states no finding about, which leaves the
/// whole request to the layers behind the door.
pub(super) fn body_findings(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    if refused.is_empty() {
        return None;
    }
    // Absence is a rule of the body's SCHEMA too, and it is found while the body is READ:
    // a body that does not carry a required property never reaches the layer that judges the
    // values it does carry, so this is asked before every finding below.
    let violations: Vec<Violation> = refused
        .iter()
        .map(|(violation, _)| violation.clone())
        .collect();
    if let Some(absent) = crate::state::missing_properties_violation_rejection(&violations) {
        return Some(Refused {
            code: BAD_REQUEST_EXCEPTION.to_string(),
            message: absent.message,
        });
    }
    let mut findings: Vec<String> = Vec::with_capacity(refused.len());
    for (violation, echo) in refused {
        // The entry-count ceiling of a MAP is not a finding of this service's request
        // schema: the only map any operation of it binds is a tag map, and how many tags
        // a request may carry is judged by the SERVICE against the tag set the resource
        // would end up holding — one sentence naming that ceiling, wherever tags are
        // written ([`crate::state::too_many_user_tags`]).
        if map_entry_ceiling(violation) {
            return Some(Refused {
                code: BAD_REQUEST_EXCEPTION.to_string(),
                message: crate::state::too_many_user_tags().message,
            });
        }
        // The ONE dispatch from a violation class to the sentence this layer states about it,
        // so nothing here can word a finding differently from another service handed the same
        // violation — and a class that dispatch states nothing for leaves the whole refusal
        // to the layers behind the door.
        findings.push(message::schema_finding(violation, echo)?);
        if let Some(attribute) = unchecked_format(&violation.path) {
            findings.push(message::format_attribute_not_supported(attribute));
        }
    }
    Some(Refused {
        code: BAD_REQUEST_EXCEPTION.to_string(),
        message: crate::state::invalid_request_body_message(&findings),
    })
}

#[cfg(test)]
mod tests {
    //! The two halves of the report no single request can drive: which members owe a `format`
    //! finding, and that a class this layer states no finding for declines the whole refusal.
    //! Every class a request CAN reach is pinned over the router in
    //! `tests/all/refusal_classes.rs`.

    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// One violation of `kind` at `path`, with the echo the collecting walk pairs it with.
    fn refused(path: &str, kind: ViolationKind, value: Option<&str>) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: value.map(str::to_string),
                sensitive: false,
            },
            match value {
                Some(value) => SubmittedEcho::Rendered(value.to_string()),
                None => SubmittedEcho::Absent,
            },
        )
    }

    /// RULE: the `format` attribute a member owes follows the TYPE this model declares it
    /// with, by the path the validating walk names it at — and a member whose type carries
    /// none owes none.
    #[test]
    fn the_format_attribute_follows_the_members_declared_type() {
        // (case, the member's validation path, the attribute it owes)
        let rows: [(&str, &str, Option<&str>); 5] = [
            ("the paging size of every list operation", "maxResults", Some(INT32)),
            ("a string member", "labelTemplate", None),
            ("the identifier members", "identifier", None),
            ("a map member", "tags", None),
            ("a member no input shape declares", "pageSize", None),
        ];
        for (case, path, expected) in rows {
            let found = unchecked_format(path);
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: a numeric member's refusal holds both findings in the one bracketed list, the
    /// `format` finding after the finding about the value.
    #[test]
    fn a_numeric_member_is_reported_as_its_two_findings() {
        let stated = body_findings(&[refused(
            "maxResults",
            ViolationKind::MaxValue("5".to_string()),
            Some("6"),
        )])
        .expect("the body layer states this refusal");
        assert_eq!(
            (stated.code.as_str(), stated.message.as_str()),
            (
                BAD_REQUEST_EXCEPTION,
                "Invalid request body: [numeric instance is greater than the required maximum \
                 (maximum: 5, found: 6), format attribute \"int32\" not supported]"
            ),
            "expected the schema layer's two findings, got {stated:?}"
        );
    }

    /// RULE: the entry-count ceiling of a map is answered with the service's own sentence
    /// about the tag set a resource may hold, rather than as a finding of the body's schema.
    #[test]
    fn a_map_past_its_entry_ceiling_is_answered_by_the_tag_set_rule() {
        let stated = body_findings(&[refused(
            "tags",
            ViolationKind::MaxLength(50),
            Some("51 entries"),
        )])
        .expect("the body layer answers this refusal");
        assert_eq!(
            (stated.code.as_str(), stated.message.as_str()),
            (
                BAD_REQUEST_EXCEPTION,
                "The resultant tag set must not have more than 50 user tags."
            ),
            "expected the service's tag-set ceiling sentence, got {stated:?}"
        );
    }

    /// RULE: a refusal this layer has no finding for is not reported half in its voice —
    /// neither an empty violation set nor a violation whose value the walk withheld.
    #[test]
    fn what_this_layer_has_no_finding_for_is_left_to_the_layers_behind_it() {
        let withheld = (
            Violation {
                path: "labelTemplate".to_string(),
                kind: ViolationKind::MaxLength(64),
                value: None,
                sensitive: true,
            },
            SubmittedEcho::Unrendered,
        );
        // (case, the violations of one request)
        let rows: [(&str, Vec<(Violation, SubmittedEcho)>); 2] = [
            ("a request that broke no rule", Vec::new()),
            ("a violation whose value is withheld", vec![withheld]),
        ];
        for (case, refusal) in rows {
            let stated = body_findings(&refusal);
            assert!(
                stated.is_none(),
                "case {case:?}: expected no wording, got {stated:?}"
            );
        }
    }
}
