// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step every operation takes BEFORE it validates the request or reads and
//! writes anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what the
//! handler would do, so a caller whose identity-based policies do not grant the action is
//! told it is not authorized rather than told anything about the resources the request
//! named, and the call performs nothing — a refused `PutLexicon` stores no lexicon, and a
//! refused `SynthesizeSpeech` renders no audio.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for (`sts_store::resolve_caller`, the same record `sts:GetCallerIdentity`
//!    answers from, so the principal a refusal blames is the one the caller reads back for
//!    the credentials it signed with), else the IAM user that owns the long-term key, else
//!    the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives — so a document `iam:PutRolePolicy` wrote takes effect on
//!    the next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation
//!    of those documents against `(action, resource, condition context)`, so this service and
//!    every other one handed the same documents answer alike: an explicit `Deny` wins,
//!    otherwise an `Allow` about the request grants it, and with neither the request falls to
//!    IAM's default deny.
//!
//! ## The action and the resource
//!
//! The action is `<arn namespace>:<OperationName>` — `polly`
//! (`smithy_query(query="service_info")` reports `arnNamespace: polly` and
//! `sigv4Name: polly`), which is the namespace every ARN this service mints is built in.
//!
//! The resource is the one the REQUEST addresses, and the operations of this service fall
//! into three groups:
//!
//! * an operation that names ONE resource is authorized on that resource's ARN — the
//!   lexicon its `Name` or its `ResourceArn` names ([`lexicon_arn`]), the custom voice its
//!   `VoiceId` names ([`voice_arn`]) — built from what the request carried rather than
//!   resolved from a stored record, so the decision does not depend on whether that resource
//!   exists, which is also what keeps a refused call from telling an unauthorized caller
//!   whether it does;
//! * a synthesis operation names a LIST of lexicons, and the action is authorized once per
//!   entry ([`authorize_each_lexicon`]), because each named lexicon is a resource the call
//!   reaches: a request naming one the caller may not use is refused whichever other
//!   lexicons it names beside it;
//! * an operation that names NO resource — a listing, a catalog read, a create whose
//!   resource does not exist yet — is authorized on [`ANY_RESOURCE`], which is how IAM
//!   writes the resource of a request that addresses none, and its refusal states no
//!   resource clause because there is nothing to name in one.
//!
//! ## The condition context
//!
//! A statement's `Condition` is part of its grant, so the decision is taken with the keys
//! this gate can answer for ([`PUBLISHED_CONDITION_KEYS`]): `aws:ResourceTag/<key>` for the
//! tags the addressed resource HOLDS, read out of this service's own store, and
//! `aws:RequestTag/<key>` with `aws:TagKeys` for the tags the request itself NAMES. A key
//! outside that set leaves its statement undecided, which never grants and never weakens a
//! deny.
//!
//! ## Applying tags at creation time
//!
//! Besides the create's own action, a create that passes `Tags` performs this service's
//! TAGGING action on the resource being created, which AWS separates from the create
//! ([`authorize_tag_on_create`]): a caller that may store the lexicon but may not tag it is
//! refused — naming the tagging action — and nothing is stored. It is decided by the same
//! evaluation of the same documents, so a caller refused it reads IAM's sentence about THAT
//! action.
//!
//! Only the store LOOKUPS live here; neither the decision nor the wording does. That is the
//! same split every other gate in this tree makes, and the lookups stay in this crate for
//! the reason those keep theirs there: hoisting them into `service-common` would make every
//! service that depends on that crate link the IAM and STS service crates.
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

use std::collections::HashMap;
use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::service_common::iam_role;

/// This service's IAM action prefix: the `arnNamespace` its model publishes, which is also
/// its SigV4 signing name, so one statement scoped to that namespace's actions covers every
/// operation it names and nothing outside it.
pub const ACTION_PREFIX: &str = crate::state::ARN_VENDOR;

/// The resource an action that is not resource-scoped is judged against, as IAM writes it
/// for such a request.
pub const ANY_RESOURCE: &str = "*";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The operation whose action tags a resource of this service, which is what a request
/// passing `Tags` at creation time also performs: "Adds specified tags to a resource with
/// the specified ARN" (`TagResource`).
pub const TAGGING_OPERATION: &str = "TagResource";

