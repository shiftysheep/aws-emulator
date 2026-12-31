// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request the framework refused before any handler ran: WHERE a
//! constraint broken by a collection's ELEMENTS is reported, and WHICH value such a clause
//! quotes.
//!
//! Nothing of the SENTENCE is this module's. The counted envelope, every requirement's
//! wording, the member paths and the grouping come from the shared home for boundary-refusal
//! wording (`::service_common::validation_message`) and from the framework behind it, so this
//! service cannot word a constraint differently from the services that state the same
//! sentence. Two things are decided here, and each is a property of the MODEL rather than of
//! one request:
//!
//! * a constraint broken by one scalar ELEMENT of a collection is stated at that COLLECTION
//!   member — the path carrying no position and no `member` step, and the requirement being
//!   every constraint the element shape declares, nested — so one offending element and three
//!   are one validation error about one member. The set is read off the operation input
//!   schemas handed over ([`DECLARING_SHAPES`]), because a refusal carries only the
//!   constraints that FAILED;
//! * a clause about a COLLECTION quotes the collection the REQUEST carried, rendered as a
//!   list renders. That half cannot be recovered from the violations alone, which is all
//!   [`::smithy_server_runtime::Service::override_refusal`] is handed — the framework's walk
//!   stores its own size summary of a collection (`<n> items`) in place of a value — so it is
//!   restored where the request still is, around the operation, by the shared wrapper that
//!   owns that rule and every bound on what one clause may quote
//!   ([`super::submitted_values`]).
//!
//! A `@pattern` requirement names the expression this service PUBLISHES, which is the model's
//! expression without the pair of whole-value anchors it is written with
//! (`::service_common::validation::unanchored`, the tree's one home for that rendering) — the
//! same rendering this service's own refusal seam states
//! ([`::smithy_server_runtime::Service::override_refusal`]), so a refusal this module words
//! and one that seam words cannot quote one expression two ways.

use ::aws_smithy_schema::Schema;
use ::service_common::validation::unanchored;
use ::smithy_server_runtime::{Refusal, Refused};

/// Every shape of this service whose own members a refused COLLECTION is looked up in: its
/// operation inputs.
///
/// A member schema carries its own target shape's TYPE and not the members of the shape it
/// targets, so a collection is found under the shape that DECLARES it. No structure this
/// model nests inside an operation input declares a collection member of its own
/// (`smithy_query(query="shape", shape="Hooks,MicrovmHooks,MicrovmImageHooks,Resources,\
/// CpuConfiguration,Logging,IdlePolicy")`), so the operation inputs are the whole set.
const DECLARING_SHAPES: &[&Schema] = &[
    crate::ops::types::CREATE_MICROVM_AUTH_TOKEN_INPUT_SCHEMA,
    crate::ops::types::CREATE_MICROVM_IMAGE_INPUT_SCHEMA,
    crate::ops::types::CREATE_MICROVM_SHELL_AUTH_TOKEN_INPUT_SCHEMA,
    crate::ops::types::DELETE_MICROVM_IMAGE_INPUT_SCHEMA,
    crate::ops::types::DELETE_MICROVM_IMAGE_VERSION_INPUT_SCHEMA,
    crate::ops::types::GET_MICROVM_INPUT_SCHEMA,
    crate::ops::types::GET_MICROVM_IMAGE_INPUT_SCHEMA,
    crate::ops::types::GET_MICROVM_IMAGE_BUILD_INPUT_SCHEMA,
    crate::ops::types::GET_MICROVM_IMAGE_VERSION_INPUT_SCHEMA,
    crate::ops::types::LIST_MANAGED_MICROVM_IMAGE_VERSIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_MANAGED_MICROVM_IMAGES_INPUT_SCHEMA,
    crate::ops::types::LIST_MICROVM_IMAGE_BUILDS_INPUT_SCHEMA,
    crate::ops::types::LIST_MICROVM_IMAGE_VERSIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_MICROVM_IMAGES_INPUT_SCHEMA,
    crate::ops::types::LIST_MICROVMS_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_INPUT_SCHEMA,
    crate::ops::types::RESUME_MICROVM_INPUT_SCHEMA,
    crate::ops::types::RUN_MICROVM_INPUT_SCHEMA,
    crate::ops::types::SUSPEND_MICROVM_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::TERMINATE_MICROVM_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_MICROVM_IMAGE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_MICROVM_IMAGE_VERSION_INPUT_SCHEMA,
];

