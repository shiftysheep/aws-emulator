// SPDX-License-Identifier: CC0-1.0

//! Whether the identity-based documents in force on the CALLER authorize one operation of this
//! service, and how a refusal of one is worded.
//!
//! Every STS operation but one is an action an IAM policy decides: `sts:GetFederationToken`
//! "needs permissions" of the user that calls it, `sts:DecodeAuthorizationMessage` is a
//! permission an administrator grants, and `sts:GetAccessKeyInfo` is an action a statement can
//! name — so an explicit `Deny` of any of them refuses the call, because a deny "overrides any
//! allow" (AWS, *Policy evaluation logic*). `GetCallerIdentity` is the exception the
//! documentation itself states: "no permissions are required to perform this operation", so it
//! is answered through any document whatever it says.
//!
//! What differs between them is the STANDING a call needs ([`RequiredStanding`]): most of them
//! need only not to be denied, while a mint that acts on a resource of its own needs an
//! `Allow` naming it. The decision, the sentence and the pointer at the decision's record are
//! stated once here, so two operations of this service cannot word the same refusal
//! differently.
//!
//! The mints decided by a ROLE's trust policy (`AssumeRole` and the federated exchanges) are
//! not here: what admits those is a resource-based document of the role, which `ops::assume_role`
//! decides beside the caller's own documents ([`super::caller_identity_denies`]).

use super::{caller_identity_decision, caller_identity_documents, Caller, IamState};

/// This service's IAM action namespace, which is its SigV4 signing name: every action a
/// statement names an operation of this service by is `sts:<ApiName>`.
const ACTION_NAMESPACE: &str = "sts";

/// The fully qualified IAM action one operation of this service asks for, built by the tree's
/// one qualification of an action name
/// ([`::service_common::iam_authorization::iam_action`]) so a refusal of this service spells it
/// the way every other service spells its own.
#[must_use]
pub fn sts_action(operation: &str) -> String {
    ::service_common::iam_authorization::iam_action(ACTION_NAMESPACE, operation)
}

/// What one operation needs of the documents in force on its caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredStanding {
    /// Served unless a statement about the request says `Deny`: the operation needs no
    /// permission of its own, so an identity with no policy at all may call it.
    NotDenied,
    /// Served only where the documents ALLOW it: the operation "requires permissions", so an
    /// identity nothing grants it to is refused exactly as one a statement denies it to.
    Granted,
}

/// What a request the documents in force do not authorize is refused with: the sentence, and
/// which decision it states.
#[derive(Debug, Clone)]
pub struct UnauthorizedCall {
    /// The sentence AWS words the refusal with, before the pointer at the decision's record.
    pub sentence: String,
    /// Whether a statement about the request said `Deny`, as against nothing allowing it —
    /// what the sentence's reason clause states and what the filed detail records.
    pub explicit_deny: bool,
}

/// Decide `operation` for `caller` against the identity-based documents in force on it, and
/// answer the whole message a refusal is stated with — `None` for a call those documents
/// authorize.
///
/// `resource` is the ARN the call acts on, where it addresses one of its own: AWS names it in
/// the refusal and the decision is made about it. A call that addresses none is decided about
/// every resource and its refusal closes after the action
/// ([`::service_common::iam_authorization::not_authorized_to_perform_action`]).
///
/// The message closes with the pointer at the authorization detail of the decision, filed
/// through the one writer of such a record, so the id a refused caller is handed resolves
/// ([`super::authorization_details::pointer_at_the_detail_of_a_withheld_grant`]). A router with
/// no identity service mounted files nothing and states the sentence alone: there is no store
/// to record the decision in, and a pointer at a record nothing holds is worse than none.
///
/// The account's OWN published credential is bounded by nothing identity-based
/// ([`Caller::identity_is_account_credential`]), so every call it signs is authorized here —
/// the position AWS account root credentials are in.
///
/// `context` is the condition context the decision is made in and `published` the keys it
/// answers for, both as the caller assembled them
/// ([`caller_condition_context`]).
pub fn unauthorized_call_message(
    iam: Option<&::engine::ServiceState<IamState>>,
    caller: &Caller,
    action: &str,
    resource: Option<&str>,
    standing: RequiredStanding,
    context: &[(String, String)],
    published: &[&str],
) -> Option<String> {
    let refused = unauthorized_call(iam, caller, action, resource, standing, context, published)?;
    let pointer = match iam {
        Some(iam) => super::authorization_details::pointer_at_the_detail_of_a_withheld_grant(
            iam,
            caller,
            action,
            resource.unwrap_or(EVERY_RESOURCE),
            context,
            refused.explicit_deny,
        ),
        None => String::new(),
    };
    Some(format!("{}{pointer}", refused.sentence))
}

/// The resource an action that addresses none of its own is decided about: every one of them,
/// as a policy spells it — the `Resource` a statement about such a call matches.
const EVERY_RESOURCE: &str = "*";

