// SPDX-License-Identifier: CC0-1.0

//! What the TAGS a request carries have to satisfy, and how this endpoint states a refusal
//! of one whose VALUE is past the bound the resource-tagging layer holds it to.
//!
//! A tag map is judged by that layer rather than by the body validator ahead of the
//! handlers, and that layer reports it its own way:
//!
//! * the clause is stated at the COLLECTION member, quoting the whole map the request
//!   carried and nesting EVERY bound the value shape has — not at the entry that broke a
//!   bound with the one bound it broke, which is where the framework's walk reports it;
//! * the member it names is that layer's own name for the tags a request ADDS
//!   ([`ADDED_TAGS_MEMBER`]) rather than the `tags` member this model binds the map to on
//!   the wire;
//! * it carries the error code the layer AHEAD of the handlers refuses a body with
//!   ([`BAD_REQUEST_EXCEPTION`], a shape no model of this endpoint declares): the tags were
//!   weighed where the body was, so the refusal is that layer's class with the tagging
//!   layer's REPORT as its sentence — not one of the operation's modelled errors.
//!
//! The bound is that layer's too: it holds a tag value to AWS's tag value — at most
//! [`TAG_VALUE_LENGTH`] characters, with no minimum of its own — which is WIDER than the
//! `TagValue` minimum this model publishes
//! (`smithy_query(query="shape",shape="TagValue")`: `@length` 1..256). So a value past the
//! maximum is this layer's refusal, while a value merely under the published minimum
//! satisfies it and is left to the layers that already answer for the body
//! ([`super::body_door`]), each in their own words.
//!
//! Every sentence is the shared one each service of this emulator states
//! (`::service_common::validation_message`, `::service_common::validation`), so this
//! endpoint's clause cannot drift from another's, and the map is quoted in KEY order —
//! the one order derivable from the entries themselves — under the shared ceiling on how
//! much of one value a clause may quote.
//!
//! The Amazon Q in Connect view of this SAME endpoint — the view the shared `wisdom` key is
//! served from (`services/service-com-amazonaws-qconnect-wisdomservice/src/service/tag_entry_bounds.rs`)
//! — states this refusal from its own copy of this module: the two are one endpoint, so a
//! client must not get a different code or sentence for the same tags depending on which key
//! it addressed. Change one and change the other.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::front_door::BAD_REQUEST_EXCEPTION;
use ::service_common::submitted_collections::submitted_map_entries;
use ::service_common::validation::{rendered_map_in_key_order, SubmittedEcho};
use ::service_common::validation_message::{
    collection_clause, envelope_over, map_value_set_requirement, requirement,
};
use ::smithy_server_runtime::Refused;

/// The member the resource-tagging layer names the tags a request ADDS at — a member no
/// model of this endpoint declares, which is why it is stated here rather than read off an
/// input shape: a member path is the name that layer REPORTS a value under, and a model
/// states its member names for the wire.
const ADDED_TAGS_MEMBER: &str = "addedTags";

/// The member every operation of this endpoint binds its tag map to on the wire, which is
/// the first segment of the path the framework's walk reports an offending entry at
/// (`<map member>.<key>`).
const TAGS_MEMBER: &str = "tags";

/// The bounds that layer holds ONE tag value to, in characters: AWS's tag value is at most
/// 256 characters and carries no minimum of its own, so the minimum stated is the smallest
/// length a bound can express.
const TAG_VALUE_LENGTH: (i64, i64) = (0, 256);

/// Both bounds of `length` as a nested clause states them — the maximum first, each in the
/// framework's own words for that class — so a requirement nested in a grouped clause reads
/// exactly like one a reported member gets.
fn both_bounds(length: (i64, i64)) -> Vec<String> {
    vec![
        requirement(ViolationKind::MaxLength(length.1)),
        requirement(ViolationKind::MinLength(length.0)),
    ]
}

/// Whether `value` is outside `length`, counted in characters as a `@length` counts a
/// string.
fn outside(value: &str, length: (i64, i64)) -> bool {
    let counted = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    counted < length.0 || counted > length.1
}

/// The refusal the resource-tagging layer states for the tags `req` carries, or `None` when
/// this refusal is not that layer's — in which case the request is left to the layers that
/// answer for the body.
///
/// It is that layer's when the request breaks a modelled constraint at the tag map and
/// NOTHING else (a body that breaks a class from each side is left whole to one voice), and
/// when a value of the map it carried is past the maximum that layer holds a tag value to.
/// A map every one of those values satisfies — one whose only fault is a value under the
/// MINIMUM this model publishes, say — is none of this layer's business.
///
/// The map is read back from the request because the clause quotes the whole collection,
/// which the violations alone cannot state: the walk reports one entry with the one bound it
/// broke.
pub fn tag_value_report(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
) -> Option<Refused> {
    let only_the_tag_map = !refused.is_empty()
        && refused.iter().all(|(violation, _)| {
            violation
                .path
                .split_once('.')
                .is_some_and(|(member, _)| member == TAGS_MEMBER)
        });
    if !only_the_tag_map {
        return None;
    }
    let entries = submitted_map_entries(req.body().bytes().unwrap_or_default(), TAGS_MEMBER)?;
    if !entries
        .iter()
        .any(|(_, value)| outside(value, TAG_VALUE_LENGTH))
    {
        return None;
    }
    let quoted: Vec<(&str, String)> = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let clause = collection_clause(
        ADDED_TAGS_MEMBER,
        rendered_map_in_key_order(&quoted).as_deref(),
        &map_value_set_requirement(&both_bounds(TAG_VALUE_LENGTH)),
    );
    Some(Refused {
        code: BAD_REQUEST_EXCEPTION.to_string(),
        message: envelope_over(&[clause])?,
    })
}

#[cfg(test)]
mod tests {
    use super::{both_bounds, outside, TAG_VALUE_LENGTH};

    /// RULE: the bounds a nested tag-value clause states are the tagging layer's own — the
    /// maximum first, then a minimum of zero — whatever the model publishes for `TagValue`.
    #[test]
    fn the_nested_set_states_the_maximum_then_a_zero_minimum() {
        assert_eq!(
            both_bounds(TAG_VALUE_LENGTH),
            vec![
                "Member must have length less than or equal to 256".to_string(),
                "Member must have length greater than or equal to 0".to_string(),
            ],
            "the nested set must read as the framework words those two classes"
        );
    }

    /// RULE: a tag value is weighed in CHARACTERS against that layer's bounds, so a value at
    /// the maximum and the empty value are both inside it and one character past it is not.
    #[test]
    fn a_tag_value_is_weighed_in_characters() {
        // (case, the value, whether it is outside the layer's bounds)
        let rows: Vec<(&str, String, bool)> = vec![
            ("the empty value", String::new(), false),
            ("one character", "v".to_string(), false),
            ("at the maximum", "v".repeat(256), false),
            ("one past the maximum", "v".repeat(257), true),
            // Characters, not bytes: 256 three-byte characters are 768 bytes and still
            // inside the bound, while 257 of them are outside it.
            ("256 multi-byte characters", "ключ".repeat(64), false),
            ("257 multi-byte characters", "я".repeat(257), true),
        ];
        for (case, value, expected) in rows {
            let got = outside(&value, TAG_VALUE_LENGTH);
            assert_eq!(
                got, expected,
                "case {case:?}: expected outside={expected}, got {got} for {} characters",
                value.chars().count()
            );
        }
    }
}
