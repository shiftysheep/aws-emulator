// SPDX-License-Identifier: CC0-1.0

//! Whether the CALLER's own identity-based IAM policies let a request to this control plane
//! perform the action it asks for — the decision every implemented operation takes BEFORE it
//! reads or writes anything of this service's store.
//!
//! `AccessDeniedException` (HTTP 403 on the shape, "You do not have sufficient access to
//! perform this action.") is declared by every operation of this model, so it is the answer
//! each of them gives a caller whose permissions do not cover the action it named. AWS takes
//! that decision at the IAM layer, ahead of the service reading anything, so the refusal says
//! nothing about the key or the alias the request addressed — not whether it exists, what
//! attributes it carries, or whether its name is free. That is what keeps a MISSING GRANT
//! distinguishable from this service's own verdicts: the first is `AccessDeniedException`, the
//! second one of the modelled refusals (`ResourceNotFoundException`, `ValidationException`,
//! `ConflictException`).
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for ([`sts_store::resolve_caller`], the same record `sts:GetCallerIdentity`
//!    answers from), else the IAM user that owns the long-term key, else the account's own
//!    published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    own accessors (`principal_policies`, `permissions_boundary_document`), so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next request and deleting it lifts it
//!    again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the one shared evaluation of
//!    those documents against `(action, resource, context)`, so this service and every other
//!    one handed the same documents answer alike: an explicit `Deny` wins, otherwise an
//!    `Allow` about the request grants it, and with neither the request falls to IAM's default
//!    deny.
//!
//! Only the store LOOKUPS live here; neither the decision, nor the wording of a refusal, nor
//! the reading of a principal ARN does. The lookups stay in this crate because the IAM service
//! crate itself depends on `service-common`, so the shared crate cannot read IAM's store
//! without a dependency cycle.
//!
//! ## The action, the resource and the tags
//!
//! The action is `payment-cryptography:<OperationName>`: this endpoint's actions are published
//! under the signing name its requests are signed with (`aws.auth#sigv4` `name` —
//! `smithy_query(query="service_info")`), which is read off the request's own resolved
//! identity rather than restated here, so a policy written for `payment-cryptography:*` covers
//! these calls and nothing outside the namespace does.
//!
//! The resource is the ARN of the thing the request addresses, in the form this namespace
//! publishes for it: a KEY's ARN for the operations taken on a key, an ALIAS's ARN for the
//! operations taken on a name ([`alias_resource`]), the collection ARN naming every key or
//! every alias of the account and Region for a create or a list that addresses no single one
//! ([`every_key_resource`], [`every_alias_resource`]), and [`EVERY_RESOURCE`] for an action
//! that addresses neither family (an account-wide setting). A key addressed by alias is decided
//! against the ARN the store holds that key under ([`key_resource`]), the same ARN a statement
//! scoped to that key states; an identifier the store does not hold is decided AS CARRIED, so
//! no statement scoped to a key ARN covers it while one over every resource still does, and the
//! caller learns nothing from the verdict about whether that key exists.
//!
//! What a REFUSAL names as the resource is what the service reports for that call, which is not
//! always the ARN the statement was matched against: a resource the REQUEST named is reported
//! by the `<type>/<id>` resource portion of its ARN ([`reported_key_resource`]) — an alias as
//! `alias/<name>`, the way the request spelled it, and a key the request addressed as
//! `key/<id>` — while the statement that decides it is written over that resource's whole ARN.
//! A call that addresses no single resource is reported against the collection ARN it is
//! judged by, since there is no one resource to name.
//!
//! A request that WRITES tags determines the global tag condition keys in full — one
//! `aws:RequestTag/<key>` per tag it passes and one `aws:TagKeys` value per key it names — so
//! those travel with the access request and a grant or a deny narrowed by them is decided
//! here exactly as IAM decides it. A request that passes tags at creation time also performs
//! the service's TAGGING action, so a caller that may create the resource but may not tag it
//! is refused and nothing is created ([`authorize_tag_on_create`]).
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS nor
//!   IAM holds a record for resolves to [`sts_store::ambient_identity`], which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to the account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the store
//!   DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no user can exist.
//!
//! An expired session credential speaks for nobody: it carries no document, so every action it
//! asks for is refused, and the refusal names that state rather than the key it presented,
//! which this module never quotes back.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::{AccessDeniedException, Tag};

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The resource an action that addresses neither a key nor an alias is judged against, as IAM
/// writes it for such a request: every resource.
pub const EVERY_RESOURCE: &str = "*";

/// The operation whose action TAGS a resource of this service, which a create carrying tags
/// performs besides its own: "To tag an existing Amazon Web Services Payment Cryptography key,
/// use the TagResource operation" (`CreateKeyInput$Tags`' own documentation), and tagging at
/// creation time is that same write.
pub const TAGGING_OPERATION: &str = "TagResource";

/// The condition keys an access request of this service declares it models, so a clause over a
/// tag key the request names no value for is decided as absent rather than left undecided: a
/// request determines in full which tags it writes and which keys it removes.
const PUBLISHED_CONDITION_KEYS: &[&str] =
    ::service_common::attached_session_tags::ATTACHED_TAG_PUBLISHED_CONDITION_KEYS;

/// This endpoint's IAM action namespace, which is the name every request to it is signed under
/// — read off the request's own resolved identity, so the actions this gate asks about cannot
/// name a different service from the one that served the request.
fn action_prefix<'ctx>(ctx: &'ctx ::smithy_server_runtime::OperationContext<'_>) -> &'ctx str {
    ctx.identity().signing_name()
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]) and `resource` the ARN it addresses.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the modelled `AccessDeniedException` otherwise, which each operation lifts
/// into its own error channel. Call it FIRST in a handler, before the store is read or
/// written.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which materialises the
/// session expiries the clock has already made due; that write is owed at the same instant
/// whether or not anybody called, which is why a reporting operation of this service may take
/// this decision too.
///
/// Asked with NO store guard of this service held.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
) -> Result<(), AccessDeniedException> {
    decide(
        engine,
        ctx,
        operation,
        Resource::named(resource),
        &[],
    )
}