/// `refusal` as this service states it, asking `quoted_collection` for the collection a
/// clause about a collection member quotes — or `None` for anything that is not a constraint
/// refusal (an unauthenticated caller keeps the framework's own code and wording) and for one
/// with no clause to state.
pub(super) fn as_stated(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    ::service_common::validation_message::aws_validation_refusal_over_elements_quoting(
        refusal,
        DECLARING_SHAPES,
        unanchored,
        quoted_collection,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::{Violation, ViolationKind};

    /// The violation the framework's walk hands over for the value `value` at `path` that
    /// broke the `@pattern` `declared`.
    fn off_the_pattern(path: &str, declared: &str, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(declared.to_string()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// The `@pattern` every tag key of this model has to satisfy
    /// (`smithy_query(query="shape", shape="TagKey")`).
    const TAG_KEY_PATTERN: &str = "^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$";

    /// The requirement set AWS nests for a tag key, read off `TagKey`'s own `@length` bounds
    /// and `@pattern` (`smithy_query(query="shape", shape="TagKeyList,TagKey")`), with the
    /// expression written as this service publishes it.
    fn tag_key_set() -> String {
        format!(
            "Member must satisfy constraint: [Member must have length less than or equal to \
             128, Member must have length greater than or equal to 1, Member must satisfy \
             regular expression pattern: {}]",
            unanchored(TAG_KEY_PATTERN)
        )
    }

    /// RULE: a constraint broken by a scalar ELEMENT of a collection is stated once at that
    /// collection member, quoting the collection the request carried and nesting every
    /// requirement the element shape declares.
    ///
    /// The rows differ along what the rule generalises over: the element position the walk
    /// reported, how many elements of one collection offended, and the two members of this
    /// model whose list elements declare constraints of their own — the tag keys an untag
    /// carries and the egress connectors an image create carries.
    #[test]
    fn an_element_constraint_is_stated_at_its_own_collection() {
        let keys = tag_key_set();
        let connectors = "Member must satisfy constraint: [Member must have length less than or \
                          equal to 2048, Member must have length greater than or equal to 1]";
        // (case, the paths the walk reported, the collection, the member and set stated)
        let rows: &[(&str, &[&str], &str, &str, &str)] = &[
            (
                "one offending tag key",
                &["tagKeys.1.member"],
                "[team#owner]",
                "tagKeys",
                &keys,
            ),
            (
                "a later tag key of the list",
                &["tagKeys.2.member"],
                "[env, team#owner]",
                "tagKeys",
                &keys,
            ),
            (
                "two offending tag keys of one list",
                &["tagKeys.1.member", "tagKeys.2.member"],
                "[team#owner, cost#centre]",
                "tagKeys",
                &keys,
            ),
            (
                "an egress network connector",
                &["egressNetworkConnectors.1.member"],
                "[]",
                "egressNetworkConnectors",
                connectors,
            ),
        ];
        for (case, paths, collection, member, set) in rows {
            let violations = paths
                .iter()
                .map(|path| off_the_pattern(path, TAG_KEY_PATTERN, "team#owner"))
                .collect();
            let stated = as_stated(&Refusal::Invalid(violations), &|asked| {
                (asked == *member).then(|| (*collection).to_string())
            })
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            let expected = format!(
                "1 validation error detected: Value '{collection}' at '{member}' failed to \
                 satisfy constraint: {set}"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE, the other half: a clause about a member that is no collection element keeps its
    /// own path and its own requirement, with a `@pattern` named as this service publishes it
    /// — the model's expression without the anchors a whole-value pattern wraps it in.
    #[test]
    fn a_scalar_members_clause_keeps_its_own_path_and_requirement() {
        let stated = as_stated(
            &Refusal::Invalid(vec![off_the_pattern(
                "name",
                r"^[a-zA-Z0-9-_]+$",
                "not a name!",
            )]),
            &|_| None,
        )
        .expect("a constraint refusal must be stated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value 'not a name!' at 'name' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+",
            "expected the ungrouped clause, got {:?}",
            stated.message
        );
        assert!(
            as_stated(&Refusal::Unauthenticated, &|_| None).is_none(),
            "an unauthenticated caller keeps the framework's own refusal"
        );
    }
}
