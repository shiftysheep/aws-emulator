// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The framework walks the modelled constraints and hands [`Refusal`] to
//! `service.rs` STRUCTURALLY — one [`Violation`] per offending value, carrying the
//! path it sits at, what it failed and what it held — and leaves the wording to the
//! service, because no model records it. This module is that wording for every
//! modelled input constraint of this service: one formatter, reached by every
//! operation's boundary validation, so no operation can word a refusal its own way.
//!
//! The envelope, the member paths, every `Member must …` requirement sentence, the
//! grouping of a refused ELEMENT onto the collection that carried it and the set
//! that grouped clause nests are the tree's shared ones
//! ([`::service_common::validation_message`], the home for every rendering AWS's
//! constraint envelope carries), so no sentence of this service can drift from the
//! same sentence of another. What is decided HERE is only what belongs to WorkSpaces
//! Instances:
//!
//! * no clause states the value the caller sent ([`withholds_value`]). An absent
//!   member is the one exception, reported as the `null` it was — a fact of the
//!   request's shape, not a rendering of a value. Echoing the value back is wrong
//!   here whatever the member: this service models `NextToken` and `ClientToken`
//!   `@sensitive`, so reproducing caller input in an error body is the wrong default
//!   for the whole service, and the clause's job is to say what the request must
//!   satisfy, which the value does not help with. For the same reason a grouped
//!   clause quotes no collection either;
//! * a `@pattern` requirement quotes the expression WITHOUT the `^` / `$` anchors
//!   the model spells it with ([`unanchored`]): a caller that lifts the advertised
//!   expression out of the message and re-applies it locally must get the character
//!   class the service advertises;
//! * an enumerated type's value set is listed in the order the SERVICE publishes for
//!   that enum ([`STATED_ENUM_VALUE_SETS`], read by the shared
//!   [`in_stated_enum_order`] for a reported member and by [`stated_requirement`]
//!   for a set nested in a grouped clause);
//! * WHICH shapes carry the element constraints a grouped clause nests
//!   ([`SHAPES_DECLARING_A_CONSTRAINED_COLLECTION`]) — the set itself is read off
//!   this model's own generated schemas, never written out here, so it cannot drift
//!   from the model.
//!
//! Nothing here is keyed to an operation or to a value: the rule is applied to
//! whatever [`Violation`] the walk produces, so it holds for every constrained
//! member of every operation in this service — the `@range` on a `MaxResults`, the
//! `@length`/`@pattern` on an id, a tag key or a client token, and the element
//! constraints of `ProvisionStates` or `TagKeys` alike.

use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations,
    element_constraint_set, element_set_requirement, in_stated_enum_order, requirement,
    stated_enum_value_set, StatedEnumValueSets,
};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The order the service lists an enum's value set in when it refuses a value outside
/// it, for each enum whose published order is known.
///
/// The bracketed set in an enum refusal is the order the SERVICE publishes, which is not
/// the order the model declares the members in and is not derivable from them: AWS lists
/// `ProvisionStateEnum` as the row below, while the model declares it `ALLOCATING,
/// ALLOCATED, DEALLOCATING, DEALLOCATED, ERROR_ALLOCATING, ERROR_DEALLOCATING`
/// (`smithy_query(query="shape",shape="ProvisionStateEnum")`). The message is part of the
/// error contract — a client that logs, diffs or asserts on it reads this sentence — so the
/// published order is recorded here.
///
/// SOURCE: the refusal AWS answers for a value outside each set. The DECLARED half of each
/// row is the generated value set, so a row cannot claim an order for values this model
/// does not declare; a row is matched by those VALUES, not by the member or the operation
/// the violation came from (`stated_enum_value_set`), so every member of an enum listed
/// here is refused with the one order the service publishes for it, and an enum with no row
/// keeps the order the model declares.
const STATED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> = &[
    (
        // `ProvisionStateEnum`, the enum of `ListWorkspaceInstances$ProvisionStates` and
        // `WorkspaceInstance$ProvisionState`.
        crate::ops::types::PROVISION_STATE_ENUM_VALUES,
        &[
            "DEALLOCATED",
            "ALLOCATED",
            "ERROR_ALLOCATING",
            "ERROR_DEALLOCATING",
            "ALLOCATING",
            "DEALLOCATING",
        ],
    ),
    (
        // `PlatformTypeEnum`, the enum of `InstanceConfigurationFilter$PlatformType` and
        // `SupportedInstanceConfiguration$PlatformType`.
        crate::ops::types::PLATFORM_TYPE_ENUM_VALUES,
        &[
            "Linux/UNIX",
            "Windows",
            "SUSE Linux",
            "Ubuntu Pro Linux",
            "Red Hat Enterprise Linux",
            "Windows BYOL",
            "Red Hat BYOL Linux",
        ],
    ),
];

