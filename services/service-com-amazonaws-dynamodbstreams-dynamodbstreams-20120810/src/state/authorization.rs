// SPDX-License-Identifier: CC0-1.0

//! WHO a DynamoDB Streams read speaks for, and whether the policies in force let it
//! perform the action it asks for on the stream it addresses.
//!
//! Every call of this service is an authorized call: AWS decides authorization at the IAM
//! layer, ahead of the service looking at what a handler would do, so a caller nothing
//! grants the action to is told it is not authorized rather than handed a stream
//! description or a change record. Change data capture carries the full item images of
//! every write, which is exactly the content a grant is written to scope.
//!
//! The pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the SAME
//!    place `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the
//!    one the caller reads back from STS for the credentials it signed with
//!    ([`request_caller`]).
//! 2. **what the STREAM's own document says** — the resource-based policy DynamoDB's
//!    control plane attached to the stream and published into this service's registry
//!    ([`super::resource_policies`]): a `Deny` about the request refuses it whatever any
//!    grant says, and an `Allow` that names the caller itself grants it, because "the
//!    resource-based policy and the identity-based policy are evaluated together, and
//!    access is granted if either allows it".
//! 3. **what the CALLER is allowed to do at all** — the identity-based documents the IAM
//!    store holds for that principal.
//! 4. **what the CREDENTIAL itself was scoped to** — the session policies the mint of the
//!    credential passed, which STS holds on the session the access key id names. They
//!    SCOPE the permissions of the identity down and grant nothing of their own.
//!
//! Both policy halves are judged by [`::service_common::iam_authorization`], the tree's
//! one evaluation of policy documents against `(action, resource, principal, context)`,
//! and the refusal is worded by that module's one statement of IAM's sentence, so this
//! service and DynamoDB — two services behind one signing name, deciding documents written
//! over the same resources — cannot answer differently.
//!
//! ## The rule
//!
//! In IAM's own order: an explicit `Deny` about the request — in the stream's policy, in
//! an identity-based document or in a session policy — refuses, whatever any grant says.
//! Otherwise the request needs a grant: an `Allow` about it in the caller's identity-based
//! policies, or one in the stream's policy that names the CALLER. With neither the request
//! is refused, which is IAM's implicit deny, and the call reports nothing about the stream.
//! A grant still has to pass the scope the credential was minted with. Each refusal names
//! the document that withheld the grant, because they need different fixes.
//!
//! A statement of a stream's policy that names the ACCOUNT rather than the caller (the
//! account's root ARN, or the bare account id that stands for it) delegates to the account
//! rather than granting, so the account spellings decide a `Deny` — which covers every
//! principal of the account — and never make a grant on their own.
//!
//! ## WHICH resource the request addresses
//!
//! A call that names ONE stream acts on that stream's own ARN, which is what the documents
//! in force are read for and what the refusal names. A call that enumerates the account's
//! streams addresses no single stream, so it acts on the stream namespace its enumeration
//! covers ([`streams_namespace`]) — every stream of the Region, or of the one table the
//! request scopes itself to — and no resource-based policy is in force for it.
//!
//! ## The two callers this gate does not bound
//!
//! * **The account's own published credential**, which is the position AWS account root
//!   credentials are in: the IAM store holds no policies for it and the account owns its
//!   tables, so such a request is allowed — while an explicit `Deny` in the stream's policy
//!   still refuses it.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   is owned by AWS rather than by the account, so the account's store holds no document
//!   for it; refusing on evidence this emulator does not have would deny access AWS
//!   permits.
//!
//! An expired session credential speaks for nobody: no statement names it, so every action
//! it asks for is refused.
//!
//! ## What the request itself contributes to the decision
//!
//! A statement may be CONDITIONED, and a condition is decided against the keys the request
//! carries values for. A read of this service answers for the keys of the calling
//! CREDENTIAL — the session tags it carries, the claims of the web identity it was minted
//! by exchanging, and the class of credential it is — each published whether or not it
//! carries a value, so a clause over one of them is decided by IAM's own rules for a key the
//! request carries no value for rather than left undecided. A clause over any other key
//! leaves its statement undecided, which withholds a grant and keeps a refusal: that is the
//! fail-closed reading [`::service_common::iam_authorization`] states.

use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The condition-key FAMILY the calling principal's session tags are named in, each member
/// after the tag key it carries: `aws:PrincipalTag/tenant` holds the value of the session
/// tag `tenant`.
const PRINCIPAL_TAG_CONDITION_KEY_FAMILY: &str = "aws:PrincipalTag/";

