// SPDX-License-Identifier: CC0-1.0

//! The ONE statement of a request this endpoint refused before any handler ran: which
//! sentence an absent member earns, and WHERE a constraint broken by a collection's
//! ELEMENTS is stated.
//!
//! # The rules
//!
//! 1. A constraint the model declares on a collection's ELEMENT is stated once, at the
//!    COLLECTION member: the clause names that member, quotes the collection the request
//!    carried and nests EVERY requirement the element shape declares inside
//!    `Member must satisfy constraint: [ … ]`. So one list is ONE validation error however
//!    many of its elements broke the constraint, and a caller is told what every element of
//!    that member has to satisfy rather than only the bound one element missed. The
//!    framework's own walk states such a constraint at the offending element instead
//!    (`<collection>.<1-based position>.member`, echoing that element and naming the one
//!    requirement it broke), which is a position no client of this route sees.
//! 2. A required member the request supplied NOTHING for keeps the sentence this endpoint
//!    refuses its own rules in, and the one the model binds a LIST to keeps the sentence
//!    that member earns — absent and empty are the same request on a query string. Both
//!    sentences live in the one home AWS Signer's wording has
//!    ([`super::absent_member_constraint`], [`super::missing_list_member_constraint`]), so
//!    this endpoint and the control plane cannot word one refusal two ways.
//!
//! Nothing of the SENTENCE is this module's. The counted envelope, the member paths, every
//! requirement and the grouping itself come from the shared home for boundary-refusal
//! wording (`::service_common::validation_message`) and from the framework behind it, and
//! the element set is read off this operation's own generated input schema — so a
//! `@length` this model declares on an entry cannot be restated here and drift from it.
//!
//! # Why the collection is asked for
//!
//! [`::smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE,
//! and the collection a grouped clause quotes is the value the member HELD, which no
//! violation carries. So the caller passes it in: the layer that still has the request
//! ([`::service_common::quoted_refusals::QuotedRefusals`], and the gate that states every
//! broken rule) answers with the collection it read, and a caller that cannot answer leaves
//! the clause without that value — the fail-safe direction, and the one difference between
//! a refusal this endpoint words with the request in reach and one it words without it.

use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The shapes a refused COLLECTION member of this route is looked up in: this service's one
/// operation input, which declares the one list the model binds to the query string.
const DECLARING_SHAPES: &[&::aws_smithy_schema::Schema] =
    &[crate::ops::types::GET_REVOCATION_STATUS_INPUT_SCHEMA];

/// `refusal` as this endpoint states it, asking `quoted_collection` for the collection a
/// grouped clause quotes — or `None` for anything that is not a constraint refusal, which
/// keeps the framework's own code and wording.
///
/// A plain `fn`, because it is handed to the layer that holds the request as a function
/// POINTER ([`::service_common::quoted_refusals::StatedGroupedRefusal`]).
pub(super) fn as_stated(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // A refusal whose ONE violation is a member the request supplied nothing for states
    // that member's own sentence ALONE: the sentence states one rule, so it is never put
    // in the enumerating envelope as though several applied.
    if let Some(refused) = absent_member_alone(violations) {
        return Some(refused);
    }
    ::service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding_violations_stating_clauses(
        refusal,
        DECLARING_SHAPES,
        as_this_service_quotes_it,
        quoted_collection,
        // No member of this model is `@sensitive`
        // (`smithy_query(query="closure", operation="GetRevocationStatus")`), so no clause
        // withholds a value the walk recorded.
        |_| false,
        stated_clause,
    )
}

/// The expression a `@pattern` requirement of this endpoint names: the one the model
/// declares, as it is written.
///
/// The anchors the model's `platformId` expression carries are part of the class this route
/// publishes for that member, so they are quoted back — this endpoint states no rendering
/// of its own.
fn as_this_service_quotes_it(declared: &str) -> String {
    declared.to_string()
}

/// The WHOLE clause a violation earns where this endpoint words one itself, and `None` for
/// every violation whose clause is the framework's or the grouping's.
///
/// The one such class: a member the model binds a LIST to that the request supplied nothing
/// for, whose framework clause asserts the value was `null` — something the wire cannot
/// support, because a query-bound list that is ABSENT and one that is EMPTY are the same
/// request. Which sentence that member earns is a fact about the MEMBER, so it is stated
/// for it however many violations the refusal carries beside it.
fn stated_clause(violation: &Violation) -> Option<String> {
    absent_list_member(violation)
        .then(|| super::missing_list_member_constraint(&violation.path))
}

/// How this endpoint states a refusal whose ONE violation is a required member the request
/// supplied nothing for: that member's own sentence, and no envelope.
///
/// `None` for every other refusal — a value that was PRESENT and outside a bound, and a
/// request that broke SEVERAL rules — which is then stated in the counted envelope over one
/// clause each.
fn absent_member_alone(violations: &[Violation]) -> Option<Refused> {
    let [violation] = violations else {
        return None;
    };
    if violation.kind != ViolationKind::MissingRequiredMember {
        return None;
    }
    let message = match absent_list_member(violation) {
        true => super::missing_list_member_constraint(&violation.path),
        false => super::absent_member_constraint(&violation.path),
    };
    Some(Refused {
        code: super::VALIDATION_EXCEPTION_CODE.to_string(),
        message,
    })
}

