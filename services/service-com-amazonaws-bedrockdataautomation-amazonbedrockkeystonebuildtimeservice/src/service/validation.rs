// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the framework's boundary refusal of a request — the
//! `Service::override_refusal` decision, kept here rather than inline so the rule is stated
//! once for every operation.
//!
//! The words are NOT written here: `service_common::validation_message` is the
//! cross-service home for the envelope, the clauses, the member paths and the requirement
//! sentences. This module makes only the choices that belong to a service.
//!
//! THE RULE this service states: a clause names the member path and the requirement, and
//! states NO VALUE at all — neither the bytes a present member submitted nor the literal
//! `null` the framework writes for an absent one. The requirement already says what the
//! member admits, so the one value that missed it adds nothing, and a message built that way
//! is bounded by the model instead of by the request. A `@pattern` is quoted as this service
//! advertises the expression, WITHOUT the `^`/`$` a whole-value pattern wraps it in.
//!
//! Two more choices follow from that one rule:
//!
//! * a constraint broken by one ELEMENT of a collection is stated at the COLLECTION member,
//!   with the element shape's whole constraint set nested inside it
//!   ([`super::element_constraints`]) — so one offending element and two are the same one
//!   validation error about one member;
//! * a member that broke SEVERAL of its constraints states the EXPRESSION it had to match
//!   first and every bound on it after
//!   ([`validation_message::in_pattern_first_order`]): the expression is the shape of the
//!   value and a bound is a measure of it.
//!
//! An enumerated type's value set is stated in the order the SET's own hash table is walked
//! ([`validation_message::in_hashed_enum_order`]) rather than in the order the model declares
//! the type: the refusals of this service enumerate a two-value set in that order whichever
//! way round the model lists it. The order is computed from the declared values alone, so it
//! belongs to the enumerated TYPE and holds for every member carrying one.
//!
//! The member path a clause names is the model's own traversal to the offending member, so
//! every segment of it is a member the request's shape has: `service_common::member_path`
//! states that rule for every service, and it is what restores the union variants the read
//! of an absent member does not name. [`member_path`] is this service's own model read
//! against it.
//!
//! The code stays the modelled `ValidationException` (HTTP 400) — what the framework
//! already answered — so nothing a client branches on changes, only the words.
//!
//! Nothing here is keyed to an operation, a member or a submitted value, so the rule holds
//! for every constrained member of every operation of this service, at whatever depth and
//! through whatever binding carried the value.

/// How a member path is spelled: the model's traversal to the offending member.
mod member_path;

use std::sync::LazyLock;

use service_common::validation_message;
use smithy_server_runtime::{Refusal, Refused, Violation};

/// This service's Smithy model: the shape graph a refusal's member paths are read against
/// ([`member_path`]), and the one the constraint set a collection's elements are held to is
/// read off ([`super::element_constraints`]).
///
/// Embedded from the copy this crate's build script writes out of that file: the model's
/// WIRE FACTS, without the entries nothing here reads, carried as one DEFLATE stream and
/// inflated on the first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice.json.deflate"
    )));

/// The shape graph of [`MODEL_JSON`], which every member path a refusal names is read
/// against ([`member_path`]), so a path states the traversal the model declares rather than
/// the one the read of an absent member could name — and which the constraints an element
/// shape declares are read off ([`super::element_constraints`]).
pub(super) static MODELLED_PATHS: LazyLock<member_path::ModelledPaths> =
    LazyLock::new(|| member_path::ModelledPaths::from_model(MODEL_JSON.as_str()));

/// How this service states `refusal`, or `None` to keep the framework's own wording for
/// anything that is not a constraint refusal (an unauthenticated caller keeps the
/// framework's own code, status and words).
pub fn refused(refusal: &Refusal) -> Option<Refused> {
    validation_message::aws_validation_refusal_over_elements_quoting_withholding_violations_stating_clauses(
        &as_this_service_states(refusal),
        // The element sets this service states are read off its MODEL rather than off the
        // operation input schemas the shared home reads: those answer for a collection bound
        // as a top-level member of an input and not for one nested inside structures, which
        // is where most of this model's constrained collections sit.
        &[],
        service_common::validation::unanchored,
        // A clause states no value at all, a collection's rendering included.
        |_collection| None,
        |_violation| true,
        super::element_constraints::element_set_clause,
    )
}

