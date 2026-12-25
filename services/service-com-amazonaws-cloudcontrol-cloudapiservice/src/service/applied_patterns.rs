// SPDX-License-Identifier: CC0-1.0

//! The REQUIREMENT a modelled `@pattern` of this model states where the engine the
//! framework's boundary applies it with reads its text more widely than the validator in
//! front of this service does.
//!
//! ## The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit
//! is refused in the input-validation plane — the constraint envelope naming the member and
//! quoting the expression — before anything the request names is resolved and before any
//! handler is asked. A Smithy `@pattern` is an ECMA-262 regular expression, and there a `.`
//! matches every character EXCEPT a line terminator: a line feed, a carriage return, a line
//! separator or a paragraph separator. So a value carrying one of those cannot be matched by
//! a `.` of such an expression, however many characters it has.
//!
//! ## Why a class and not the expression's text
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate, whose `.`
//! excludes the line FEED alone (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`, read-only from here), and the
//! look-around-capable engine behind [`::service_common::unapplied_patterns`] compiles every
//! expression with the flag that makes a `.` match a line terminator too. Either way a value
//! carrying a carriage return, a line separator or a paragraph separator satisfies an
//! expression whose `.` had to match it, travels past the boundary and is answered from a
//! state lookup — a different error class and a diagnostic naming the wrong thing.
//!
//! So the requirement those expressions state is applied as the class it is — a pass over the
//! value ([`::service_common::unapplied_patterns::AdmittedValues`]) — through the shared entry
//! point for a requirement a validator applies and a published expression leaves unenforced
//! ([`::service_common::unapplied_patterns::violations_outside_the_applied_class`]). Nothing
//! about the refusal is this module's: the clause quotes the member's DECLARED expression, and
//! the envelope, the error code and the status stay the framework's and
//! [`super::element_refusals`]'s.
//!
//! ## Which expressions are here
//!
//! The ones this model writes a `.` in, and only those: in each of them the `.` is the one
//! atom that could match a line terminator at all — every other atom is a literal or a digit
//! class — so the class each states is its own text as the boundary compiles it, with a value
//! carrying a line terminator excluded. An expression this model writes no `.` in
//! (`^[-A-Za-z0-9+/=]+$`, `^[A-Za-z0-9]{2,64}::…$`, `^[A-Za-z0-9-]+$`) admits no line
//! terminator in the first place, and one whose class NAMES every character (`^[\s\S]*$`, the
//! expression a resource model and a patch document declare) admits one deliberately: neither
//! is touched here.

use ::service_common::unapplied_patterns::AdmittedValues;

use crate::state::reads_as_a_single_line;

/// The expression a resource REFERENCE and a continuation token declare: one or more
/// characters.
///
/// Declared by `Identifier` and `HandlerNextToken`
/// (`smithy_query(query="shape",shape="Identifier,HandlerNextToken")`), so one entry covers
/// `GetResource$Identifier`, `UpdateResource$Identifier`, `DeleteResource$Identifier` and
/// `ListResources$NextToken`.
const ANY_NON_EMPTY_VALUE: &str = "^.+$";

/// The expression the role a resource operation is carried out under declares: an IAM role ARN
/// of a twelve-digit account.
///
/// Declared by `RoleArn` (`smithy_query(query="shape",shape="RoleArn")`), carried by every
/// operation of this service that names one — read from the step that resolves that role
/// ([`crate::state::ROLE_ARN_PATTERN`]), so the form the door reads and the form a role has to
/// have to be one are the same text.
const ROLE_ARN: &str = crate::state::ROLE_ARN_PATTERN;

