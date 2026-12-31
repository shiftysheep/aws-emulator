// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands [`Refusal`] to
//! `service.rs` STRUCTURALLY — one [`Violation`] per offending member, carrying the dotted
//! path it sits at, what it failed and what it held — because no model records the sentence
//! a service says. This module is the choices this service makes about that sentence, and it
//! makes each of them for a constraint CLASS rather than for an operation or a member:
//!
//! * a clause names the offending MEMBER PATH and the REQUIREMENT that member violated, and
//!   NOTHING of the value the caller sent — a length bound, an enumerated type's value set, a
//!   numeric bound and a regular expression alike: the requirement is what every value of
//!   that member has to satisfy rather than the one value that did not, so the refusal reads
//!   the same whatever a caller submitted, and a caller's own bytes (a 4 KB pagination token,
//!   say) never travel back out in an error body. A member ABSENT from the request is the one
//!   exception, stated as the `null` it was — a fact of the request's shape and not a
//!   rendering of a value;
//! * an enumerated type's value SET is listed in the order this front door walks its own
//!   table of the admissible values — a table keyed on each value's own text, read bucket by
//!   bucket ([`in_hashed_enum_order`]) — and not in the order the model declares them. That
//!   order is derived from the values themselves, so it belongs to the enumerated TYPE: one
//!   type is listed alike wherever it is carried, at whatever depth and in whatever
//!   operation, and a type the model gains needs nothing added here;
//! * a constraint broken by an ELEMENT of a collection is stated at the COLLECTION member
//!   — no position and no `member` step — with every requirement the element shape declares
//!   nested inside it, rather than as a clause about the one element that failed: the member
//!   the request names is the collection, and what every element of it has to satisfy is the
//!   element shape's whole set
//!   ([`aws_validation_refusal_over_elements_quoting_withholding_violations`]). Two offending
//!   elements of one collection are therefore ONE validation error about one member;
//! * a member modelled as a MAP carrying more entries than its `@length` maximum is answered
//!   by the schema layer that reads the request as a JSON object, which states the object's
//!   property count instead of the per-member envelope
//!   ([`property_count_refusal`]), so that layer is asked first.
//!
//! The envelope, the clause, the member paths, the `@pattern` rendering (the model's
//! expression without the whole-value anchors it is wrapped in) and every constraint class's
//! requirement belong to [`service_common::validation_message`] — the shared home for this
//! wording — and to the framework behind it. None of them is spelled here, so this service
//! cannot word a constraint differently from the services that state the same sentence.