/// `refusal` as this service STATES it: every member path read back against the model
/// ([`member_path`]), every enumerated value set in the order this service lists one
/// ([`validation_message::in_hashed_enum_order`]), and the violations in the order the
/// clauses are stated ([`validation_message::in_pattern_first_order`]). Nothing else about
/// it changes — the violation's class and its value are the framework's.
fn as_this_service_states(refusal: &Refusal) -> Refusal {
    let Refusal::Invalid(violations) = refusal else {
        return refusal.clone();
    };
    let at_modelled_paths: Vec<Violation> = violations
        .iter()
        .map(|violation| Violation {
            path: MODELLED_PATHS.modelled(&violation.path),
            ..validation_message::in_hashed_enum_order(violation)
        })
        .collect();
    Refusal::Invalid(
        validation_message::in_pattern_first_order(&at_modelled_paths)
            .into_iter()
            .cloned()
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// One violation of `kind` at `path`, holding `value` — a framework refusal as the
    /// validating walk reports it.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    #[test]
    fn a_pattern_clause_states_the_expression_and_no_value() {
        let refusal = Refusal::Invalid(vec![violation(
            "libraryArn",
            ViolationKind::Pattern("^arn:aws:bedrock:[a-z0-9-]*$".to_string()),
            Some("arn:aws:bedrock:us-west-2:000000000000:blueprint/x"),
        )]);
        let stated = refused(&refusal).expect("a constraint refusal is restated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'libraryArn' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: arn:aws:bedrock:[a-z0-9-]*",
            "expected the pattern clause to state no value, got {:?}",
            stated.message
        );
    }

    #[test]
    fn an_enum_clause_states_the_value_set_and_no_value() {
        let refusal = Refusal::Invalid(vec![violation(
            "entityType",
            ViolationKind::EnumValue(vec!["VOCABULARY".to_string()]),
            Some("NOPE"),
        )]);
        let stated = refused(&refusal).expect("a constraint refusal is restated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'entityType' failed to satisfy constraint: \
             Member must satisfy enum value set: [VOCABULARY]",
            "expected the enum clause to state no value, got {:?}",
            stated.message
        );
    }

    /// RULE: a clause whose requirement is a BOUND states no value either — the member path
    /// and the requirement are the whole clause, whatever class it is about.
    #[test]
    fn a_bound_clause_states_no_value_either() {
        let refusal = Refusal::Invalid(vec![violation(
            "clientToken",
            ViolationKind::MinLength(33),
            Some("abc"),
        )]);
        let stated = refused(&refusal).expect("a constraint refusal is restated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'clientToken' failed to satisfy \
             constraint: Member must have length greater than or equal to 33",
            "expected a bound clause to state no value, got {:?}",
            stated.message
        );
    }

    #[test]
    fn a_sensitive_member_states_no_value_for_a_bound_either() {
        let refusal = Refusal::Invalid(vec![violation(
            "blueprintName",
            ViolationKind::MaxLength(128),
            Some("a-name-the-caller-sent"),
        )]);
        let stated = refused(&refusal).expect("a constraint refusal is restated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'blueprintName' failed to satisfy \
             constraint: Member must have length less than or equal to 128",
            "expected a withheld member to state no value, got {:?}",
            stated.message
        );
    }

    /// RULE: an enumerated type's value set is stated in the order this service lists one —
    /// the order the set's own hash table is walked — whichever order the walk handed the
    /// values over in.
    #[test]
    fn an_enum_value_set_is_stated_in_the_order_this_service_lists_one() {
        // (case, the values as the walk handed them over)
        let rows: [(&str, [&str; 2]); 2] = [
            ("declared owner-first", ["SERVICE", "ACCOUNT"]),
            ("declared the other way round", ["ACCOUNT", "SERVICE"]),
        ];
        for (case, declared) in rows {
            let refusal = Refusal::Invalid(vec![violation(
                "resourceOwner",
                ViolationKind::EnumValue(declared.iter().map(|v| (*v).to_string()).collect()),
                Some("NEITHER"),
            )]);
            let stated = refused(&refusal).expect("a constraint refusal is restated");
            assert_eq!(
                stated.message,
                "1 validation error detected: Value at 'resourceOwner' failed to satisfy \
                 constraint: Member must satisfy enum value set: [ACCOUNT, SERVICE]",
                "case {case:?}: expected the set in this service's own order, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a member that broke several of its constraints states the EXPRESSION it had to
    /// match first and the bounds on it after, whichever order the walk reported them in.
    #[test]
    fn the_expression_is_stated_before_the_bounds_of_one_member() {
        let expression = "^arn:aws:bedrock:[a-z0-9-]*:[0-9]{12}:blueprint/[a-zA-Z0-9-]{12,36}$";
        // (case, the violations as the walk reported them)
        let rows: [(&str, Vec<Violation>); 2] = [
            (
                "the bound reported first",
                vec![
                    violation("resourceARN", ViolationKind::MinLength(20), Some("short")),
                    violation(
                        "resourceARN",
                        ViolationKind::Pattern(expression.to_string()),
                        Some("short"),
                    ),
                ],
            ),
            (
                "the expression reported first",
                vec![
                    violation(
                        "resourceARN",
                        ViolationKind::Pattern(expression.to_string()),
                        Some("short"),
                    ),
                    violation("resourceARN", ViolationKind::MinLength(20), Some("short")),
                ],
            ),
        ];
        let expected = format!(
            "2 validation errors detected: Value at 'resourceARN' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: {}; Value at \
             'resourceARN' failed to satisfy constraint: Member must have length greater \
             than or equal to 20",
            service_common::validation::unanchored(expression)
        );
        for (case, reported) in rows {
            let stated =
                refused(&Refusal::Invalid(reported)).expect("a constraint refusal is restated");
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a clause about a member the request did not carry states NO value — the
    /// framework's `null` half is dropped — and names the member at the traversal the model
    /// declares, whatever depth and whatever union variants that traversal crosses.
    #[test]
    fn an_absent_member_states_no_value_at_the_modelled_path() {
        // (case, the path the read reports, the path the clause states)
        let rows: [(&str, &str, &str); 4] = [
            (
                "a top-level member",
                "outputConfiguration",
                "outputConfiguration",
            ),
            (
                "a member of a nested structure",
                "outputConfiguration.s3Uri",
                "outputConfiguration.s3Uri",
            ),
            (
                "a member under a union, a list and a second union",
                "inputConfiguration.inlinePayload.1.member.phrases",
                "inputConfiguration.inlinePayload.upsertEntitiesInfo.1.member.vocabulary.phrases",
            ),
            (
                "a member of the union's other variant",
                "inputConfiguration.inlinePayload.entityIds",
                "inputConfiguration.inlinePayload.deleteEntitiesInfo.entityIds",
            ),
        ];
        for (case, reported, stated_at) in rows {
            let refusal = Refusal::Invalid(vec![violation(
                reported,
                ViolationKind::MissingRequiredMember,
                None,
            )]);
            let stated = refused(&refusal).expect("a constraint refusal is restated");
            let expected = format!(
                "1 validation error detected: Value at '{stated_at}' failed to satisfy \
                 constraint: Member must not be null"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }
}
