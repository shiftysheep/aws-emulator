// SPDX-License-Identifier: CC0-1.0

//! The INVITE MESSAGE a pool writes for the users an administrator creates, held to the
//! classes Amazon Cognito's own validation layer measures its templates against.
//!
//! # The rule
//!
//! An invite message is a TEMPLATE: the pool substitutes the temporary password it minted for a
//! placeholder in it before it sends the message, and `AdminCreateUserConfig`'s own
//! documentation states the requirement — "the template for the welcome message to new users.
//! This template must include the `{####}` temporary password placeholder"
//! (`smithy_query(query="shape",shape="AdminCreateUserConfigType")`). A template that carries
//! no placeholder is a message no temporary password could ever be written into, so it is
//! refused as invalid input rather than stored, over the SMS template and the email template
//! alike.
//!
//! This model declares a WIDER expression for each of those members — `SmsInviteMessageType` is
//! `^(?s)` and `EmailInviteMessageType` the character class without the placeholder,
//! `^[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*$`
//! (`smithy_query(query="shape",shape="MessageTemplateType")`) — so the validating walk in
//! front of the operation reports nothing about such a template: the requirement the API
//! publishes for the member reaches no request. This module is that requirement applied, as
//! [`super::published_constraints`] applies the grammars one operation publishes for one
//! member, and the expression each clause states is the one that refused the value: the
//! placeholder-bearing expression this model declares for the pool's OTHER template of the
//! same kind, which is the one Amazon Cognito holds both of them to
//! ([`INVITE_TEMPLATES_PUBLISHED`]).
//!
//! # Where a clause states it
//!
//! Amazon Cognito names the member `inviteMessage` rather than the `InviteMessageTemplate`
//! this model declares, and spells the SMS template's member `smsMessage` rather than the
//! `sMSMessage` a member path is otherwise spelled with, so each row carries the path a clause
//! STATES beside the path the request CARRIED the value at. The clause is otherwise the
//! ordinary one: the envelope, the value the request carried and the expression quoted without
//! the whole-value anchors, each from the one rendering every clause of this endpoint takes
//! ([`super::stated_violations`]).
//!
//! The values are read from the REQUEST, through the same collecting walk every other reading
//! of this service's requests uses, so a value that walk declined to render adds no clause —
//! the fail-safe direction — and no operation is named: the paths exist on the two operations
//! that write a pool's `AdminCreateUserConfig` and nowhere else, so each is held to the same
//! requirement with nothing keyed by either.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::regex::Regex;
use ::service_common::validation::submitted_request_leaves;
use ::smithy_server_runtime::{Operation, ServerHttpProtocol};
use ::std::sync::LazyLock;

/// One template of a pool's invite message, with the class Amazon Cognito holds it to.
#[derive(Debug)]
struct InviteTemplate {
    /// Where a request CARRIES it, as the framework spells a member path (lowerCamel at every
    /// step, an acronym keeping every letter it was declared with).
    submitted_at: &'static str,
    /// Where a clause STATES it, as Amazon Cognito's own validation layer names the member.
    stated_at: &'static str,
    /// The expression that layer holds the template to, as a whole-value expression where the
    /// model writes one; a clause quotes it the way this endpoint quotes any `@pattern`
    /// ([`super::pattern_as_stated`]).
    expression: &'static str,
}

/// The expression Amazon Cognito holds the invite message's EMAIL template to: this model's own
/// character class for a pool's email messages with the temporary-password PLACEHOLDER the
/// template must carry between two runs of it — the expression this model declares for the
/// pool's other placeholder-bearing email template, `EmailVerificationMessageType`
/// (`smithy_query(query="shape",shape="EmailVerificationMessageType")`).
const INVITE_EMAIL_MESSAGE_CLASS_PUBLISHED: &str =
    r"^[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*\{####\}[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*$";

/// The expression it holds the invite message's SMS template to: the temporary-password
/// PLACEHOLDER with whatever surrounds it, which is what this model's own text for that member
/// leaves to require — `^(?s)`
/// (`smithy_query(query="shape",shape="SmsInviteMessageType")`) is that expression truncated to
/// the inline-flag group it opens with, and the sibling template this service's own pool
/// verification messages are held to requires the placeholder and nothing else
/// (`smithy_query(query="shape",shape="SmsVerificationMessageType")`).
///
/// That flag group is kept, and kept where the source writes it — once at the open and once
/// after the placeholder: it turns the run on either side into one that spans NEWLINES too,
/// which is what a multi-line template needs, and a clause quotes the expression as it is
/// written here.
///
/// A clause quotes it without the whole-value anchors, as it quotes the email template's
/// expression ([`super::pattern_as_stated`]).
const INVITE_SMS_MESSAGE_CLASS_PUBLISHED: &str = r"^(?s).*\{####\}(?s).*$";

/// Every template of a pool's invite message, in the order this model declares them
/// (`MessageTemplateType`).
const INVITE_TEMPLATES_PUBLISHED: &[InviteTemplate] = &[
    InviteTemplate {
        submitted_at: "adminCreateUserConfig.inviteMessageTemplate.sMSMessage",
        stated_at: "adminCreateUserConfig.inviteMessage.smsMessage",
        expression: INVITE_SMS_MESSAGE_CLASS_PUBLISHED,
    },
    InviteTemplate {
        submitted_at: "adminCreateUserConfig.inviteMessageTemplate.emailMessage",
        stated_at: "adminCreateUserConfig.inviteMessage.emailMessage",
        expression: INVITE_EMAIL_MESSAGE_CLASS_PUBLISHED,
    },
];