/// Which values the requirement `declared` states admits, or `None` for an expression this
/// service leaves to the engines that compile it.
///
/// Keyed by the expression's own text, so the class answered for a member is the one its model
/// declares and a member whose expression is not among these is untouched. The reading itself —
/// the expression's own text with its `.` matching no line terminator — is
/// [`reads_as_a_single_line`], held beside the step that needs the same reading of `RoleArn` to
/// decide whether a value names a role at all. Both expressions above are ones the LINEAR-TIME
/// engine compiles, so a caller's value buys that engine's own match and one pass over its
/// characters, and never a backtracking search.
pub(super) fn applied_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        ANY_NON_EMPTY_VALUE => Some(|value| reads_as_a_single_line(ANY_NON_EMPTY_VALUE, value)),
        ROLE_ARN => Some(crate::state::names_a_role),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the class answered for a declared expression is that expression with its `.`
    /// matching no line terminator — so a value is admitted exactly when the expression's own
    /// text accounts for it and it carries none of the four.
    ///
    /// The rows span what each expression decides and each line terminator ECMA-262 names,
    /// carried in each place one can sit: a value that is nothing but the terminator, one
    /// ending with it and one carrying it inside — plus the characters a reader might take for
    /// line breaks and that grammar does not (a tab, a vertical tab, a form feed, the
    /// next-line character U+0085).
    #[test]
    fn each_declared_expression_admits_a_single_line_value_alone() {
        let role = "arn:aws:iam::123456789012:role/cloud-control";
        // (case, the declared expression, the value, whether the class admits it)
        let mut rows: Vec<(String, &str, String, bool)> = vec![
            (
                "a plain identifier".to_string(),
                ANY_NON_EMPTY_VALUE,
                "/orders/v2".to_string(),
                true,
            ),
            (
                "an identifier of one character".to_string(),
                ANY_NON_EMPTY_VALUE,
                "x".to_string(),
                true,
            ),
            (
                "no identifier at all".to_string(),
                ANY_NON_EMPTY_VALUE,
                String::new(),
                false,
            ),
            (
                "an identifier with a tab, which is no line terminator".to_string(),
                ANY_NON_EMPTY_VALUE,
                "orders\tv2".to_string(),
                true,
            ),
            (
                "an identifier with the next-line character, which ECMA-262 does not name"
                    .to_string(),
                ANY_NON_EMPTY_VALUE,
                "orders\u{0085}v2".to_string(),
                true,
            ),
            (
                "an identifier with a vertical tab and a form feed".to_string(),
                ANY_NON_EMPTY_VALUE,
                "orders\u{000B}\u{000C}v2".to_string(),
                true,
            ),
            ("a role ARN".to_string(), ROLE_ARN, role.to_string(), true),
            (
                "a role ARN of another partition".to_string(),
                ROLE_ARN,
                "arn:aws-us-gov:iam::123456789012:role/cc".to_string(),
                true,
            ),
            (
                "a role ARN whose account is not twelve digits".to_string(),
                ROLE_ARN,
                "arn:aws:iam::12345:role/cc".to_string(),
                false,
            ),
            (
                "a value that is no ARN at all".to_string(),
                ROLE_ARN,
                "cloud-control".to_string(),
                false,
            ),
        ];
        // Every line terminator, in every place it can sit in a value the expression would
        // otherwise admit.
        for (name, terminator) in [
            ("a line feed", '\n'),
            ("a carriage return", '\r'),
            ("a line separator", '\u{2028}'),
            ("a paragraph separator", '\u{2029}'),
        ] {
            for (place, identifier, arn) in [
                (
                    "as the whole value",
                    terminator.to_string(),
                    terminator.to_string(),
                ),
                (
                    "at the end",
                    format!("/orders/v2{terminator}"),
                    format!("{role}{terminator}"),
                ),
                (
                    "inside",
                    format!("/orders{terminator}/v2"),
                    format!("arn:aws{terminator}:iam::123456789012:role/cc"),
                ),
            ] {
                rows.push((
                    format!("an identifier carrying {name} {place}"),
                    ANY_NON_EMPTY_VALUE,
                    identifier,
                    false,
                ));
                rows.push((
                    format!("a role ARN carrying {name} {place}"),
                    ROLE_ARN,
                    arn,
                    false,
                ));
            }
        }

        for (case, declared, value, expected) in rows {
            let class = applied_class(declared)
                .unwrap_or_else(|| panic!("case {case:?}: expected {declared:?} to state a class"));
            let admitted = class(&value);
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected the class of {declared:?} to admit {value:?} \
                 {expected}, got {admitted}"
            );
        }
    }

    /// RULE: the class is answered for the expressions this model writes a `.` in and for no
    /// other, so an expression that admits every character keeps admitting one.
    #[test]
    fn an_expression_with_no_dot_states_no_class_of_its_own() {
        for declared in [
            // The token and type-name expressions, whose classes name no line terminator.
            "^[-A-Za-z0-9+/=]+$",
            "^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}$",
            "^[A-Za-z0-9-]+$",
            // The expression a resource model and a patch document declare, whose class names
            // every character there is.
            r"^[\s\S]*$",
        ] {
            assert!(
                applied_class(declared).is_none(),
                "expression {declared:?}: expected no class of this service's own"
            );
        }
    }
}