/// [`authorize`] for an ALIAS operation: the decision is taken against the alias's own ARN, so
/// a statement scoped to a name — or to a prefix of names — covers it, while the refusal names
/// the alias the way the request spelled it, which is how the service reports the resource of
/// such a call.
pub fn authorize_alias<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    region: &str,
    alias_name: &str,
) -> Result<(), AccessDeniedException> {
    let judged = alias_resource(region, alias_name);
    decide(
        engine,
        ctx,
        operation,
        Resource {
            judged: &judged,
            reported: alias_name,
        },
        &[],
    )
}

/// [`authorize`] for a request that WRITES tags: the same decision, taken with the tags the
/// request itself names in the condition context, so a grant or a deny narrowed by
/// `aws:RequestTag/<key>` or `aws:TagKeys` decides it as IAM does.
pub fn authorize_tagging<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
    tags: &[Tag],
) -> Result<(), AccessDeniedException> {
    authorize_tagging_reported_as(engine, ctx, operation, resource, resource, tags)
}

/// [`authorize_tagging`] for a request whose refusal NAMES another resource than the one the
/// decision is taken against.
///
/// The split an ALIAS operation already needs ([`authorize_alias`]) and for the same reason:
/// the resource a statement is written over is an ARN, while the resource the service reports
/// for the call is the one the REQUEST named. It is the whole of what a create whose request
/// addresses an existing resource needs — the resource being created has no ARN yet, so the
/// decision stays over the collection, while the refusal names what the request asked about.
pub fn authorize_tagging_reported_as<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    judged: &str,
    reported: &str,
    tags: &[Tag],
) -> Result<(), AccessDeniedException> {
    decide(
        engine,
        ctx,
        operation,
        Resource { judged, reported },
        &tag_context(tags),
    )
}

