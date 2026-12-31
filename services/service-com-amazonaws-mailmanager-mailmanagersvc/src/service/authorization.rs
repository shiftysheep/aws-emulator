// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step an ingress-endpoint operation takes BEFORE it validates the request or
//! reads and writes anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what the
//! handler would do, so a caller whose identity-based policies do not grant the action is told
//! it is not authorized rather than told anything about the resources the request named, and
//! the call performs nothing. The refusal is `AccessDeniedException` at HTTP 403 — the error
//! every operation of every service can answer, which this service's model declares as a shape
//! and many of its operations list; an operation whose own error list omits it widens that same
//! shape in through `extra_errors`, so the refusal travels through the operation's own error
//! channel and carries the status and the code the model gives it.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for (`sts_store::resolve_caller`, the same record `sts:GetCallerIdentity`
//!    answers from, so the principal a refusal blames is the one the caller reads back for the
//!    credentials it signed with), else the IAM user that owns the long-term key, else the
//!    account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's OWN
//!    accessors (`principal_policies`, `permissions_boundary_document`), where the collection
//!    rule itself lives — so a document `iam:PutUserPolicy` wrote takes effect on the next
//!    request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation of
//!    those documents against `(action, resource, condition context)`, so this service and
//!    every other one handed the same documents answer alike: an explicit `Deny` wins,
//!    otherwise an `Allow` about the request grants it, and with neither the request falls to
//!    IAM's default deny.
//!
//! ## The action and the resource
//!
//! The action is `<arn namespace>:<OperationName>` — `ses`
//! (`smithy_query(query="service_info")` reports `arnNamespace: ses` and `sigv4Name: ses` for
//! this service), which is the namespace every ARN this service mints is built in — so one
//! statement scoped to that namespace's actions covers every operation it names and nothing
//! outside it.
//!
//! The resource is the one the REQUEST addresses: the ARN of the ingress endpoint its input
//! names, and — for a create or a listing, which address no endpoint of their own — the
//! COLLECTION of this account's ingress endpoints in the Region the call was signed for
//! ([`collection_arn`]), since the endpoint a create would make has no ARN yet.
//!
//! ## The condition context
//!
//! A statement's `Condition` is part of its grant, so the decision is taken with the keys this
//! gate can answer for ([`PUBLISHED_CONDITION_KEYS`]): `aws:ResourceTag/<key>` for the tags the
//! addressed resource HOLDS, read out of this service's own store, `aws:RequestTag/<key>` with
//! `aws:TagKeys` for the tags the request itself NAMES, and the keys the request publishes of
//! its own ([`RequestContext::service_keys`]) — what an ingress-endpoint request states about
//! the endpoint it asks for: its type, and the rule set and traffic policy it attaches. A key
//! outside that set leaves its statement undecided, which never grants and never weakens a
//! deny.
//!
//! ## Applying tags at creation time
//!
//! Besides the create's own action, a create that passes tags performs this service's TAGGING
//! action on the resource being created, which AWS separates from the create
//! ([`authorize_tag_on_create`]): a caller that may create the endpoint but may not tag it is
//! refused and nothing is created. It is decided by the same evaluation of the same documents,
//! so a caller refused it reads IAM's sentence about THAT action.
//!
//! Only the store LOOKUPS live here; neither the decision nor the ARN readings do. That is the
//! same split every other gate in this tree makes, and the lookups stay in this crate for the
//! reason those keep theirs there: hoisting them into `service-common` would make every service
//! that depends on that crate link the IAM and STS service crates.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS nor
//!   IAM holds a record for resolves to the account's own identity, which is not a principal
//!   the IAM store holds policies for — the position AWS account root credentials are in. Such
//!   a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the store
//!   DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused. (A session the authenticating layer has
//! already refused never reaches a handler at all.)

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::{AccessDeniedException, Tag};