/// The condition keys this gate can answer for, whether or not a request carries a value for
/// each: the global tag families, written up to and including the separator their members
/// are named after. A key outside that set leaves its statement undecided, which never
/// grants and never weakens a deny.
const PUBLISHED_CONDITION_KEYS: &[&str] = &["aws:RequestTag/", "aws:ResourceTag/", "aws:TagKeys"];

/// The condition-key family the tags the ADDRESSED resource holds answer: "compares the tag
/// key-value pair that you specify in the policy with the key-value pair attached to the
/// resource" (AWS General Reference, *Global condition context keys*).
const RESOURCE_TAG_PREFIX: &str = "aws:ResourceTag/";

/// The condition-key family the tags the REQUEST carries answer.
const REQUEST_TAG_PREFIX: &str = "aws:RequestTag/";

/// The condition key carrying one value per tag KEY the request names.
const TAG_KEYS_CONDITION_KEY: &str = "aws:TagKeys";

/// IAM's sentence refusing a request, as a handler receives it: the message its
/// `AccessDeniedException` carries.
pub type Denial = String;

/// What ONE request states about itself for the condition keys: the tags it names.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestContext<'a> {
    /// The tags the request APPLIES, as a `Tags` member carries them — the values of
    /// `aws:RequestTag/<key>`, whose keys are also [`TAG_KEYS_CONDITION_KEY`] values.
    pub applied_tags: Option<&'a HashMap<String, String>>,
    /// The tag KEYS the request names without a value, as an untagging call carries them:
    /// [`TAG_KEYS_CONDITION_KEY`] values and nothing more, there being no value to compare
    /// under `aws:RequestTag/<key>`.
    pub tag_keys: &'a [String],
}

impl<'a> RequestContext<'a> {
    /// The context of a request that applies `tags`.
    #[must_use]
    pub fn with_tags(tags: Option<&'a HashMap<String, String>>) -> Self {
        Self {
            applied_tags: tags,
            tag_keys: &[],
        }
    }

    /// The context of a request that names `keys` without values.
    #[must_use]
    pub fn with_tag_keys(keys: &'a [String]) -> Self {
        Self {
            applied_tags: None,
            tag_keys: keys,
        }
    }
}

/// The ARN of the pronunciation lexicon `name` in `region`, as this service mints it.
///
/// Built through the one ARN builder every resource ARN of this service comes from, so the
/// ARN a decision is taken on is the ARN the lexicon reports as its own.
#[must_use]
pub fn lexicon_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(
        ACTION_PREFIX,
        region,
        &format!("{}/{name}", crate::state::RESOURCE_TYPE_LEXICON),
    )
}

/// The ARN of the custom voice `voice_id` in `region`, for the same reason.
#[must_use]
pub fn voice_arn(region: &str, voice_id: &str) -> String {
    ::engine::emulator_arn(
        ACTION_PREFIX,
        region,
        &format!("{}/{voice_id}", crate::state::RESOURCE_TYPE_VOICE),
    )
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]), `resource` the ARN it ADDRESSES — or
/// [`ANY_RESOURCE`] for an operation that addresses none — and `request` what the request
/// states about itself for the condition keys.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see
/// the module docs); IAM's sentence otherwise, which each operation answers as its own
/// `AccessDeniedException`. Call it BEFORE the store is read or written.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
    request: RequestContext<'_>,
) -> Result<(), Denial> {
    let action = iam::iam_action(ACTION_PREFIX, operation);
    let context = condition_context(engine, ctx, resource, request);
    decide(engine, ctx, &action, resource, &context)
}

/// Authorize `operation` ONCE PER lexicon the request names, and once on [`ANY_RESOURCE`]
/// for a request that names none.
///
/// A synthesis request applies the lexicons it names, so each of them is a resource the call
/// reaches and each is its own evaluation: a request naming a lexicon the caller may not use
/// is refused whichever other lexicons it names beside it, and the refusal names THAT
/// lexicon. The names are judged in the order the request wrote them, so the sentence names
/// the first one no document allows.
pub fn authorize_each_lexicon<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    lexicon_names: &[String],
) -> Result<(), Denial> {
    if lexicon_names.is_empty() {
        // The request names no resource of its own, so what IAM evaluates is the
        // resource-less form — and its refusal states no resource clause.
        return authorize(
            engine,
            ctx,
            operation,
            ANY_RESOURCE,
            RequestContext::default(),
        );
    }
    let region = crate::state::request_region(ctx.parts());
    for name in lexicon_names {
        authorize(
            engine,
            ctx,
            operation,
            &lexicon_arn(&region, name),
            RequestContext::default(),
        )?;
    }
    Ok(())
}