/// Whether `violation` reports a required LIST member the request supplied nothing for —
/// the one class whose clause this endpoint's own wording replaces.
///
/// The ONE statement of that rule: both paths that word such a refusal ask this function,
/// so the class a member belongs to cannot depend on which of them stated it.
fn absent_list_member(violation: &Violation) -> bool {
    violation.kind == ViolationKind::MissingRequiredMember && super::is_list_member(&violation.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `@length` this model declares on a `certificateHashes` ENTRY, as the nested set
    /// of a grouped clause states it: the ceiling, then the floor
    /// (`smithy_query(query="shape", shape="CertificateHashes")` reads
    /// `member: {target: CertificateHash, length: {min: 1, max: 2048}}`).
    const ENTRY_SET: &str = "Member must satisfy constraint: [Member must have length less \
                             than or equal to 2048, Member must have length greater than or \
                             equal to 1]";

    /// The violation the framework's walk hands over for the entry at the 1-based `position`
    /// of `certificateHashes` being longer than the declared ceiling.
    fn over_long_entry(position: usize, entry: &str) -> Violation {
        Violation {
            path: format!("certificateHashes.{position}.member"),
            kind: ViolationKind::MaxLength(2048),
            value: Some(entry.to_string()),
            sensitive: false,
        }
    }

    /// RULE 1: a constraint a `certificateHashes` ENTRY broke is stated at that member, with
    /// the collection the request carried and the element shape's whole declared set — one
    /// clause however many entries broke it.
    ///
    /// The rows span what the rule generalises over: WHICH position the offending entry sits
    /// at, how MANY of them offend at once, and whether the caller can answer with the
    /// collection at all.
    #[test]
    fn an_entry_constraint_is_stated_at_the_certificate_hashes_member() {
        // (case, the violations the walk reported, the collection the caller answers with,
        //  the whole message)
        let rows: Vec<(&str, Vec<Violation>, Option<&str>, String)> = vec![
            (
                "the first entry",
                vec![over_long_entry(1, "aaaa")],
                Some("[aaaa]"),
                format!(
                    "1 validation error detected: Value '[aaaa]' at 'certificateHashes' \
                     failed to satisfy constraint: {ENTRY_SET}"
                ),
            ),
            (
                "a later entry",
                vec![over_long_entry(2, "bbbb")],
                Some("[aaaa, bbbb]"),
                format!(
                    "1 validation error detected: Value '[aaaa, bbbb]' at \
                     'certificateHashes' failed to satisfy constraint: {ENTRY_SET}"
                ),
            ),
            (
                "two entries at once, which are one validation error",
                vec![over_long_entry(1, "aaaa"), over_long_entry(2, "bbbb")],
                Some("[aaaa, bbbb]"),
                format!(
                    "1 validation error detected: Value '[aaaa, bbbb]' at \
                     'certificateHashes' failed to satisfy constraint: {ENTRY_SET}"
                ),
            ),
            (
                "a caller that cannot answer with the collection",
                vec![over_long_entry(1, "aaaa")],
                None,
                format!(
                    "1 validation error detected: Value at 'certificateHashes' failed to \
                     satisfy constraint: {ENTRY_SET}"
                ),
            ),
        ];

        for (case, violations, collection, expected) in rows {
            let stated = as_stated(&Refusal::Invalid(violations), &|member| {
                collection
                    .filter(|_| member == "certificateHashes")
                    .map(str::to_string)
            })
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE 2: the sentence a member the request supplied nothing for earns is a fact about
    /// that MEMBER — stated alone when it is the only rule broken, and inside the counted
    /// envelope beside the other clauses when it is not.
    #[test]
    fn an_absent_member_keeps_its_own_sentence() {
        let absent = |member: &str| Violation {
            path: member.to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };

        // (case, the violations, the whole message)
        let rows: Vec<(&str, Vec<Violation>, String)> = vec![
            (
                "a single-value member alone",
                vec![absent("jobArn")],
                "Invalid jobArn: value must not be null".to_string(),
            ),
            (
                "the list member alone",
                vec![absent("certificateHashes")],
                "certificateHashes must not be null or empty".to_string(),
            ),
            (
                "the list member beside an entry outside its length",
                vec![absent("jobArn"), over_long_entry(1, "aaaa")],
                format!(
                    "2 validation errors detected: Value null at 'jobArn' failed to satisfy \
                     constraint: Member must not be null; Value '[aaaa]' at \
                     'certificateHashes' failed to satisfy constraint: {ENTRY_SET}"
                ),
            ),
            (
                "the list member beside another absent member",
                vec![absent("certificateHashes"), absent("jobArn")],
                "2 validation errors detected: certificateHashes must not be null or empty; \
                 Value null at 'jobArn' failed to satisfy constraint: Member must not be null"
                    .to_string(),
            ),
        ];

        for (case, violations, expected) in rows {
            let stated = as_stated(&Refusal::Invalid(violations), &|_| {
                Some("[aaaa]".to_string())
            })
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }

        assert!(
            as_stated(&Refusal::Unauthenticated, &|_| None).is_none(),
            "a refusal that is no constraint refusal keeps the framework's own answer"
        );
    }
}