/// The resource an action that is not resource-scoped is judged against, as IAM writes it for
/// such a request.
pub const ANY_RESOURCE: &str = "*";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// This service's IAM action prefix: Mail Manager is the Amazon SES feature whose actions and
/// resources live in SES's own namespace (`smithy_query(query="service_info")` reports
/// `arnNamespace: ses`), which is the string every ARN this service builds carries.
pub const ACTION_PREFIX: &str = "ses";

/// The resource-type segment the ARN of an ingress endpoint carries, as
/// [`crate::state::ingress_point_arn`] builds it — what the COLLECTION a create or a listing
/// addresses is named by.
pub const INGRESS_POINT_RESOURCE_TYPE: &str = "mailmanager-ingress-point";

/// The condition keys this gate can answer for, whether or not a request carries a value for
/// each: the global tag families, written up to and including the separator their members are
/// named after, beside the keys the REQUEST itself publishes
/// ([`RequestContext::service_keys`]). A key outside that set leaves its statement undecided,
/// which never grants and never weakens a deny.
const PUBLISHED_CONDITION_KEYS: &[&str] = &["aws:RequestTag/", "aws:ResourceTag/", "aws:TagKeys"];

/// The condition key an ingress-endpoint request reports the TYPE of the endpoint under, in
/// this service's own key namespace — where every key of this SES feature carries the feature's
/// name after the namespace: the value of the request member that names it
/// (`CreateIngressPointRequest$Type`, "the type of the ingress endpoint to create", one of
/// `AUTH | MTLS | OPEN`), so a grant written against it admits exactly the endpoint types the
/// account means to have.
pub const INGRESS_POINT_TYPE_KEY: &str = "ses:MailManagerIngressPointType";

/// The condition key such a request reports the rule set it ATTACHES under, as that rule set's
/// ARN — the value a grant scoped to one rule set is written against.
pub const RULE_SET_ARN_KEY: &str = "ses:MailManagerRuleSetArn";

/// The condition key such a request reports the traffic policy it ATTACHES under, as that
/// policy's ARN, for the same reason.
pub const TRAFFIC_POLICY_ARN_KEY: &str = "ses:MailManagerTrafficPolicyArn";

/// The operation whose action tags a resource of this service, which is what a request passing
/// tags at creation time also performs: "adds one or more tags to the specified resource"
/// (`TagResource` doc).
pub const TAGGING_OPERATION: &str = "TagResource";

/// What ONE request states about itself for the condition keys: the tags it names, and the
/// values of this service's own condition keys its members decide.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestContext<'a> {
    /// The tags the request APPLIES, as a `Tags` member carries them.
    pub applied_tags: &'a [Tag],
    /// This service's own condition keys the request states a value for, as `(key, value)`
    /// pairs — [`INGRESS_POINT_TYPE_KEY`] and the two attachment ARNs for a request that asks
    /// for an ingress endpoint, say. A key named here is one the request knows in full, so it
    /// is published with the tag families.
    pub service_keys: &'a [(&'a str, String)],
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]), `resource` the ARN the request ADDRESSES and
/// `request` what the request states about itself for the condition keys.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the modelled refusal otherwise, which each operation returns as its own
/// `AccessDeniedException`. Call it BEFORE the store is read or written, and with the ARN built
/// from what the request carried rather than one resolved from a stored record, so the decision
/// does not depend on whether that resource exists — which is also what keeps a refused call
/// from telling an unauthorized caller whether it does.
pub fn authorize_request<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
    request: RequestContext<'_>,
) -> Result<(), AccessDeniedException> {
    let action = format!("{ACTION_PREFIX}:{operation}");
    let context = condition_context(engine, resource, request);
    let published: Vec<&str> = request.service_keys.iter().map(|(key, _)| *key).collect();
    decide(engine, ctx, &action, resource, &context, &published)
}

