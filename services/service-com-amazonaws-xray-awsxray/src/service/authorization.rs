// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step taken in front of every operation, before it reads or writes
//! anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what a
//! handler would do, so a caller whose identity-based policies do not grant the action — or
//! that an explicit `Deny` covers — is told it is not authorized rather than told anything
//! about the resource it named, and the call changes nothing. The refusal is
//! `AccessDeniedException` at HTTP 403: it is the AUTHORIZATION layer's answer rather than
//! one of this service's modelled errors (`smithy_query(query="operation",
//! operation="StartTraceRetrieval")` declares `InvalidRequestException`,
//! `ResourceNotFoundException` and `ThrottledException`, and no operation of this model
//! declares an access-denied shape), which is why it is rendered here in the same
//! `restJson1` envelope this service's other pre-dispatch refusals are rendered in
//! ([`crate::service::request_layer`]) rather than returned by a handler.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for (`sts_store::resolve_caller`, the same record
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one the
//!    caller reads back for the credentials it signed with), else the IAM user that owns the
//!    long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives — so a document `iam:PutUserPolicy` wrote takes effect on
//!    the next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation
//!    of those documents against `(action, resource)`, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the ARN readings do. The
//! lookups stay in this crate because hoisting them into `service-common` would make every
//! service that depends on that crate link the IAM and STS service crates.
//!
//! ## The action and the resource
//!
//! The action is `<signing name>:<OperationName>` — this service's `arnNamespace`, which is
//! also its `sigv4Name` (`smithy_query(query="service_info")`) — read off the request's own
//! resolved identity rather than restated here, so one statement scoped to this service's
//! actions covers every operation of it and nothing outside it.
//!
//! The resource is the one the REQUEST addresses ([`addressed`]): the ARN of this
//! service its input names at the member the model BINDS one to ([`ARN_MEMBERS`] — the
//! `ResourceARN` a tag call carries, the `GroupARN` a group or graph query names, a rule's
//! `RuleARN`), the ARN of the resource its input names by NAME at one of
//! [`NAME_MEMBERS`], and [`ANY_RESOURCE`] — the resource IAM writes for a request that
//! addresses no resource of its own — for everything else.
//!
//! A resource NAME is not an ARN, and a policy statement's `Resource` element is matched
//! against the ARN: a group's ARN carries a minted suffix no request carries, so the ARN a
//! request addresses by name is the one THIS SERVICE holds that resource under, read back
//! through the service's own lookup. That is what makes a statement scoped to one group's
//! ARN cover the calls on that group and no others, however the request spells the group.
//! A name this service holds no resource under addresses no ARN at all — nothing is minted
//! for it, since a name is free to be taken by a resource an allow was never written for —
//! so such a request keeps the weaker GRANT question `iam_authorization` states for a gate
//! that does not know the resource ARN: whether any readable `Allow` covers the action at
//! all. Refusing it on the resource element instead would deny the creates AWS permits. The
//! DENY question is always decided against the resource, so a `Deny` scoped to the ARN a
//! request addresses still refuses it.
//!
//! What the refusal NAMES is the resource as the REQUEST addressed it — the ARN where the
//! request carried one, the name where it named one — so a caller reads back the identifier
//! it sent rather than one it never wrote.
//!
//! This service publishes a resource-based policy of its own (`PutResourcePolicy`), and it
//! is not part of this decision: that document grants principals OUTSIDE this account —
//! other accounts and AWS services sending trace data in — while every request this gate
//! judges is signed by a credential of this account, whose grants are its identity's. So
//! the decision here is the identity-based one alone.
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

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The resource IAM writes for a request that addresses no resource of this service.
pub const ANY_RESOURCE: &str = "*";

/// The wire name of the refusal this gate answers with, and the status an authorization
/// failure carries.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The media type this restJson1 service renders an error in.
const JSON_CONTENT_TYPE: &str = "application/json";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// One refused request: the sentence IAM states the refusal with, and nothing else — the
/// status and the error shape are this module's constants.
#[derive(Debug, Clone)]
pub struct Denial {
    /// What the caller is told: who was refused, which action, on which resource when the
    /// request addressed one, and which of IAM's rules refused it.
    pub message: String,
}

