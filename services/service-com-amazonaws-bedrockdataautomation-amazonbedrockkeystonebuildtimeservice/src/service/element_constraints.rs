// SPDX-License-Identifier: CC0-1.0

//! What this service states when a constraint is broken by one ELEMENT of a collection the
//! request carried.
//!
//! THE RULE: such a violation is stated at the COLLECTION MEMBER — no element position and
//! no step into the collection — with the whole constraint set the ELEMENT shape declares
//! nested inside `Member must satisfy constraint: [ … ]`. The set is the element shape's,
//! not only the constraint that happened to fail, because the clause tells a caller what
//! EVERY element of that member has to satisfy; so one request breaking two constraints of
//! one element, and two offending elements of one collection, are each ONE validation error
//! about one member.
//!
//! Nothing here words a sentence: the clause, the nested wrapper and every requirement
//! inside it are `service_common::validation_message`'s
//! ([`validation_message::collection_clause`] over
//! [`validation_message::element_set_requirement`] over
//! [`validation_message::requirement`]), which is where every other service's grouped
//! clause is spelled too. What this module decides is the SET: which constraints the
//! element shape of a given collection declares.
//!
//! WHERE THE SET COMES FROM: this service's own model, read at the element the violation
//! names (`service_common::member_path::ModelledPaths::declared_constraints` over
//! [`super::validation::MODELLED_PATHS`], the same shape graph a refusal's member paths are
//! read against). A violation carries only the constraints that FAILED, so a set
//! read off the violations would be missing the ones the value satisfied; and the shared
//! home's own reading is off the operation input SCHEMAS, which answer for a collection
//! bound as a TOP-LEVEL member of an input and not for one nested inside structures. The
//! model read answers at any depth, which is what a collection reached through four
//! structures needs.
//!
//! Nothing here is keyed to an operation or to a submitted value: a collection is named by
//! the member path the model traverses to it, so the rule holds for every collection of
//! every operation of this service, at whatever depth.

use service_common::{validation, validation_message};
use smithy_server_runtime::{Violation, ViolationKind};

/// The shape this service's tag-key collections target, as the model names it
/// (`smithy_query(query="shape",shape="TagKey")`).
const TAG_KEY_SHAPE: &str = "com.amazonaws.bedrockdataautomation#TagKey";

/// The expression this service publishes for a TAG KEY.
///
/// The AWS tag-key character class — any letter, any separator and any digit of any script,
/// beside `_ . : / = + - @` — which this service's sibling Bedrock Data Automation data
/// plane declares for its own `TagKey`
/// (`smithy_query(query="shape",shape="TagKey")` on that model, which spells the same class
/// behind a reserved-prefix look-ahead this plane does not state).
///
/// It is named HERE because the model snapshot this crate is generated from declares
/// `TagKey` with its `@length` alone and no `@pattern`
/// (`smithy_query(query="shape",shape="TagKey")`), while the service states the expression
/// in the constraint set of a refused tag key — so, like the entity type the snapshot
/// understates (`smithy-model/LOCAL-ADDITIONS.md`), it is a fact about the API the snapshot
/// does not carry. Stated as the model would write a whole-value expression, `^`/`$`
/// included, so the one rendering of an expression this service makes
/// (`validation::unanchored`) applies to it exactly as it applies to a declared one.
const TAG_KEY_PATTERN: &str = r"^[\p{L}\p{Z}\p{N}_.:/=+\-@]*$";

/// The expressions this service publishes for the SHAPES whose `@pattern` the model snapshot
/// does not declare, keyed by the shape id a member targets.
///
/// Reference data about a SHAPE rather than about a member or a request, exactly as the
/// expression renderings a service publishes are
/// (`service-com-amazonaws-eventbridge-awsevents/src/state/published_pattern.rs` is the
/// tree's other such table): what is published belongs to the shape, so an entry holds for
/// every member targeting it, in any operation and at any depth.
const PUBLISHED_PATTERNS: &[(&str, &str)] = &[(TAG_KEY_SHAPE, TAG_KEY_PATTERN)];

/// The clause `violation` earns when it is about one ELEMENT of a collection, and `None`
/// for every other violation — which keeps the clause the framework's own walk reported it
/// with.
///
/// `None` as well when the set this module read does not COVER the requirement the value
/// broke: a set that left that requirement out would tell a caller less than the refusal
/// knows, so the per-element clause stands instead. That is the fail-safe direction, and it
/// is what an element shape declaring a constraint class the read does not answer for would
/// take.
pub fn element_set_clause(violation: &Violation) -> Option<String> {
    let collection = validation::list_of_element(&violation.path)?;
    let declared = declared_element_constraints(&violation.path, violation);
    if !declared.iter().any(|kind| states(kind, &violation.kind)) {
        return None;
    }
    let requirements: Vec<String> = declared.into_iter().map(stated_requirement).collect();
    Some(validation_message::collection_clause(
        collection,
        None,
        &validation_message::element_set_requirement(&requirements),
    ))
}

