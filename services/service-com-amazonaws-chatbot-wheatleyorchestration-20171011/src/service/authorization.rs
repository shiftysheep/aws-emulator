// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step an operation runs BEFORE it reads or writes the chatbot store.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at the
//! request's own input, so a caller whose identity-based policies do not grant the action
//! is told it is not authorized rather than told anything about the resource it named, and
//! the call changes nothing. That decision is answered with the error code
//! `AccessDeniedException` (HTTP 403), which this service's model declares for no
//! operation at all — it belongs to the layer in FRONT of the service — so it travels
//! through [`crate::scaffolded::Scaffolded::AccessDenied`] rather than through an
//! operation's modeled error enum.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for (`sts_store::resolve_caller`, the same place
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one
//!    the caller reads back for the credentials it signed with), else the IAM user that
//!    owns the long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for
//!    that principal and the permissions boundary that caps them, read through the IAM
//!    service's OWN accessors (`principal_policies`, `permissions_boundary_document`),
//!    where the collection rule itself lives — so a policy `iam:PutRolePolicy` wrote takes
//!    effect on the next request, deleting it lifts it again, and this service reads an
//!    identity's permissions exactly as IAM's own authorizer does;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared
//!    evaluation of those documents against `(action, resource)`, so this service and
//!    every other one handed the same documents answer alike: an explicit `Deny` wins,
//!    otherwise an `Allow` about the request grants it, and with neither the request falls
//!    to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the ARN readings do. The
//! lookups stay in this service crate because hoisting them into `service-common` would
//! make every service that depends on that crate link the IAM and STS service crates.
//! WHICH IAM ENTITY a principal ARN names carries no such dependency, so it is read
//! through the shared [`::service_common::iam_role`] rather than parsed again here.
//!
//! AWS Chatbot publishes no resource-based policy of its own — the model declares no
//! policy operation and no policy member — so the decision here is the identity-based one
//! alone. The resource an operation is judged against is the ARN of the chatbot resource
//! the request NAMES, built from what the request carried rather than from a stored
//! record, so the decision does not depend on whether that resource exists. A call that
//! addresses NO single custom action — the listing of them, which names none — is judged
//! against the ARN naming every custom action of the Region it was made in
//! ([`crate::state::custom_actions_arn`]).
//!
//! ## The condition context
//!
//! A statement's `Condition` is decided from the values the REQUEST carries for the keys it
//! names, so every decision here is taken with the keys this gate can answer for
//! ([`PUBLISHED_CONDITION_KEYS`]):
//!
//! * `aws:ResourceTag/<key>` — one entry per tag the ADDRESSED chatbot resource holds, read
//!   from this service's own store ([`crate::state::ComAmazonawsChatbotWheatleyorchestration20171011State::resource_tags`]),
//!   which is what lets a grant or a guard written over a resource's tags decide the way IAM
//!   decides it;
//! * `aws:RequestTag/<key>` and `aws:TagKeys` — the tags the REQUEST itself carries, which
//!   is what a tag-on-create or a tagging call is scoped by;
//! * `aws:RequestedRegion` — the Region the request was made in, read off its own credential
//!   scope ([`request_region`]).
//!
//! They are PUBLISHED, so a request that carries no value for one of them answers that it
//! has none rather than leaving the clause undecided: a `Null` guard over a tag key the
//! addressed resource does not hold holds, and one over a key it does hold does not. A key
//! outside that set is a key this emulator does not model, and a statement conditioned on it
//! stays undecided — which never grants and never weakens a deny.
//!
//! ## Tag on create
//!
//! "To allow users to tag resources on creation, they must have permissions to use the
//! action that creates the resource as well as the tagging action" (IAM, tagging AWS
//! resources): a create carrying `Tags` is therefore judged twice
//! ([`authorize_create`]) — on the create's own action and on this service's tagging action
//! — and a principal allowed only the first creates nothing.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed
//!   policy belongs to AWS rather than to this account, so the IAM store holds no document
//!   for it; refusing on a grant this emulator cannot see would deny access AWS permits.
//!   An explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no
//! principal spelling, so every action it asks for is refused. (A session the
//! authenticating layer has already refused never reaches a handler at all.)

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::scaffolded::AccessDeniedException;

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// This service's IAM action prefix: an action is `chatbot:<OperationName>` ("Actions
/// defined by AWS Chatbot", IAM Service Authorization Reference), which is this service's
/// `arnNamespace` — the same string every ARN it publishes spells.
pub const ACTION_PREFIX: &str = crate::state::ARN_SERVICE;

