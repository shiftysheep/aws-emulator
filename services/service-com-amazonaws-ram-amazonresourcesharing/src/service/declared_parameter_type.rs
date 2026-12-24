// SPDX-License-Identifier: CC0-1.0

//! The TYPE of a template parameter declaration, refused in this service's own words.
//!
//! # The rule
//!
//! An operation that declares the template parameters of a managed permission version
//! refuses a declaration typed outside the value set the model admits by naming THAT
//! declaration — its own `name` and the type it carried — and the types that are admitted,
//! under the input-parameter error class every operation of this service declares. A
//! refusal keyed to a member PATH cannot say which declaration of a multi-parameter list
//! the service objected to, and the caller's job is to fix that one entry.
//!
//! The sentence itself, and the value set it lists, belong to the state module that owns
//! every rule about a declaration
//! ([`crate::state::invalid_template_parameter_type_message`]), so the two operations that
//! take declarations word one refusal.
//!
//! # Why a seam in front of the request walk
//!
//! The declaration's type targets an enumerated shape, so the walk that refuses a value
//! outside its value set is model-driven and runs inside the framework's own
//! deserialize -> validate -> handle -> serialize sequence, before any handler is reached —
//! and that walk is handed one violation at a time, so it can name the offending member's
//! path but never the `name` its sibling member carried. The only layer that can state the
//! declaration is one that holds the whole request: a handler. So a request the walk
//! refuses for nothing but a declaration's type is served PAST that walk, through the same
//! three steps the framework's own sequence runs
//! ([`service_common::past_the_walk`]), and the handler applies the rule.
//!
//! Nothing is relaxed: the enum is still enforced, by the handler, with the same value set
//! the walk checks against; and a request that breaks any OTHER modelled requirement —
//! including the declared `@length` of the declaration list itself — keeps the refusal the
//! walk raises for it.
//!
//! The seam that serves such a request is [`super::served_past_the_walk`]; this module is the
//! one judgement it is registered with for the two operations that take declarations.

use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::{Violation, ViolationKind};

/// The member a request carries its template parameter declarations in, as the model
/// declares it on both operations that take them
/// (`CreatePermissionRequest$permissionTemplateParameters` and the same member of
/// `CreatePermissionVersionRequest`).
const DECLARATION_LIST_MEMBER: &str = "permissionTemplateParameters";

/// The member of one declaration that names its type
/// (`PermissionTemplateParameterDeclaration$type`).
const DECLARED_TYPE_MEMBER: &str = "type";

/// Whether `violation` is the one requirement a handler of this service states for itself:
/// the value set of the type of one template parameter declaration.
///
/// Keyed on the member path and the CLASS of violation alone, so every other requirement of
/// that member, every other member of a declaration, and the declaration list's own
/// declared length keep the refusal the walk raises.
pub(super) fn stated_by_the_handler(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::EnumValue(_))
        && declares_a_parameter_type(&violation.path)
}

/// Whether `violation_path` addresses the type of one element of the declaration list.
///
/// The path is spelled by the framework — a member in lowerCamel, a list element as its
/// 1-based position and the collection step — and is compared against that same spelling
/// ([`path`]) rather than against a second rendering of it written out here.
fn declares_a_parameter_type(violation_path: &str) -> bool {
    let Some((holder, element)) = violation_path.split_once('.') else {
        return false;
    };
    if holder != path::member(DECLARATION_LIST_MEMBER) {
        return false;
    }
    let Some(position) = element
        .split('.')
        .next()
        .and_then(|position| position.parse::<usize>().ok())
    else {
        return false;
    };
    element == path::join(&[path::element(position), path::member(DECLARED_TYPE_MEMBER)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("NUMBER".to_string()),
            sensitive: false,
        }
    }

    /// The value set the walk reports for the declaration's type.
    fn admitted() -> ViolationKind {
        ViolationKind::EnumValue(
            crate::ops::types::PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
        )
    }

    /// RULE: only the value set of a DECLARATION's type is left to the handler — at any
    /// position of the declaration list — and every other requirement of that member, of
    /// the declaration's other members, of the list itself and of every other member of
    /// either operation keeps the walk's own refusal.
    #[test]
    fn only_a_declared_types_value_set_is_left_to_the_handler() {
        let cases: Vec<(&str, Violation, bool)> = vec![
            (
                "the first declaration's type outside the value set",
                violation("permissionTemplateParameters.1.member.type", admitted()),
                true,
            ),
            (
                "a later declaration's type outside the value set",
                violation("permissionTemplateParameters.7.member.type", admitted()),
                true,
            ),
            (
                "the hundredth declaration's type outside the value set",
                violation("permissionTemplateParameters.100.member.type", admitted()),
                true,
            ),
            (
                "a declaration's name past a length the model declared for it",
                violation(
                    "permissionTemplateParameters.1.member.name",
                    ViolationKind::MaxLength(256),
                ),
                false,
            ),
            (
                "more declarations than the list admits",
                violation(
                    "permissionTemplateParameters",
                    ViolationKind::MaxLength(100),
                ),
                false,
            ),
            (
                "a declaration's type reported at the list rather than at an element",
                violation("permissionTemplateParameters.type", admitted()),
                false,
            ),
            (
                "a value set of some other member of this service",
                violation("permissionType", admitted()),
                false,
            ),
            (
                "the permission name outside its declared pattern",
                violation("name", ViolationKind::Pattern(r"[\w.-]*".to_string())),
                false,
            ),
            (
                "the permission name past its declared maximum",
                violation("name", ViolationKind::MaxLength(36)),
                false,
            ),
            (
                "a required member the request left out",
                violation("policyTemplate", ViolationKind::MissingRequiredMember),
                false,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = stated_by_the_handler(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected stated_by_the_handler == {expected}, got {actual}"
            );
        }
    }
}
