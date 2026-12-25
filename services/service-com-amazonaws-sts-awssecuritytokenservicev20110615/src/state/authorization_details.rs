// SPDX-License-Identifier: CC0-1.0

//! The AUTHORIZATION DETAIL of an assume this service refused, and the clause that points the
//! refused caller at it.
//!
//! Almost every assume this service will not perform is answered with the one sentence naming
//! the principal that signed, the action it asked to perform and the role the request
//! addressed, and nothing after it — the service states WHAT it refused and never WHY. The
//! refusal classes that hand the caller more are the ones where the grant the decision could not
//! find is BEYOND THAT CALLER'S REACH ([`points_at_its_detail`]): nothing the caller changes
//! about the request, and nothing the account writes into a document of its own, brings the
//! grant within reach, so there is a decision worth reading rather than a document to amend.
//! Two things put it there. The grant was narrowed by a `Condition` over one of the calling
//! credential's MULTI-FACTOR claims while the request carries no value for them at all
//! ([`gated_on_an_unanswered_multi_factor_claim`]): such a claim "is present in the request
//! context only when the principal uses temporary credentials" (AWS General Reference, *Global
//! condition context keys*), so for a long-term access key the clause can never hold and no
//! grant about the action is in force for that credential — which is the same line the identity
//! service draws for a grant its caller's credential puts out of reach. Or the document that
//! would have to carry the grant is one the account cannot write at all
//! ([`trust_document_the_account_cannot_write`]). Such a refusal closes
//! with the pointer at the detail of the decision, naming one authorization id minted for that
//! request twice, so the caller can read what was decided.
//!
//! The record the id resolves to is NOT filed here: `GetRequestAuthorizationDetails` belongs to
//! another service and the identity service already owns the one writer of such a record
//! ([`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::authorization::details`]),
//! so a refusal of this service mints its id and files its detail through that writer. One
//! definition of the record and one wording of the pointer, whichever service refused the call.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::authorization::details::{
    pointer_clause, record_denial, DecidedRequest,
};

use super::{Caller, IamState, ResolvedRole, MULTI_FACTOR_AUTH_PRESENT_CONDITION_KEY};

/// How long ago the multi-factor challenge that validated the calling credential was answered
/// (`aws:MultiFactorAuthAge`, "the number of seconds since the MFA-validated credentials were
/// issued", AWS General Reference, *Global condition context keys*).
///
/// The other claim a trust policy writes about the challenge behind a credential, and absent
/// from the request context for exactly the credentials
/// [`MULTI_FACTOR_AUTH_PRESENT_CONDITION_KEY`] is absent for — "if MFA was not used, this key is
/// not present" — so a grant narrowed by it is out of reach of the same callers. It is named
/// here alone because this service publishes no value for it: it is read only to tell WHICH
/// refusal class a withheld grant belongs to.
const MULTI_FACTOR_AUTH_AGE_CONDITION_KEY: &str = "aws:MultiFactorAuthAge";

/// Whether a refusal of `action` on `role` is one of the class that points its caller at the
/// decision's authorization detail: the trust policy's grant of that action to this caller is
/// narrowed by a `Condition` over one of the calling credential's multi-factor claims, and the
/// request answers NO value for those claims.
///
/// `multi_factor_auth_present` is what the global claim answers for this request
/// ([`super::assume_role_multi_factor_auth_present`]): `None` — the key ABSENT from the request
/// context — is the long-term access key presenting no challenge of its own, the credential no
/// clause over a multi-factor claim can ever admit. A request that does answer the claim is one
/// another request of the same credential satisfies such a clause with, so its refusal states
/// the sentence alone, as every other refusal of an assume does.
#[must_use]
pub fn gated_on_an_unanswered_multi_factor_claim(
    role: &ResolvedRole,
    action: &str,
    principals: &[String],
    multi_factor_auth_present: Option<bool>,
) -> bool {
    multi_factor_auth_present.is_none()
        && [
            MULTI_FACTOR_AUTH_PRESENT_CONDITION_KEY,
            MULTI_FACTOR_AUTH_AGE_CONDITION_KEY,
        ]
        .iter()
        .any(|key| role.trust_policy_grant_turns_on(action, principals, key))
}