/// Authorize the TAGS a create applies at creation time: besides the create's own action,
/// such a request performs this service's TAGGING action, so a caller that may create the
/// resource but may not tag it is refused and nothing is created.
///
/// `resource` is the resource the tags land on, so the decision is taken on the same
/// `(action, resource, context)` triple the separate tagging call would be. A request
/// carrying no tag performs no tagging action and is not judged for one.
pub fn authorize_tag_on_create<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource: &str,
    tags: Option<&HashMap<String, String>>,
) -> Result<(), Denial> {
    if tags.is_none_or(HashMap::is_empty) {
        return Ok(());
    }
    authorize(
        engine,
        ctx,
        TAGGING_OPERATION,
        resource,
        RequestContext::with_tags(tags),
    )
}

/// The condition keys this request carries values for: the tags the addressed resource
/// HOLDS, and the tags the request itself names.
fn condition_context<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource: &str,
    request: RequestContext<'_>,
) -> Vec<(String, String)> {
    let mut context: Vec<(String, String)> = resource_tags(engine, ctx, resource)
        .into_iter()
        .map(|(key, value)| (format!("{RESOURCE_TAG_PREFIX}{key}"), value))
        .collect();
    for (key, value) in request.applied_tags.into_iter().flatten() {
        context.push((format!("{REQUEST_TAG_PREFIX}{key}"), value.clone()));
        // `aws:TagKeys` carries one value per key the request names, which is what IAM's
        // set qualifiers compare against.
        context.push((TAG_KEYS_CONDITION_KEY.to_string(), key.clone()));
    }
    for key in request.tag_keys {
        context.push((TAG_KEYS_CONDITION_KEY.to_string(), key.clone()));
    }
    context
}

