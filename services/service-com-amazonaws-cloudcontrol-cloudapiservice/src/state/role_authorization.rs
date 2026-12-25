// SPDX-License-Identifier: CC0-1.0

//! The step that resolves the ROLE a request hands this service, and how it refuses a value
//! that names none.
//!
//! ## The rule
//!
//! `RoleArn` is "the ARN of the IAM role for Cloud Control API to use when performing this
//! resource operation" (`CreateResource$RoleArn`): the value is not a datum the request
//! describes a resource with, it is a role this service has to perform authorization on before
//! it can carry the operation out as it. So the value is taken to THAT step rather than judged
//! by the front door's modelled-constraint report, and a value that names no role of the form
//! the member publishes is refused there — HTTP 400, with the sentence this service states for
//! a role it could not perform authorization on ([`failed_authorization_message`]), echoing the
//! ARN the request carried.
//!
//! RECORDED behaviour: a request carrying a `RoleArn` shorter than the `@length` minimum and
//! outside the `@pattern` the member declares is answered with that sentence and not with the
//! aggregate constraint report, so neither of those two requirements is applied to this member
//! on the wire; a value past the `@length` MAXIMUM is refused by the door with that one clause,
//! because the ceiling on how much input the service reads for a member is applied whatever the
//! member means ([`crate::service`]). The difference matters to a caller: a constraint report
//! says "reformat the ARN", the authorization sentence says "this service could not assume that
//! role", which is the remediation a client of this API acts on.
//!
//! The requests this step says nothing about are the ones it has no evidence about: a request
//! naming NO role is carried out with the caller's own credentials (`RoleArn` is optional), and
//! a role of the published form that this account holds no record of may belong to another
//! account — what the documents in force on a role it DOES hold let the work do is a different
//! question, asked where the work falls due ([`super::native::RolePermissions`]).
//!
//! ## Where it is applied
//!
//! At the head of every operation of this service whose input declares the member —
//! `CreateResource`, `UpdateResource`, `DeleteResource`, `GetResource` and `ListResources`
//! (`smithy_query(query="shape",shape="CreateResourceInput,UpdateResourceInput,\
//! DeleteResourceInput,GetResourceInput,ListResourcesInput")`) — with no store locked and
//! before anything the request names is resolved, so a refused call reads and writes nothing.
//! The front door passes such a request THROUGH its constraint walk for this member
//! ([`crate::service`]), which is what lets the value reach here at all.

/// The ARN form the model publishes for this member: an IAM role of a twelve-digit account
/// (`smithy_query(query="shape",shape="RoleArn")`, `@pattern`).
///
/// Held here, beside the step that resolves the role, because this is the form a value has to
/// have to NAME one — and read from here by the front door's reading of the same expression
/// ([`crate::service`]), so the two cannot state different forms.
pub const ROLE_ARN_PATTERN: &str = "^arn:.+:iam::[0-9]{12}:role/.+$";

/// The characters an ECMA-262 `.` does not match: the four line terminators that grammar
/// names — a line feed, a carriage return, a line separator and a paragraph separator.
const LINE_TERMINATORS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

/// Whether `value` satisfies `declared` read as the validator in FRONT of this service reads
/// it: the expression's own text, with its `.` matching no line terminator.
///
/// Two independent reads and no expression of its own: the text is the MODEL's, held to by the
/// same engines every other request of this tree is held to
/// ([`::service_common::unapplied_patterns::modelled_pattern_admits`]), and the one thing those
/// engines read more widely is what a `.` reaches, which is a linear pass over the value
/// ([`LINE_TERMINATORS`]).
///
/// Published because TWO readings of one requirement need it: the class the front door applies
/// for an expression this model writes a `.` in, and the form this step needs a value to have
/// to name a role at all.
#[must_use]
pub fn reads_as_a_single_line(declared: &'static str, value: &str) -> bool {
    !value.chars().any(|held| LINE_TERMINATORS.contains(&held))
        && ::service_common::unapplied_patterns::modelled_pattern_admits(declared, value)
}

/// Whether `value` names a role this service could perform authorization on: the ARN form the
/// member publishes, read the way the validator in front of this service reads it.
#[must_use]
pub fn names_a_role(value: &str) -> bool {
    reads_as_a_single_line(ROLE_ARN_PATTERN, value)
}

