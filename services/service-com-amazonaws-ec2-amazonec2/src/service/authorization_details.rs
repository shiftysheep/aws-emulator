// SPDX-License-Identifier: CC0-1.0

//! Where the AUTHORIZATION DETAIL of a request this service's gate refused is filed, and the
//! clause that points the refused caller at it.
//!
//! A call refused on the policies in force is a DECISION, stated in the sentence naming the
//! principal, the action, the resource it was refused on and the rule that withheld the grant
//! ([`super::authorization::Denied::message`]). Such a refusal says it a second time, in the
//! pointer at the record of that decision — the console address it can be read at, and the API
//! to read it from, naming the authorization id it is filed under. "Supported services include
//! an authorization ID in the access denied error message. Pass that ID to this operation to
//! retrieve the details" (`GetRequestAuthorizationDetails`): the id is how a caller, or a
//! support tool acting for it, gets from a refusal to WHICH statement withheld the call.
//!
//! Nothing of that record or of that clause is this service's own:
//!
//! * the record is filed through the identity service's own seam
//!   (`state::authorization::details::record_denial`), into the store the service that SERVES
//!   `GetRequestAuthorizationDetails` owns — so the id this service hands out resolves through
//!   the operation the message names, and no second copy of the record exists;
//! * the clause is the tree's ONE wording of such a pointer
//!   ([`::service_common::iam_authorization::authorization_details_pointer`]), so this
//!   service's refusal reads exactly as the identity service's own does.
//!
//! What this service decides is the CONSOLE the clause names: this endpoint is REGIONAL, and a
//! call to it is decided in the Region it was addressed in, so the detail of that decision is
//! shown by that Region's console — the Region the request was signed for, read from its
//! credential scope by `crate::state::request_region`, which admits nothing but an AWS Region
//! token.
//!
//! An engine carrying no identity store holds no such record, and the refusal then states its
//! sentence alone rather than handing out an id nothing could resolve.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

/// What the gate decided about the call it is refusing, as the record of that decision is built
/// from it: the principal it was taken about, the identity whose documents were read, the
/// action and the resource it was taken on, the context it was taken in, whether a statement
/// about the request said `Deny`, and the documents that capped the grant.
#[derive(Debug)]
pub struct Decided<'a> {
    /// The ARN of the principal the request speaks for, as the refusal names it.
    pub principal: &'a str,
    /// The IAM identity whose policies were evaluated: the ROLE behind an assumed-role
    /// session, the user that owns a long-term key, and the principal itself for a caller the
    /// identity store holds no documents for.
    pub identity: &'a str,
    /// The IAM action the call was decided on.
    pub action: &'a str,
    /// The ARN the decision was taken against, which is every resource for an action that
    /// supports no resource-level permissions.
    pub resource: &'a str,
    /// The condition context the decision was taken in, as the gate assembled it.
    pub context: &'a [(String, String)],
    /// Whether a statement about the request said `Deny`, as against nothing allowing it.
    pub explicit_deny: bool,
    /// The ARN of the permissions boundary in force on that identity, where one was read.
    pub boundary: Option<&'a str>,
    /// How many session policy documents scoped the credential the request was signed with.
    pub session_policies: usize,
}

/// File the detail of `decided` and answer the clause the refusal closes with, or `None` where
/// there is no store to file it in (see the module docs).
///
/// `console_region` is the Region whose console shows the detail: the Region the refused
/// request was decided in.
#[must_use]
pub fn pointer_at_the_detail<Eng: Send + Sync + 'static>(
    engine: &Eng,
    console_region: &str,
    decided: &Decided<'_>,
) -> Option<String> {
    let store = iam_store::service_state(engine)?;
    let authorization_id = {
        let store = store.lock();
        iam_store::authorization::details::record_denial(
            &store,
            &iam_store::authorization::details::DecidedRequest {
                principal: decided.principal,
                identity: decided.identity,
                action: decided.action,
                resource: decided.resource,
                context: decided.context,
                explicit_deny: decided.explicit_deny,
                boundary: decided.boundary,
                session_policies: decided.session_policies,
            },
        )
    };
    Some(
        ::service_common::iam_authorization::authorization_details_pointer(
            console_region,
            &authorization_id,
        ),
    )
}

/// `sentence` closed by `pointer`, as the one message a refusal answers.
///
/// The clause opens with the full stop that ends the sentence it closes, and a refusal this
/// service states ON a resource closes its own sentence with one
/// ([`super::authorization::Denied::message`]) — so the clause follows that stop rather than
/// adding a second one, and one full stop separates the two sentences either way. Stated here,
/// beside the clause it is about, so every caller joins the two the same way.
#[must_use]
pub fn closed_by(sentence: &str, pointer: &str) -> String {
    match sentence.ends_with('.') {
        true => format!("{sentence}{}", pointer.strip_prefix('.').unwrap_or(pointer)),
        false => format!("{sentence}{pointer}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: one full stop separates the sentence stating the decision from the clause
    /// pointing at its record, whether or not that sentence ends in one, and the sentence
    /// itself is kept exactly as the refusal words it.
    #[test]
    fn one_full_stop_separates_the_sentence_from_the_clause() {
        let pointer = ::service_common::iam_authorization::authorization_details_pointer(
            "us-west-2",
            "abc123",
        );
        // Rows spanning the two forms this service's refusal sentence takes: one stated ON a
        // resource, which this service closes with a full stop of its own, and one naming no
        // resource, which closes after the rule that withheld the grant.
        let rows: &[(&str, &str)] = &[
            (
                "a sentence closing with a full stop",
                "User: someone is not authorized to perform: ec2:CreateTags on resource: \
                 arn:aws:ec2:us-east-1:000000000000:vpc/vpc-1 because no session policy allows \
                 the ec2:CreateTags action.",
            ),
            (
                "a sentence closing without one",
                "User: someone is not authorized to perform: ec2:DescribeVpcs with an explicit \
                 deny in an identity-based policy",
            ),
        ];
        for (case, sentence) in rows {
            let closed = closed_by(sentence, &pointer);
            assert!(
                closed.starts_with(sentence),
                "case {case:?}: expected the sentence to be kept whole, got {closed:?}"
            );
            assert!(
                closed.contains(". Go to https://") && !closed.contains(".. Go to https://"),
                "case {case:?}: expected one full stop before the clause, got {closed:?}"
            );
            assert!(
                closed.ends_with("authorization id: abc123"),
                "case {case:?}: expected the clause to close the message, got {closed:?}"
            );
        }
    }
}