/// The global condition key carrying the Region the request was made in ("`aws:RequestedRegion`
/// — the AWS Region that was called in the request", IAM global condition context keys).
const REQUESTED_REGION_KEY: &str = "aws:RequestedRegion";

/// The global condition key family carrying the tags the ADDRESSED resource holds
/// ("`aws:ResourceTag/tag-key` — compares the tag key-value pair that you specify in the
/// policy with the key-value pair attached to the resource"), written up to and including
/// the separator its members are named after.
const RESOURCE_TAG_PREFIX: &str = "aws:ResourceTag/";

/// The global condition key family carrying the tags the REQUEST carries
/// ("`aws:RequestTag/tag-key` — compares the tag key-value pair that was passed in the
/// request"), written the same way.
const REQUEST_TAG_PREFIX: &str = "aws:RequestTag/";

/// The global condition key carrying one value per tag KEY the request names
/// ("`aws:TagKeys` — compares the tag keys in a request"), which is what IAM's set
/// qualifiers compare against.
const TAG_KEYS_KEY: &str = "aws:TagKeys";

/// The condition keys this gate answers for, whether or not one request carries a value for
/// each: a key named here that the request has no value for answers that it has none, while
/// a key outside this set leaves its statement undecided. See the module docs.
const PUBLISHED_CONDITION_KEYS: &[&str] = &[
    REQUESTED_REGION_KEY,
    RESOURCE_TAG_PREFIX,
    REQUEST_TAG_PREFIX,
    TAG_KEYS_KEY,
];

/// The longest Region token [`request_region`] accepts: every published Region name is far
/// shorter.
const MAX_REGION_LEN: usize = 32;

/// The Region a request whose credential scope names none was made in: the emulator's own
/// default, which is the Region its endpoint answers for.
const DEFAULT_REGION: &str = "us-east-1";

/// What a request ASKS for, as the decision needs it: the chatbot resource it addresses and
/// the tags it carries, which is what the condition context is built from.
#[derive(Debug, Clone, Default)]
pub struct Asked {
    /// The ARN of the chatbot resource the request NAMES, or — for a request that names no
    /// single one — the ARN of the resources it reads (see the module docs).
    resource: String,
    /// The tags the request itself carries, as `(key, value)` pairs — the values of
    /// `aws:RequestTag/<key>`.
    request_tags: Vec<(String, String)>,
    /// Every tag KEY the request names: the keys of the tags it carries, and the keys an
    /// untagging request removes. The values of `aws:TagKeys`.
    tag_keys: Vec<String>,
}

impl Asked {
    /// A request addressing the chatbot resource `resource` names and carrying no tags.
    #[must_use]
    pub fn on(resource: &str) -> Self {
        Self {
            resource: resource.to_string(),
            ..Self::default()
        }
    }

    /// The same request, carrying the tags `tags` names — the values of
    /// `aws:RequestTag/<key>`, whose keys are also values of `aws:TagKeys`.
    #[must_use]
    pub fn with_request_tags<I>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = (String, String)>,
    {
        let tags: Vec<(String, String)> = tags.into_iter().collect();
        self.tag_keys
            .extend(tags.iter().map(|(key, _value)| key.clone()));
        self.request_tags = tags;
        self
    }