/// The tags the resource `resource` names HOLDS, as `(key, value)` pairs, and none for a
/// request that addresses no single resource or whose resource this account does not hold.
///
/// A READ of this service's own store, taken and given up again BEFORE the operation runs,
/// so it changes nothing a later caller sees — and it is what makes an `aws:ResourceTag`
/// condition decide in the allow direction: a grant scoped to a tagged resource covers the
/// request exactly when that resource carries the tag the grant names. Every taggable
/// resource of this service is resolved through the store's own one lookup
/// ([`crate::state::ComAmazonawsPollyParrotV1State::tags_of`]), so a resource kind this
/// service persists later is covered there rather than by a second reading here.
fn resource_tags<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource: &str,
) -> Vec<(String, String)> {
    if resource == ANY_RESOURCE {
        return Vec::new();
    }
    let region = crate::state::request_region(ctx.parts());
    let Ok(addressed) = crate::state::addressed_resource_of_type(
        resource,
        &region,
        &crate::state::TAGGABLE_RESOURCE_TYPES,
    ) else {
        return Vec::new();
    };
    let Some(state) = crate::state::service_state(engine) else {
        return Vec::new();
    };
    let guard = state.lock();
    guard
        .tags_of(&addressed, &region)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The decision itself: whether the documents in force on this request's caller let it
/// perform `action` on `resource` under `context`.
fn decide<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    resource: &str,
    context: &[(String, String)],
) -> Result<(), Denial> {
    let caller = caller(engine, ctx);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, so the decision below rests on the action, the resource and the
    // condition context.
    let request = iam::Request::new(action, resource, &caller.principals)
        .with_context(context)
        .with_published_keys(PUBLISHED_CONDITION_KEYS);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            action,
            resource,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(not_authorized(
            &caller.arn,
            action,
            resource,
            &iam::no_identity_policy_allows(action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not
    // a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(action),
        };
        return Err(not_authorized(&caller.arn, action, resource, &reason));
    }
    Ok(())
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on
/// which resource, and which of IAM's rules refused it. Every value in it comes from the
/// request and from the stored policies — the principal from the credential the request
/// presented, the action from the operation it named, the resource from the ARN it
/// addressed.
///
/// Both sentences are the shared ones
/// ([`iam::not_authorized_by_identity_policy`] and
/// [`iam::not_authorized_to_perform_action`]), so two services that reach the same decision
/// word it alike. An action that addresses no resource of its own is judged against
/// [`ANY_RESOURCE`] and states no resource clause: there is nothing to name in one.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> Denial {
    if resource == ANY_RESOURCE {
        return format!(
            "{} {reason}",
            iam::not_authorized_to_perform_action(principal, action)
        );
    }
    iam::not_authorized_by_identity_policy(principal, action, resource, reason)
}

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
    ///
    /// `principal_policies` is where the collection rule itself lives — a role's or user's
    /// inline policies, the default version of each managed policy attached to it, and for a
    /// user the policies of the groups it belongs to — so this service reads an identity's
    /// permissions exactly as IAM's own authorizer does.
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
        // principal spelling, and every action it asks for falls to the default deny. The
        // key id it presented is NOT quoted back — this module echoes no value of the
        // request — and in the assembled emulator the layer that authenticates a request
        // refuses an expired credential before any handler runs.
        Err(_expired) => {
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
    if let Some(role_name) = iam_role::assumed_role_session_role_name(&caller.arn) {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not. WHICH role a session ARN names is the tree's one reading of that form
        // ([`::service_common::iam_role`]), so a session of another account or one carrying a
        // Region is not read as a role this account holds.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            caller.read_policies_of(&store, &held.arn.clone());
        }
    } else if iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by — read
        // through the same one reading, so a user ARN of another account names no principal
        // here either.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The principal a refusal names in these rows.
    const PRINCIPAL: &str = "arn:aws:sts::000000000000:assumed-role/lexicon-reader/session-1";

    /// The decision one stored document reaches about an action on a resource under
    /// `context`, through the shared evaluator this gate consults.
    fn decision(document: &str, action: &str, resource: &str, context: &[(String, String)]) -> Decision {
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, resource, &[])
                .with_context(context)
                .with_published_keys(PUBLISHED_CONDITION_KEYS),
        )
    }

    /// RULE: the action this gate asks about is `polly:<OperationName>`, so a policy scoped
    /// to this namespace's actions covers every operation of it and nothing outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document = r#"{"Statement":[{"Effect":"Allow","Action":"polly:*","Resource":"*"}]}"#;
        for operation in [
            "GetLexicon",
            "PutLexicon",
            "DeleteLexicon",
            "ListLexicons",
            "DescribeVoices",
            "SynthesizeSpeech",
            "ListSpeechSynthesisTasks",
            TAGGING_OPERATION,
        ] {
            let action = iam::iam_action(ACTION_PREFIX, operation);
            let reached = decision(document, &action, ANY_RESOURCE, &[]);
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected polly:* to allow {action}, got {reached:?}"
            );
        }
        let outside = decision(document, "s3:GetObject", ANY_RESOURCE, &[]);
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected polly:* to grant nothing outside this \
             namespace, got {outside:?}"
        );
    }

    /// RULE: the ARN a decision is taken on is the resource's own, built in this service's
    /// namespace with the resource type the resource reports — so a statement scoped to one
    /// resource type's ARNs is about exactly that type.
    #[test]
    fn the_resource_arns_are_this_services_own() {
        let region = "eu-west-1";
        let account = ::engine::emulator_account_id();
        // (case, the ARN this gate builds, the ARN the service mints)
        let rows: &[(&str, String, String)] = &[
            (
                "a lexicon",
                lexicon_arn(region, "Colors"),
                format!("arn:aws:polly:{region}:{account}:lexicon/Colors"),
            ),
            (
                "a custom voice",
                voice_arn(region, "vc-9a8fa85dd3"),
                format!("arn:aws:polly:{region}:{account}:voice/vc-9a8fa85dd3"),
            ),
        ];
        for (case, built, expected) in rows {
            assert_eq!(
                built, expected,
                "case {case:?}: expected {expected}, got {built}"
            );
        }
    }

    /// RULE: a statement's `Condition` over the tag families is decided with the tags the
    /// request carries — `aws:ResourceTag/<key>` for the ones the addressed resource holds,
    /// `aws:RequestTag/<key>` and `aws:TagKeys` for the ones the request names — so a grant
    /// narrowed by a tag admits exactly the requests whose tags satisfy it.
    #[test]
    fn a_tag_condition_is_decided_with_the_requests_own_tags() {
        let resource = lexicon_arn("us-west-2", "Speech");
        let action = iam::iam_action(ACTION_PREFIX, "GetLexicon");
        let put = iam::iam_action(ACTION_PREFIX, "PutLexicon");
        let resource_tag = |value: &str| {
            vec![(
                format!("{RESOURCE_TAG_PREFIX}team"),
                value.to_string(),
            )]
        };
        let request_tag = |value: &str| {
            vec![
                (format!("{REQUEST_TAG_PREFIX}team"), value.to_string()),
                (TAG_KEYS_CONDITION_KEY.to_string(), "team".to_string()),
            ]
        };
        // One row: the document in force, the action asked about, the condition context the
        // request carries, and the decision the evaluator must reach.
        struct Row {
            case: &'static str,
            document: String,
            action: String,
            context: Vec<(String, String)>,
            decision: Decision,
        }
        let row = |case, document: String, action: &String, context, decision| Row {
            case,
            document,
            action: action.clone(),
            context,
            decision,
        };
        let rows: Vec<Row> = vec![
            row(
                "the resource carries the tag the grant names",
                conditioned("Allow", &action, r#"{"StringEquals":{"aws:ResourceTag/team":"speech"}}"#),
                &action,
                resource_tag("speech"),
                Decision::Allowed,
            ),
            row(
                "the resource carries another value",
                conditioned("Allow", &action, r#"{"StringEquals":{"aws:ResourceTag/team":"speech"}}"#),
                &action,
                resource_tag("music"),
                Decision::NotStated,
            ),
            row(
                "the resource carries no such tag",
                conditioned("Allow", &action, r#"{"StringEquals":{"aws:ResourceTag/team":"speech"}}"#),
                &action,
                Vec::new(),
                Decision::NotStated,
            ),
            row(
                "the request carries the tag the grant names",
                conditioned("Allow", &put, r#"{"StringEquals":{"aws:RequestTag/team":"speech"}}"#),
                &put,
                request_tag("speech"),
                Decision::Allowed,
            ),
            row(
                "the request carries another value",
                conditioned("Allow", &put, r#"{"StringEquals":{"aws:RequestTag/team":"speech"}}"#),
                &put,
                request_tag("music"),
                Decision::NotStated,
            ),
            row(
                "the request carries no tag at all",
                conditioned("Allow", &put, r#"{"StringEquals":{"aws:RequestTag/team":"speech"}}"#),
                &put,
                Vec::new(),
                Decision::NotStated,
            ),
            row(
                "a key set the grant bounds",
                conditioned("Allow", &put, r#"{"ForAllValues:StringEquals":{"aws:TagKeys":"team"}}"#),
                &put,
                request_tag("speech"),
                Decision::Allowed,
            ),
            row(
                "an explicit deny on the tagged resource",
                conditioned("Deny", &action, r#"{"StringEquals":{"aws:ResourceTag/team":"music"}}"#),
                &action,
                resource_tag("music"),
                Decision::Denied,
            ),
        ];
        for Row {
            case,
            document,
            action,
            context,
            decision: expected,
        } in &rows
        {
            let reached = decision(document, action, &resource, context);
            assert_eq!(
                reached, *expected,
                "case {case:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }

    /// A document stating `effect` on `action` for every resource only under `condition`.
    fn conditioned(effect: &str, action: &str, condition: &str) -> String {
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Action":"{action}",
             "Resource":"*","Condition":{condition}}}]}}"#
        )
    }

    /// RULE: the refusal names the principal, the action, the resource the request addressed
    /// and which of IAM's rules refused — every part taken from the request and the stored
    /// policies — and it names no resource for an action that addresses none.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let lexicon = lexicon_arn("us-west-2", "Colors");
        // (case, the operation, the resource it addressed, the reason, the sentence)
        let rows: &[(&str, &str, &str, String)] = &[
            (
                "a resource-scoped action, nothing allowing it",
                "GetLexicon",
                lexicon.as_str(),
                format!(
                    "User: {PRINCIPAL} is not authorized to perform: polly:GetLexicon on \
                     resource: {lexicon} because no identity-based policy allows the \
                     polly:GetLexicon action"
                ),
            ),
            (
                "an action that addresses no resource",
                "DescribeVoices",
                ANY_RESOURCE,
                format!(
                    "User: {PRINCIPAL} is not authorized to perform: polly:DescribeVoices \
                     because no identity-based policy allows the polly:DescribeVoices action"
                ),
            ),
            (
                "the tagging action a tagged create also performs",
                TAGGING_OPERATION,
                lexicon.as_str(),
                format!(
                    "User: {PRINCIPAL} is not authorized to perform: polly:TagResource on \
                     resource: {lexicon} because no identity-based policy allows the \
                     polly:TagResource action"
                ),
            ),
        ];
        for (case, operation, resource, expected) in rows {
            let action = iam::iam_action(ACTION_PREFIX, operation);
            let message = not_authorized(
                PRINCIPAL,
                &action,
                resource,
                &iam::no_identity_policy_allows(&action),
            );
            assert_eq!(
                message, *expected,
                "case {case:?}: expected IAM's wording, got {message:?}"
            );
        }
        let denied = not_authorized(
            PRINCIPAL,
            &iam::iam_action(ACTION_PREFIX, "SynthesizeSpeech"),
            &lexicon,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        );
        assert_eq!(
            denied,
            format!(
                "User: {PRINCIPAL} is not authorized to perform: polly:SynthesizeSpeech on \
                 resource: {lexicon} with an explicit deny in an identity-based policy"
            ),
            "case \"an explicit deny\": expected IAM's explicit-deny wording, got {denied:?}"
        );
    }

    /// RULE: the policies a request is judged on are those of the IAM entity its principal
    /// ARN names — the ROLE behind an assumed-role session of this account, or the USER an
    /// IAM user ARN names — and every other principal form names neither, so nothing of this
    /// account's is read for it.
    ///
    /// The forms are read through the tree's one reading of them
    /// ([`::service_common::iam_role`]), which is what this pins: the rows span the session
    /// and user forms, a path, a session name carrying a separator, the account's own
    /// identity, the forms that name ANOTHER account or carry a Region (an identity ARN
    /// carries none), and a value that is no ARN.
    #[test]
    fn a_principal_arn_names_the_entity_its_policies_are_read_from() {
        let account = ::engine::emulator_account_id();
        // (case, the ARN, the role it names, the user it names)
        let rows: &[(&str, String, Option<&str>, Option<&str>)] = &[
            (
                "an assumed-role session",
                format!("arn:aws:sts::{account}:assumed-role/lexicon-reader/session-1"),
                Some("lexicon-reader"),
                None,
            ),
            (
                "a session name carrying a slash",
                format!("arn:aws:sts::{account}:assumed-role/lexicon-reader/one/two"),
                Some("lexicon-reader"),
                None,
            ),
            (
                "an IAM user",
                format!("arn:aws:iam::{account}:user/polly-user"),
                None,
                Some("polly-user"),
            ),
            (
                "an IAM user under a path",
                format!("arn:aws:iam::{account}:user/team/polly-user"),
                None,
                Some("polly-user"),
            ),
            (
                "the account's own identity",
                format!("arn:aws:iam::{account}:root"),
                None,
                None,
            ),
            (
                "a session of another account",
                "arn:aws:sts::111122223333:assumed-role/lexicon-reader/session-1".to_string(),
                None,
                None,
            ),
            (
                "a user of another account",
                "arn:aws:iam::111122223333:user/polly-user".to_string(),
                None,
                None,
            ),
            (
                "a session ARN carrying a Region, which an identity ARN never does",
                format!("arn:aws:sts:us-west-2:{account}:assumed-role/lexicon-reader/session-1"),
                None,
                None,
            ),
            (
                "a value that is no ARN",
                "AKIDTESTONLY".to_string(),
                None,
                None,
            ),
        ];
        for (case, arn, role, user) in rows {
            let named_role = iam_role::assumed_role_session_role_name(arn);
            assert_eq!(
                named_role, *role,
                "case {case:?}: expected the role {role:?}, got {named_role:?}"
            );
            let named_user = iam_role::user_name(arn);
            assert_eq!(
                named_user, *user,
                "case {case:?}: expected the user {user:?}, got {named_user:?}"
            );
        }
    }
}