/// The resource a refusal of this service NAMES for the key identifier `identifier` the
/// request carried: the `<type>/<id>` resource portion of its ARN.
///
/// The form this service reports a resource in, which is what [`authorize_alias`] already
/// names an alias by (`alias/<name>`, the resource portion of the alias ARN a statement is
/// written over) and what a key is named by too (`key/<id>`). An identifier that is not an
/// ARN — the bare `alias/<name>` form the modelled `KeyArnOrKeyAliasType` admits — already IS
/// that portion and is named as carried.
pub fn reported_key_resource(identifier: &str) -> &str {
    ::service_common::arn::resource(identifier).unwrap_or(identifier)
}

/// [`authorize`] for a request that REMOVES tags: the keys it names are what `aws:TagKeys`
/// carries, since that key holds "the tag keys that are in the request" whichever way the
/// request names them.
pub fn authorize_untagging<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
    tag_keys: &[String],
) -> Result<(), AccessDeniedException> {
    let context: Vec<(String, String)> = tag_keys
        .iter()
        .map(|key| {
            (
                ::service_common::attached_session_tags::TAG_KEYS_CONDITION_KEY.to_string(),
                key.clone(),
            )
        })
        .collect();
    decide(
        engine,
        ctx,
        operation,
        Resource::named(resource),
        &context,
    )
}

/// Authorize the TAGS a create applies at creation time: besides the create's own action, such
/// a request performs this service's tagging action, so a caller that may create the resource
/// but may not tag it is refused and nothing is created.
///
/// A request carrying no tag performs no tagging action and is not judged for one. The
/// resource the decision is taken against is the one the create is judged against, because the
/// resource being created has no ARN yet: a grant of the tagging action over the collection, or
/// over every resource, covers such a request, while one scoped to a particular ARN does not —
/// the one place this decision is narrower than AWS's, where the new resource's own ARN is what
/// the tagging action is evaluated against.
pub fn authorize_tag_on_create<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource: &str,
    tags: &[Tag],
) -> Result<(), AccessDeniedException> {
    authorize_tag_on_create_reported_as(engine, ctx, resource, resource, tags)
}

/// [`authorize_tag_on_create`] for a create whose refusal NAMES another resource than the one
/// the decision is taken against ([`authorize_tagging_reported_as`]).
pub fn authorize_tag_on_create_reported_as<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    judged: &str,
    reported: &str,
    tags: &[Tag],
) -> Result<(), AccessDeniedException> {
    if tags.is_empty() {
        return Ok(());
    }
    authorize_tagging_reported_as(engine, ctx, TAGGING_OPERATION, judged, reported, tags)
}

/// The condition context the tags a request WRITES determine: one `aws:RequestTag/<key>`
/// holding the value written under that key, and one `aws:TagKeys` value per key named.
fn tag_context(tags: &[Tag]) -> Vec<(String, String)> {
    let mut context = Vec::with_capacity(tags.len().saturating_mul(2));
    for tag in tags {
        context.push((
            format!(
                "{}{}",
                ::service_common::attached_session_tags::REQUEST_TAG_CONDITION_KEY_FAMILY,
                tag.key
            ),
            tag.value.clone(),
        ));
        context.push((
            ::service_common::attached_session_tags::TAG_KEYS_CONDITION_KEY.to_string(),
            tag.key.clone(),
        ));
    }
    context
}

/// The resource ONE decision is about: the ARN it is taken against, and how the refusal names
/// it.
///
/// The two differ where the service reports a resource by the identifier the request carried
/// while the statement that decides it is written over an ARN — an alias, which a caller names
/// `alias/<name>` and a policy scopes by its whole ARN.
#[derive(Debug, Clone, Copy)]
struct Resource<'a> {
    /// The ARN the policy documents are evaluated against.
    judged: &'a str,
    /// What a refusal names as the resource the decision was taken about.
    reported: &'a str,
}

impl<'a> Resource<'a> {
    /// A resource a statement and a refusal spell the same way.
    fn named(resource: &'a str) -> Self {
        Self {
            judged: resource,
            reported: resource,
        }
    }
}