/// The global condition key naming the CLASS of the credential the request was signed with
/// — the workspace's one spelling of it.
const PRINCIPAL_TYPE_CONDITION_KEY: &str =
    ::service_common::temporary_credential_classes::PRINCIPAL_TYPE_CONDITION_KEY;

/// The Region a request that names none in its credential scope addresses — the Region a
/// generated emulator serves by default, and the one the ARNs of its streams carry.
const DEFAULT_REGION: &str = "us-east-1";

/// The resource-field position a namespace ARN writes for "every stream", and for "every
/// table": the wildcard a policy statement's `Resource` element matches a whole family of
/// resources with.
const ANY_NAME: &str = "*";

/// The principal a request speaks for, and everything the decision is made from.
///
/// Resolved once per request, BEFORE this service's own store is locked, so the STS and IAM
/// stores are never reached while this service's state guard is held.
#[derive(Debug, Clone, Default)]
pub struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    pub arn: String,
    /// Every spelling of the principal a policy may name IT by: the ARN STS reports, and
    /// the ARN of the IAM role behind an assumed-role session. These decide a GRANT.
    pub principals: Vec<String>,
    /// The spellings that name the ACCOUNT the principal belongs to rather than the
    /// principal: they decide a deny and never grant (see the module docs).
    pub account_principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    pub documents: Vec<String>,
    /// The session policy documents the mint of this credential scoped it with, as they
    /// read at the instant of this request. Empty for a credential no mint scoped.
    pub scope: sts_store::ScopingPolicies,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    pub account_credential: bool,
    /// Set when the principal carries a policy whose document the IAM store does not hold
    /// — an AWS-managed policy (see the module docs).
    pub unreadable_attachment: bool,
    /// The session tags the principal carries, as STS attached them when the session was
    /// minted: the values `aws:PrincipalTag/<key>` holds for a request this credential
    /// signs.
    pub tags: Vec<(String, String)>,
    /// Set when the principal's session tags are KNOWN — a session this emulator's STS
    /// registry holds — which is what lets a clause over a tag key the principal does NOT
    /// carry be decided rather than left undecided.
    pub tags_known: bool,
    /// The CLASS of the credential the request was signed with, as STS reports it. `None`
    /// for a request this gate resolved no credential for.
    pub principal_type: Option<&'static str>,
    /// The condition keys the web identity this credential was minted by exchanging
    /// publishes, as STS recorded them on the session.
    pub federated_claims: Vec<(String, String)>,
}

impl Caller {
    /// Every spelling a DENY is decided against: the principal's own and its account's,
    /// because a statement denying the account denies each of its principals.
    fn denied_spellings(&self) -> Vec<String> {
        let mut named = self.principals.clone();
        named.extend(self.account_principals.iter().cloned());
        named
    }
}

/// Who this request speaks for, resolved from the access key id it signed with.
///
/// Call it before locking this service's store (see [`Caller`]).
pub fn request_caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let iam = sts_store::iam_state(engine);
    // A long-term access key speaks for the IAM user that holds it, which is the identity
    // STS itself reports for it; a key no store holds is the account's own published
    // credential.
    let long_term = match &iam {
        Some(iam) => sts_store::long_term_identity(Some(&iam.lock()), &access_key_id),
        None => sts_store::ambient_identity(),
    };
    let resolved = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_request_caller(
            &mut sts.lock(),
            &access_key_id,
            ::std::time::SystemTime::now(),
            ctx.credential_store(),
            long_term.clone(),
        )
        .map(|caller| {
            (
                caller.identity.arn.clone(),
                caller.identity.account.clone(),
                caller.role_arn.clone(),
                // WHOSE identity-based documents are in force for this credential, which
                // is not always the principal it speaks for: STS's one answer for it.
                caller.identity_policies_arn().to_string(),
                // The tags are that registry's record of the session, so they are known
                // exactly for a credential it minted.
                caller.kind.is_some(),
                caller.tags.clone(),
                caller.session_policies.clone(),
                caller.federated_claims.clone(),
                Some(caller.principal_type()),
            )
        }),
        // No STS store on this engine: the credential names no session, so it speaks for
        // the long-term identity it was resolved to.
        None => Ok((
            long_term.arn.clone(),
            long_term.account.clone(),
            None,
            long_term.arn.clone(),
            false,
            Vec::new(),
            sts_store::SessionPolicies::default(),
            Vec::new(),
            Some(::service_common::temporary_credential_classes::PRINCIPAL_TYPE_USER),
        )),
    };
    // An expired session credential speaks for nobody: it carries no documents and no
    // principal spelling. The refusal still names what was presented, so a caller reading
    // it can tell an expired credential from an unauthorized one.
    let Ok((
        arn,
        account,
        role_arn,
        policies_arn,
        tags_known,
        tags,
        session_policies,
        federated_claims,
        principal_type,
    )) = resolved
    else {
        return Caller {
            arn: format!("an expired session credential ({access_key_id})"),
            ..Caller::default()
        };
    };
    let mut caller = Caller {
        account_credential: arn == sts_store::ambient_identity().arn,
        principals: vec![arn.clone()],
        account_principals: iam::account_principals(&arn),
        arn,
        tags,
        tags_known,
        federated_claims,
        principal_type,
        ..Caller::default()
    };
    // An assumed-role session is also named by the ARN of the role it is a session of,
    // which is the spelling a policy uses to name the role itself.
    if let Some(role_arn) = &role_arn {
        if !caller.principals.contains(role_arn) {
            caller.principals.push(role_arn.clone());
        }
    }
    if caller.account_principals.is_empty() {
        caller.account_principals = vec![account_root_arn(&account), account];
    }
    // The IAM store of the same engine, read ONCE for both halves of what the caller may
    // do: the documents in force on its identity, and the documents its credential was
    // scoped with. An engine carrying no IAM store holds neither.
    let held = iam.as_ref().map(|iam| iam.lock());
    if let Some(iam) = held.as_deref() {
        if let Some(policies) = iam.principal_policies(&policies_arn) {
            caller.documents = policies.documents;
            caller.unreadable_attachment = !policies.uncarried.is_empty();
        }
    }
    // What the credential itself was scoped to, read at the instant of the request so a
    // managed scoping policy edited since the mint scopes by what it says NOW.
    caller.scope = sts_store::session_scoping_documents(held.as_deref(), &session_policies);
    caller
}