/// This service's IAM action prefix: the signing name the request's own resolved identity
/// carries, which is this service's `arnNamespace` and `sigv4Name` alike.
#[must_use]
pub fn action_prefix<'ctx>(ctx: &'ctx ::smithy_server_runtime::OperationContext<'_>) -> &'ctx str {
    ctx.identity().signing_name()
}

/// The input members this model binds an ARN of this service to, in the order a request is
/// read for one.
///
/// Source: `smithy_query(query="shape", shape="…Request")` over this model's inputs —
/// `ResourceARN` (the tag calls, over an X-Ray group or sampling rule), `GroupARN` (a group's
/// own calls and the graph and insight queries scoped to one) and `RuleARN` (a sampling rule
/// addressed by ARN rather than by name). No input of this model binds two of them, so the
/// first one a request carries is the resource it addresses.
///
/// Only a member the model BINDS is read: a `restJson1` request may carry members the input
/// shape does not declare, which the codec discards, so reading an ARN out of one would judge
/// the request against a resource the operation never acts on.
const ARN_MEMBERS: &[&str] = &["ResourceARN", "GroupARN", "RuleARN"];

/// The input members this model binds the NAME of one of this service's OWN resources to,
/// with the resource each one names, in the order a request is read for one.
///
/// Source: `smithy_query(query="shape", shape="…Request")` over this model's inputs —
/// `GroupName` ("the case-sensitive name of the group", carried by the group's own calls
/// and by every query scoped to one) and `RuleName` (a sampling rule addressed by name,
/// at the top of a request and inside the `SamplingRuleUpdate` an update carries). No
/// input names two resources, so the first name a request carries is the resource it
/// addresses.
const NAME_MEMBERS: &[(&[&str], NamedResource)] = &[
    (&["GroupName"], NamedResource::Group),
    (&["RuleName"], NamedResource::SamplingRule),
    (
        &["SamplingRuleUpdate", "RuleName"],
        NamedResource::SamplingRule,
    ),
];

/// One of this service's own resource kinds, as a request names one by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NamedResource {
    /// An X-Ray group, whose ARN carries the suffix this service minted with it.
    Group,
    /// A sampling rule, whose ARN is derived from its name.
    SamplingRule,
}

impl NamedResource {
    /// The ARN this service holds the resource `name` names in `region` under, or `None`
    /// where it holds none — read through the store's OWN lookups, so the ARN a decision
    /// is taken against is the one every reader of that resource answers.
    fn arn_of<Eng: Send + Sync + 'static>(
        self,
        engine: &Eng,
        region: &str,
        name: &str,
    ) -> Option<String> {
        let state = crate::state::service_state(engine)?;
        let store = state.lock();
        match self {
            Self::Group => store
                .find_group(region, Some(name), None)
                .ok()
                .map(|group| group.group_arn),
            Self::SamplingRule => store
                .visible_sampling_rule(region, name)
                .map(|_| crate::state::sampling_rule_arn(region, name)),
        }
    }
}

/// What a request ADDRESSES: the resource the decision is taken against, and the
/// resource a refusal names.
#[derive(Debug, Clone)]
pub struct Addressed {
    /// The resource element the policy documents are evaluated against: an ARN of this
    /// service, or [`ANY_RESOURCE`] for a request that addresses none.
    pub resource: String,
    /// The resource a refusal names, as the request spelled it, or `None` for a request
    /// that addresses none — the sentence then states no resource clause.
    pub stated: Option<String>,
}

impl Addressed {
    /// A request that addresses no resource of this service.
    #[must_use]
    pub fn no_resource() -> Self {
        Self {
            resource: ANY_RESOURCE.to_string(),
            stated: None,
        }
    }
}