/// Whether the role a refused assume addressed carries a trust document the ACCOUNT cannot
/// write: a role the identity service composed the document of and will not let any caller
/// replace it on.
///
/// A service-linked role is that role: it is filed under the path the identity service reserves
/// for roles linked to a service, its trust document is written by the create that linked it and
/// names that service alone, and `iam:UpdateAssumeRolePolicy` refuses to replace it: such a role
/// is a "protected Amazon Web Services resource" and "only the service that depends on the
/// service-linked role can modify or delete the role" (AWS, *Using service-linked roles*). So an
/// assume of it by anything but the service it is linked
/// to can never be granted — not by amending the trust document, which nothing may amend, and
/// not by granting the caller the action elsewhere, which does not make a resource-based
/// document admit a principal it does not name. The same refusal on a role of the account's own
/// names a document the account WRITES, so that caller is left the sentence alone: there is a
/// policy to fix rather than a decision to read.
///
/// The path, and the reading of it, are the identity service's own
/// ([`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::is_service_linked_role_path`]):
/// that service files the role and decides what a service-linked role is, so this asks it rather
/// than spelling a path prefix again.
#[must_use]
pub fn trust_document_the_account_cannot_write(role: &ResolvedRole) -> bool {
    ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::is_service_linked_role_path(
        &role.path,
    )
}

/// Whether a refusal of `action` on `role` CLOSES with the pointer at the authorization detail
/// of the decision behind it, as against stating its sentence alone.
///
/// The one place the line is drawn, for every refusal a trust-policy decision reaches: the
/// pointer closes a refusal whose grant is beyond the caller's reach — put there by a clause
/// over a claim the calling credential answers nothing for
/// ([`gated_on_an_unanswered_multi_factor_claim`]), or by a trust document the account cannot
/// write ([`trust_document_the_account_cannot_write`]) — and every other refusal of an assume
/// states the sentence alone.
#[must_use]
pub fn points_at_its_detail(
    role: &ResolvedRole,
    action: &str,
    principals: &[String],
    multi_factor_auth_present: Option<bool>,
) -> bool {
    trust_document_the_account_cannot_write(role)
        || gated_on_an_unanswered_multi_factor_claim(
            role,
            action,
            principals,
            multi_factor_auth_present,
        )
}

/// File the authorization detail of this refusal and answer the clause that points the caller
/// at it: the console address of the record and the API to read it from, naming the id it was
/// filed under twice.
///
/// The id is minted per refused request and the record is written into the store the service
/// that SERVES it owns, so the pointer a caller is handed resolves rather than naming a record
/// nothing holds. `context` is the condition context the decision was made in and `resource`
/// the ARN it was made about, both exactly as the gate assembled them.
pub fn pointer_at_the_filed_detail(
    iam: &::engine::ServiceState<IamState>,
    caller: &Caller,
    action: &str,
    resource: &str,
    context: &[(String, String)],
) -> String {
    let decided = DecidedRequest {
        principal: &caller.identity.arn,
        // The identity whose documents were read: the ROLE a session speaks for, and the
        // principal itself for a long-term credential, which has its own.
        identity: caller
            .role_arn
            .as_deref()
            .unwrap_or(&caller.identity.arn),
        action,
        resource,
        context,
        // A grant a `Condition` withheld is a request nothing allowed, not one a statement
        // about it denied.
        explicit_deny: false,
        // A trust-policy decision reads no permissions boundary of the caller.
        boundary: None,
        session_policies: scoping_document_count(caller),
    };
    let authorization_id = {
        let store = iam.lock();
        record_denial(&store, &decided)
    };
    pointer_clause(&authorization_id)
}

/// How many session policy documents scoped the credential the refused request was signed
/// with: the inline document its mint passed, each managed session policy that mint named and
/// each scope-down layer appended since ([`super::SessionPolicies`]). None at all for a
/// long-term access key, which no mint scoped.
fn scoping_document_count(caller: &Caller) -> usize {
    let scope = &caller.session_policies;
    usize::from(scope.inline.is_some()) + scope.managed_arns.len() + scope.scope_downs.len()
}