/// The ARN of an account's root user, the spelling that stands for the whole account in a
/// policy's `Principal` element.
fn account_root_arn(account: &str) -> String {
    format!("arn:aws:iam::{account}:root")
}

/// The IAM action `operation` performs, fully qualified.
///
/// The namespace is the signing name the request's own resolved identity carries — this
/// service's `arnNamespace` and `sigv4Name` alike (`smithy_query(query="service_info")`
/// reports `dynamodb` for both), read off the request rather than restated here, so one
/// statement scoped to that namespace's actions covers every operation of it.
#[must_use]
pub fn action(ctx: &::smithy_server_runtime::OperationContext<'_>, operation: &str) -> String {
    iam::iam_action(ctx.identity().signing_name(), operation)
}

/// The stream NAMESPACE an enumeration of this account's streams acts on: every stream of
/// every table in the Region the request addresses, or every stream of the one table the
/// request scopes itself to.
///
/// Minted in the form [`super::stream_arn_prefix`] mints every stream ARN of this service
/// in, so a statement naming a table's streams — or the account's — decides the
/// enumeration.
#[must_use]
pub fn streams_namespace(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    table_name: Option<&str>,
) -> String {
    format!(
        "{}{ANY_NAME}",
        super::stream_arn_prefix(&request_region(ctx), table_name.unwrap_or(ANY_NAME))
    )
}

