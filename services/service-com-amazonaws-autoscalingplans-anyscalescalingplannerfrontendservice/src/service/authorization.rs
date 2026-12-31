// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step taken at the top of every operation, before anything of the plan
//! store is read or written.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at the
//! resources a request names, so a caller whose identity-based policies do not grant the
//! action is told it is not authorized and the call performs nothing. It is a fact of the
//! CREDENTIAL the request presented and the policies in force on the principal it speaks
//! for, not of the store, so it is decided once here rather than in each of this service's
//! handlers.
//!
//! Three pieces, each held in exactly one place — the shape every other gate in this tree
//! takes, because this is one rule and not one per service:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for ([`sts_store::resolve_caller`], the same place
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one
//!    the caller reads back for the credentials it signed with), else the IAM user that
//!    owns the long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for
//!    that principal and the permissions boundary that caps them, read through the IAM
//!    service's OWN accessors (`principal_policies`, `permissions_boundary_document`),
//!    where the collection rule itself lives — so a policy `iam:PutUserPolicy` wrote takes
//!    effect on the next request and deleting it lifts the grant again;
//! 3. **the decision, and the sentence it is stated in** —
//!    [`::service_common::iam_authorization`], the ONE shared evaluation of those documents
//!    against `(action, resource, condition context)`, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    ABOUT the request grants it, and with neither the request falls to IAM's default
//!    deny. The WORDS of a refusal come from that same module, so no part of IAM's wording
//!    is spelled in this crate.
//!
//! Only the store LOOKUPS live here; neither the decision nor its wording does. They stay
//! in this service crate for the reason every other gate keeps theirs there: hoisting them
//! into `service-common` would make every service that depends on that crate link the IAM
//! and STS service crates.
//!
//! ## What the decision is taken about
//!
//! The ACTION is `autoscaling-plans:<OperationName>` ([`ACTION_PREFIX`], this service's
//! `arnNamespace` and `sigv4Name`, `smithy_query(query="service_info")`) in front of the
//! operation the request named.
//!
//! The RESOURCE is [`ANY_RESOURCE`]. This service declares no resource shape and no ARN
//! member of its own — nothing in its model names a resource an action could be scoped to
//! (`smithy_query(query="digest")` lists six operations, none of them a tagging or policy
//! operation, and no input or output member carries an ARN of a scaling plan) — so an
//! action of it is taken on no resource of its own, and the only resource element a
//! statement can cover that call with is one that matches everything. A statement scoped to
//! an ARN pattern therefore covers no request to this service, which is exactly what the
//! shared evaluator answers for it: the pattern does not match, the statement is not about
//! the request, and the request falls to the default deny.
//!
//! The CONDITION CONTEXT is [`condition_context`], and it is handed over as the WHOLE
//! context of the request — so every key absent from it is one the request carries no value
//! for, whatever its name. That is a statement this service can make where most cannot:
//! it publishes no condition key of its own (the IAM Service Authorization Reference lists
//! none for AWS Auto Scaling, and the model declares no member a key could be built from),
//! no operation of it takes tags (so nothing fills `aws:RequestTag/<key>` or
//! `aws:TagKeys`), and a scaling plan holds no tags at all (so nothing fills
//! `aws:ResourceTag/<key>`) — what is left is the Region the call was made in and the
//! principal that made it. A clause asking whether such a key is ABSENT therefore holds, a
//! clause comparing it to a value does not, and a statement conditioned on a key this
//! service would have had to publish itself grants nothing. The handful of keys AWS fills
//! for every request of every service and this gate does not answer — the clock, the
//! transport, the user agent — are absent here too: a grant conditioned on one of them is
//! withheld rather than given.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An
//!   explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no user can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no
//! principal spelling, so every action it asks for falls to the default deny. (In the
//! assembled emulator the layer that authenticates a request refuses such a credential
//! before any handler runs.)
//!
//! Resolving the caller goes through STS's own `resolve_caller`, which first materialises
//! the session expiries the clock has already made due; that write is owed at the same
//! instant whether or not anybody called, which is why a REPORTING operation of this
//! service may take this decision too.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// This service's IAM action prefix: an action is `autoscaling-plans:<OperationName>`
/// ("Actions defined by AWS Auto Scaling", IAM Service Authorization Reference), which is
/// this service's `arnNamespace` and `sigv4Name`
/// (`smithy_query(query="service_info")`).
pub const ACTION_PREFIX: &str = "autoscaling-plans";

