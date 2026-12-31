// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request CONFIGURE or READ a table's auto scaling — the decision taken
//! before any such request is served.
//!
//! Amazon Keyspaces implements a table's auto scaling ON TOP of Application Auto Scaling:
//! the settings a caller configures through `autoScalingSpecification` are a scalable
//! target per capacity dimension plus the target-tracking policy that steers it, in THAT
//! service ([`crate::state::publish_auto_scaling`] writes them, and
//! [`crate::state::reported_auto_scaling`] reads them back). Those calls are made on the
//! CALLER'S behalf, not under a permission of this service's own, so the caller must itself
//! hold the Application Auto Scaling permissions they need — which is why
//! `GetTableAutoScalingSettings` documents
//! `application-autoscaling:DescribeScalableTargets` and
//! `application-autoscaling:DescribeScalingPolicies` as the two actions an IAM policy must
//! allow for it, and why a principal holding this service's own actions alone is refused.
//!
//! The refusal is `AccessDeniedException` (HTTP 403), which every operation of this surface
//! models, and it is decided BEFORE the request is served, so a refused call changes
//! nothing — neither the stored table nor the scalable targets the settings live in.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for (`sts_store::resolve_caller`, the same record `sts:GetCallerIdentity`
//!    answers from), else the IAM user that owns the long-term key, else the account's own
//!    published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    own accessors (`principal_policies`, `permissions_boundary_document`), so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next request and deleting it lifts it
//!    again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the one shared evaluation
//!    of those documents against `(action, resource)`, so this gate and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; the decision does not. That is the split the sibling
//! gate of this service family makes
//! (`services/service-com-amazonaws-keyspacesstreams-keyspacesstreams/src/service/authorization.rs`),
//! and the lookups stay in this crate for the reason that one keeps its own there: hoisting
//! them into `service-common` would make every service depending on that crate link the IAM
//! and STS service crates.
//!
//! ## The actions and the resource
//!
//! The actions are the Application Auto Scaling calls the request makes the service perform:
//! the describe this service takes of a table's current scalable targets before it reports
//! or rewrites them, the policy describe a settings READ also needs, and — for a request
//! that CONFIGURES a capacity — the registration and policy write that turn auto scaling on
//! for it, or the deregistration that turns it off ([`configuring_actions`]). They are asked
//! about in the order the service performs them, and the first one the caller does not hold
//! is the one the refusal names.
//!
//! The resource is the SET of this account's scalable targets in the Region the request was
//! signed for ([`scalable_targets_of_region`]): the calls address a table's targets by the
//! `ServiceNamespace`/`ResourceId` pair they are registered under rather than by ARN, a
//! configuring call names targets that may not exist yet, and a scalable target's ARN
//! carries an identifier Application Auto Scaling MINTS, which is no value a policy could
//! have been written against in advance.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused. (A session the authenticating layer has
//! already refused never reaches a handler at all.)

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::{AccessDeniedException, AutoScalingSpecification};

/// The IAM action prefix of Application Auto Scaling — the service whose API Amazon
/// Keyspaces calls on the caller's behalf to hold a table's auto scaling settings, and whose
/// `arnNamespace` this is.
const AUTO_SCALING_ACTION_PREFIX: &str = "application-autoscaling";

/// The describe of a table's registered scalable targets: the first call every auto scaling
/// request makes, since the settings live in those targets, and the action a refusal of such
/// a request therefore names first.
const DESCRIBE_SCALABLE_TARGETS: &str = "DescribeScalableTargets";

/// The describe of the policies steering those targets, which a settings READ also needs:
/// the second of the two actions `GetTableAutoScalingSettings` documents for its own IAM
/// policy statement.
const DESCRIBE_SCALING_POLICIES: &str = "DescribeScalingPolicies";

/// The registration of a capacity's scalable target, which a request turning auto scaling ON
/// for that capacity performs.
const REGISTER_SCALABLE_TARGET: &str = "RegisterScalableTarget";

/// The write of that target's target-tracking policy, the other half of turning auto scaling
/// on for a capacity.
const PUT_SCALING_POLICY: &str = "PutScalingPolicy";

/// The deregistration of a capacity's scalable target, which a request turning auto scaling
/// OFF for that capacity performs — and which takes that target's scaling policies with it.
const DEREGISTER_SCALABLE_TARGET: &str = "DeregisterScalableTarget";

/// The two actions a READ of a table's auto scaling settings performs on the caller's behalf,
/// in the order it performs them: "To define permissions for `GetTableAutoScalingSettings`,
/// you must allow the following two actions in the IAM policy statement's `Action` element:
/// `application-autoscaling:DescribeScalableTargets`,
/// `application-autoscaling:DescribeScalingPolicies`"
/// (`smithy_query(query="doc",shape="com.amazonaws.keyspaces#GetTableAutoScalingSettings")`).
pub const READING_ACTIONS: &[&str] = &[DESCRIBE_SCALABLE_TARGETS, DESCRIBE_SCALING_POLICIES];

/// What a refusal of a settings READ names as the resource the permission is missing on.
///
/// A read of a table's auto scaling settings is refused about the auto scaling of a table
/// rather than about a named table of the request, so the sentence names that and no value
/// of the request reaches it; a request that CONFIGURES a table names the table it
/// configures instead.
pub const SETTINGS_RESOURCE: &str = "autoscaling";