/// Authorize the TAGS a create applies at creation time: besides the create's own action, such
/// a request performs this service's TAGGING action, so a caller that may create the resource
/// but may not tag it is refused and nothing is created.
///
/// `resource` is the resource the tags land on, so the decision is taken on the same
/// `(action, resource, context)` triple the separate tagging call would be. For a CREATE that
/// is the collection the create reaches ([`collection_arn`]), because the resource being
/// created has no ARN yet: a grant of the tagging action scoped to the collection, or to every
/// resource, covers such a request, while one scoped to a particular resource's ARN does not —
/// which is the one place this decision is narrower than AWS's, where the new resource's own
/// ARN is what the tagging action is evaluated against. A request carrying no tag performs no
/// tagging action and is not judged for one.
pub fn authorize_tag_on_create<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource: &str,
    tags: &[Tag],
) -> Result<(), AccessDeniedException> {
    if tags.is_empty() {
        return Ok(());
    }
    authorize_request(
        engine,
        ctx,
        TAGGING_OPERATION,
        resource,
        RequestContext {
            applied_tags: tags,
            ..RequestContext::default()
        },
    )
}

/// The ARN a request that names no resource of its own is judged against: every resource of
/// `resource_type` this account holds in the Region the caller signed for.
///
/// A create and a listing name no single resource, so what IAM evaluates is the collection the
/// action reaches — built through the same ARN builder every resource ARN this service mints
/// comes from, so a policy scoped to this account's resources covers it.
#[must_use]
pub fn collection_arn(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource_type: &str,
) -> String {
    ::engine::emulator_arn(
        ACTION_PREFIX,
        &crate::state::request_region(ctx),
        &format!("{resource_type}/*"),
    )
}

/// The condition keys this request carries values for: the tags the addressed resource HOLDS,
/// the tags the request itself names, and this service's own keys the request states.
fn condition_context<Eng: Send + Sync + 'static>(
    engine: &Eng,
    resource: &str,
    request: RequestContext<'_>,
) -> Vec<(String, String)> {
    let mut context: Vec<(String, String)> = resource_tags(engine, resource)
        .into_iter()
        .map(|(tag, value)| (format!("aws:ResourceTag/{tag}"), value))
        .collect();
    for tag in request.applied_tags {
        context.push((format!("aws:RequestTag/{}", tag.key), tag.value.clone()));
        // `aws:TagKeys` carries one value per key the request names, which is what IAM's set
        // qualifiers compare against.
        context.push(("aws:TagKeys".to_string(), tag.key.clone()));
    }
    for (key, value) in request.service_keys {
        context.push(((*key).to_string(), value.clone()));
    }
    context
}

