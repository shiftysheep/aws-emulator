// SPDX-License-Identifier: CC0-1.0

//! The step that resolves the ROLE a request hands this service, and how it refuses a value
//! that names none.
//!
//! ## The rule
//!
//! `RoleArn` is "the ARN of the IAM role for Cloud Control API to use when performing this
//! resource operation" (`CreateResource$RoleArn`): the value is not a datum the request
//! describes a resource with, it is a role this service has to perform authorization on before
//! it can carry the operation out as it. WHICH of the two steps judges a value is decided by
//! whether the value can be READ as an Amazon Resource Name at all ([`reads_as_an_arn`]):
//!
//! * a value that reads as one names an identity, so whether that identity is a ROLE is a
//!   question about the value's form, and it is answered where every other member's form is —
//!   at the front door, by the aggregate constraint report naming the member, the requirement
//!   and the expression the member declares ([`crate::service`]). A caller is pointed at the
//!   field it has to correct;
//! * a value that reads as no ARN names no identity to report a form violation about, so it is
//!   carried to the step that resolves the role, which refuses it — HTTP 400, with the sentence
//!   this service states for a role it could not perform authorization on
//!   ([`failed_authorization_message`]), echoing the value the request carried.
//!
//! A value past the `@length` MAXIMUM is refused by the door with that one clause whichever of
//! the two it is, because the ceiling on how much input the service reads for a member is
//! applied whatever the member means ([`crate::service`]).
//!
//! Why the FORM of the value and not its LENGTH: a value too short for the member's declared
//! minimum is also short of the ARN format's fields, so the two readings answer the recorded
//! values alike; the form is what either step can act on, because the question each of them
//! answers is about an identity — one names an identity whose kind the form decides, the other
//! names none at all — where a character count is about neither, and a value of any length can
//! be an ARN or not. A recording that tells the two apart (a long value carrying no ARN fields,
//! or a short value carrying all of them) is what this reading would have to be revisited on.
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
//! The front door passes a request whose `RoleArn` reads as no ARN THROUGH its constraint walk
//! for this member ([`crate::service`]), which is what lets such a value reach here at all; one
//! that reads as an ARN it refuses itself, with the member's own clause.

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

/// Whether `value` reads as an Amazon Resource Name at all — the six colon-separated fields of
/// that format, the first of them literally `arn`
/// ([`::service_common::arn::parse`], the tree's ONE reading of the form).
///
/// This is what decides WHICH of the two steps judges a value handed over as a role: a value
/// that reads as one names an identity, whose form the door holds to the member's declared
/// expression, and one that reads as none names no identity to state a form clause about and is
/// resolved by the authorization step instead (see the module docs).
///
/// Published beside the two readings of this member it divides, so a caller of either can ask
/// the same question of a value the request carried.
#[must_use]
pub fn reads_as_an_arn(value: &str) -> bool {
    ::service_common::arn::parse(value).is_some()
}

/// Whether a `RoleArn` of `value` is the authorization step's to resolve rather than the door's
/// to report a constraint clause about: it names no role of the published form, and it reads as
/// no ARN at all.
///
/// The ONE division between the two steps, asked by both of them — by the door, of the value a
/// clause about this member would quote ([`crate::service`]), and by the step itself
/// ([`failed_authorization`]).
#[must_use]
pub fn resolved_by_the_authorization_step(value: &str) -> bool {
    !names_a_role(value) && !reads_as_an_arn(value)
}

