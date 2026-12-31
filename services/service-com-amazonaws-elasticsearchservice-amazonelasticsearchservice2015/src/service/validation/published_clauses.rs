// SPDX-License-Identifier: CC0-1.0

//! The two parts of a constraint clause this API PUBLISHES rather than derives from its
//! model: which members state no value once the value is past their length ceiling, and the
//! requirement set stated at a collection member whose own schema the input shapes do not
//! name.
//!
//! Both are reference data about a SHAPE, in the sense [`crate::state::PUBLISHED_AS_DECLARED`]
//! is: the model states the constraint, never the sentence a violation of it is answered
//! with, so which of two published forms a shape takes is read off what the API answers for
//! it and cannot be recovered from the model. Everything around them — the envelope, the
//! member paths, the clause and every requirement sentence — stays the framework's and the
//! fleet's ([`::service_common::validation_message`]), so a clause this module decides a part
//! of cannot drift from one another service states for the same constraint.

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::service_common::validation::list_of_element;
use ::service_common::validation_message::{
    element_constraint_set, element_set_requirement, requirement,
};

/// The segment the validating walk carries for the step from a collection into one of its
/// elements, behind that element's 1-based position
/// (`::aws_smithy_schema_server::constraints::path::element`).
const COLLECTION_STEP: &str = "member";

/// The members whose clause about a value LONGER than the member admits states NO value at
/// all, each spelled the way the validating walk spells a path SEGMENT.
///
/// What is published here belongs to the SHAPE a member targets — the DOMAIN NAME, whose
/// over-long value the API answers with the bound alone — so the rows name the members that
/// target it and every clause about one is stated alike, wherever the request carried it: a
/// URI label, a body member, a member of a structure the body nests, or an element of a list
/// of them.
///
/// WHY A TABLE and not a rule over the class: this API quotes the rejected value for the same
/// class on other shapes of this surface (a cross-cluster connection ALIAS past its own
/// maximum is quoted back), so being past a ceiling does not decide it on its own, and
/// nothing in the model distinguishes the two. Nor is it about the VALUE: a domain name
/// BELOW the floor, or outside the expression, is quoted back whatever its length — only the
/// clause about the ceiling states none.
const WITHHELD_PAST_THE_CEILING: &[&str] = &["domainName", "domainNames"];

/// Whether the clause `violation` earns states the member and its requirement ALONE, because
/// the value is past the ceiling of a member [`WITHHELD_PAST_THE_CEILING`] names.
///
/// Asked about the violation the walk reported, so the member it names is the one the clause
/// is stated at: a constraint one of a collection's ELEMENTS broke is reported at the
/// element and stated at the collection ([`stated_member`]), and the published form belongs
/// to the element shape either way.
pub(super) fn withholds_the_value_past_the_ceiling(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxLength(_))
        && stated_member(&violation.path)
            .is_some_and(|member| WITHHELD_PAST_THE_CEILING.contains(&member))
}

/// The member a clause about `path` NAMES: the last segment of the path the clause is stated
/// at, which for a violation on a collection's element is the collection member's own.
fn stated_member(path: &str) -> Option<&str> {
    list_of_element(path).unwrap_or(path).rsplit('.').next()
}

/// The requirement set a clause states at the collection member `collection`, and `None` for
/// a collection the refusal seam's own reading of the input shapes already answers.
///
/// A collection member the model nests INSIDE a structure is named by the input shapes only
/// under that structure's member, so the set cannot be looked up by the member path the
/// clause is stated at ([`::service_common::validation_message::element_constraint_set`] reads
/// the TOP-LEVEL members of the shapes it is handed). [`nested_schemas`] says where each such
/// structure sits, and the set is read off that structure's own schema — the model's, as
/// every other set is — with the two parts the API publishes for an element shape this model
/// declares none for spliced in ([`published_requirements`]).
pub(super) fn stated_element_set(collection: &str) -> Option<String> {
    let member = without_positions(collection);
    let (enclosing, name) = member.rsplit_once('.')?;
    let schema = nested_schemas()
        .into_iter()
        .find(|(at, _)| *at == enclosing)
        .map(|(_, schema)| schema)?;
    let declared = element_constraint_set(&[schema], name)?;
    Some(element_set_requirement(&published_requirements(&declared)))
}

