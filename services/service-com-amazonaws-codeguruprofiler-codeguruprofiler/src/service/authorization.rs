// SPDX-License-Identifier: CC0-1.0

//! Whether the caller of an AGENT call may perform it on the profiling group the request
//! addresses — the decision those operations take BEFORE they read or write that group.
//!
//! A profiling group carries its own resource-based policy, written by `PutPermission`, and
//! that policy is the grant an agent's credential normally holds: "Adds permissions to a
//! profiling group's resource-based policy … the agentPermissions action group … grants
//! ConfigureAgent and PostAgentProfile permissions" (`PutPermission`, this service's model).
//! A policy is a document ABOUT ONE GROUP — the statement this service renders names that
//! group's own ARN as its `Resource` ([`crate::state::ResourcePolicy::document`]) — so a
//! grant made on one group authorizes nothing on another, and a call no document in force
//! authorizes is refused rather than served.
//!
//! The three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the SAME
//!    place `sts:GetCallerIdentity` answers from ([`sts_store::resolve_caller`]) for a
//!    session credential and from IAM's own access-key map for a long-term key, so the
//!    principal a refusal blames is the one the caller reads back for the credentials it
//!    signed with;
//! 2. **what it may do** — the addressed group's resource-based policy, read through the
//!    group's own accessor ([`crate::state::ProfilingGroup::resource_policy`]) so the
//!    document decided on is the one `PutPermission` wrote, beside the identity-based policy
//!    documents and the permissions boundary IAM holds for that principal, read through
//!    IAM's OWN accessors (`principal_policies`, `permissions_boundary_document`);
//! 3. **the decision and its wording** — [`::service_common::iam_authorization`], the tree's
//!    one evaluation of those documents against `(action, resource)` and the one sentence a
//!    refusal carries, so nothing of IAM's rules or wording is spelled here.
//!
//! Only the store LOOKUPS live here; neither the collection nor the decision does. They stay
//! in this service crate because the IAM service crate depends on `service-common`, so the
//! shared crate cannot read IAM's store without a dependency cycle.
//!
//! ## The action and the resource
//!
//! The action is `codeguru-profiler:<OperationName>` ([`action_for`]):
//! [`crate::state::ARN_NAMESPACE`] is this service's `arnNamespace` and its SigV4 signing
//! name alike, which is the namespace its actions are published under. The resource is the
//! profiling group the request addresses, by the one ARN form this namespace publishes for a
//! group ([`crate::state::profiling_group_arn`]) — the group's own stored ARN where the
//! account holds that group, and otherwise the ARN of the name the request carried, so the
//! decision is the same whether or not the group exists and a refusal tells an unauthorized
//! caller nothing about what this account holds.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to [`sts_store::ambient_identity`], which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//!
//! An expired session credential speaks for nobody: it carries no document, so every action
//! it asks for is refused, and the refusal names that state rather than the key it presented,
//! which this module never quotes back.

use ::std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The IAM action `operation` is performed under: `codeguru-profiler:<OperationName>`.
#[must_use]
pub fn action_for(operation: &str) -> String {
    iam::iam_action(crate::state::ARN_NAMESPACE, operation)
}

/// The authorization refusal of this request as an operation's error channel carries it —
/// HTTP 403 `AccessDeniedException` with the sentence [`refusal`] states — or `None` when the
/// documents in force allow the call.
///
/// The one form the gated operations ask in, so no handler words the refusal or chooses its
/// status and code for itself. Asked with NO store guard of this service held, and before the
/// handler resolves the group the request names.
#[must_use]
pub fn refused<Eng: Send + Sync + 'static, E>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    group_name: &str,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    refusal(engine, ctx, operation, group_name).map(crate::scaffolded::Scaffolded::access_denied)
}

/// The sentence a request to `operation` against the profiling group `group_name` is refused
/// with when the documents in force do not allow it, and `None` when they do.
///
/// Resolving the caller goes through STS's own resolution, which materialises the session
/// expiries the clock has already made due before it answers: that write is owed at the same
/// instant whether or not anybody called.
#[must_use]
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    group_name: &str,
) -> Option<String> {
    let action = action_for(operation);
    let region = crate::state::request_region(ctx);
    let (resource, policy) = addressed_group(engine, &region, group_name);
    let caller = caller(engine, ctx);
    caller.refusal(&action, &resource, policy.as_deref())
}