/// Why this service could not perform authorization on the role `role_arn` names, or `None`
/// where the request hands over no role or hands over one that names a role (see the module
/// docs for what this step does NOT answer).
///
/// `role_arn` is the `RoleArn` the request carried, as the framework bound it: `None` for a
/// request that names no role, and `Some("")` for one that names an empty value, which hands
/// over a role this service can no more authorize than any other value this step resolves.
///
/// A value that READS as an ARN and still names no role is the door's to state a clause about,
/// so this step answers nothing about it ([`resolved_by_the_authorization_step`]); such a
/// request never reaches a handler at all, because the door refuses it with that clause before
/// the operation's own sequence is reached.
#[must_use]
pub fn failed_authorization(role_arn: Option<&str>) -> Option<String> {
    role_arn
        .filter(|role_arn| resolved_by_the_authorization_step(role_arn))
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

    /// Which step a `RoleArn` is judged by, as a row states it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Judged {
        /// The value names a role of the published form, so neither step refuses it.
        NamesARole,
        /// The value reads as an ARN and names no role: the DOOR states the member's own
        /// constraint clause about it, so this step answers nothing.
        AtTheDoor,
        /// The value reads as no ARN at all: this step refuses it, in its own sentence.
        ByThisStep,
    }

    /// RULE: a `RoleArn` that reads as no ARN at all is refused by this step, in the sentence
    /// that step states, echoing the value the request carried; a value that READS as an ARN is
    /// left to the door's constraint report whether or not it names a role, and a value that
    /// names a role of the published form reaches the work.
    ///
    /// The rows differ along what the two readings decide: how many of the ARN format's fields
    /// the value carries and which of them are empty, the ARN's partition, its account segment,
    /// the identity its resource section names, the length of the whole value (shorter than the
    /// member's declared minimum, and longer than any ARN of the form), a value that is no ARN
    /// at all, an empty value and no value — plus a line terminator in each place one can sit,
    /// which the expression's `.` does not match.
    #[test]
    fn a_value_reading_as_no_arn_is_refused_by_the_authorization_step() {
        let role = "arn:aws:iam::123456789012:role/cloud-control";
        // (case, the RoleArn the request carried, which step judges it)
        let mut rows: Vec<(String, Option<String>, Judged)> = vec![
            (
                "a role ARN of this account".to_string(),
                Some(role.to_string()),
                Judged::NamesARole,
            ),
            (
                "a role ARN of another partition".to_string(),
                Some("arn:aws-us-gov:iam::123456789012:role/cc".to_string()),
                Judged::NamesARole,
            ),
            (
                "a role ARN with a path".to_string(),
                Some("arn:aws:iam::123456789012:role/service-role/cc".to_string()),
                Judged::NamesARole,
            ),
            (
                "a role ARN past the member's declared maximum, which the DOOR's own ceiling is \
                 what refuses"
                    .to_string(),
                Some(format!("arn:aws:iam::123456789012:role/{}", "n".repeat(4096))),
                Judged::NamesARole,
            ),
            (
                "an ARN whose account is not twelve digits".to_string(),
                Some("arn:aws:iam::12345:role/cc".to_string()),
                Judged::AtTheDoor,
            ),
            (
                "an ARN naming no role at all".to_string(),
                Some("arn:aws:iam::123456789012:user/cc".to_string()),
                Judged::AtTheDoor,
            ),
            (
                "an ARN naming another vendor's resource".to_string(),
                Some("arn:aws:s3:::bucket/key".to_string()),
                Judged::AtTheDoor,
            ),
            (
                "an ARN whose resource section names nothing after the role segment".to_string(),
                Some("arn:aws:iam::123456789012:role/".to_string()),
                Judged::AtTheDoor,
            ),
            (
                "an ARN shorter than the member's declared minimum, carrying five fields"
                    .to_string(),
                Some("arn:aws:iam::role/x".to_string()),
                Judged::ByThisStep,
            ),
            (
                "a value carrying the fields of an ARN with no partition".to_string(),
                Some("arn::iam::123456789012:role/cc".to_string()),
                Judged::ByThisStep,
            ),
            (
                "a value carrying the fields of an ARN with an empty resource section"
                    .to_string(),
                Some("arn:aws:iam::123456789012:".to_string()),
                Judged::ByThisStep,
            ),
            (
                "a value whose first field is not the literal the format opens with".to_string(),
                Some("brn:aws:iam::123456789012:role/cc".to_string()),
                Judged::ByThisStep,
            ),
            (
                "a value that is no ARN".to_string(),
                Some("cloud-control".to_string()),
                Judged::ByThisStep,
            ),
            (
                // Longer than the ceiling a clause restores a value up to
                // (`service_common::validation::MAX_RESTORED_ECHO`, 16 KiB), so the step's own
                // reading of the value is what decides it whatever a clause could have quoted.
                "a value that is no ARN, past the ceiling a clause quotes a value up to"
                    .to_string(),
                Some("n".repeat(16 * 1024 + 1)),
                Judged::ByThisStep,
            ),
            (
                "an empty value".to_string(),
                Some(String::new()),
                Judged::ByThisStep,
            ),
            ("no role at all".to_string(), None, Judged::NamesARole),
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
                    Judged::AtTheDoor,
                ));
            }
        }

        for (case, role_arn, judged) in rows {
            let refusal = failed_authorization(role_arn.as_deref());
            assert_eq!(
                refusal.is_some(),
                judged == Judged::ByThisStep,
                "case {case:?}: expected {judged:?}, got {refusal:?}"
            );
            if let Some(role_arn) = role_arn.as_deref() {
                assert_eq!(
                    names_a_role(role_arn),
                    judged == Judged::NamesARole,
                    "case {case:?}: expected {judged:?} from the published form"
                );
            }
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