/// Why this service could not perform authorization on the role `role_arn` names, or `None`
/// where the request hands over no role or hands over one that names a role (see the module
/// docs for what this step does NOT answer).
///
/// `role_arn` is the `RoleArn` the request carried, as the framework bound it: `None` for a
/// request that names no role, and `Some("")` for one that names an empty value, which hands
/// over a role this service can no more authorize than any other value outside the form.
#[must_use]
pub fn failed_authorization(role_arn: Option<&str>) -> Option<String> {
    role_arn
        .filter(|role_arn| !names_a_role(role_arn))
        .map(failed_authorization_message)
}

/// How this service states a role it could not perform authorization on: its fixed text around
/// the ARN the REQUEST carried, echoed as it was sent.
fn failed_authorization_message(role_arn: &str) -> String {
    format!("Failed to perform authorization on role [{role_arn}]")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `RoleArn` the published form does not admit is refused by this step, in the
    /// sentence that step states, whatever the value is; one the form admits and a request
    /// naming no role reach the work.
    ///
    /// The rows differ along what the form decides: the ARN's partition, the account segment,
    /// the length of the whole value (shorter than the member's declared minimum, and longer
    /// than any ARN of the form), a value that is no ARN at all, an empty value and no value —
    /// plus a line terminator in each place one can sit, which the expression's `.` does not
    /// match.
    #[test]
    fn a_value_that_names_no_role_is_refused_by_the_authorization_step() {
        let role = "arn:aws:iam::123456789012:role/cloud-control";
        // (case, the RoleArn the request carried, whether it names a role)
        let mut rows: Vec<(String, Option<String>, bool)> = vec![
            (
                "a role ARN of this account".to_string(),
                Some(role.to_string()),
                true,
            ),
            (
                "a role ARN of another partition".to_string(),
                Some("arn:aws-us-gov:iam::123456789012:role/cc".to_string()),
                true,
            ),
            (
                "a role ARN with a path".to_string(),
                Some("arn:aws:iam::123456789012:role/service-role/cc".to_string()),
                true,
            ),
            (
                "a role ARN past the member's declared maximum, which the DOOR's own ceiling is \
                 what refuses"
                    .to_string(),
                Some(format!("arn:aws:iam::123456789012:role/{}", "n".repeat(4096))),
                true,
            ),
            (
                "an ARN whose account is not twelve digits".to_string(),
                Some("arn:aws:iam::12345:role/cc".to_string()),
                false,
            ),
            (
                "an ARN naming no role at all".to_string(),
                Some("arn:aws:iam::123456789012:user/cc".to_string()),
                false,
            ),
            (
                "an ARN shorter than the member's declared minimum".to_string(),
                Some("arn:aws:iam::role/x".to_string()),
                false,
            ),
            (
                "a value that is no ARN".to_string(),
                Some("cloud-control".to_string()),
                false,
            ),
            ("an empty value".to_string(), Some(String::new()), false),
            ("no role at all".to_string(), None, true),
        ];
        for (name, terminator) in [
            ("a line feed", '\n'),
            ("a carriage return", '\r'),
            ("a line separator", '\u{2028}'),
            ("a paragraph separator", '\u{2029}'),
        ] {
            for (place, value) in [
                ("at the end", format!("{role}{terminator}")),
                (
                    "inside",
                    format!("arn:aws:iam::123456789012:role/cloud{terminator}control"),
                ),
            ] {
                rows.push((
                    format!("a role ARN carrying {name} {place}"),
                    Some(value),
                    false,
                ));
            }
        }

        for (case, role_arn, authorized) in rows {
            let refusal = failed_authorization(role_arn.as_deref());
            assert_eq!(
                refusal.is_none(),
                authorized,
                "case {case:?}: expected the step to authorize {authorized}, got {refusal:?}"
            );
            if let (Some(refusal), Some(role_arn)) = (refusal.as_ref(), role_arn.as_ref()) {
                let expected = format!("Failed to perform authorization on role [{role_arn}]");
                assert_eq!(
                    refusal, &expected,
                    "case {case:?}: expected {expected:?}, got {refusal:?}"
                );
            }
        }
    }
}