/// The structures this model carries BELOW an input member whose own members declare ELEMENT
/// constraints, each at the member path the validating walk reports those members under, with
/// the position of every collection step taken out ([`without_positions`]).
///
/// WHY A TABLE and not a walk: a member schema carries its member's NAME and TYPE rather than
/// the members of the shape it TARGETS, so a walk over the input schemas alone cannot reach
/// inside a structure member. The schemas themselves are the model's, as the input schemas
/// are, and what this adds is only WHERE each sits; one row covers every operation that
/// carries that structure at that path.
///
/// A structure absent from here is not a wrong clause, only a clause stating the constraints
/// that failed at the element's own path rather than the element shape's whole set at the
/// collection's.
fn nested_schemas() -> [(&'static str, &'static Schema); 1] {
    [(
        // One entry of a PACKAGE listing's filter list (`DescribePackagesFilter`, whose
        // `Value` is a list of the filter-value shape), carried at that member by
        // `DescribePackages`.
        "filters.member",
        crate::ops::types::DESCRIBE_PACKAGES_FILTER_SCHEMA,
    )]
}

/// The `@length` bounds this API publishes for an ELEMENT shape this model declares none for,
/// keyed by the expression that shape's `@pattern` declares, as `(minimum, maximum)`.
///
/// A collection member's clause states the element shape's WHOLE requirement set, so a bound
/// the model has not caught up with would otherwise be missing from it. Keyed by the
/// EXPRESSION for the reason [`crate::state::PUBLISHED_AS_DECLARED`] is: what is published
/// belongs to the SHAPE, so every collection whose elements target it — in any operation, at
/// any depth — states the one set.
///
/// A shape absent from here states the bounds the model declares for it, which is every other
/// element shape of this model.
const PUBLISHED_ELEMENT_LENGTHS: &[(&str, i64, i64)] = &[(
    crate::state::DESCRIBE_PACKAGES_FILTER_VALUE_PATTERN,
    3,
    28,
)];

/// The ELEMENT shapes whose published requirement set ends by stating that an element may not
/// be NULL, keyed by the expression that shape's `@pattern` declares.
///
/// WHY A TABLE and not a rule over the model: every list of this model is non-sparse alike,
/// while only part of this surface is published with that requirement, so which of the two a
/// shape states is not recoverable from the model and is reference data about the shape.
const PUBLISHED_NON_NULLABLE_ELEMENTS: &[&str] =
    &[crate::state::DESCRIBE_PACKAGES_FILTER_VALUE_PATTERN];

/// `declared` as the clause states it: the requirement sentences of the constraints the model
/// declares on the element shape, with the `@length` bounds the API publishes for a shape the
/// model bounds none of in front of them and the not-null requirement a shape that publishes
/// one at the end.
///
/// The ORDER is the one the shared reading already states a declared set in — the `@length`
/// maximum, then its minimum, then the numeric bounds, then the `@pattern`, then an
/// enumerated value set — so a published bound sits exactly where a declared one would, and
/// the not-null requirement follows the whole set.
///
/// Every sentence is the framework's own ([`requirement`]) and every `@pattern` is quoted the
/// way this API quotes one everywhere else ([`crate::state::quoted_pattern`]), so a
/// requirement nested into a collection clause reads exactly like one a reported member gets.
fn published_requirements(declared: &[ViolationKind]) -> Vec<String> {
    let expression = declared.iter().find_map(|kind| match kind {
        ViolationKind::Pattern(expression) => Some(expression.as_str()),
        _ => None,
    });
    let bounded = declared.iter().any(|kind| {
        matches!(
            kind,
            ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
        )
    });
    let mut kinds: Vec<ViolationKind> = Vec::new();
    if !bounded {
        if let Some((min, max)) = expression.and_then(published_element_length) {
            kinds.push(ViolationKind::MaxLength(max));
            kinds.push(ViolationKind::MinLength(min));
        }
    }
    kinds.extend(declared.iter().cloned());
    if expression.is_some_and(|expression| PUBLISHED_NON_NULLABLE_ELEMENTS.contains(&expression)) {
        kinds.push(ViolationKind::MissingRequiredMember);
    }
    kinds
        .into_iter()
        .map(|kind| match kind {
            ViolationKind::Pattern(expression) => requirement(ViolationKind::Pattern(
                crate::state::quoted_pattern(&expression),
            )),
            other => requirement(other),
        })
        .collect()
}

/// The `@length` bounds this API publishes for the element shape whose `@pattern` declares
/// `expression`, and `None` for a shape it publishes none for.
fn published_element_length(expression: &str) -> Option<(i64, i64)> {
    PUBLISHED_ELEMENT_LENGTHS
        .iter()
        .find(|(declared, _, _)| *declared == expression)
        .map(|(_, min, max)| (*min, *max))
}