/// The matcher of each row's published expression, compiled once and indexed as the table
/// above is.
///
/// Each is compiled as the model writes it, so an expression written to account for the WHOLE
/// template accounts for the whole of it and one written to be FOUND is found in it — the
/// reading the framework's own boundary gives a `@pattern`.
static ADMITTED: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    INVITE_TEMPLATES_PUBLISHED
        .iter()
        .map(|template| {
            Regex::new(template.expression)
                .expect("every published class is one this crate's regex engine compiles")
        })
        .collect()
});

/// The violations a request for `O` earns for an invite message template outside the class
/// Amazon Cognito holds it to, where this model's own `@pattern` for the member admitted it.
///
/// At most one per template, because each path names one member of one structure: a request
/// carrying no template, and one whose templates the published classes admit, earns none.
pub(super) fn refused_invite_messages<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    refused_templates(submitted_request_leaves::<O>(protocol, req))
}

/// [`refused_invite_messages`] over the leaves the request carried, which the per-operation
/// shim above reads: nothing here is about the input TYPE those leaves were carried in, so one
/// copy of this body serves every operation of this service instead of one copy per operation.
fn refused_templates(submitted: Vec<(String, String)>) -> Vec<Violation> {
    let mut refused = Vec::new();
    for (at, template) in INVITE_TEMPLATES_PUBLISHED.iter().enumerate() {
        let Some((_, value)) = submitted
            .iter()
            .find(|(path, _)| path == template.submitted_at)
        else {
            continue;
        };
        if ADMITTED[at].is_match(value) {
            continue;
        }
        refused.push(Violation {
            path: template.stated_at.to_string(),
            kind: ViolationKind::Pattern(template.expression.to_string()),
            value: Some(value.clone()),
            sensitive: false,
        });
    }
    refused
}

#[cfg(test)]
mod tests {
    use super::{refused_templates, ADMITTED, INVITE_TEMPLATES_PUBLISHED};
    use ::aws_smithy_schema_server::constraints::ViolationKind;

    /// RULE: a template carrying the temporary-password placeholder is admitted and one
    /// carrying none is refused at the member Amazon Cognito names, over either template and
    /// whatever else the request carried.
    ///
    /// The rows differ along what the rule generalises over: which template carried the value,
    /// whether the placeholder is there, where in the template it sits, what surrounds it, and
    /// whether the value sat at one of these members at all.
    #[test]
    fn only_a_template_carrying_the_placeholder_is_admitted() {
        let email = &INVITE_TEMPLATES_PUBLISHED[1];
        let sms = &INVITE_TEMPLATES_PUBLISHED[0];
        // (case, the path the value was carried at, the value, whether it is refused)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "an email template with no placeholder",
                email.submitted_at,
                "Welcome aboard.",
                true,
            ),
            (
                "an email template that is nothing but the placeholder",
                email.submitted_at,
                "{####}",
                false,
            ),
            (
                "a placeholder with prose on both sides",
                email.submitted_at,
                "Welcome! Your temporary password is {####}. Sign in soon.",
                false,
            ),
            (
                "a placeholder at the end of the email template",
                email.submitted_at,
                "Your code: {####}",
                false,
            ),
            (
                "a placeholder written with the wrong number of hashes",
                email.submitted_at,
                "Your code: {###}",
                true,
            ),
            ("an empty email template", email.submitted_at, "", true),
            (
                "an SMS template with no placeholder",
                sms.submitted_at,
                "Welcome aboard.",
                true,
            ),
            (
                "an SMS template carrying the placeholder",
                sms.submitted_at,
                "Your code is {####}",
                false,
            ),
            (
                "an SMS template whose placeholder sits on a LINE of its own, which the flag \
                 group the expression carries admits",
                sms.submitted_at,
                "Your code is\n{####}\nSign in soon.",
                false,
            ),
            (
                "an SMS template that is nothing but the placeholder",
                sms.submitted_at,
                "{####}",
                false,
            ),
            (
                "the same text at another member of the same structure",
                "adminCreateUserConfig.inviteMessageTemplate.emailSubject",
                "Welcome aboard.",
                false,
            ),
            (
                "the pool's verification template, which the walk itself decides",
                "verificationMessageTemplate.emailMessage",
                "Welcome aboard.",
                false,
            ),
        ];
        for (case, path, value, refused) in rows {
            let violations = refused_templates(vec![((*path).to_string(), (*value).to_string())]);
            assert_eq!(
                !violations.is_empty(),
                *refused,
                "case {case:?}: expected refused == {refused} for {value:?} at {path:?}, got \
                 {violations:?}"
            );
            for violation in violations {
                let stated = INVITE_TEMPLATES_PUBLISHED
                    .iter()
                    .find(|template| template.submitted_at == *path)
                    .unwrap_or_else(|| panic!("case {case:?}: the row names a template"));
                assert_eq!(
                    violation.path, stated.stated_at,
                    "case {case:?}: the clause names the member Amazon Cognito states"
                );
                assert_eq!(
                    violation.kind,
                    ViolationKind::Pattern(stated.expression.to_string()),
                    "case {case:?}: the clause quotes the expression that refused the value"
                );
                assert_eq!(
                    violation.value.as_deref(),
                    Some(*value),
                    "case {case:?}: the clause quotes the template the request carried"
                );
            }
        }

        assert_eq!(
            ADMITTED.len(),
            INVITE_TEMPLATES_PUBLISHED.len(),
            "one matcher per row, so the index a lookup uses names its own row"
        );
    }
}