/// The shapes whose own members carry the element constraints a grouped clause nests.
///
/// A violation path names the constrained member in the segment before its position, and a
/// member schema carries its own traits rather than the members of the shape it targets —
/// so what is listed here is every shape of this model DECLARING a collection of
/// CONSTRAINED SCALARS: each operation input that declares one, and the structures an input
/// nests that declare one of their own.
///
/// SOURCE, for adding a shape: an operation input (or a structure one nests) whose model
/// declares a collection member whose ELEMENT shape carries constraints —
/// `smithy_query(query="closure",operation="<the operation>")` reports the member's target
/// list and that list's member constraints. The SET itself is never written here: it is
/// read off these schemas, where codegen attached the element constraints as a trait of
/// the collection member, so a model refresh moves the bounds and the expression with it.
/// An operation this model grows such a member in needs its shape here, or its clause keeps
/// the framework's own per-element one.
const SHAPES_DECLARING_A_CONSTRAINED_COLLECTION: &[&Schema] = &[
    // `TagKeys` (`TagKeyList`, elements `TagKey`: `@length 1..128` and a `@pattern`).
    &crate::ops::types::UntagResourceInput::SCHEMA,
    // `ProvisionStates` (elements the `ProvisionStateEnum` value set).
    &crate::ops::types::ListWorkspaceInstancesInput::SCHEMA,
    // `SecurityGroupIds` and `SecurityGroups` (elements `SecurityGroupId` /
    // `SecurityGroupName`, a `@pattern` each), nested in the create's managed instance and
    // again in one of its network interfaces.
    &crate::ops::types::ManagedInstanceRequest::SCHEMA,
    &crate::ops::types::InstanceNetworkInterfaceSpecification::SCHEMA,
];

/// Whether the clause for `violation` states NO value at all.
///
/// Every clause but one: this service names the member and the constraint and nothing of
/// what the caller sent. An absent member keeps the `null` the framework states it with,
/// because that is the shape of the request rather than a value the caller sent.
fn withholds_value(violation: &Violation) -> bool {
    !matches!(violation.kind, ViolationKind::MissingRequiredMember)
}

/// A `@pattern` expression without the anchors the model spells it with.
///
/// A `$` preceded by an odd number of backslashes is an ESCAPED dollar sign — a literal
/// character of the expression, not the end anchor — so it stays. Each end is decided on
/// its own, which is why the tree's pair-positional reading
/// (`::service_common::validation::unanchored`) is not the one here: this service's
/// advertised expressions include one the model anchors at the start only (`ARN`,
/// `^arn:.*`), and the character class it advertises for it carries no anchor either.
fn unanchored(pattern: &str) -> &str {
    let body = pattern.strip_prefix('^').unwrap_or(pattern);
    match body.strip_suffix('$') {
        Some(trimmed) => {
            let escapes = trimmed.len() - trimmed.trim_end_matches('\\').len();
            if escapes % 2 == 0 {
                trimmed
            } else {
                body
            }
        }
        None => body,
    }
}

/// One requirement of a nested element set, as this service states it: the framework's own
/// sentence for the constraint ([`requirement`]), with the two halves this service spells
/// differently applied — a `@pattern` quoted without the anchors, and an enumerated set in
/// the order the service publishes for that enum.
fn stated_requirement(kind: ViolationKind) -> String {
    let stated = match kind {
        // The CHECK ran the model's pattern as written; only the rendering quotes the
        // expression this service advertises.
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(unanchored(&pattern).to_string()),
        ViolationKind::EnumValue(declared) => ViolationKind::EnumValue(
            match stated_enum_value_set(&declared, STATED_ENUM_VALUE_SETS) {
                Some(stated) => stated.iter().map(|value| (*value).to_string()).collect(),
                None => declared,
            },
        ),
        other => other,
    };
    requirement(stated)
}