/// The ARN the group `group_name` is addressed by, and the resource-based policy document in
/// force on it — `None` for a group that holds no policy, and for a name this account holds
/// no group under.
///
/// The ARN is the group's OWN stored one where the account holds it, so the decision is taken
/// against the same ARN a statement scoped to that group states; a name no group is held
/// under is decided against the ARN this emulator mints for it
/// ([`crate::state::profiling_group_arn`]), which no group's policy names. The store is read
/// and nothing here writes to it.
fn addressed_group<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    group_name: &str,
) -> (String, Option<String>) {
    let addressed_as = || crate::state::profiling_group_arn(region, group_name);
    let Some(state) = crate::state::service_state(engine) else {
        return (addressed_as(), None);
    };
    let guard = state.lock();
    match guard.groups.get(group_name) {
        Some(group) => {
            let document = group
                .resource_policy()
                .map(|policy| policy.document(&group.arn));
            (group.arn.clone(), document)
        }
        None => (addressed_as(), None),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal a resource policy's `Principal` element can name it
    /// by: the session ARN STS reports, the ARN of the IAM role behind an assumed-role
    /// session, and the account the principal belongs to.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// `Some(message)` when the documents in force do not let this caller perform `action` on
    /// `resource` — the sentence the refusal carries — and `None` when they do.
    ///
    /// IAM's order: an explicit `Deny` in a document that CAN be read refuses the request
    /// whatever else the principal carries; otherwise a grant is needed, which either half of
    /// the decision gives (within one account "the resource-based policy and the
    /// identity-based policy are evaluated together, and access is granted if either allows
    /// it") and which a caller this gate does not bound has by definition (see the module
    /// docs); and a grant is capped by the permissions boundary, since "a permissions
    /// boundary sets the maximum permissions that an identity-based policy can grant" (IAM,
    /// permissions boundaries), which takes permissions away and grants none of its own.
    fn refusal(&self, action: &str, resource: &str, policy: Option<&str>) -> Option<String> {
        // An identity-based document states no `Principal` element; a resource-based one is
        // matched against the spellings of the principal that signed.
        let request = iam::Request::new(action, resource, &self.principals);
        let said = iam::identity_decision(&self.documents, &request);
        let resource_said = match policy {
            Some(policy) => iam::resource_decision(policy, &request),
            None => Decision::NotStated,
        };
        let granted = iam::is_allowed(said, resource_said)
            || (said != Decision::Denied
                && resource_said != Decision::Denied
                && self.identity_is_unbounded());
        // The ceiling in force on the principal. A call a document explicitly DENIES is
        // already refused on that deny, so no ceiling is read for it.
        let denied = said == Decision::Denied || resource_said == Decision::Denied;
        let capped = match (denied, self.boundary.as_ref()) {
            (false, Some(boundary)) => {
                iam::identity_decision(::std::slice::from_ref(boundary), &request)
            }
            _ => Decision::Allowed,
        };
        if granted && capped == Decision::Allowed {
            return None;
        }
        // WHICH document the deny stands in is a fact the clause names: an explicit `Deny` in
        // one of the principal's own documents is the identity-based clause, and one in the
        // group's own policy is the resource-based clause, since "an explicit deny in any
        // policy overrides any allow" and the caller is told which policy to go and change.
        let reason = if said == Decision::Denied {
            iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string()
        } else if resource_said == Decision::Denied {
            iam::RESOURCE_POLICY_EXPLICIT_DENY.to_string()
        } else if !granted {
            iam::no_identity_policy_allows(action)
        } else if capped == Decision::Denied {
            iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string()
        } else {
            iam::no_permissions_boundary_allows(action)
        };
        Some(iam::not_authorized_by_identity_policy(
            &self.arn, action, resource, &reason,
        ))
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
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the policies in force on it.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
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
    // An expired session credential speaks for nobody: it carries no document, so every action
    // it asks for is refused — and the refusal names the credential's STATE rather than the
    // key id that was presented, which this module never quotes back.
    let identity = match identity {
        Ok(identity) => identity,
        Err(_) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            };
        }
    };
    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (the map IAM's own `GetUser` resolves a caller through), so a request
    // signed with one speaks for THAT user and is judged on the user's policies. A key the IAM
    // store does not hold either really is the account's own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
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
            caller.principals.push(role_arn.clone());
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    // The account the principal belongs to, which is how a resource policy delegates to a
    // whole account rather than to one of its principals.
    caller
        .principals
        .extend(iam::account_principals(&caller.arn));
    caller
}

#[cfg(test)]
mod served;
#[cfg(test)]
mod tests;