/// The tags the Mail Manager resource `resource` names HOLDS, as `(key, value)` pairs, and none
/// for a request that addresses no single resource or whose resource this account does not
/// hold.
///
/// A READ of this service's own store, taken and given up again BEFORE the operation runs, so
/// it changes nothing a later caller sees — and it is what makes an `aws:ResourceTag` condition
/// decide in the allow direction: a grant scoped to a tagged resource covers the request exactly
/// when that resource carries the tag the grant names. Every taggable resource of this service
/// is resolved through the store's own one lookup
/// ([`crate::state::ComAmazonawsMailmanagerMailmanagersvcState::tags_of_resource`]), so a
/// resource kind this service persists later is covered there rather than by a second reading
/// here.
fn resource_tags<Eng: Send + Sync + 'static>(engine: &Eng, resource: &str) -> Vec<(String, String)> {
    // A collection ARN addresses no resource, so there is no resource tag: a clause a statement
    // states over one is then decided against a request that carries no value for it rather
    // than left unanswered.
    if resource == ANY_RESOURCE || resource.ends_with("/*") {
        return Vec::new();
    }
    let Some(state) = crate::state::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    store
        .tags_of_resource(resource)
        .map(|tags| {
            tags.iter()
                .map(|tag| (tag.key.clone(), tag.value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The decision itself: whether the documents in force on this request's caller let it perform
/// `action` on `resource` under `context`, where `published` names the keys BESIDE the tag
/// families this request knows in full.
fn decide<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    resource: &str,
    context: &[(String, String)],
    published: &[&str],
) -> Result<(), AccessDeniedException> {
    let caller = caller(engine, ctx);
    let published: Vec<&str> = PUBLISHED_CONDITION_KEYS
        .iter()
        .copied()
        .chain(published.iter().copied())
        .collect();
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, so the decision below rests on the action, the resource and the condition
    // context.
    let request = iam::Request::new(action, resource, &caller.principals)
        .with_context(context)
        .with_published_keys(&published);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read refuses
    // the request whatever else the principal carries — including a grant this emulator cannot
    // read, which only lifts the DEFAULT deny of a request no readable statement allows (see the
    // module docs).
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            action,
            resource,
            "with an explicit deny in an identity-based policy",
        ));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(not_authorized(
            &caller.arn,
            action,
            resource,
            &format!("because no identity-based policy allows the {action} action"),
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
            Decision::Denied => "with an explicit deny in a permissions boundary".to_string(),
            Decision::NotStated => {
                format!("because no permissions boundary allows the {action} action")
            }
        };
        return Err(not_authorized(&caller.arn, action, resource, &reason));
    }
    Ok(())
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on which
/// resource, and which of IAM's two rules refused it. Every value in it comes from the request
/// and from the stored policies — the principal from the credential the request presented, the
/// action from the operation it named, the resource from the ARN it addressed.
///
/// An action that addresses no resource of its own is judged against [`ANY_RESOURCE`], and the
/// sentence states no resource clause for it: there is nothing to name.
fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    let on_resource = if resource == ANY_RESOURCE {
        String::new()
    } else {
        format!(" on resource: {resource}")
    };
    AccessDeniedException {
        message: Some(format!(
            "User: {principal} is not authorized to perform: {action}{on_resource} {reason}"
        )),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM role
    /// behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no IAM
    /// policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not hold —
    /// an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no readable
    /// document DENIES the action: the account's own credential, which holds no IAM policies, or
    /// a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose document
    /// this emulator cannot read, and the permissions boundary that caps it.
    ///
    /// `principal_policies` is where the collection rule itself lives — a role's or user's inline
    /// policies, the default version of each managed policy attached to it, and for a user the
    /// policies of the groups it belongs to — so this service reads an identity's permissions
    /// exactly as IAM's own authorizer does.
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
        // No STS store on this engine: the only identity a request can present is the account's
        // own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody: no documents, no
        // principal spelling, and every action it asks for falls to the default deny. The key id
        // it presented is NOT quoted back — this module echoes no value of the request — and in
        // the assembled emulator the layer that authenticates a request refuses an expired
        // credential before any handler runs.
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
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller through),
    // so a request signed with one speaks for THAT user and is judged on the user's policies
    // rather than served as the account. A key the IAM store does not hold either really is the
    // account's own published credential.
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
    if let Some(role_name) = assumed_role_name(&caller.arn) {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by the
        // ARN the account holds it under — which carries its PATH, where the session ARN does
        // not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            caller.read_policies_of(&store, &held.arn.clone());
        }
    } else if iam_user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

/// The role name an STS assumed-role session ARN names.
///
/// `sts:AssumeRole` reports the session as
/// `arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>`, so the role is the
/// first segment after `assumed-role/`.
fn assumed_role_name(arn: &str) -> Option<&str> {
    let resource = arn_resource(arn, "sts")?;
    let name = resource.strip_prefix("assumed-role/")?.split('/').next()?;
    (!name.is_empty()).then_some(name)
}

/// The user name an IAM user ARN names: the LAST segment of `user/<path…>/<name>`, since the
/// path is optional and only the last segment is the name.
fn iam_user_name(arn: &str) -> Option<&str> {
    let resource = arn_resource(arn, "iam")?;
    let name = resource.strip_prefix("user/")?.split('/').next_back()?;
    (!name.is_empty()).then_some(name)
}

/// The resource part of an ARN whose service segment is `service`.
fn arn_resource<'a>(arn: &'a str, service: &str) -> Option<&'a str> {
    let mut fields = arn.splitn(6, ':');
    let (Some("arn"), Some(_partition), Some(named), Some(_region), Some(_account), Some(resource)) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return None;
    };
    (named == service).then_some(resource)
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

    /// RULE: the action this gate asks about is `ses:<OperationName>`, so a policy scoped to
    /// this namespace's actions covers every operation of it and nothing outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document = r#"{"Statement":[{"Effect":"Allow","Action":"ses:*","Resource":"*"}]}"#;
        for operation in [
            "CreateIngressPoint",
            "GetIngressPoint",
            "ListIngressPoints",
            "DeleteIngressPoint",
            TAGGING_OPERATION,
        ] {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let reached = decision(document, &action, ANY_RESOURCE);
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected ses:* to allow {action}, got {reached:?}"
            );
        }
        let outside = decision(document, "s3:GetObject", ANY_RESOURCE);
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected ses:* to grant nothing outside this namespace, \
             got {outside:?}"
        );
    }

    /// RULE: a session ARN names the role whose policies are read, an IAM user ARN the user
    /// whose policies are; every other principal form names neither.
    #[test]
    fn a_principal_arn_names_the_entity_its_policies_are_read_from() {
        // (case, the ARN, the role it names, the user it names)
        let rows: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "an assumed-role session",
                "arn:aws:sts::000000000000:assumed-role/mail-operator/session-1",
                Some("mail-operator"),
                None,
            ),
            (
                "a session name carrying a slash",
                "arn:aws:sts::000000000000:assumed-role/mail-operator/one/two",
                Some("mail-operator"),
                None,
            ),
            (
                "an IAM user",
                "arn:aws:iam::000000000000:user/mail-user",
                None,
                Some("mail-user"),
            ),
            (
                "an IAM user under a path",
                "arn:aws:iam::000000000000:user/team/mail-user",
                None,
                Some("mail-user"),
            ),
            (
                "the account's own identity",
                "arn:aws:iam::000000000000:root",
                None,
                None,
            ),
            ("a value that is no ARN", "AKIDTESTONLY", None, None),
        ];
        for (case, arn, role, user) in rows {
            assert_eq!(
                assumed_role_name(arn),
                *role,
                "case {case:?}: expected the role {role:?}, got {:?}",
                assumed_role_name(arn)
            );
            assert_eq!(
                iam_user_name(arn),
                *user,
                "case {case:?}: expected the user {user:?}, got {:?}",
                iam_user_name(arn)
            );
        }
    }

    /// RULE: the refusal names the principal, the action, the resource the request addressed and
    /// which of IAM's rules refused — every part taken from the request and the stored policies
    /// — and it names no resource for an action that addresses none.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = "arn:aws:iam::000000000000:user/mail-user";
        let endpoint = "arn:aws:ses:us-east-1:000000000000:mailmanager-ingress-point/inp-one";
        // (case, the operation, the resource it addressed, the clause the sentence carries)
        let rows: &[(&str, &str, &str, String)] = &[
            (
                "a resource-scoped action",
                "GetIngressPoint",
                endpoint,
                format!(" on resource: {endpoint}"),
            ),
            (
                "an action that addresses no resource",
                "ListIngressPoints",
                ANY_RESOURCE,
                String::new(),
            ),
        ];
        for (case, operation, resource, clause) in rows {
            let action = format!("{ACTION_PREFIX}:{operation}");
            let reason = format!("because no identity-based policy allows the {action} action");
            let refusal = not_authorized(principal, &action, resource, &reason);
            let message = refusal.message.unwrap_or_default();
            assert_eq!(
                message,
                format!(
                    "User: {principal} is not authorized to perform: {action}{clause} {reason}"
                ),
                "case {case:?}: expected IAM's wording, got {message:?}"
            );
        }
    }
}