/// `path` with the POSITION of every collection step it still carries dropped.
///
/// The validating walk spells a step into a collection as the element's 1-based position
/// followed by the collection step, so a path reaching INSIDE a collection names a position
/// no model declares (`filters.1.member.value`). What this module keys on is the one spelling
/// every element of that collection shares (`filters.member.value`).
///
/// A segment is dropped only where it is all digits AND the step it precedes is the collection
/// step, so a member merely NAMED `member`, and a map entry under a key of a caller's own, are
/// left exactly as the walk spelled them.
fn without_positions(path: &str) -> String {
    let segments: Vec<&str> = path.split('.').collect();
    let mut kept: Vec<&str> = Vec::with_capacity(segments.len());
    for (at, segment) in segments.iter().enumerate() {
        let position = !segment.is_empty()
            && segment.bytes().all(|byte| byte.is_ascii_digit())
            && segments.get(at + 1) == Some(&COLLECTION_STEP);
        if !position {
            kept.push(segment);
        }
    }
    kept.join(".")
}

#[cfg(test)]
mod tests {
    use super::{
        stated_element_set, withholds_the_value_past_the_ceiling, without_positions,
        WITHHELD_PAST_THE_CEILING,
    };
    use ::aws_smithy_schema_server::{Violation, ViolationKind};

    /// One violation of `kind` at `path`, over the value a request carried there.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some("a-value-the-request-carried".to_owned()),
            sensitive: false,
        }
    }

    /// RULE: the value is withheld for the CEILING clause of a published member, whatever
    /// position the request carried that member at — and for no other constraint class.
    #[test]
    fn only_a_published_members_ceiling_clause_states_no_value() {
        for (case, path, kind, withheld) in [
            (
                "a URI label past its ceiling",
                "domainName",
                ViolationKind::MaxLength(28),
                true,
            ),
            (
                "a member of a nested structure past its ceiling",
                "destinationDomainInfo.domainName",
                ViolationKind::MaxLength(28),
                true,
            ),
            (
                "an element of a published list past its ceiling",
                "domainNames.2.member",
                ViolationKind::MaxLength(28),
                true,
            ),
            (
                "the same member below its floor",
                "domainName",
                ViolationKind::MinLength(3),
                false,
            ),
            (
                "the same member outside its expression",
                "domainName",
                ViolationKind::Pattern("[a-z][a-z0-9\\-]+".to_owned()),
                false,
            ),
            (
                "another shape past its own ceiling",
                "connectionAlias",
                ViolationKind::MaxLength(20),
                false,
            ),
        ] {
            let violation = violation(path, kind);
            assert_eq!(
                withholds_the_value_past_the_ceiling(&violation),
                withheld,
                "case {case:?}: expected withheld={withheld}, got {:?}",
                withholds_the_value_past_the_ceiling(&violation)
            );
        }
    }

    /// RULE: the published set is stated at a collection member the input shapes name only
    /// under the structure that holds it, at whatever position the request carried it.
    #[test]
    fn a_nested_collection_states_the_published_element_set() {
        let expected = format!(
            "Member must satisfy constraint: [Member must have length less than or equal to 28, \
             Member must have length greater than or equal to 3, Member must satisfy regular \
             expression pattern: {}, Member must not be null]",
            crate::state::DESCRIBE_PACKAGES_FILTER_VALUE_PUBLISHED
        );
        for (case, collection) in [
            ("the first filter", "filters.1.member.value"),
            ("a later filter", "filters.7.member.value"),
        ] {
            let stated = stated_element_set(collection);
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
        for (case, collection) in [
            ("a collection the input shapes name themselves", "domainNames"),
            ("a member that is no collection at all", "domainName"),
        ] {
            let stated = stated_element_set(collection);
            assert!(
                stated.is_none(),
                "case {case:?}: expected no stated set, got {stated:?}"
            );
        }
    }

    /// RULE: a position is dropped only in front of the collection step.
    #[test]
    fn positions_are_dropped_only_where_the_walk_wrote_one() {
        for (case, path, expected) in [
            ("an element of a nested list", "filters.1.member.value", "filters.member.value"),
            ("a member named member", "filters.1.member.member", "filters.member.member"),
            ("a plain member", "domainName", "domainName"),
            ("a map entry under a digit key", "logPublishingOptions.1", "logPublishingOptions.1"),
        ] {
            let stated = without_positions(path);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: every published row names a member of this model, spelled as the walk spells a
    /// path segment.
    #[test]
    fn every_withheld_row_is_spelled_as_the_walk_spells_a_member() {
        for member in WITHHELD_PAST_THE_CEILING {
            assert!(
                member
                    .chars()
                    .next()
                    .is_some_and(|first| first.is_ascii_lowercase()),
                "case {member:?}: a member path segment opens in lowerCamel"
            );
        }
    }
}