/// The resource this request addresses: the ARN of `vendor` its input names, the ARN this
/// service holds the resource its input NAMES under, else [`ANY_RESOURCE`].
#[must_use]
pub fn addressed<Eng: Send + Sync + 'static>(
    engine: &Eng,
    vendor: &str,
    region: &str,
    req: &RtRequest,
) -> Addressed {
    let Some(body) = req.body().bytes() else {
        return Addressed::no_resource();
    };
    if let Some(arn) = addressed_arn(vendor, body) {
        return Addressed {
            resource: arn.clone(),
            stated: Some(arn),
        };
    }
    let Some((kind, name)) = addressed_name(body) else {
        return Addressed::no_resource();
    };
    match kind.arn_of(engine, region, &name) {
        Some(arn) => Addressed {
            resource: arn,
            stated: Some(name),
        },
        None => Addressed::no_resource(),
    }
}

/// The ARN of `vendor` the request body `body` names at one of [`ARN_MEMBERS`], or `None` for
/// a body that names none — which covers a body that is not a readable JSON object, one whose
/// bound ARN member carries something that is not an ARN of this service, and a request that
/// names its resource by NAME rather than by ARN (see the module docs for what that leaves
/// the decision resting on).
fn addressed_arn(vendor: &str, body: &[u8]) -> Option<String> {
    let document: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
    let members = document.as_object()?;
    ARN_MEMBERS
        .iter()
        .filter_map(|member| members.get(*member).and_then(::serde_json::Value::as_str))
        .find(|value| ::service_common::arn::is_resource_arn_of(value, vendor))
        .map(str::to_string)
}

/// The resource the request body `body` NAMES at one of [`NAME_MEMBERS`], with the kind of
/// resource that member names it as — or `None` for a body that names none, which covers a
/// body that is not a readable JSON object and one whose named member carries something
/// that is not a name.
///
/// Only a member the model BINDS is read, for the reason [`addressed_arn`] reads only
/// those: a `restJson1` request may carry members the input shape does not declare, which
/// the codec discards, so reading a name out of one would judge the request against a
/// resource the operation never acts on.
fn addressed_name(body: &[u8]) -> Option<(NamedResource, String)> {
    let document: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
    document.as_object()?;
    NAME_MEMBERS.iter().find_map(|(path, kind)| {
        let mut value = &document;
        for member in *path {
            value = value.as_object()?.get(*member)?;
        }
        Some((*kind, value.as_str()?.to_string()))
    })
}

/// Every spelling a RESOURCE-based policy of this service may name the calling principal
/// by: the principal `sts:GetCallerIdentity` reports for the credential the request signed
/// with, the ARN of the IAM role behind an assumed-role session, and the account-wide
/// spellings a `Deny` over its account would refuse it through
/// ([`iam::account_principals`]).
///
/// Read off the SAME resolution [`authorize`] takes its principal from, so the identity a
/// resource-policy decision is made about is the one a refusal would blame and the one the
/// caller reads back for its own credentials. A credential that speaks for nobody — an
/// expired session — names no spelling at all, which is what a document naming principals
/// then decides against.
#[must_use]
pub fn caller_principals<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Vec<String> {
    let caller = caller(engine, ctx);
    let mut principals = caller.principals;
    principals.extend(iam::account_principals(&caller.arn));
    principals
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]) and `addressed` the resource the request
/// ADDRESSES ([`addressed`]).
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the refusal otherwise. Taken BEFORE the operation runs, so a refused request
/// reads and writes nothing.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
/// session expiries the clock has already made due; that write is owed at the same instant
/// whether or not anybody called, which is why a REPORTING operation of this service takes
/// this decision too.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    addressed: &Addressed,
) -> Result<(), Denial> {
    let action = format!("{}:{operation}", action_prefix(ctx));
    authorize_action(engine, ctx, &action, addressed)
}

/// The same decision for the FULLY QUALIFIED action `action` — `<service>:<Action>` — on the
/// resource `addressed`.
///
/// A request serves the action its own operation names ([`authorize`]), and a request whose
/// handling performs a call of ANOTHER service besides also asks for that service's action on
/// that service's resource: AWS decides every one of them against the SAME identity-based
/// policies of the calling principal, which is why the two forms share this body and differ
/// only in how the action is spelled.
pub fn authorize_action<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    addressed: &Addressed,
) -> Result<(), Denial> {
    decided(&caller(engine, ctx), action, addressed)
}