/// The Region this request addresses: the Region of the SigV4 credential scope it was
/// signed with, which is the field of the endpoint it named, and [`DEFAULT_REGION`] for a
/// request that names none.
fn request_region(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// Why the policies in force refuse `caller` the action `action` on the stream
/// `stream_arn`, or `None` when they permit it.
///
/// `policy` is the resource-based policy that stream carries at this instant, as the
/// control plane published it ([`super::resource_policies`]), and `None` for a stream
/// carrying none — which is also what a stream this service does not hold carries, so a
/// request for a stream that is not there is decided on the caller's own documents alone
/// and refused before it is told anything about the resource.
#[must_use]
pub fn stream_denial(
    caller: &Caller,
    action: &str,
    stream_arn: &str,
    policy: Option<&super::StreamResourcePolicy>,
) -> Option<String> {
    let context = principal_context(caller);
    let published = principal_published_keys(caller);

    // An explicit deny wins over every grant, the account's own credential included. It is
    // decided against every spelling the caller may be named by, its account's included.
    if let Some(policy) = policy {
        let denied = caller.denied_spellings();
        let denying = iam::Request::new(action, stream_arn, &denied)
            .with_context(&context)
            .with_published_keys(&published);
        if policy.decision(&denying) == Decision::Denied {
            return Some(iam::not_authorized_by_identity_policy(
                &caller.arn,
                action,
                stream_arn,
                iam::RESOURCE_POLICY_EXPLICIT_DENY,
            ));
        }
    }

    let granting = iam::Request::new(action, stream_arn, &caller.principals)
        .with_context(&context)
        .with_published_keys(&published);
    // What the CALLER may do at all, handed the one grant a STREAM's own policy can make:
    // an `Allow` that names this principal directly, which is a permission of its own.
    // Read only where the identity-based documents did not already grant the call.
    identity_denial(caller, action, stream_arn, &granting, || {
        policy.is_some_and(|policy| {
            let granting = iam::Request::new(action, stream_arn, &caller.principals)
                .with_context(&context)
                .with_published_keys(&published);
            policy.decision(&granting) == Decision::Allowed
        })
    })
}

/// Why the policies in force refuse `caller` the action `action` on the stream NAMESPACE
/// `resource` ([`streams_namespace`]), or `None` when they permit it.
///
/// Such a call addresses no single stream, so no resource-based policy is in force for it
/// and the caller's own documents and the scope its credential was minted with decide it.
#[must_use]
pub fn namespace_denial(caller: &Caller, action: &str, resource: &str) -> Option<String> {
    let context = principal_context(caller);
    let published = principal_published_keys(caller);
    let granting = iam::Request::new(action, resource, &caller.principals)
        .with_context(&context)
        .with_published_keys(&published);
    identity_denial(caller, action, resource, &granting, || false)
}

/// The condition keys the calling CREDENTIAL carries values for, whatever the call asks
/// for: one entry per session tag it carries, one per claim of the web identity its
/// credential was minted by exchanging, and the class of credential it is.
fn principal_context(caller: &Caller) -> Vec<(String, String)> {
    let mut context: Vec<(String, String)> = caller
        .tags
        .iter()
        .map(|(key, value)| {
            (
                format!("{PRINCIPAL_TAG_CONDITION_KEY_FAMILY}{key}"),
                value.clone(),
            )
        })
        .collect();
    context.extend(caller.federated_claims.iter().cloned());
    context.extend(
        ::service_common::temporary_credential_classes::principal_type_conditions(
            caller.principal_type,
        ),
    );
    context
}

/// The keys [`principal_context`] answers for whether or not it carries a value for each:
/// the keys whose absence from the context means the request carries no value for them
/// rather than that this emulator cannot answer for them.
fn principal_published_keys(caller: &Caller) -> Vec<&str> {
    let mut published: Vec<&str> = Vec::new();
    if caller.tags_known {
        published.push(PRINCIPAL_TAG_CONDITION_KEY_FAMILY);
    }
    if caller.principal_type.is_some() {
        published.push(PRINCIPAL_TYPE_CONDITION_KEY);
    }
    published.extend(sts_store::federated_claim_keys(&caller.federated_claims));
    published
}

/// The `AccessDeniedException` message the policies in force on the CALLER earn a request,
/// or `None` when they permit it: the one decision ladder this service judges every call
/// by, so the stream-level gate and the namespace-level one cannot drift apart.
///
/// `granting` is the request as the policy evaluator reads it, and `granted_by_resource`
/// what the addressed STREAM's own policy says about it — `false` for a call that addresses
/// no stream of its own, and read only where the identity-based documents did not already
/// grant the call. A resource policy's DENY is not this function's: it refuses whatever any
/// grant says, so the caller decides it before reaching here.
///
/// In IAM's order: the scope the credential was minted with can only refuse, so its
/// explicit deny is taken first. The account's own published credential holds no IAM
/// documents and owns its resources (see the module docs). Otherwise an explicit deny in an
/// identity-based document refuses; the call then needs a grant — from those documents,
/// from the stream's own policy, or unreadable because the principal carries a document
/// this emulator does not hold — and finally that grant has to pass the scope, whose
/// refusal names THEM as the document that withheld it, because the two need different
/// fixes.
fn identity_denial(
    caller: &Caller,
    action: &str,
    resource: &str,
    granting: &iam::Request<'_>,
    granted_by_resource: impl FnOnce() -> bool,
) -> Option<String> {
    let refusal = |reason: &str| {
        Some(iam::not_authorized_by_identity_policy(
            &caller.arn,
            action,
            resource,
            reason,
        ))
    };
    let scoped = caller.scope.decision(granting);
    if scoped == Decision::Denied {
        return refusal(iam::SESSION_POLICY_EXPLICIT_DENY);
    }
    if caller.account_credential {
        return None;
    }
    let decided = iam::identity_decision(&caller.documents, granting);
    if decided == Decision::Denied {
        return refusal(iam::IDENTITY_POLICY_EXPLICIT_DENY);
    }
    let granted =
        decided == Decision::Allowed || granted_by_resource() || caller.unreadable_attachment;
    if !granted {
        return refusal(&iam::no_identity_policy_allows(action));
    }
    if scoped != Decision::Allowed {
        return refusal(&iam::no_session_policy_allows(action));
    }
    None
}