    /// The same request, naming the tag keys `keys` holds — an untagging request's own
    /// keys, which are values of `aws:TagKeys` exactly as a carried tag's key is.
    #[must_use]
    pub fn with_tag_keys<I>(mut self, keys: I) -> Self
    where
        I: IntoIterator<Item = String>,
    {
        self.tag_keys.extend(keys);
        self
    }

    /// Whether this request carries tags of its own, which is what makes it a tag-on-create
    /// ([`authorize_create`]).
    #[must_use]
    pub fn carries_tags(&self) -> bool {
        !self.request_tags.is_empty()
    }
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]) and `asked` what the request asks for: the
/// ARN of the chatbot resource it NAMES, and the tags it carries.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see
/// the module docs); the refusal otherwise, which `?` lifts into any operation's error
/// channel. Call it BEFORE the store is read or written.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises
/// the session expiries the clock has already made due; that write is owed at the same
/// instant whether or not anybody called, which is why a REPORTING operation of this
/// service may take this decision too. The tags of the addressed resource are READ from
/// this service's own store and given up again before the operation runs, so this decision
/// changes nothing a later caller sees.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    asked: &Asked,
) -> Result<(), AccessDeniedException> {
    let action = iam::iam_action(ACTION_PREFIX, operation);
    let resource = asked.resource.as_str();
    let caller = caller(engine, ctx);
    let context = condition_context(engine, ctx, asked);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, and this service publishes no resource-based policy (see the module
    // docs), so the decision below rests on the action, the resource and the context.
    let request = iam::Request::new(&action, resource, &caller.principals)
        .with_context(&context)
        .with_published_keys(PUBLISHED_CONDITION_KEYS);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource,
            &iam::no_identity_policy_allows(&action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow
    // is not a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(&action),
        };
        return Err(not_authorized(&caller.arn, &action, resource, &reason));
    }
    Ok(())
}

/// Authorize a CREATE, which may carry tags of its own.
///
/// "To allow users to tag resources on creation, they must have permissions to use the
/// action that creates the resource as well as the tagging action" (IAM, tagging AWS
/// resources): a create carrying `Tags` is judged on BOTH, on the resource the create would
/// mint, so a principal allowed only the create is refused and creates nothing. A create
/// carrying no tag asks for no tagging and is judged on its own action alone.
///
/// The tagging action's name is read off this service's own tagging operation rather than
/// spelled here, so the two cannot drift apart.
pub fn authorize_create<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    asked: &Asked,
) -> Result<(), AccessDeniedException> {
    authorize(engine, ctx, operation, asked)?;
    if asked.carries_tags() {
        authorize(engine, ctx, tagging_operation::<Eng>(), asked)?;
    }
    Ok(())
}

/// The name of the operation that tags a chatbot resource, which is the action a tag-on-create
/// also needs ([`authorize_create`]).
fn tagging_operation<Eng: Send + Sync + 'static>() -> &'static str {
    <crate::ops::tag_resource::TagResource<Eng> as ::smithy_server_runtime::Operation>::NAME
}

/// The condition keys this request carries values for: the tags the ADDRESSED resource
/// holds, the tags the request itself names, and the Region it was made in. See the module
/// docs for why nothing else is in it.
fn condition_context<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    asked: &Asked,
) -> Vec<(String, String)> {
    let mut context = vec![(REQUESTED_REGION_KEY.to_string(), request_region(ctx))];
    // A READ of this service's own store, taken and given up again before the operation
    // runs, so it changes nothing a later caller sees.
    if let Some(state) = crate::state::service_state(engine) {
        let store = state.lock();
        if let Some(tags) = store.resource_tags(&asked.resource) {
            for (key, value) in tags {
                context.push((format!("{RESOURCE_TAG_PREFIX}{key}"), value.clone()));
            }
        }
    }
    for (key, value) in &asked.request_tags {
        context.push((format!("{REQUEST_TAG_PREFIX}{key}"), value.clone()));
    }
    for key in &asked.tag_keys {
        context.push((TAG_KEYS_KEY.to_string(), key.clone()));
    }
    context
}