/// The resource an action of this service is judged against: the only one a statement can
/// cover a call that addresses no resource of its own with. See the module docs.
pub const ANY_RESOURCE: &str = "*";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The global condition key carrying the Region the request was made in ("aws:RequestedRegion
/// — the Region that was called in the request", IAM global condition context keys).
const REQUESTED_REGION_KEY: &str = "aws:RequestedRegion";

/// The global condition keys naming the principal the request speaks for: its ARN, the
/// account it belongs to, and — where it is an IAM user — its user name.
const PRINCIPAL_ARN_KEY: &str = "aws:PrincipalArn";
const PRINCIPAL_ACCOUNT_KEY: &str = "aws:PrincipalAccount";
const USERNAME_KEY: &str = "aws:username";

/// An authorization refusal: who was refused which action, and which of IAM's rules
/// withheld the grant.
#[derive(Debug, Clone)]
pub struct Denied {
    /// The principal the request speaks for, as `sts:GetCallerIdentity` reports it.
    principal: String,
    /// The IAM action the request asked for.
    action: String,
    /// Why the grant was withheld, as the refusal's closing clause words it.
    reason: String,
}

impl Denied {
    /// The refusal in IAM's own wording: the principal the credential speaks for, the
    /// action the request asked for, and which of IAM's rules refused it. Every value in
    /// it comes from the request and from the stored policies.
    ///
    /// The sentence names NO resource, and that is the whole of this service's form of it:
    /// an action here is taken on no resource of its own ([`ANY_RESOURCE`]), so there is
    /// nothing to name in a resource clause. Both halves are the shared ones
    /// (`::service_common::iam_authorization`), so a correction to IAM's wording reaches
    /// this service instead of being copied into it.
    #[must_use]
    pub fn message(&self) -> String {
        format!(
            "{} {}",
            iam::not_authorized_to_perform_action(&self.principal, &self.action),
            self.reason
        )
    }
}

/// The IAM action `operation` is authorized under: `autoscaling-plans:<OperationName>`.
#[must_use]
pub fn action_of(operation: &str) -> String {
    iam::iam_action(ACTION_PREFIX, operation)
}

/// Whether IAM lets this request perform the action of `operation` — the operation's own
/// name ([`::smithy_server_runtime::Operation::NAME`]).
///
/// `Ok(())` for a request IAM permits and for every caller this gate does not bound (see
/// the module docs); `Err` carries the refusal the operation answers as
/// `AccessDeniedException` ([`crate::scaffolded::Scaffolded::access_denied`]).
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
) -> Result<(), Denied> {
    let action = action_of(operation);
    let caller = caller(engine, ctx);
    let context = condition_context(ctx, &caller);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, and this service publishes no resource-based policy, so the decision
    // below rests on the action, the resource and the context.
    let request = iam::Request::new(&action, ANY_RESOURCE, &caller.principals)
        .with_context(&context)
        .with_complete_context();
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(caller.refused(&action, iam::IDENTITY_POLICY_EXPLICIT_DENY));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(caller.refused(&action, &iam::no_identity_policy_allows(&action)));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow is
    // not a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(&action),
        };
        return Err(caller.refused(&action, &reason));
    }
    Ok(())
}

