// SPDX-License-Identifier: CC0-1.0

//! What the TAGS a request carries have to satisfy, and how the layer that weighs them
//! states a refusal.
//!
//! # The rule
//!
//! The three `/tags/{resourceArn}` operations are not served by this service's own
//! application layer but by the resource-tagging layer AWS fronts every service's tag API
//! with ([`super::untyped_errors`]), and that layer weighs its OWN parameters rather than
//! the members the serving model binds on the wire:
//!
//! * the tags a call ADDS are its [`ADDED_TAGS_MEMBER`] parameter and the tag keys a call
//!   REMOVES its [`REMOVED_TAG_KEYS_MEMBER`] one, so a refusal of either is reported at that
//!   name and not at the `tags` / `tagKeys` member this model declares
//!   (`smithy_query(query="operation",operation="TagResource,UntagResource",model_path="services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json")`);
//! * the whole COLLECTION the parameter held is quoted as the clause's value — a map as
//!   `{<key>=<value>, …}`, a list as `[<element>, …]` — where the framework's own walk
//!   reports one entry's value, or a summary of a collection's size, neither of which the
//!   caller sent;
//! * a constraint one of the tag map's VALUES broke is stated once at the map parameter,
//!   nesting EVERY bound that layer holds a tag value to ([`TAG_VALUE_LENGTH`]) rather than
//!   the one bound that failed;
//! * and the refusal names that layer's request-validation type rather than one of this
//!   service's modelled errors ([`FRONT_END_VALIDATION_SHAPE`]).
//!
//! The bound is that layer's too: it holds a tag value to AWS's own tag value — at most 256
//! characters, with no minimum — which is WIDER than the `TagValue` minimum this model
//! publishes (`smithy_query(query="shape",shape="TagValue")`: `@length` 1..256). So a value
//! past the maximum is this layer's refusal, while a value merely under the published
//! minimum satisfies it and is left to the layers that answer for the body.
//!
//! Every sentence, every bound rendering and the envelope around them are the shared ones
//! (`::service_common::validation_message`), so this endpoint's clause cannot drift from
//! another's.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::submitted_collections::submitted_map_entries;
use ::service_common::validation::{rendered_map_in_key_order, SubmittedEcho};
use ::service_common::validation_message::{
    collection_clause, envelope_over, map_value_set_requirement, quoting_the_submitted_collection,
    requirement,
};
use ::smithy_server_runtime::Refused;

/// The type the fronting request-validation layer names a refused parameter with: the
/// bad-request class of the SHARED resource-tagging layer
/// ([`::service_common::front_door::BAD_REQUEST_EXCEPTION`]), which no model of this
/// endpoint declares and which this service already answers that layer's other bad-request
/// class with ([`super::untyped_errors`]).
///
/// Recorded behaviour: the refusals below arrive naming that layer's own class rather than
/// the modelled `InvalidParameterException` a handler or this service's refusal seam raises,
/// because the tags were weighed at that layer and not behind it.
pub const FRONT_END_VALIDATION_SHAPE: &str = ::service_common::front_door::BAD_REQUEST_EXCEPTION;

/// The member this model binds a tag map to on the wire, which is the first segment of the
/// path the framework's walk reports an offending entry at (`<map member>.<key>`).
const TAGS_MEMBER: &str = "tags";

/// The parameter the tagging layer names the tags a request ADDS — a member no model of this
/// endpoint declares, which is why it is stated here rather than read off an input shape: a
/// member path is the name that layer REPORTS a value under, and a model states its member
/// names for the wire.
pub const ADDED_TAGS_MEMBER: &str = "addedTags";

/// The member this model binds the keys an untag removes to (`@httpQuery tagKeys`).
const TAG_KEYS_MEMBER: &str = "tagKeys";

/// The parameter the tagging layer names those keys, for the reason [`ADDED_TAGS_MEMBER`] is
/// stated here.
pub const REMOVED_TAG_KEYS_MEMBER: &str = "removedTagKeys";

/// The bounds that layer holds ONE tag value to, in characters: AWS's tag value is at most
/// 256 characters and carries no minimum of its own, so the minimum stated is the smallest
/// length a `@length` bound can express.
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

/// The refusal the tagging layer states for the tag MAP `req` carries, or `None` when the
/// refusal is not that layer's — in which case the request is left to the layers behind the
/// door, which refuse it in this service's own modelled wording.
///
/// It is that layer's when the request breaks a modelled constraint at the tag map and
/// NOTHING else (a body that breaks a class from each side is left whole to one voice), and
/// when a value of the map it carried is outside the bounds that layer holds a tag value to.
/// A map every one of those values satisfies — one whose only fault is a value under the
/// MINIMUM this model publishes — is none of this layer's business.
///
/// The map is read back from the request because the clause quotes the whole collection,
/// which the violations alone cannot state: the walk reports one entry with the one bound it
/// broke.
pub fn added_tags_report(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    _input_schema: &'static Schema,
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
        code: FRONT_END_VALIDATION_SHAPE.to_string(),
        message: envelope_over(&[clause])?,
    })
}