/// The ARN naming EVERY key of this account in `region`: the resource a call that addresses no
/// single key is judged and reported against, since the key a create would mint has no ARN of
/// its own yet.
pub fn every_key_resource(region: &str) -> String {
    ::engine::emulator_arn(
        crate::state::ARN_SERVICE,
        region,
        &format!("{}*", crate::state::KEY_ARN_RESOURCE_PREFIX),
    )
}

/// The ARN naming EVERY alias of this account in `region`, the twin of
/// [`every_key_resource`] for the alias registry.
pub fn every_alias_resource(region: &str) -> String {
    ::engine::emulator_arn(
        crate::state::ARN_SERVICE,
        region,
        &format!("{}*", crate::state::ALIAS_NAME_PREFIX),
    )
}

/// The resource a decision about the key `identifier` is taken against: the `KeyArn` this
/// store holds that key under, and otherwise the identifier the request carried.
///
/// The ARN is what an IAM statement names a key by, so a request addressing its key by an
/// alias is decided against the same ARN a statement scoped to that key states. The store is
/// read with no guard of this service held by the caller, and nothing here writes to it.
pub fn key_resource<Eng: Send + Sync + 'static>(engine: &Eng, identifier: &str) -> String {
    let registered = crate::state::service_state(engine)
        .and_then(|keys| keys.lock().resolve_key_arn(identifier));
    registered.unwrap_or_else(|| identifier.to_string())
}

/// The ARN of the alias `alias_name` in `region`: the resource form this namespace publishes
/// for a name, which is what a statement scoped to an alias — or to a prefix of alias names —
/// states.
///
/// Built from the name the request carried rather than from a stored binding, so the decision
/// does not depend on whether the alias exists: a create is judged against the name it asks
/// for, exactly as a delete is judged against the name it names.
pub fn alias_resource(region: &str, alias_name: &str) -> String {
    ::engine::emulator_arn(crate::state::ARN_SERVICE, region, alias_name)
}

/// The decision itself: whether the documents in force on this request's caller let it perform
/// `operation` on `resource` under `context`.
fn decide<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: Resource<'_>,
    context: &[(String, String)],
) -> Result<(), AccessDeniedException> {
    let action = iam::iam_action(action_prefix(ctx), operation);
    let caller = caller(engine, ctx);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, so the decision below rests on the action, the resource and the context.
    let request = iam::Request::new(&action, resource.judged, &caller.principals)
        .with_context(context)
        .with_published_keys(PUBLISHED_CONDITION_KEYS);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // Taken FIRST, so an explicit `Deny` in a document that CAN be read refuses the request
    // whatever else the principal carries — including a grant this emulator cannot read, which
    // only lifts the DEFAULT deny of a request no readable statement allows.
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource.reported,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    if !(iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded()) {
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource.reported,
            &iam::no_identity_policy_allows(&action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names it;
            // a boundary that merely states nothing withheld the grant the identity-based
            // policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(&action),
        };
        return Err(not_authorized(
            &caller.arn,
            &action,
            resource.reported,
            &reason,
        ));
    }
    Ok(())
}

/// The modelled refusal of an unauthorized request: IAM's own sentence — the principal that
/// signed, the action it asked for, the resource the request addressed and which of IAM's
/// rules withheld the grant — built by the shared helper, so this service and every other one
/// that reaches the same decision word it alike.
fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    AccessDeniedException {
        message: Some(iam::not_authorized_by_identity_policy(
            principal, action, resource, reason,
        )),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM
    /// role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not hold
    /// — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
    /// accessors: the documents in force on it, whether it carries an attachment whose document
    /// this emulator cannot read, and the permissions boundary that caps it.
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

/// The principal this request speaks for, with the identity-based policies in force on it.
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
        // No STS store on this engine: the only identity a request can present is the account's
        // own published credential, which holds no identity policy.
        None => Ok(sts_store::ambient_identity()),
    };
    // An expired session credential speaks for nobody: it carries no document, so every action
    // it asks for falls to the default deny — and the refusal names the credential's STATE
    // rather than the key id that was presented, which this module never quotes back.
    let identity = match identity {
        Ok(identity) => identity,
        Err(_) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            }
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
    // user that owns it (the map `iam:GetUser` resolves a caller through), so a request signed
    // with one speaks for THAT user and is judged on the user's policies. A key the IAM store
    // does not hold either really is the account's own published credential.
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
    caller
}