/// The Application Auto Scaling actions a request CONFIGURING `configured` makes the service
/// perform on the caller's behalf, in the order it performs them.
///
/// Every such request starts by describing what the table's capacities are registered as.
/// Then, per capacity the request names: settings that turn auto scaling ON for it register
/// that capacity's scalable target and write the target-tracking policy that steers it,
/// while settings that turn it OFF deregister the target — which is the whole of what
/// [`crate::state::publish_auto_scaling`] materialises. A capacity the request does not name
/// is not reconfigured, so it adds no action.
#[must_use]
pub fn configuring_actions(configured: &AutoScalingSpecification) -> Vec<&'static str> {
    let mut actions = vec![DESCRIBE_SCALABLE_TARGETS];
    for capacity in crate::state::TableCapacity::ALL {
        let Some(settings) = capacity.settings_of(configured) else {
            continue;
        };
        let performed: &[&'static str] = if settings.auto_scaling_disabled {
            &[DEREGISTER_SCALABLE_TARGET]
        } else {
            &[REGISTER_SCALABLE_TARGET, PUT_SCALING_POLICY]
        };
        for action in performed {
            if !actions.contains(action) {
                actions.push(action);
            }
        }
    }
    actions
}

/// This account's scalable targets in `region`, as IAM writes the collection the calls this
/// gate is about are judged against (see the module docs).
///
/// Built through the same ARN builder Application Auto Scaling's own scalable-target ARNs
/// come from, so a policy scoped to this account's targets in this Region covers it.
#[must_use]
pub fn scalable_targets_of_region(region: &str) -> String {
    ::emulator_server::emulator_arn(AUTO_SCALING_ACTION_PREFIX, region, "scalable-target/*")
}

/// Whether IAM lets this request have `performed` — the Application Auto Scaling actions it
/// makes the service perform on the caller's behalf — carried out for it.
///
/// `named_resource` is what the refusal names the missing permission on: the table a
/// configuring request names, or [`SETTINGS_RESOURCE`] for a read of the settings.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see
/// the module docs); the modelled refusal otherwise, naming the FIRST action of `performed`
/// the caller does not hold. Call it FIRST in a handler, before anything is read or written.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which materialises the
/// session expiries the clock has already made due; that write is owed at the same instant
/// whether or not anybody called, which is why a REPORTING operation may take this decision
/// too.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    performed: &[&str],
    named_resource: &str,
) -> Result<(), AccessDeniedException> {
    let caller = caller(engine, ctx);
    let resource = scalable_targets_of_region(&crate::state::request_region(ctx));
    for action in performed {
        let action = format!("{AUTO_SCALING_ACTION_PREFIX}:{action}");
        if !permits(&caller, &action, &resource) {
            return Err(refusal(&caller.arn, &action, named_resource));
        }
    }
    Ok(())
}

/// Whether the policies in force on `caller` allow `action` on `resource`, under IAM's own
/// evaluation order: an explicit `Deny` wins, an `Allow` about the request grants it, a
/// request no readable statement allows falls to the default deny, and a permissions
/// boundary caps whatever the identity-based documents gave.
fn permits(caller: &Caller, action: &str, resource: &str) -> bool {
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, so the decision rests on the action and the resource.
    let request = iam::Request::new(action, resource, &caller.principals);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // Taken FIRST, so an explicit `Deny` in a document that CAN be read refuses the request
    // whatever else the principal carries — including a grant this emulator cannot read,
    // which only lifts the DEFAULT deny of a request no readable statement allows.
    if identity_said == Decision::Denied {
        return false;
    }
    if !iam::is_allowed(identity_said, Decision::NotStated) && !caller.identity_is_unbounded() {
        return false;
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    match &caller.boundary {
        Some(boundary) => {
            iam::identity_decision(::std::slice::from_ref(boundary), &request) == Decision::Allowed
        }
        None => true,
    }
}

/// The modelled refusal of a request whose caller does not hold `action`.
///
/// Amazon Keyspaces states it about the principal, the Application Auto Scaling permission
/// it is missing and the resource that permission was needed on — "or any of its parents",
/// since a grant on a resource's parent covers the resource. The principal comes from the
/// credential the request presented, the action from the call the service would have made
/// for it, and the resource from what the request addressed.
fn refusal(principal: &str, action: &str, named_resource: &str) -> AccessDeniedException {
    AccessDeniedException {
        message: Some(format!(
            "User {principal} has no {action} permission on table {named_resource} or any of \
             its parents."
        )),
    }
}

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM
    /// role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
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

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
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

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody: no documents, no
        // principal spelling, and every action it asks for falls to the default deny. The key
        // id it presented is NOT quoted back — this module echoes no value of the request.
        Err(expired) => {
            let _ = expired;
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                principals: Vec::new(),
                documents: Vec::new(),
                boundary: None,
                account_credential: false,
                unreadable_attachment: false,
            };
        }
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the user's
    // policies rather than served as the account.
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
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            caller.read_policies_of(&store, &held.arn.clone());
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests;