/// The refusal the tagging layer states for the tag KEYS an untag names, or `None` when the
/// refusal is not one it states.
///
/// The keys travel OUTSIDE the body (`@httpQuery`), so this is the URI half of the same
/// rule the report above states for the body half: the clause is stated at the layer's own
/// parameter, quoting the whole list the request carried — which the framework's walk
/// replaces with a summary of the list's size, text no caller sent — and keeping the
/// framework's own requirement for the `@length` bound the list broke.
pub fn removed_tag_keys_wording(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let [(violation, echo)] = refused else {
        return None;
    };
    if violation.path != TAG_KEYS_MEMBER
        || !matches!(
            violation.kind,
            ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
        )
    {
        return None;
    }
    let quoted = quoting_the_submitted_collection(violation.clone(), echo.clone());
    // A list the collecting walk could not render leaves the clause to the layers behind
    // the door rather than stating the walk's own size summary under this layer's name:
    // the parameter and the value half are one claim about the request.
    if quoted.value == violation.value {
        return None;
    }
    let stated = Violation {
        path: REMOVED_TAG_KEYS_MEMBER.to_string(),
        ..quoted
    };
    Some(Refused {
        code: FRONT_END_VALIDATION_SHAPE.to_string(),
        message: envelope_over(&[stated.message()])?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// One violation of `kind` at `path`, holding `value`, paired with the echo the walk
    /// restores for it.
    fn refused_list(
        path: &str,
        kind: ViolationKind,
        summary: &str,
        rendered: Option<&str>,
    ) -> Vec<(Violation, SubmittedEcho)> {
        vec![(
            Violation {
                path: path.to_string(),
                kind,
                value: Some(summary.to_string()),
                sensitive: false,
            },
            match rendered {
                Some(rendered) => SubmittedEcho::Rendered(rendered.to_string()),
                None => SubmittedEcho::Unrendered,
            },
        )]
    }

    /// One row of the table below: the case, the violations one request raised, and the
    /// message this layer states for them.
    type Row = (
        &'static str,
        Vec<(Violation, SubmittedEcho)>,
        Option<String>,
    );

    /// RULE: a refused tag-key list is stated at the layer's own parameter, quoting the
    /// whole list the request carried.
    ///
    /// The rows differ along what the rule generalises over: which `@length` bound the list
    /// broke, how many keys it carried, and the class and member of a refusal this layer
    /// does not state.
    #[test]
    fn a_refused_key_list_is_stated_at_the_layers_parameter() {
        // (case, the violations, the message the layer states)
        let rows: Vec<Row> = vec![
            (
                "a list past the declared maximum",
                refused_list(
                    "tagKeys",
                    ViolationKind::MaxLength(200),
                    "201 items",
                    Some("[north, south]"),
                ),
                Some(
                    "1 validation error detected: Value '[north, south]' at 'removedTagKeys' \
                     failed to satisfy constraint: Member must have length less than or equal \
                     to 200"
                        .to_string(),
                ),
            ),
            (
                "a list under a declared minimum",
                refused_list(
                    "tagKeys",
                    ViolationKind::MinLength(1),
                    "0 items",
                    Some("[]"),
                ),
                Some(
                    "1 validation error detected: Value '[]' at 'removedTagKeys' failed to \
                     satisfy constraint: Member must have length greater than or equal to 1"
                        .to_string(),
                ),
            ),
            (
                "a list the walk could not render",
                refused_list("tagKeys", ViolationKind::MaxLength(200), "201 items", None),
                None,
            ),
            (
                "another member's length bound",
                refused_list(
                    "nextToken",
                    ViolationKind::MaxLength(200),
                    "201 items",
                    Some("[north]"),
                ),
                None,
            ),
            (
                "another class on the same member",
                refused_list(
                    "tagKeys",
                    ViolationKind::MissingRequiredMember,
                    "201 items",
                    Some("[north]"),
                ),
                None,
            ),
            ("no violation at all", Vec::new(), None),
        ];

        for (case, violations, expected) in rows {
            let stated = removed_tag_keys_wording(&violations);
            let message = stated.as_ref().map(|refused| refused.message.clone());
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            if let Some(refused) = stated {
                assert_eq!(
                    refused.code, FRONT_END_VALIDATION_SHAPE,
                    "case {case:?}: the refusal must name the fronting layer's type, got {:?}",
                    refused.code
                );
            }
        }
    }
}