use aws_smithy_schema::Schema;
use service_common::validation::unanchored;
use service_common::validation_message::{
    aws_validation_refusal_over_elements_quoting_withholding_violations, in_hashed_enum_order,
    property_count_refusal,
};
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The operation input shapes a clause about a COLLECTION's elements is read off: codegen
/// attaches a collection member's element constraints to that member's schema, and a refusal
/// carries only the constraints a value actually BROKE, so the element shape's whole set can
/// only come from the schema the walk read them from.
///
/// ALL of them, not the ones one refusal happens to name: the rule holds for every
/// constrained collection of every operation. `grep -h 'super::types::.*_INPUT_SCHEMA'
/// src/ops/*.rs` names exactly these, one per operation file; one missing from this list is
/// not a wrong clause, only a clause stating the constraint that failed rather than the
/// element shape's whole set.
const INPUT_SCHEMAS: &[&Schema] = {
    use crate::ops::types;

    &[
        types::ASSOCIATE_CHANNEL_INPUT_SCHEMA,
        types::ASSOCIATE_MANAGED_NOTIFICATION_ACCOUNT_CONTACT_INPUT_SCHEMA,
        types::ASSOCIATE_MANAGED_NOTIFICATION_ADDITIONAL_CHANNEL_INPUT_SCHEMA,
        types::ASSOCIATE_ORGANIZATIONAL_UNIT_INPUT_SCHEMA,
        types::CREATE_EVENT_RULE_INPUT_SCHEMA,
        types::CREATE_NOTIFICATION_CONFIGURATION_INPUT_SCHEMA,
        types::DELETE_EVENT_RULE_INPUT_SCHEMA,
        types::DELETE_NOTIFICATION_CONFIGURATION_INPUT_SCHEMA,
        types::DEREGISTER_NOTIFICATION_HUB_INPUT_SCHEMA,
        types::DISABLE_NOTIFICATIONS_ACCESS_FOR_ORGANIZATION_INPUT_SCHEMA,
        types::DISASSOCIATE_CHANNEL_INPUT_SCHEMA,
        types::DISASSOCIATE_MANAGED_NOTIFICATION_ACCOUNT_CONTACT_INPUT_SCHEMA,
        types::DISASSOCIATE_MANAGED_NOTIFICATION_ADDITIONAL_CHANNEL_INPUT_SCHEMA,
        types::DISASSOCIATE_ORGANIZATIONAL_UNIT_INPUT_SCHEMA,
        types::ENABLE_NOTIFICATIONS_ACCESS_FOR_ORGANIZATION_INPUT_SCHEMA,
        types::GET_EVENT_RULE_INPUT_SCHEMA,
        types::GET_MANAGED_NOTIFICATION_CHILD_EVENT_INPUT_SCHEMA,
        types::GET_MANAGED_NOTIFICATION_CONFIGURATION_INPUT_SCHEMA,
        types::GET_MANAGED_NOTIFICATION_EVENT_INPUT_SCHEMA,
        types::GET_NOTIFICATIONS_ACCESS_FOR_ORGANIZATION_INPUT_SCHEMA,
        types::GET_NOTIFICATION_CONFIGURATION_INPUT_SCHEMA,
        types::GET_NOTIFICATION_EVENT_INPUT_SCHEMA,
        types::LIST_CHANNELS_INPUT_SCHEMA,
        types::LIST_EVENT_RULES_INPUT_SCHEMA,
        types::LIST_MANAGED_NOTIFICATION_CHANNEL_ASSOCIATIONS_INPUT_SCHEMA,
        types::LIST_MANAGED_NOTIFICATION_CHILD_EVENTS_INPUT_SCHEMA,
        types::LIST_MANAGED_NOTIFICATION_CONFIGURATIONS_INPUT_SCHEMA,
        types::LIST_MANAGED_NOTIFICATION_EVENTS_INPUT_SCHEMA,
        types::LIST_MEMBER_ACCOUNTS_INPUT_SCHEMA,
        types::LIST_NOTIFICATION_CONFIGURATIONS_INPUT_SCHEMA,
        types::LIST_NOTIFICATION_EVENTS_INPUT_SCHEMA,
        types::LIST_NOTIFICATION_HUBS_INPUT_SCHEMA,
        types::LIST_ORGANIZATIONAL_UNITS_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::REGISTER_NOTIFICATION_HUB_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_EVENT_RULE_INPUT_SCHEMA,
        types::UPDATE_MANAGED_NOTIFICATION_CHANNEL_ASSOCIATION_INPUT_SCHEMA,
        types::UPDATE_NOTIFICATION_CONFIGURATION_INPUT_SCHEMA,
    ]
};

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own code and status, and nothing about it is this service's
/// to word. The code travels with the message and stays the modelled `ValidationException`
/// (HTTP 400) a client branches on.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    // The schema layer answers a map over its maximum with the object's property count
    // INSTEAD of the per-member envelope, so it is asked before the envelope is rendered.
    if let Some(stated) = property_count_refusal(refusal) {
        return Some(stated);
    }
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // An enumerated type's admissible values are listed in the order the table of them is
    // walked rather than in the order the schema presented them, so each violation is
    // re-ordered BEFORE the envelope words it: only the values move, and every other
    // violation class comes back untouched. Doing it on the one refusal this service states
    // is what makes the order hold for every enum of this model.
    let stated = Refusal::Invalid(violations.iter().map(in_hashed_enum_order).collect());
    aws_validation_refusal_over_elements_quoting_withholding_violations(
        &stated,
        INPUT_SCHEMAS,
        // The expression a clause quotes is the model's without the whole-value anchors it is
        // wrapped in; the CHECK still runs the pattern as written.
        unanchored,
        // A grouped clause states no collection: a list has no scalar rendering, and this
        // service quotes no submitted value anywhere.
        |_| None,
        states_no_value,
    )
}

/// Whether the clause for `violation` states no value: every class but a member ABSENT from
/// the request, which is stated as the `null` it was rather than with no value at all.
fn states_no_value(violation: &Violation) -> bool {
    !matches!(violation.kind, ViolationKind::MissingRequiredMember)
}