#[cfg(test)]
mod tests {
    use super::{iam, Decision};

    /// What one stored document says about `action` on `resource`, through the shared
    /// evaluator this gate consults.
    fn decision(document: &str, action: &str, resource: &str) -> Decision {
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, resource, &[]),
        )
    }

    /// RULE: the action this gate asks about carries this service's namespace and the
    /// operation's own name, so a document written over that namespace covers these calls and
    /// one written over another service's covers none of them.
    #[test]
    fn the_action_asked_about_carries_this_services_namespace() {
        let resource = super::alias_resource("us-west-2", "alias/payments");
        let action = iam::iam_action(crate::state::ARN_SERVICE, "CreateAlias");
        assert_eq!(
            action, "payment-cryptography:CreateAlias",
            "case the action: expected the namespace and the operation name, got {action}"
        );
        // (case, the document in force, what it says about this action)
        let rows: &[(&str, &str, Decision)] = &[
            (
                "every action of this namespace",
                r#"{"Statement":[{"Effect":"Allow","Action":"payment-cryptography:*",
                 "Resource":"*"}]}"#,
                Decision::Allowed,
            ),
            (
                "exactly this action",
                r#"{"Statement":[{"Effect":"Allow","Action":"payment-cryptography:CreateAlias",
                 "Resource":"*"}]}"#,
                Decision::Allowed,
            ),
            (
                "another operation of this namespace",
                r#"{"Statement":[{"Effect":"Allow","Action":"payment-cryptography:CreateKey",
                 "Resource":"*"}]}"#,
                Decision::NotStated,
            ),
            (
                "another service entirely",
                r#"{"Statement":[{"Effect":"Allow","Action":"kms:*","Resource":"*"}]}"#,
                Decision::NotStated,
            ),
            (
                "an explicit deny of this action beside an allow of the namespace",
                r#"{"Statement":[
                 {"Effect":"Allow","Action":"payment-cryptography:*","Resource":"*"},
                 {"Effect":"Deny","Action":"payment-cryptography:CreateAlias",
                  "Resource":"*"}]}"#,
                Decision::Denied,
            ),
        ];
        for (case, document, expected) in rows {
            let reached = decision(document, &action, &resource);
            assert_eq!(
                reached, *expected,
                "case {case:?}: expected {expected:?} for {action}, got {reached:?}"
            );
        }
    }

    /// RULE: an alias is addressed by its own ARN, so a statement scoped to one alias name — or
    /// to a PREFIX of alias names — covers the names it spells and no others.
    #[test]
    fn a_statement_is_read_for_the_alias_arn_the_request_names() {
        let action = iam::iam_action(crate::state::ARN_SERVICE, "CreateAlias");
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{action}",
             "Resource":"{}"}}]}}"#,
            super::alias_resource("us-west-2", "alias/team-in-*")
        );
        // (case, the alias name the request asks for, whether the grant covers it)
        let rows: &[(&str, &str, bool)] = &[
            ("a name the prefix spells", "alias/team-in-1", true),
            ("another name under the prefix", "alias/team-in-other", true),
            ("the prefix itself", "alias/team-in-", true),
            ("a name outside the prefix", "alias/team-out-1", false),
            ("a name of another team", "alias/other", false),
        ];
        for (case, alias_name, covered) in rows {
            let resource = super::alias_resource("us-west-2", alias_name);
            let said = decision(&document, &action, &resource);
            let allowed = said == Decision::Allowed;
            assert_eq!(
                allowed, *covered,
                "case {case:?}: expected the grant to {}cover {resource}, got {said:?}",
                if *covered { "" } else { "not " }
            );
        }
    }
}