/// The Region this request was made in, which is the value `aws:RequestedRegion` answers
/// with: the Region of the credential scope the request was signed under.
///
/// A request whose scope carries no Region, or one the ARN grammar (`[a-zA-Z0-9-]+`, and
/// short enough to be a published Region name) cannot hold, was made in the emulator's
/// default Region — the one its endpoint answers for.
///
/// `pub` so a handler whose resource is the Region's own ([`crate::state::custom_actions_arn`])
/// reads the Region the same way the condition context does.
pub fn request_region(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| {
            !region.is_empty()
                && region.len() <= MAX_REGION_LEN
                && region
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The refusal IAM states an authorization failure with: who was refused, which action,
/// on which resource, and which of IAM's two rules refused it. Every value in it comes
/// from the request and from the stored policies — the principal from the credential the
/// request presented, the action from the operation it named, the resource from the ARN it
/// addressed, or — where it addressed no single one — of the resources it reads.
///
/// The sentence itself is the shared one every service's gate states a refusal with
/// ([`iam::not_authorized_by_identity_policy`]), so IAM's wording lives in one place rather
/// than being spelled again here.
fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    AccessDeniedException::new(iam::not_authorized_by_identity_policy(
        principal, action, resource, reason,
    ))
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
        // key id it presented is NOT quoted back — this module echoes no credential of the
        // request — and in the assembled emulator the layer that authenticates a request
        // refuses an expired credential before any handler runs.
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
        // by the ARN the account holds it under — which carries its PATH, where the
        // session ARN does not.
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
mod tests {
    use super::*;

    /// The decision one stored document reaches about an action on a resource, through the
    /// shared evaluator this gate consults.
    fn decision(document: &str, action: &str, resource: &str) -> Decision {
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, resource, &[]),
        )
    }

    /// RULE: the action this gate asks about is `chatbot:<OperationName>`, so a policy
    /// scoped to this service's actions covers every operation of it and nothing outside
    /// it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document = r#"{"Statement":[{"Effect":"Allow","Action":"chatbot:*","Resource":"*"}]}"#;
        for operation in [
            "CreateCustomAction",
            "GetCustomAction",
            "UpdateCustomAction",
            "DeleteCustomAction",
            "AssociateToConfiguration",
            "DisassociateFromConfiguration",
        ] {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let reached = decision(document, &action, "*");
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected chatbot:* to allow {action}, got {reached:?}"
            );
        }
        let outside = decision(document, "s3:GetObject", "*");
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected chatbot:* to grant nothing outside this \
             service, got {outside:?}"
        );
    }

    /// RULE: the refusal names the principal, the action, the resource the request
    /// addressed and which of IAM's rules refused — every part taken from the request and
    /// the stored policies.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = "arn:aws:sts::000000000000:assumed-role/chatbot-operator/session-1";
        // (case, the operation, the resource it addressed)
        let rows: &[(&str, &str, String)] = &[
            (
                "a create, judged against the ARN it would mint",
                "CreateCustomAction",
                crate::state::custom_action_arn("run-command"),
            ),
            (
                "a read, judged against the ARN it addressed",
                "GetCustomAction",
                crate::state::custom_action_arn("a"),
            ),
        ];
        for (case, operation, resource) in rows {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let reason = format!("because no identity-based policy allows the {action} action");
            let refusal = not_authorized(principal, &action, resource, &reason);
            assert_eq!(
                refusal.message,
                format!(
                    "User: {principal} is not authorized to perform: {action} on resource: \
                     {resource} {reason}"
                ),
                "case {case:?}: expected IAM's wording, got {:?}",
                refusal.message
            );
        }
    }
}