/// The same decision for a request whose principal is named by something other than a SigV4
/// credential scope: the IAM identity `identity_arn`, whose own identity-based policies are
/// what it may do.
///
/// A request presenting a long-term API key as a bearer credential is such a request — the
/// account issued that key to an IAM USER ([`crate::service::otlp_traces`]), so the principal
/// is that user rather than whatever an access key id would resolve to. Everything past
/// resolving the principal is shared with [`authorize_action`], so the two cannot decide the
/// same `(action, resource)` differently. Such a credential belongs to no session, so nothing
/// scoped it beyond the policies and the boundary in force on the identity itself.
pub fn authorize_action_as_identity<Eng: Send + Sync + 'static>(
    engine: &Eng,
    identity_arn: &str,
    action: &str,
    addressed: &Addressed,
) -> Result<(), Denial> {
    decided(&identity(engine, identity_arn), action, addressed)
}

/// IAM's decision about `action` on `addressed` for `caller`: `Ok(())` where it is permitted,
/// the refusal otherwise — the one body both forms above reach it through.
fn decided(caller: &Caller, action: &str, addressed: &Addressed) -> Result<(), Denial> {
    let resource = addressed.resource.as_str();
    let stated = addressed.stated.as_deref();
    let action = action.to_string();
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, so the decision below rests on the action and the resource.
    let request = iam::Request::new(&action, resource, &caller.principals);
    let documents = iam::prepare_documents(&caller.documents);
    let identity_said = iam::identity_decision_prepared(&documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            &action,
            stated,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    let granted = iam::is_allowed(identity_said, Decision::NotStated)
        || may_allow(&documents, &action, resource)
        || caller.identity_is_unbounded();
    if !granted {
        return Err(not_authorized(
            &caller.arn,
            &action,
            stated,
            &iam::no_identity_policy_allows(&action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let boundary = iam::prepare_documents(::std::slice::from_ref(boundary));
        let reason = match iam::identity_decision_prepared(&boundary, &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the identity-based
            // policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => {
                if may_allow(&boundary, &action, resource) {
                    return Ok(());
                }
                iam::no_permissions_boundary_allows(&action)
            }
        };
        return Err(not_authorized(&caller.arn, &action, stated, &reason));
    }
    Ok(())
}

/// Whether `documents` could allow `action` at all, asked only for a request judged against
/// [`ANY_RESOURCE`] — one whose input names no ARN of this service, and so may still be about
/// a resource a statement is scoped to (see the module docs).
///
/// A request that DOES name an ARN is decided against that ARN alone, where the resource
/// element is what AWS matches it on.
fn may_allow(documents: &[iam::PreparedDocument], action: &str, resource: &str) -> bool {
    resource == ANY_RESOURCE && iam::identity_may_allow_action(documents, action)
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on
/// which resource, and which of IAM's rules refused it. Every value in it comes from the
/// request and from the stored policies — the principal from the credential the request
/// presented, the action from the operation it named, the resource from the ARN it addressed.
///
/// A request that addresses no resource of this service states no resource clause: there is
/// nothing to name. Every other refusal is the shared sentence, so this service and the
/// others that reach the same decision word it alike — naming the resource as the request
/// addressed it, which for a request that named it by name is that name.
fn not_authorized(
    principal: &str,
    action: &str,
    resource: Option<&str>,
    reason: &str,
) -> Denial {
    let message = match resource {
        Some(resource) => {
            iam::not_authorized_by_identity_policy(principal, action, resource, reason)
        }
        None => format!("User: {principal} is not authorized to perform: {action} {reason}"),
    };
    Denial { message }
}

/// The wire answer to a request this gate refused: HTTP 403 `AccessDeniedException`, in the
/// envelope the framework renders every other pre-dispatch failure of this restJson1 service
/// in — the `__type` plus lowercase `message` body, and the `x-amzn-errortype` header
/// restJson1 resolves an error shape from.
#[must_use]
pub fn refusal_response(denial: &Denial) -> RtResponse {
    let body = ::serde_json::json!({
        "__type": ACCESS_DENIED_EXCEPTION,
        "message": denial.message,
    });
    let mut response = RtResponse::new(
        StatusCode::try_from(ACCESS_DENIED_STATUS).expect("the status is a constant of this module"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", ACCESS_DENIED_EXCEPTION);
    response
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

/// The IAM identity `identity_arn` as a caller, with the identity-based policies in force on
/// it — the principal of a request whose credential names an IAM USER rather than resolving
/// through an access key id ([`authorize_action_as_identity`]).
fn identity<Eng: Send + Sync + 'static>(engine: &Eng, identity_arn: &str) -> Caller {
    let mut caller = Caller {
        arn: identity_arn.to_string(),
        principals: vec![identity_arn.to_string()],
        documents: Vec::new(),
        boundary: None,
        account_credential: false,
        unreadable_attachment: false,
    };
    if let Some(iam) = iam_store::service_state(engine) {
        let store = iam.lock();
        caller.read_policies_of(&store, identity_arn);
    }
    caller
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
        // id it presented is NOT quoted back — this module echoes no value of the request —
        // and in the assembled emulator the layer that authenticates a request refuses an
        // expired credential before any handler runs.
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
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the user's
    // policies rather than served as the account. A key the IAM store does not hold either
    // really is the account's own published credential.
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
mod tests {
    use super::*;

    /// This service's ARN namespace, which is the vendor every ARN it mints carries.
    const VENDOR: &str = "xray";

    /// RULE: the refusal names the principal, the action, the resource the request addressed
    /// and which of IAM's rules refused — every part taken from the request and the stored
    /// policies — and it names no resource for a request that addresses none.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = format!("arn:aws:iam::{}:user/probe", ::engine::emulator_account_id());
        let group = format!(
            "arn:aws:xray:us-east-1:{}:group/probed/0123456789ab",
            ::engine::emulator_account_id()
        );
        // (case, the operation, the resource it addressed, the clause the sentence carries)
        let rows: &[(&str, &str, Option<&str>, String)] = &[
            (
                "an operation that addresses no resource",
                "StartTraceRetrieval",
                None,
                String::new(),
            ),
            (
                "an operation addressing a resource of this service",
                "ListTagsForResource",
                Some(&group),
                format!(" on resource: {group}"),
            ),
            (
                "an operation addressing a group the request named by name",
                "GetGroup",
                Some("probed"),
                " on resource: probed".to_string(),
            ),
        ];
        for (case, operation, resource, clause) in rows {
            let action = format!("{VENDOR}:{operation}");
            for reason in [
                iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
                iam::no_identity_policy_allows(&action),
            ] {
                let refused = not_authorized(&principal, &action, *resource, &reason);
                assert_eq!(
                    refused.message,
                    format!(
                        "User: {principal} is not authorized to perform: {action}{clause} {reason}"
                    ),
                    "case {case:?}: expected IAM's wording, got {:?}",
                    refused.message
                );
            }
        }
    }

    /// RULE: the resource a request is judged against is the ARN of this service its input
    /// names at a member the model BINDS one to, and the any-resource wildcard for a request
    /// that names none — including one carrying an ARN at a member the input shape does not
    /// declare, which the codec discards and the operation never acts on.
    #[test]
    fn the_judged_resource_is_the_arn_the_input_names() {
        let group = format!(
            "arn:aws:xray:us-east-1:{}:group/probed/0123456789ab",
            ::engine::emulator_account_id()
        );
        let rule = format!(
            "arn:aws:xray:us-east-1:{}:sampling-rule/probed",
            ::engine::emulator_account_id()
        );
        // Another group of this account, which no row's request addresses: a decoy an
        // unmodelled member carries.
        let elsewhere = format!(
            "arn:aws:xray:us-east-1:{}:group/elsewhere/ba9876543210",
            ::engine::emulator_account_id()
        );
        // (case, the request body, the resource it addresses)
        let rows: Vec<(&str, String, String)> = vec![
            (
                "a tag call naming a group",
                ::serde_json::json!({ "ResourceARN": group, "Tags": [] }).to_string(),
                group.clone(),
            ),
            (
                "a graph query naming a group",
                ::serde_json::json!({ "GroupARN": group, "StartTime": 1 }).to_string(),
                group.clone(),
            ),
            (
                "a rule update naming a rule",
                ::serde_json::json!({ "RuleARN": rule }).to_string(),
                rule.clone(),
            ),
            (
                "a request naming a group by name",
                ::serde_json::json!({ "GroupName": "probed" }).to_string(),
                ANY_RESOURCE.to_string(),
            ),
            (
                "a request naming another service's ARN",
                ::serde_json::json!({ "KeyId": "arn:aws:kms:us-east-1:111111111111:key/abc" })
                    .to_string(),
                ANY_RESOURCE.to_string(),
            ),
            (
                "an unmodelled member carrying an ARN of this service",
                ::serde_json::json!({ "GroupName": "probed", "AAA": elsewhere }).to_string(),
                ANY_RESOURCE.to_string(),
            ),
            (
                "an unmodelled member beside the bound one",
                ::serde_json::json!({ "AAA": elsewhere, "ResourceARN": group }).to_string(),
                group.clone(),
            ),
            (
                "a request carrying no member at all",
                "{}".to_string(),
                ANY_RESOURCE.to_string(),
            ),
            (
                "a body that is not a JSON object",
                "[]".to_string(),
                ANY_RESOURCE.to_string(),
            ),
            (
                "a body that is not JSON",
                "not-json".to_string(),
                ANY_RESOURCE.to_string(),
            ),
        ];
        for (case, body, expected) in rows {
            let actual = addressed_arn(VENDOR, body.as_bytes())
                .unwrap_or_else(|| ANY_RESOURCE.to_string());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the judged resource {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a request that names one of this service's own resources by NAME addresses
    /// that resource, read off the member the model binds the name to — wherever the model
    /// binds it — and names none when it carries no such member.
    #[test]
    fn a_request_names_the_resource_its_name_members_carry() {
        /// One row: the case, the request body, and the resource it names.
        type Row = (&'static str, String, Option<(NamedResource, &'static str)>);

        let rows: Vec<Row> = vec![
            (
                "a group read naming a group",
                ::serde_json::json!({ "GroupName": "probed" }).to_string(),
                Some((NamedResource::Group, "probed")),
            ),
            (
                "a graph query naming a group beside its window",
                ::serde_json::json!({ "GroupName": "probed", "StartTime": 1 }).to_string(),
                Some((NamedResource::Group, "probed")),
            ),
            (
                "a rule delete naming a rule",
                ::serde_json::json!({ "RuleName": "sampled" }).to_string(),
                Some((NamedResource::SamplingRule, "sampled")),
            ),
            (
                "a rule update naming the rule inside its update document",
                ::serde_json::json!({ "SamplingRuleUpdate": { "RuleName": "sampled" } })
                    .to_string(),
                Some((NamedResource::SamplingRule, "sampled")),
            ),
            (
                "a request naming its resource by ARN only",
                ::serde_json::json!({ "GroupARN": "arn:aws:xray:us-east-1:1:group/probed/x" })
                    .to_string(),
                None,
            ),
            (
                "a name member carrying something that is no name",
                ::serde_json::json!({ "GroupName": 7 }).to_string(),
                None,
            ),
            ("a request carrying no member at all", "{}".to_string(), None),
            ("a body that is not a JSON object", "[]".to_string(), None),
            ("a body that is not JSON", "not-json".to_string(), None),
        ];
        for (case, body, expected) in rows {
            let actual = addressed_name(body.as_bytes());
            let expected = expected.map(|(kind, name)| (kind, name.to_string()));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the named resource {expected:?}, got {actual:?}"
            );
        }
    }
}
