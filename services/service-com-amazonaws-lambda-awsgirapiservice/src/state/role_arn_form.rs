// SPDX-License-Identifier: CC0-1.0

//! What Lambda's own ARN READER requires of a function's execution `Role`, and the refusal a
//! value it cannot construct an ARN from gets.
//!
//! # The rule
//!
//! "To create a function, you need a deployment package and an execution role": the `Role` a
//! function is created or updated with is an ARN Lambda READS, to find the role it assumes to
//! run the function. That reader holds every ARN it is handed to one ceiling —
//! [`MAX_PARSED_ARN_LEN`] characters, the same one an event source mapping's ARN-valued
//! parameter is held to (`super::event_source_request::ARN_PARAMETER_MAX_LENGTH`) — and a
//! longer value is one it cannot construct an ARN object from at all. That is a fault of the
//! VALUE rather than a constraint of the member, so it is the modelled
//! `InvalidParameterValueException` naming what the reader could not do
//! ([`unreadable_role_arn_refusal`]), and not the validation clause a member's own bound
//! earns.
//!
//! The member's own bound is the model's and nothing else: `RoleArn` is
//! `@length(min: 0, max: 10000)` (`smithy_query(query="shape", shape="RoleArn")`), so a value
//! past THAT is the request-boundary walk's own `ValidationException` — the envelope over the
//! clause naming the member and the modelled maximum — which the walk raises before any
//! handler runs. The two gates are different numbers with different error classes, and a
//! client distinguishing a value no reader can parse from a value outside the member's schema
//! reads which from the class.
//!
//! A value the reader DOES construct an ARN from is then the role itself: whether this account
//! could hold it at all (`super::names_no_holdable_role`) and whether this service may assume
//! it (`super::execution_role_is_unassumable`), both of which are refused with the sentence
//! Lambda words from the fact that it could not assume the role
//! (`super::ROLE_NOT_ASSUMABLE_MESSAGE`).

/// The most characters Lambda's ARN reader constructs an ARN from.
///
/// The same ceiling that reader applies to every ARN it is handed, which this crate already
/// states for an event source mapping's ARN-valued parameter
/// (`super::event_source_request::ARN_PARAMETER_MAX_LENGTH`, recorded from a refusal of one
/// past it), read from there rather than restated so the two doors cannot come to name two
/// ceilings.
pub const MAX_PARSED_ARN_LEN: usize = super::event_source_request::ARN_PARAMETER_MAX_LENGTH;

/// The refusal a `Role` no ARN can be constructed from gets, or `None` for a value the reader
/// reads.
///
/// The sentence names what failed and why — the reader could not construct an ARN object from
/// the role ARN, because an ARN is at most [`MAX_PARSED_ARN_LEN`] characters — and then carries
/// the value the request sent, held to the ceiling every clause of this service quotes a value
/// up to (`service_common::validation::quoted_echo_up_to`), so one request cannot draw an
/// unbounded message. The CHECK is made against the value the caller sent, never against that
/// rendering.
///
/// It is a fact of the REQUEST, so every operation that takes a `Role` asks it before anything
/// is looked up or written, and answers it with the modelled
/// `InvalidParameterValueException`.
#[must_use]
pub fn unreadable_role_arn_refusal(role_arn: &str) -> Option<String> {
    (role_arn.chars().count() > MAX_PARSED_ARN_LEN).then(|| {
        format!(
            "Could not construct arn object from role arn. Error : ARNs must be at most \
             {MAX_PARSED_ARN_LEN}: {}",
            ::service_common::validation::quoted_echo_up_to(
                role_arn,
                crate::service::LARGEST_QUOTED_VALUE_BYTES
            )
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `Role` longer than the ARN reader's ceiling is refused with the sentence naming
    /// what the reader could not do and the value it was handed; one at the ceiling or shorter
    /// is read, whatever it says.
    ///
    /// The rows span what the rule generalises over: the length either side of the ceiling and
    /// at it, a value that is no ARN at all, and a value whose characters are multi-byte (the
    /// ceiling counts CHARACTERS, as every bound of this service's own does).
    #[test]
    fn a_role_past_the_readers_ceiling_is_refused_and_one_inside_it_is_read() {
        let prefix = "arn:aws:iam::000000000000:role/";
        let padded = |characters: usize| -> String {
            format!("{prefix}{}", "r".repeat(characters - prefix.chars().count()))
        };
        // (case, the role the request states, whether the reader refuses it)
        let rows: &[(&str, String, bool)] = &[
            ("an ordinary role ARN", format!("{prefix}lambda-exec"), false),
            ("a role at the reader's ceiling", padded(MAX_PARSED_ARN_LEN), false),
            (
                "one character past the ceiling",
                padded(MAX_PARSED_ARN_LEN + 1),
                true,
            ),
            (
                "far past the ceiling",
                padded(MAX_PARSED_ARN_LEN * 2),
                true,
            ),
            ("a value that is no ARN at all", "lambda-exec".to_string(), false),
            (
                // The ceiling counts characters: this many two-byte characters is twice as
                // many BYTES and still inside it.
                "a value of multi-byte characters inside the ceiling",
                "é".repeat(MAX_PARSED_ARN_LEN),
                false,
            ),
            (
                "a value of multi-byte characters past the ceiling",
                "é".repeat(MAX_PARSED_ARN_LEN + 1),
                true,
            ),
        ];
        for (case, role, refused) in rows {
            let stated = unreadable_role_arn_refusal(role);
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused = {refused}, got {stated:?}"
            );
            if let Some(message) = stated {
                let expected_head = format!(
                    "Could not construct arn object from role arn. Error : ARNs must be at \
                     most {MAX_PARSED_ARN_LEN}: "
                );
                assert!(
                    message.starts_with(&expected_head),
                    "case {case:?}: expected the sentence to open {expected_head:?}, got \
                     {message:?}"
                );
                assert!(
                    message.ends_with(
                        ::service_common::validation::quoted_echo_up_to(
                            role,
                            crate::service::LARGEST_QUOTED_VALUE_BYTES
                        )
                        .as_ref()
                    ),
                    "case {case:?}: expected the sentence to carry the value the request \
                     sent, got {message:?}"
                );
            }
        }
    }
}
