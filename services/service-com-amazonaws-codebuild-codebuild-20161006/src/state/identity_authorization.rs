// SPDX-License-Identifier: CC0-1.0

//! Whether the CALLER's own identity-based IAM policies let a request to this service
//! perform the action it asks for, on the resource it addresses — the decision an
//! operation takes before it resolves anything the request names.
//!
//! AWS decides a signed call against the calling principal's identity-based policies
//! before the service evaluates what the request names, so a caller holding a grant
//! scoped to ONE project ARN is refused the same action on any other project, a refused
//! write changes nothing, and the refusal says nothing about whether the resource it
//! named exists. No operation of this service models an authorization error — authorization
//! is not a property of the request the model describes — so the denial travels as the AWS
//! COMMON error, worded and rendered once for the whole service in
//! [`super::wire_refusals`].
//!
//! The three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the SAME
//!    place `sts:GetCallerIdentity` answers from for a session credential, and from IAM's
//!    own access-key map (the map `iam:GetUser` resolves a caller through) for a long-term
//!    key, so the principal a refusal blames is the one the caller reads back for the
//!    credentials it signed with;
//! 2. **what it may do** — the identity-based policy documents in force on that principal
//!    and the permissions boundary that caps them, read through the IAM service's OWN
//!    accessors, where the collection rule itself lives;
//! 3. **the decision** — [`::service_common::iam_authorization`], the one shared evaluation
//!    of those documents against `(action, resource)` AND the one wording of the refusal it
//!    answers with, so this service and every other one handed the same documents answer
//!    alike.
//!
//! Only the store LOOKUPS live here; neither the collection nor the decision does. They
//! stay in this service crate because the IAM service crate depends on `service-common`, so
//! the shared crate cannot read IAM's store without a dependency cycle — the same reason the
//! other services that decide this keep their lookups beside their own state.
//!
//! ## The two callers the decision cannot refuse
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   is owned by AWS, not by the account, so the IAM store holds no document for it. A
//!   principal with such a policy attached is allowed: this service cannot see what that
//!   document grants, and refusing on evidence it does not have would deny access AWS
//!   permits.
//!
//! An expired session credential speaks for nobody: it carries no document, so every action
//! it asks for is refused, and the refusal names the credential that was presented rather
//! than a blank principal.
//!
//! The decision is taken with no guard of this service's own store held, and it writes
//! nothing to either store it reads.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// `Some(message)` when IAM does not allow `codebuild:<operation>` on `resource` for the
/// calling principal — the sentence the refusal carries — and `None` when it does.
///
/// `resource` is the ARN the request addresses, computed from the request before anything is
/// looked up so the decision does not depend on whether that resource exists: a caller
/// holding no grant must not learn from the refusal what the account holds. The action is
/// this service's own publication of the operation
/// ([`super::wire_refusals::action_of`]), so the action a refusal names cannot drift from
/// the one a policy has to grant.
///
/// IAM's order: an explicit `Deny` in a document that CAN be read refuses the request
/// whatever else the principal carries; otherwise a grant is needed, which a caller this
/// gate does not bound has by definition (see the module docs); and a grant is capped by the
/// permissions boundary, since "a permissions boundary sets the maximum permissions that an
/// identity-based policy can grant" (IAM, permissions boundaries).
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
) -> Option<String> {
    let action = super::wire_refusals::action_of(operation);
    let caller = caller(engine, ctx);
    let reason = withheld(&caller, &action, resource)?;
    Some(iam::not_authorized_by_identity_policy(
        &caller.arn,
        &action,
        resource,
        &reason,
    ))
}

/// WHICH of IAM's rules withholds `action` on `resource` from `caller`, or `None` when none
/// does.
fn withheld(caller: &Caller, action: &str, resource: &str) -> Option<String> {
    // An identity-based document states no `Principal` element, so the decision rests on
    // the action and the resource the request addressed.
    let request = iam::Request::new(action, resource, &[]);
    let said = iam::identity_decision(&caller.documents, &request);
    if said == Decision::Denied {
        return Some(iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string());
    }
    if !(iam::is_allowed(said, Decision::NotStated) || caller.identity_is_unbounded()) {
        return Some(iam::no_identity_policy_allows(action));
    }
    let boundary = caller.boundary.as_ref()?;
    match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
        Decision::Allowed => None,
        // An explicit deny is a fact about the boundary document, so the refusal names it;
        // a boundary that merely states nothing withheld the grant the policies gave.
        Decision::Denied => Some(iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string()),
        Decision::NotStated => Some(iam::no_permissions_boundary_allows(action)),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no
    /// IAM policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's
            // own catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// WHO a request speaks for, before anything is read about what it may do.
#[derive(Debug, Clone)]
pub struct Principal {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — or, for a credential that
    /// speaks for nobody, what was presented instead (see [`Principal::nobody`]).
    pub arn: String,
    /// Set when the request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    pub account_credential: bool,
    /// Set for a credential that speaks for NOBODY: an expired session, whose `arn` names
    /// what was presented rather than a principal.
    pub nobody: bool,
}

/// The principal this request speaks for: the identity `sts:GetCallerIdentity` reports for
/// the access key id it signed with.
///
/// Resolving it goes through STS's own `resolve_caller`, which materialises the session
/// expiries the clock has already made due before it answers: that write is owed at the same
/// instant whether or not anybody called.
///
/// `pub`, because WHO made a call is read for two different decisions — whether IAM allows it
/// ([`caller`]) and what a build records as the entity that started it
/// ([`super::build_initiator`]) — and the two must not resolve a credential differently.
pub fn request_principal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Principal {
    let access_key_id = ::emulator_server::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential, which holds no identity policy.
        None => Ok(sts_store::ambient_identity()),
    };
    // An expired session credential speaks for nobody: it carries no document, so every
    // action it asks for is refused — and the refusal still names what was presented rather
    // than a blank principal.
    let identity = match identity {
        Ok(identity) => identity,
        Err(expired) => {
            return Principal {
                arn: format!("an expired session credential ({})", expired.access_key_id),
                account_credential: false,
                nobody: true,
            }
        }
    };
    let mut principal = Principal {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        arn: identity.arn,
        nobody: false,
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return principal;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to
    // the user that owns it (the map `iam:GetUser` resolves a caller through), so a request
    // signed with one speaks for THAT user and is judged on the user's policies. A key the
    // IAM store does not hold either really is the account's own published credential.
    if principal.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            principal.account_credential = false;
            principal.arn = user.arn.clone();
        }
    }
    principal
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let principal = request_principal(engine, ctx);
    if principal.nobody {
        return Caller {
            arn: principal.arn,
            ..Caller::default()
        };
    }
    let mut caller = Caller {
        arn: principal.arn,
        account_credential: principal.account_credential,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // Which IAM identity the principal's policies are held under is read through the tree's
    // shared readings of a principal ARN.
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
        if let Some(role_arn) = store
            .roles
            .get(&iam_store::name_key(role_name))
            .map(|held| held.arn.clone())
        {
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}