/// The WHOLE condition context of a request to this service: the Region it was made in,
/// read off its own credential scope, and the principal it speaks for. See the module docs
/// for why nothing else is in it.
fn condition_context(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    caller: &Caller,
) -> Vec<(String, String)> {
    let mut context = vec![
        (
            REQUESTED_REGION_KEY.to_string(),
            crate::state::application_auto_scaling::request_region(ctx.parts()),
        ),
        (PRINCIPAL_ARN_KEY.to_string(), caller.arn.clone()),
        (
            PRINCIPAL_ACCOUNT_KEY.to_string(),
            ::engine::emulator_account_id().to_string(),
        ),
    ];
    // "aws:username — the friendly name of the principal that made the request" (IAM global
    // condition context keys), which only an IAM user has: read off the principal's ARN by
    // the one reading of that form this tree has.
    if let Some(user_name) = ::service_common::iam_role::user_name(&caller.arn) {
        context.push((USERNAME_KEY.to_string(), user_name.to_string()));
    }
    context
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the
    /// IAM role behind an assumed-role session.
    principals: Vec<String>,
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

    /// This caller's refusal of one action.
    fn refused(&self, action: &str, reason: &str) -> Denied {
        Denied {
            principal: self.arn.clone(),
            action: action.to_string(),
            reason: reason.to_string(),
        }
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's
    /// own accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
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
        // principal spelling, and every action it asks for falls to the default deny. The
        // key id it presented is NOT quoted back — this module echoes no value of the
        // request.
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
    // minted is the account's ambient identity — but IAM's store maps an access key id to
    // the user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the
    // user's policies rather than served as the account. A key the IAM store does not hold
    // either really is the account's own published credential.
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
        // An assumed-role session's permissions are the ROLE's, and the role is addressed
        // by the ARN the account holds it under — which carries its PATH, where the session
        // ARN does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            let role_arn = held.arn.clone();
            caller.principals.push(role_arn.clone());
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The decision one stored document reaches about this service's action, through the
    /// shared evaluator this gate consults, handed the resource and the condition context
    /// this gate hands it.
    fn decision(document: &str, action: &str, context: &[(String, String)]) -> Decision {
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, ANY_RESOURCE, &[])
                .with_context(context)
                .with_complete_context(),
        )
    }

    /// The condition context a request made in `region` by `principal` carries.
    fn context(region: &str, principal: &str) -> Vec<(String, String)> {
        vec![
            (REQUESTED_REGION_KEY.to_string(), region.to_string()),
            (PRINCIPAL_ARN_KEY.to_string(), principal.to_string()),
            (
                PRINCIPAL_ACCOUNT_KEY.to_string(),
                ::engine::emulator_account_id().to_string(),
            ),
        ]
    }

    /// RULE: the action asked about carries this service's own prefix, so a policy scoped
    /// to its actions covers every operation of it and nothing outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document =
            r#"{"Statement":[{"Effect":"Allow","Action":"autoscaling-plans:*","Resource":"*"}]}"#;
        let context = context("us-east-1", "arn:aws:iam::000000000000:user/probe");
        for operation in [
            "CreateScalingPlan",
            "DeleteScalingPlan",
            "DescribeScalingPlanResources",
            "DescribeScalingPlans",
            "GetScalingPlanResourceForecastData",
            "UpdateScalingPlan",
        ] {
            let action = action_of(operation);
            assert_eq!(
                action,
                format!("{ACTION_PREFIX}:{operation}"),
                "case {operation:?}: the action is this service's prefix and the operation"
            );
            let reached = decision(document, &action, &context);
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected autoscaling-plans:* to allow {action}, got \
                 {reached:?}"
            );
        }
        let outside = decision(document, "autoscaling:DescribeAutoScalingGroups", &context);
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected autoscaling-plans:* to grant nothing outside \
             this service, got {outside:?}"
        );
    }

    /// RULE: the refusal names the principal, the action and which of IAM's rules refused,
    /// and names no resource — an action of this service is taken on none.
    #[test]
    fn the_refusal_names_the_principal_and_the_action_and_no_resource() {
        let caller = Caller {
            arn: "arn:aws:iam::000000000000:user/asp-reader".to_string(),
            principals: Vec::new(),
            documents: Vec::new(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        };
        for operation in ["DescribeScalingPlans", "CreateScalingPlan"] {
            let action = action_of(operation);
            let reason = iam::no_identity_policy_allows(&action);
            let message = caller.refused(&action, &reason).message();
            assert_eq!(
                message,
                format!("User: {} is not authorized to perform: {action} {reason}", caller.arn),
                "case {operation:?}: expected IAM's wording, got {message:?}"
            );
            assert!(
                !message.contains("on resource"),
                "case {operation:?}: this service's actions name no resource, got {message:?}"
            );
        }
    }
}