/// Every constraint the ELEMENT shape at `element` declares, in the order a clause states
/// them: the bounds and the expression the MODEL declares, then an enumerated type's value
/// set.
///
/// The bounds and the expression are the shared model read
/// (`service_common::member_path::ModelledPaths::declared_constraints`), taken at the element
/// path itself — that traversal ends at the collection's own member node, whose constraints
/// are the ones on it or on the shape it targets — widened by the expression this service
/// PUBLISHES for a shape the snapshot declares none for ([`PUBLISHED_PATTERNS`]). The value
/// SET is the violation's: it is the set the walk held the value to, which is the one this
/// service admits even where the snapshot understates it
/// (`smithy-model/LOCAL-ADDITIONS.md`), and an enumerated element shape declares no other
/// constraint beside it.
fn declared_element_constraints(element: &str, violation: &Violation) -> Vec<ViolationKind> {
    let mut declared = super::validation::MODELLED_PATHS.declared_constraints(element);
    if !declared
        .iter()
        .any(|kind| matches!(kind, ViolationKind::Pattern(_)))
    {
        if let Some(published) = published_pattern(element) {
            declared.push(ViolationKind::Pattern(published));
        }
    }
    if let ViolationKind::EnumValue(admitted) = &violation.kind {
        declared.push(ViolationKind::EnumValue(admitted.clone()));
    }
    declared
}

/// The expression this service publishes for the shape the member at `element` targets, where
/// the snapshot declares none for it ([`PUBLISHED_PATTERNS`]).
fn published_pattern(element: &str) -> Option<String> {
    let targeted = super::validation::MODELLED_PATHS.declared_target(element)?;
    PUBLISHED_PATTERNS
        .iter()
        .find(|(shape, _)| *shape == targeted)
        .map(|(_, published)| (*published).to_owned())
}

/// Whether `declared` is the constraint class `broken` is a violation of — what tells a set
/// that covers the requirement the value broke from one that does not.
fn states(declared: &ViolationKind, broken: &ViolationKind) -> bool {
    std::mem::discriminant(declared) == std::mem::discriminant(broken)
}

/// One constraint of an element shape as the clause states it: the framework's own
/// requirement sentence, with an expression quoted the one way this service quotes one.
fn stated_requirement(declared: ViolationKind) -> String {
    match declared {
        ViolationKind::Pattern(expression) => validation_message::requirement(
            ViolationKind::Pattern(validation::unanchored(&expression)),
        ),
        other => validation_message::requirement(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, as the validating walk reports an element's.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        }
    }

    /// RULE: a constraint one ELEMENT broke is stated at the collection member with the
    /// element shape's WHOLE set, and a violation that is not an element's keeps the
    /// framework's own clause.
    ///
    /// The rows span a top-level collection of constrained strings (`tagKeys`), a
    /// collection nested four structures deep whose elements are an enumerated type
    /// (`piiEntityTypes`), a member INSIDE a structure element (`tags.1.member.key`), a
    /// collection's own `@length` and a plain member — the last three of which earn no
    /// grouped clause at all.
    #[test]
    fn an_elements_constraint_is_stated_at_its_collection() {
        let pii = "overrideConfiguration.audio.sensitiveDataConfiguration.\
                   piiEntitiesConfiguration.piiEntityTypes";
        // (case, the violation, the clause it earns)
        let rows: [(&str, Violation, Option<String>); 6] = [
            (
                "a tag key past its element shape's length ceiling",
                violation("tagKeys.1.member", ViolationKind::MaxLength(128)),
                Some(format!(
                    "Value at 'tagKeys' failed to satisfy constraint: Member must satisfy \
                     constraint: [Member must have length less than or equal to 128, Member \
                     must have length greater than or equal to 1, Member must satisfy regular \
                     expression pattern: {}]",
                    validation::unanchored(TAG_KEY_PATTERN)
                )),
            ),
            (
                "another element of the same collection earns the same clause",
                violation("tagKeys.7.member", ViolationKind::MinLength(1)),
                Some(format!(
                    "Value at 'tagKeys' failed to satisfy constraint: Member must satisfy \
                     constraint: [Member must have length less than or equal to 128, Member \
                     must have length greater than or equal to 1, Member must satisfy regular \
                     expression pattern: {}]",
                    validation::unanchored(TAG_KEY_PATTERN)
                )),
            ),
            (
                "an enumerated element of a collection nested four structures deep",
                violation(
                    &format!("{pii}.2.member"),
                    ViolationKind::EnumValue(vec!["ALL".to_string(), "ADDRESS".to_string()]),
                ),
                Some(format!(
                    "Value at '{pii}' failed to satisfy constraint: Member must satisfy \
                     constraint: [Member must satisfy enum value set: [ALL, ADDRESS]]"
                )),
            ),
            (
                "a member inside a structure element keeps its own clause",
                violation("tags.1.member.key", ViolationKind::MaxLength(128)),
                None,
            ),
            (
                "a collection's own length keeps its own clause",
                violation("tagKeys", ViolationKind::MaxLength(200)),
                None,
            ),
            (
                "a plain member keeps its own clause",
                violation("projectName", ViolationKind::MaxLength(128)),
                None,
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = element_set_clause(&reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