/// The decision itself, without the pointer at its record: the sentence a refusal states and
/// which of the two decisions it rests on. `None` for a call the documents authorize.
fn unauthorized_call(
    iam: Option<&::engine::ServiceState<IamState>>,
    caller: &Caller,
    action: &str,
    resource: Option<&str>,
    standing: RequiredStanding,
    context: &[(String, String)],
    published: &[&str],
) -> Option<UnauthorizedCall> {
    use ::service_common::iam_authorization::Decision;

    if caller.identity_is_account_credential() {
        return None;
    }
    let documents = caller_identity_documents(iam, caller);
    let decision = caller_identity_decision(
        &documents,
        caller,
        action,
        resource.unwrap_or(EVERY_RESOURCE),
        context,
        published,
    );
    let explicit_deny = match (decision, standing) {
        (Decision::Denied, _) => true,
        // Nothing allowed a call that needs a grant, which is a refusal without a denying
        // statement behind it: the sentence carries no reason clause naming one.
        (Decision::NotStated, RequiredStanding::Granted) => false,
        (Decision::Allowed, _) | (Decision::NotStated, RequiredStanding::NotDenied) => {
            return None
        }
    };
    let sentence = match resource {
        Some(resource) => ::service_common::iam_authorization::not_authorized_to_perform(
            &caller.identity.arn,
            action,
            resource,
        ),
        None => ::service_common::iam_authorization::not_authorized_to_perform_action(
            &caller.identity.arn,
            action,
        ),
    };
    // Which document withheld the call is a fact AWS states only where a statement DENIED it;
    // a call nothing allowed is stated in the sentence alone.
    let sentence = if explicit_deny {
        format!(
            "{sentence} {}",
            ::service_common::iam_authorization::IDENTITY_POLICY_EXPLICIT_DENY
        )
    } else {
        sentence
    };
    Some(UnauthorizedCall {
        sentence,
        explicit_deny,
    })
}

/// The condition keys a request of this service answers about the CALLING principal and the
/// instant it was made at, for a statement's `Condition` to be decided against.
///
/// The keys every AWS request carries whatever it asks for: the `aws:` keys describing the
/// principal that signed — its ARN, its account, its class, its unique id — the
/// `aws:PrincipalTag/<key>` of every tag that principal carries
/// ([`super::caller_principal_tags`]), whether multi-factor authentication validated the
/// credential, and the clock ([`super::request_time_conditions`]). Nothing is invented: a key
/// the request does not determine is left out, so a clause over it stays undecided.
///
/// It is the non-assume counterpart of [`super::assume_role_condition_context`], which carries
/// the members an assume supplies beside these; both answer the principal keys the same way, so
/// a statement conditioned on the caller decides an assume and a report alike.
#[must_use]
pub fn caller_condition_context(
    caller: &Caller,
    principal_tags: &[(String, String)],
    now: ::std::time::SystemTime,
) -> Vec<(String, String)> {
    let mut context = vec![
        (
            "aws:PrincipalArn".to_string(),
            caller
                .role_arn
                .clone()
                .unwrap_or_else(|| caller.identity.arn.clone()),
        ),
        (
            "aws:PrincipalAccount".to_string(),
            caller.identity.account.clone(),
        ),
        (
            "aws:PrincipalType".to_string(),
            caller.principal_type().to_string(),
        ),
        ("aws:userid".to_string(), caller.identity.user_id.clone()),
    ];
    for (key, value) in principal_tags {
        context.push((format!("aws:PrincipalTag/{key}"), value.clone()));
    }
    if let Some(present) = caller.multi_factor_auth_present() {
        context.push((
            super::MULTI_FACTOR_AUTH_PRESENT_CONDITION_KEY.to_string(),
            present.to_string(),
        ));
    }
    if let Some(issued_at) = caller.token_issue_time() {
        context.push((TOKEN_ISSUE_TIME_CONDITION_KEY.to_string(), issued_at));
    }
    context.extend(super::request_time_conditions(now));
    context
}

/// The global condition key naming when the calling credential's session was issued: "the date
/// and time that temporary security credentials were issued" (AWS General Reference, *Global
/// condition context keys*), which [`Caller::token_issue_time`] answers and a credential
/// belonging to no session carries no value for.
const TOKEN_ISSUE_TIME_CONDITION_KEY: &str = "aws:TokenIssueTime";

/// The keys [`caller_condition_context`] ANSWERS for: the ones whose absence from it means the
/// request carried no value for them rather than this emulator not knowing the key.
///
/// The principal keys and the clock are answered for every request; the principal-tag FAMILY is
/// published only where the caller's tag set is known in full
/// ([`super::caller_principal_tags`]), and the multi-factor and token-issue keys only where the
/// credential carries a value for them, because "this key is present in the request context only
/// when the principal uses temporary credentials".
#[must_use]
pub fn published_caller_condition_keys(
    caller: &Caller,
    principal_tags_known: bool,
) -> Vec<&'static str> {
    let mut published = vec![
        "aws:PrincipalArn",
        "aws:PrincipalAccount",
        "aws:PrincipalType",
        "aws:userid",
    ];
    if principal_tags_known {
        published.push(super::PRINCIPAL_TAG_CONDITION_KEY_FAMILY);
    }
    if caller.multi_factor_auth_present().is_some() {
        published.push(super::MULTI_FACTOR_AUTH_PRESENT_CONDITION_KEY);
    }
    if caller.issued_at.is_some() {
        published.push(TOKEN_ISSUE_TIME_CONDITION_KEY);
    }
    published.extend(super::PUBLISHED_TIME_CONDITION_KEYS.iter().copied());
    published
}