/// The requirement a clause stated at a COLLECTION member nests — the element shape's WHOLE
/// declared constraint set, as this service states each of those requirements — and `None`
/// for a member this model declares no element constraints for.
///
/// The set is read off this model's own schemas
/// ([`SHAPES_DECLARING_A_CONSTRAINED_COLLECTION`]) and not off the violations: a refusal
/// carries only the constraints the value BROKE, while the clause states what an element has
/// to satisfy, so a set read off the violations would be missing the ones the value met.
/// `collection` is the member path the clause is stated at, and the constrained member is
/// its last segment — the shape that NESTS a collection declares it under its own member
/// name, which is how a collection inside a structure is looked up.
fn element_set(collection: &str) -> Option<String> {
    let member = collection.split('.').next_back()?;
    let declared = element_constraint_set(SHAPES_DECLARING_A_CONSTRAINED_COLLECTION, member)?;
    let requirements: Vec<String> = declared.into_iter().map(stated_requirement).collect();
    Some(element_set_requirement(&requirements))
}

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// Only an input-constraint refusal is reworded. An authentication refusal is a different
/// failure with a different code and status, and nothing about it is this service's to word.
///
/// The violations are handed through the service's enum order first, so a reported member's
/// own clause lists that set as the service publishes it; everything after that is the shared
/// grouped rendering over the three choices this service makes — no value in any clause, no
/// collection quoted, and the nested element set read off this model's schemas.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let stated: Vec<Violation> = violations
        .iter()
        .map(|violation| in_stated_enum_order(violation, STATED_ENUM_VALUE_SETS))
        .collect();
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations(
        &Refusal::Invalid(stated),
        SHAPES_DECLARING_A_CONSTRAINED_COLLECTION,
        |pattern: &str| unanchored(pattern).to_string(),
        |_| None,
        withholds_value,
        element_set,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two path forms this service's own model reaches are covered end-to-end by
    /// `tests/all/validation_messages.rs`. This pins the branches no input shape of THIS
    /// model can produce, so the rule stays stated for a model that grows one: a `$` that
    /// is part of the expression, and an expression anchored at one end only.
    #[test]
    fn an_escaped_dollar_is_part_of_the_expression() {
        for (pattern, expected) in [
            (r"^[a-z]+$", "[a-z]+"),
            (r"[a-z]+", "[a-z]+"),
            (r"^\$[0-9]+$", r"\$[0-9]+"),
            // An escaped backslash before the `$` leaves the `$` an anchor.
            (r"^[a-z]\\$", r"[a-z]\\"),
            (r"^\$", r"\$"),
            (r"^", ""),
            // The one form this model declares with a single anchor
            // (`smithy_query(query="shape",shape="ARN")`).
            (r"^arn:.*", "arn:.*"),
        ] {
            let actual = unanchored(pattern);
            assert_eq!(
                actual, expected,
                "case {pattern:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A published order states the values the MODEL declares, in another order: it may
    /// neither drop one the model admits nor invent one it does not.
    #[test]
    fn a_stated_enum_order_lists_exactly_the_values_the_model_declares() {
        for (declared, stated) in STATED_ENUM_VALUE_SETS {
            let mut sorted_declared: Vec<&str> = declared.to_vec();
            sorted_declared.sort_unstable();
            let mut sorted_stated: Vec<&str> = stated.to_vec();
            sorted_stated.sort_unstable();
            assert_eq!(
                sorted_stated, sorted_declared,
                "case {declared:?}: expected the stated order to list the declared value \
                 set, got {stated:?}"
            );
        }
    }

    /// The nested set comes off the model's own schemas, in the order the service states
    /// them, for every collection of constrained scalars this model declares — including
    /// the two nested inside a structure, which are looked up by their own member name.
    #[test]
    fn an_element_set_is_read_off_the_model_for_every_constrained_collection() {
        for (case, collection, expected) in [
            (
                "a tag key, whose element shape declares a length and a pattern",
                "tagKeys",
                element_set_requirement(&[
                    requirement(ViolationKind::MaxLength(128)),
                    requirement(ViolationKind::MinLength(1)),
                    requirement(ViolationKind::Pattern(
                        r"([\p{L}\p{Z}\p{N}_.:/=+\-@]+)".to_string(),
                    )),
                ]),
            ),
            (
                "a provision state, whose element shape declares the enum value set",
                "provisionStates",
                element_set_requirement(&[requirement(ViolationKind::EnumValue(
                    STATED_ENUM_VALUE_SETS[0]
                        .1
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect(),
                ))]),
            ),
            (
                "a security group id, nested in the managed instance",
                "managedInstance.securityGroupIds",
                element_set_requirement(&[requirement(ViolationKind::Pattern(
                    "sg-[0-9a-zA-Z]{1,63}".to_string(),
                ))]),
            ),
            (
                "a security group id, nested in a network interface of the same create",
                "managedInstance.networkInterfaces.1.member.groups",
                element_set_requirement(&[requirement(ViolationKind::Pattern(
                    "sg-[0-9a-zA-Z]{1,63}".to_string(),
                ))]),
            ),
        ] {
            let actual = element_set(collection);
            assert_eq!(
                actual.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // A member this model declares no element constraints for keeps the framework's
        // own per-element clause: a list of structures (whose members carry their own
        // paths), and a member that is not a collection at all.
        for (case, collection) in [
            ("a list of structures", "tags"),
            ("a scalar member", "workspaceInstanceId"),
        ] {
            let actual = element_set(collection);
            assert_eq!(
                actual, None,
                "case {case:?}: expected no element set, got {actual:?}"
            );
        }
    }
}