#[cfg(test)]
mod tests {
    use super::*;
    use service_common::validation_message::hashed_enum_order;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some("submitted".to_owned()),
            sensitive: false,
        }
    }

    /// RULE: every constraint class of a PRESENT member states the member and the
    /// requirement and nothing of the value that was submitted. The wire-level counterpart,
    /// over real operations and real members, is `tests/all/validation_message_rendering.rs`.
    #[test]
    fn a_clause_names_the_member_and_the_requirement_only() {
        for (kind, expected) in [
            (
                ViolationKind::MinLength(1),
                "Member must have length greater than or equal to 1",
            ),
            (
                ViolationKind::MaxLength(128),
                "Member must have length less than or equal to 128",
            ),
            (
                ViolationKind::MinValue("1".to_owned()),
                "Member must have value greater than or equal to 1",
            ),
            (
                ViolationKind::MaxValue("100".to_owned()),
                "Member must have value less than or equal to 100",
            ),
            (
                ViolationKind::Pattern("^aws.([a-z0-9\\-])+$".to_owned()),
                "Member must satisfy regular expression pattern: aws.([a-z0-9\\-])+",
            ),
            (ViolationKind::UniqueItems, "Member must have unique values"),
        ] {
            let stated = refused(&Refusal::Invalid(vec![violation("source", kind.clone())]))
                .expect("an input-constraint refusal is this service's to state");
            let expected = format!(
                "1 validation error detected: Value at 'source' failed to satisfy constraint: \
                 {expected}"
            );
            assert_eq!(
                stated.message, expected,
                "case {kind:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert!(
                !stated.message.contains("submitted"),
                "case {kind:?}: expected no submitted value in the clause, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a member absent from the request is the one clause that keeps a value half, the
    /// `null` the request's shape states.
    #[test]
    fn an_absent_member_is_stated_as_null() {
        let absent = Violation {
            path: "notificationHubRegion".to_owned(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let stated = refused(&Refusal::Invalid(vec![absent]))
            .expect("an absent required member is a constraint refusal");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value null at 'notificationHubRegion' failed to \
             satisfy constraint: Member must not be null",
            "an absent member states the null it was, got {:?}",
            stated.message
        );
    }

    /// RULE: an enumerated type's value set is listed in the order the table of them is
    /// walked, and no submitted value reaches the clause. The order is derived from the
    /// values themselves — for two values that share a bucket, up to the order they were
    /// declared in, which `SHORT` and `LONG` of this type do.
    ///
    /// Catalog source: `AggregationDuration`, declared `LONG`, `SHORT`, `NONE`
    /// (`smithy_query(query="shape",shape="AggregationDuration",
    /// model_path="smithy-model/com-amazonaws-notifications-notifications.json")`).
    #[test]
    fn an_enum_value_set_is_listed_in_the_order_the_table_is_walked() {
        let declared = ["LONG", "SHORT", "NONE"];
        let listed = format!("[{}]", hashed_enum_order(&declared).join(", "));
        let refusal = Refusal::Invalid(vec![violation(
            "aggregationDuration",
            ViolationKind::EnumValue(declared.iter().map(|value| (*value).to_owned()).collect()),
        )]);
        let stated = refused(&refusal).expect("an enum value set is a constraint refusal");
        let expected = format!(
            "1 validation error detected: Value at 'aggregationDuration' failed to satisfy \
             constraint: Member must satisfy enum value set: {listed}"
        );
        assert_eq!(
            stated.message, expected,
            "expected {expected:?}, got {:?}",
            stated.message
        );
        assert!(
            !stated.message.contains("submitted"),
            "expected no submitted value in the clause, got {:?}",
            stated.message
        );
    }

    /// RULE: two violations in one request make ONE envelope, each clause worded by its own
    /// class and neither quoting what was submitted.
    #[test]
    fn two_violations_make_one_envelope_of_two_valueless_clauses() {
        let refusal = Refusal::Invalid(vec![
            violation("maxResults", ViolationKind::MaxValue("100".to_owned())),
            violation("nextToken", ViolationKind::MaxLength(4096)),
        ]);
        let stated = refused(&refusal).expect("an input-constraint refusal is reworded");
        assert_eq!(
            stated.message,
            "2 validation errors detected: Value at 'maxResults' failed to satisfy constraint: \
             Member must have value less than or equal to 100; Value at 'nextToken' failed to \
             satisfy constraint: Member must have length less than or equal to 4096",
            "two violations make one two-clause envelope, got {:?}",
            stated.message
        );
    }

    /// RULE: only an input-constraint refusal is this service's to word, and the code it
    /// travels with stays the modelled one.
    #[test]
    fn only_an_input_constraint_refusal_is_reworded() {
        assert_eq!(
            refused(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
        let chosen = refused(&Refusal::Invalid(vec![violation(
            "eventType",
            ViolationKind::MaxLength(128),
        )]))
        .expect("an input-constraint refusal is reworded");
        assert_eq!(
            chosen.code, "ValidationException",
            "the code stays the modelled one, got {:?}",
            chosen.code
        );
    }
}
