// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this front door perform the action it names — the decision
//! taken ahead of EVERY operation, before any handler resolves the resource the request named.
//!
//! AWS decides authorization at the IAM layer, in front of the service: a caller whose
//! identity-based policies do not allow the action it asked for — or that an explicit `Deny`
//! covers — is refused rather than served, and the call reads nothing and changes nothing.
//! This model declares no error shape for that decision (`smithy_query(query="operation",
//! operation="FailoverPrimaryCompute")` lists `ClusterNotFoundFault`,
//! `InvalidClusterStateFault`, `UnauthorizedOperation` and `UnsupportedOperationFault`, and
//! none of them is the authorization layer's answer), because the refusal belongs to the layer
//! in FRONT of a service's own code: on this Query wire it is the error code [`ACCESS_DENIED`]
//! at HTTP 403, which is the code a client branches on.
//!
//! Because the decision precedes resolution, a caller no policy allows is never told whether
//! the resource it named exists: the refusal of the CALLER and the absence of a resource stay
//! two different answers, in that order.
//!
//! The decision is a fact about the REQUEST's credential and the policies in force at the
//! instant of the call, not about what any one operation would do with its input — which is
//! why it is taken once here, for every request this front door serves, rather than per
//! handler.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — [`crate::state::caller_identity_arn`], this crate's ONE resolution of the
//!    identity a credential speaks for, which is the identity `sts:GetCallerIdentity` answers
//!    for that very credential, so the principal a refusal blames is the one the caller reads
//!    back for the credentials it signed with;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives — so a document `iam:PutUserPolicy` wrote takes effect on
//!    the next request and deleting it lifts it again;
//! 3. **the decision and its wording** — [`::service_common::iam_authorization`], the tree's
//!    ONE evaluation of policy documents against `(action, resource)` and the one sentence
//!    every service in this tree refuses an unauthorized request with, so two services handed
//!    the same documents answer alike and word the refusal alike.
//!
//! Only the store LOOKUPS live here; neither the decision nor the sentence does.
//!
//! ## The action, and the resource it is judged over
//!
//! The action is `redshift:<OperationName>`: the prefix is the signing name the request's own
//! resolved identity carries, which for this service is its `arnNamespace`, its `sigv4Name`
//! and its `endpointPrefix` alike (`smithy_query(query="service_info")`), read off that
//! identity rather than restated here. The operation name is the request's own routing key,
//! and only when the routing table SERVES that key — so it is always a modelled operation's
//! name, never a value the body carried.
//!
//! The resource is the one the REQUEST ADDRESSES ([`addressed_in_pairs`]): the ARN this crate
//! gives the resource a request names at the members this model binds a resource identifier
//! to. Taking it from the request rather than from a stored record is what lets the decision
//! be taken BEFORE the resource is resolved — the ARN of a cluster that does not exist is
//! still the resource such a request was made on, and it is what the refusal names.
//!
//! A request that addresses no resource of this service — an account-wide read, a report over
//! every cluster, a create whose resource has no name yet — is judged over [`EVERY_RESOURCE`],
//! the resource IAM writes for such a request, and the refusal names none: there is nothing to
//! name.
//!
//! Not every action of this service is published over the resource its request NAMES: a
//! get-credentials call names a cluster and is published over the database and the database
//! user it asks credentials for. Where this gate can spell the ARN of the resource the action
//! IS published over, it asks IAM about that ARN and about nothing else
//! ([`published_resources`]), because that is the resource a policy's `Resource` element
//! scopes such a grant by — so a grant naming one database user refuses a request for another,
//! and the refusal names the resource the request was really made on.
//!
//! Everywhere else the GRANT question is the weaker one `iam_authorization` states for a gate
//! that may not know which resource TYPE IAM publishes an action over
//! ([`::service_common::iam_authorization::identity_may_allow_action`]): whether any readable
//! `Allow` covers the action at all — so refusing a call whose published resource type this
//! gate cannot spell on the resource element read here would deny a call AWS permits. The DENY
//! half is always decided against the ARN, so a `Deny` scoped to the resource a request does
//! name still refuses it.
//!
//! This service's own resource policies (`PutResourcePolicy`) are not part of this decision:
//! such a document grants principals OUTSIDE this account — a data share's consumer, another
//! account's cluster — while every request this gate judges is signed by a credential of this
//! account, whose grants are its identity's.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither the
//!   session registry nor IAM holds a record for resolves to the account's own identity, which
//!   is not a principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed, which is also what keeps every in-process
//!   call another emulated service makes to this one served.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the store
//!   DOES hold still caps the grant.
//! * **A credential this account's IAM holds nothing about** — a federated-user session, a
//!   session of a role IAM holds no record of — where nothing can be read about what it may
//!   do.
//! * **An engine carrying no IAM store**, where the account can hold no identity and no policy
//!   at all.
//!
//! LOCK ORDER: the identity is resolved first (which takes the IAM store's lock and then the
//! session registry's, each in turn and each given up again), and the IAM store's lock is then
//! taken on its own. Both happen BEFORE this service's own store lock, because the gate runs
//! in front of every handler, so no handler holds this service's guard while the decision is
//! taken. Neither of those services reads this one's state.

use std::time::SystemTime;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::{Refused, Service};

/// The resource a request that addresses no resource of this service is judged over, as IAM
/// writes it for such a request: every resource.
pub const EVERY_RESOURCE: &str = "*";

/// The error code this service refuses an unauthorized caller with, which is what a client
/// branches on. A CLIENT fault, so the Query envelope reports it as `<Type>Sender</Type>` with
/// HTTP 403.
pub const ACCESS_DENIED: &str = "AccessDenied";

/// One refused request: who was refused, which action, over which resource, and which of IAM's
/// rules withheld the grant.
#[derive(Debug, Clone)]
pub struct Denied {
    /// The principal the request speaks for, as `sts:GetCallerIdentity` reports it.
    principal: String,
    /// The IAM action the request asked for.
    action: String,
    /// The ARN of the resource the request addressed, or `None` for a request judged over
    /// every resource because it addressed none.
    resource: Option<String>,
    /// Why the grant was withheld, as the refusal's closing clause words it — one of the
    /// clauses `services/common` states.
    reason: String,
}

impl Denied {
    /// The refusal's message: the principal the credential speaks for, the action the request
    /// asked for, the resource the decision was taken over, and which of IAM's rules withheld
    /// the grant. Every part comes from the request and from the stored policies.
    ///
    /// A request that addressed a resource of this service is the shared sentence every
    /// service of this tree states an identity-based refusal with
    /// ([`::service_common::iam_authorization::not_authorized_by_identity_policy`]), so this
    /// refusal cannot drift from theirs. A request that addressed none names none: that
    /// sentence's own documentation says such a call is outside it, there being nothing to
    /// name.
    #[must_use]
    pub fn message(&self) -> String {
        match &self.resource {
            Some(resource) => iam::not_authorized_by_identity_policy(
                &self.principal,
                &self.action,
                resource,
                &self.reason,
            ),
            None => format!(
                "User: {} is not authorized to perform: {} {}",
                self.principal, self.action, self.reason
            ),
        }
    }
}

/// This service's [`ACCESS_DENIED`] response for a request whose caller the IAM policies in
/// force do not permit to perform the action it named, or `None` when they do.
///
/// The action asked about is the operation's own name, taken from the request's routing key and
/// only when the routing table SERVES that key: a request naming no operation of this service
/// still reaches the routing failure rather than an authorization decision about a name nothing
/// serves.
///
/// The code and the sentence are this service's ([`ACCESS_DENIED`], [`Denied::message`]); the
/// status is the 403 the framework's own pre-dispatch renderer answers an authorization refusal
/// with, and the envelope is the protocol's, closed by this service's own `<RequestId>` writer
/// — so this refusal is rendered exactly like every other error of this service.
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Option<RtResponse> {
    let operation = svc.definition().protocol().routing_key(req).ok()?;
    svc.definition().routing_table().get(operation)?;
    let refused = authorize(engine, ctx, operation, req).err()?;
    Some(super::query_error_envelope::with_request_id(
        ::smithy_server_runtime::protocol_error_response_with(
            ::smithy_server_runtime::PreDispatchProtocol::Query { ec2: false },
            ProtocolError::Unauthenticated {
                code: ACCESS_DENIED,
                message: ACCESS_DENIED,
            },
            Some(Refused {
                code: ACCESS_DENIED.to_string(),
                message: refused.message(),
            }),
        ),
    ))
}

/// Whether IAM lets this request perform the action of `operation` — the operation's own name,
/// which is the routing key the request named — over every resource that request is judged
/// over ([`requirements`]): the ARN of the resource the action is PUBLISHED over when this
/// gate can spell it, else the ARN of the resource the request addresses, or every resource
/// when it addresses none.
///
/// `Ok(())` for a request IAM permits and for every caller this gate does not bound (see the
/// module docs); `Err` carries the refusal this service answers as [`ACCESS_DENIED`], naming
/// the FIRST resource the policies in force do not cover — which is the resource such a caller
/// has to widen its policy to.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    req: &RtRequest,
) -> Result<(), Denied> {
    let action = iam::iam_action(ctx.identity().signing_name(), operation);
    let caller = caller(engine, ctx);
    let documents = iam::prepare_documents(&caller.documents);
    let boundary = caller
        .boundary
        .as_ref()
        .map(|boundary| iam::prepare_documents(::std::slice::from_ref(boundary)));
    for requirement in requirements(&action, operation, req, ctx) {
        decide(&caller, &documents, boundary.as_deref(), &requirement)?;
    }
    Ok(())
}

/// One question IAM is asked about a request: whether the caller may perform `action` over
/// `resource`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Requirement {
    /// The IAM action the question is about.
    action: String,
    /// The ARN the question is asked over, or `None` for a request judged over every resource.
    resource: Option<String>,
    /// Whether `resource` is the resource type IAM PUBLISHES this action over, so a grant
    /// whose `Resource` element does not cover that very ARN withholds the permission.
    published: bool,
}

/// Every question IAM is asked about this request, in order.
///
/// The body is read through the Query wire's own reading of it, so each question rests on what
/// the request STATED and on nothing looked up — which is what lets the decision be taken
/// before the resource is resolved.
fn requirements(
    action: &str,
    operation: &str,
    req: &RtRequest,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Vec<Requirement> {
    let region = crate::state::request_region(ctx);
    let vendor = ctx.identity().signing_name();
    let body = req.body().bytes().unwrap_or_default();
    requirements_in_body(action, operation, vendor, &region, body)
}

/// The whole of the reading above over the bytes alone.
fn requirements_in_body(
    action: &str,
    operation: &str,
    vendor: &str,
    region: &str,
    body: &[u8],
) -> Vec<Requirement> {
    let pairs = ::aws_smithy_schema_server::parse_form_urlencoded(body);
    let published = published_resources(operation, region, &pairs);
    if published.is_empty() {
        return vec![Requirement {
            action: action.to_string(),
            resource: addressed_in_pairs(vendor, region, &pairs),
            published: false,
        }];
    }
    published
        .into_iter()
        .map(|resource| Requirement {
            action: action.to_string(),
            resource: Some(resource),
            published: true,
        })
        .collect()
}

/// The ARNs of the resources IAM publishes `operation`'s action over, when they are resources
/// this gate can spell from the request's own members and are NOT the resource the request
/// addresses — empty for every other request, which is judged over what it addresses.
///
/// The credential-vending calls are the ones this holds for. The model states their
/// permissions itself: the identity running `GetClusterCredentials` "must have an IAM policy
/// attached that allows access to all necessary actions and resources"
/// (`smithy_query(query="doc", operation="GetClusterCredentials")`) — the database user the
/// credentials are for — and both operations state the database rule, "If the `DbName`
/// parameter is specified, the IAM policy must allow access to the resource `dbname` for the
/// specified database name" (and, for the IAM-identity variant, "If the database name is not
/// specified, access to all databases is allowed", which is why a request naming none is
/// judged over no database at all).
///
/// The cluster the database and the user belong to is read from `ClusterIdentifier`, both
/// halves of such an ARN needing it: a request naming its cluster by `CustomDomainName` alone
/// names a cluster only a stored record resolves, so this gate can spell no ARN for it and it
/// falls through to the resource it addresses.
fn published_resources(operation: &str, region: &str, pairs: &[(String, String)]) -> Vec<String> {
    if !matches!(
        operation,
        GET_CLUSTER_CREDENTIALS | GET_CLUSTER_CREDENTIALS_WITH_IAM
    ) {
        return Vec::new();
    }
    let Some(cluster) = stated(pairs, "ClusterIdentifier") else {
        return Vec::new();
    };
    let mut resources = Vec::new();
    // The database USER is named by the request only for the operation that takes one; the
    // IAM-identity variant maps its user 1:1 to the caller and takes no such member.
    if operation == GET_CLUSTER_CREDENTIALS {
        if let Some(db_user) = stated(pairs, "DbUser") {
            resources.push(crate::state::db_user_arn(cluster, db_user, region));
        }
    }
    if let Some(db_name) = stated(pairs, "DbName") {
        resources.push(crate::state::db_name_arn(cluster, db_name, region));
    }
    resources
}

/// The operation that vends temporary database credentials for the database user its request
/// names.
const GET_CLUSTER_CREDENTIALS: &str = "GetClusterCredentials";

/// The operation that vends them for the IAM identity the request is signed by.
const GET_CLUSTER_CREDENTIALS_WITH_IAM: &str = "GetClusterCredentialsWithIAM";

/// The value the request STATED for `member`, or `None` when it carried the member with no
/// value at all — which names nothing.
fn stated<'p>(pairs: &'p [(String, String)], member: &str) -> Option<&'p str> {
    pairs
        .iter()
        .find(|(name, value)| name == member && !value.is_empty())
        .map(|(_, value)| value.as_str())
}

/// IAM's decision about one [`Requirement`]: its action over the ARN it names, or over every
/// resource when it names none.
fn decide(
    caller: &Caller,
    documents: &[iam::PreparedDocument],
    boundary: Option<&[iam::PreparedDocument]>,
    requirement: &Requirement,
) -> Result<(), Denied> {
    let action = requirement.action.as_str();
    let resource = requirement.resource.as_deref();
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, so the decision below rests on the action and the resource.
    let judged = resource.unwrap_or(EVERY_RESOURCE);
    let request = iam::Request::new(action, judged, &caller.principals);
    let identity_said = iam::identity_decision_prepared(documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(caller.refused(action, resource, iam::IDENTITY_POLICY_EXPLICIT_DENY));
    }
    // The weaker grant question is asked only where the resource is not the one IAM publishes
    // the action over: there, a grant scoped to the very ARN the action IS published over is
    // what the permission consists of, so a grant that names another resource of that type is
    // no grant for this request.
    let granted = iam::is_allowed(identity_said, Decision::NotStated)
        || (!requirement.published && iam::identity_may_allow_action(documents, action))
        || caller.unbounded;
    if !granted {
        return Err(caller.refused(action, resource, &iam::no_identity_policy_allows(action)));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = boundary {
        let reason = match iam::identity_decision_prepared(boundary, &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the identity-based
            // policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => {
                if !requirement.published && iam::identity_may_allow_action(boundary, action) {
                    return Ok(());
                }
                iam::no_permissions_boundary_allows(action)
            }
        };
        return Err(caller.refused(action, resource, &reason));
    }
    Ok(())
}

/// The resource a request addresses, over the members it stated.
///
/// The members are the ones this model names a resource of this service by, each with this
/// crate's own spelling of that resource's ARN
/// (`crate::state::cluster_arn` and its siblings, whose source is the Amazon Redshift ARN
/// construction reference). They are read in this order because a request carrying two of them
/// is made on the NARROWER resource: a snapshot call names the cluster the snapshot was taken
/// of beside the snapshot, and it acts on the snapshot.
///
/// A request naming none of them addresses no resource of this service — an account-wide read,
/// a report over every cluster, a create whose resource has no name yet — and is judged over
/// every resource.
fn addressed_in_pairs(vendor: &str, region: &str, pairs: &[(String, String)]) -> Option<String> {
    // The tag calls name the resource they act on by its ARN outright
    // (`smithy_query(query="doc", shape="CreateTagsMessage", member="ResourceName")`), so the
    // value IS the resource — whichever of this service's resource types it names.
    if let Some(named) = stated(pairs, "ResourceName") {
        if ::service_common::arn::is_resource_arn_of(named, vendor) {
            return Some(named.to_string());
        }
    }
    // A snapshot is named by its own identifier beside the cluster it was taken of, which both
    // halves of its ARN need; a request that names only the snapshot addresses no ARN this
    // gate can spell, and falls through.
    if let Some(snapshot) = stated(pairs, "SnapshotIdentifier") {
        if let Some(cluster) = stated(pairs, "SnapshotClusterIdentifier")
            .or_else(|| stated(pairs, "ClusterIdentifier"))
        {
            return Some(crate::state::snapshot_arn(cluster, snapshot, region));
        }
    }
    if let Some(cluster) = stated(pairs, "ClusterIdentifier") {
        return Some(crate::state::cluster_arn(cluster, region));
    }
    if let Some(group) = stated(pairs, "ParameterGroupName") {
        return Some(crate::state::parameter_group_arn(group, region));
    }
    if let Some(group) = stated(pairs, "ClusterSubnetGroupName") {
        return Some(crate::state::subnet_group_arn(group, region));
    }
    if let Some(configuration) = stated(pairs, "HsmConfigurationIdentifier") {
        return Some(crate::state::hsm_configuration_arn(configuration, region));
    }
    None
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the identity the credential resolves to, and the ARN of
    /// the IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when nothing the identity-based decision can read bounds this caller once no
    /// readable document DENIES the action: the account's own published credential, a principal
    /// carrying an attachment this emulator cannot read, and a credential this account's IAM
    /// holds nothing about (see the module docs).
    unbounded: bool,
}

impl Caller {
    /// This caller's refusal of `action` over `resource` — the ARN the request addressed, or
    /// `None` for a request judged over every resource — closed by `reason`.
    fn refused(&self, action: &str, resource: Option<&str>, reason: &str) -> Denied {
        Denied {
            principal: self.arn.clone(),
            action: action.to_string(),
            resource: resource.map(str::to_string),
            reason: reason.to_string(),
        }
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::service_common::request_access_key_id(ctx.parts());
    // WHO the request speaks for: this crate's one resolution of that question, which answers
    // the identity `sts:GetCallerIdentity` reports for the very same credential.
    let arn = crate::state::caller_identity_arn(engine, ctx);
    let mut caller = Caller {
        // A credential neither the session registry nor IAM holds a record for resolves to the
        // account's own published identity, which holds no IAM policies.
        unbounded: arn == sts_store::ambient_identity().arn,
        principals: vec![arn.clone()],
        arn,
        documents: Vec::new(),
        boundary: None,
    };
    let Some(iam) = sts_store::iam_state(engine) else {
        // No IAM store on this engine: the account can hold no identity and no policy at all.
        caller.unbounded = true;
        return caller;
    };
    let store = iam.lock();
    let now = ::aws_smithy_types::DateTime::from(SystemTime::now());
    // WHICH identity's policies are in force. For a session of a role they are the ROLE's —
    // "the temporary security credentials ... have the permissions of the role" (`AssumeRole`)
    // — and the role is addressed by the ARN the account holds it under, which the record IAM
    // keeps for the session carries. For a long-term key they are the IAM user's that holds it.
    let identity_arn = match store.role_session(&access_key_id, now) {
        Some(session) => {
            caller.principals.push(session.role_arn.clone());
            Some(session.role_arn.clone())
        }
        None => store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
            .map(|user| user.arn.clone()),
    };
    let Some(identity_arn) = identity_arn else {
        // This account's IAM holds nothing about the credential, so nothing can be read about
        // what it may do.
        caller.unbounded = true;
        return caller;
    };
    match store.principal_policies(&identity_arn) {
        Some(policies) => {
            caller.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            if !policies.uncarried.is_empty() {
                caller.unbounded = true;
            }
        }
        // IAM holds no identity under that ARN, so nothing can be read about it either.
        None => caller.unbounded = true,
    }
    caller.boundary = store.permissions_boundary_document(&identity_arn);
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's ARN namespace, which is the vendor every ARN it mints carries and the
    /// prefix of every action it publishes.
    const VENDOR: &str = "redshift";

    /// The Region the rows below are signed for.
    const REGION: &str = "us-east-1";

    /// A caller carrying exactly `documents` and bounded by nothing else.
    fn principal(documents: &[&str]) -> Caller {
        Caller {
            arn: format!("arn:aws:iam::{}:user/probe", ::engine::emulator_account_id()),
            principals: vec![format!(
                "arn:aws:iam::{}:user/probe",
                ::engine::emulator_account_id()
            )],
            documents: documents.iter().map(|text| (*text).to_string()).collect(),
            boundary: None,
            unbounded: false,
        }
    }

    /// RULE: the resource a request is judged over is the ARN this service gives the resource
    /// the request's own body names, and a request that names none of them addresses no
    /// resource of this service.
    #[test]
    fn the_judged_resource_is_the_one_the_body_names() {
        let account = ::engine::emulator_account_id();
        // (case, the form-encoded body, the resource it addresses)
        let rows: Vec<(&str, String, Option<String>)> = vec![
            (
                "a failover naming a cluster",
                "Action=FailoverPrimaryCompute&Version=2012-12-01&ClusterIdentifier=warehouse"
                    .to_string(),
                Some(format!("arn:aws:redshift:{REGION}:{account}:cluster:warehouse")),
            ),
            (
                "a cluster that does not exist is still the resource the request was made on",
                "Action=FailoverPrimaryCompute&ClusterIdentifier=never-created".to_string(),
                Some(format!(
                    "arn:aws:redshift:{REGION}:{account}:cluster:never-created"
                )),
            ),
            (
                "a snapshot delete naming the snapshot and its cluster",
                "Action=DeleteClusterSnapshot&SnapshotIdentifier=nightly\
                 &SnapshotClusterIdentifier=warehouse"
                    .to_string(),
                Some(format!(
                    "arn:aws:redshift:{REGION}:{account}:snapshot:warehouse/nightly"
                )),
            ),
            (
                "a snapshot create naming the cluster it is taken of",
                "Action=CreateClusterSnapshot&ClusterIdentifier=warehouse\
                 &SnapshotIdentifier=nightly"
                    .to_string(),
                Some(format!(
                    "arn:aws:redshift:{REGION}:{account}:snapshot:warehouse/nightly"
                )),
            ),
            (
                "a snapshot named without its cluster addresses no ARN this gate can spell",
                "Action=DescribeClusterSnapshots&SnapshotIdentifier=nightly".to_string(),
                None,
            ),
            (
                "a parameter group delete",
                "Action=DeleteClusterParameterGroup&ParameterGroupName=tuned".to_string(),
                Some(format!(
                    "arn:aws:redshift:{REGION}:{account}:parametergroup:tuned"
                )),
            ),
            (
                "a subnet group delete",
                "Action=DeleteClusterSubnetGroup&ClusterSubnetGroupName=private".to_string(),
                Some(format!(
                    "arn:aws:redshift:{REGION}:{account}:subnetgroup:private"
                )),
            ),
            (
                "an HSM configuration delete",
                "Action=DeleteHsmConfiguration&HsmConfigurationIdentifier=vault".to_string(),
                Some(format!(
                    "arn:aws:redshift:{REGION}:{account}:hsmconfiguration:vault"
                )),
            ),
            (
                "a tag call naming its resource by ARN",
                format!(
                    "Action=CreateTags&ResourceName=arn%3Aaws%3Aredshift%3A{REGION}%3A{account}\
                     %3Acluster%3Awarehouse"
                ),
                Some(format!("arn:aws:redshift:{REGION}:{account}:cluster:warehouse")),
            ),
            (
                "a tag call naming another service's ARN",
                "Action=CreateTags&ResourceName=arn%3Aaws%3As3%3A%3A%3Abucket".to_string(),
                None,
            ),
            (
                "an account-wide read",
                "Action=DescribeClusters&Version=2012-12-01".to_string(),
                None,
            ),
            (
                "an empty identifier is no resource named",
                "Action=DescribeClusters&ClusterIdentifier=".to_string(),
                None,
            ),
            (
                "a body that is not form-encoded at all",
                "not a form".to_string(),
                None,
            ),
        ];
        for (case, body, expected) in rows {
            let pairs = ::aws_smithy_schema_server::parse_form_urlencoded(body.as_bytes());
            let actual = addressed_in_pairs(VENDOR, REGION, &pairs);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the judged resource {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a caller whose readable identity-based policies do not allow the action is refused,
    /// one they do allow is permitted, and an explicit `Deny` refuses whatever else allows it.
    #[test]
    fn the_decision_follows_the_documents_in_force() {
        let cluster = format!(
            "arn:aws:redshift:{REGION}:{}:cluster:warehouse",
            ::engine::emulator_account_id()
        );
        let allow_all = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
            "Action":"redshift:FailoverPrimaryCompute","Resource":"*"}]}"#;
        let allow_other = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
            "Action":"redshift:DescribeClusters","Resource":"*"}]}"#;
        let deny = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny",
            "Action":"redshift:*","Resource":"*"}]}"#;
        // (case, the documents in force, whether the call is permitted)
        let rows: &[(&str, &[&str], bool)] = &[
            ("a principal holding no policy at all", &[], false),
            ("a policy about another action", &[allow_other], false),
            ("a policy allowing the action", &[allow_all], true),
            (
                "an explicit deny beside the allow",
                &[allow_all, deny],
                false,
            ),
        ];
        for (case, documents, permitted) in rows {
            let caller = principal(documents);
            let prepared = iam::prepare_documents(&caller.documents);
            let decided = decide(
                &caller,
                &prepared,
                None,
                &Requirement {
                    action: "redshift:FailoverPrimaryCompute".to_string(),
                    resource: Some(cluster.clone()),
                    published: false,
                },
            );
            assert_eq!(
                decided.is_ok(),
                *permitted,
                "case {case:?}: expected permitted={permitted}, got {decided:?}"
            );
        }
    }

    /// One question IAM is asked, as a row states it.
    fn question(action: &str, resource: Option<&str>, published: bool) -> Requirement {
        Requirement {
            action: action.to_string(),
            resource: resource.map(str::to_string),
            published,
        }
    }

    /// RULE: a credential-vending call is judged over the ARN of the database resource it
    /// vends for — the database user it names and, when it names one, the database — rather
    /// than over the cluster that holds them, and over the cluster when this gate can spell no
    /// such ARN.
    #[test]
    fn the_credential_calls_are_judged_over_the_database_resources() {
        let account = ::engine::emulator_account_id();
        let credentials = format!("{VENDOR}:GetClusterCredentials");
        let with_iam = format!("{VENDOR}:GetClusterCredentialsWithIAM");
        let arn = |resource: &str| format!("arn:aws:redshift:{REGION}:{account}:{resource}");
        // (case, the operation, the form-encoded body, the questions IAM is asked)
        let rows: Vec<(&str, &str, &str, Vec<Requirement>)> = vec![
            (
                "a credential mint for one database user",
                "GetClusterCredentials",
                "Action=GetClusterCredentials&ClusterIdentifier=warehouse&DbUser=audit_viewer",
                vec![question(
                    &credentials,
                    Some(&arn("dbuser:warehouse/audit_viewer")),
                    true,
                )],
            ),
            (
                "a mint that names a database too is judged over both",
                "GetClusterCredentials",
                "Action=GetClusterCredentials&ClusterIdentifier=warehouse&DbUser=audit_viewer\
                 &DbName=finance",
                vec![
                    question(
                        &credentials,
                        Some(&arn("dbuser:warehouse/audit_viewer")),
                        true,
                    ),
                    question(&credentials, Some(&arn("dbname:warehouse/finance")), true),
                ],
            ),
            (
                "an IAM-identity mint naming a database is judged over that database",
                "GetClusterCredentialsWithIAM",
                "Action=GetClusterCredentialsWithIAM&ClusterIdentifier=warehouse&DbName=finance",
                vec![question(
                    &with_iam,
                    Some(&arn("dbname:warehouse/finance")),
                    true,
                )],
            ),
            (
                "an IAM-identity mint naming no database is judged over no database",
                "GetClusterCredentialsWithIAM",
                "Action=GetClusterCredentialsWithIAM&ClusterIdentifier=warehouse",
                vec![question(
                    &with_iam,
                    Some(&arn("cluster:warehouse")),
                    false,
                )],
            ),
            (
                "a mint naming its cluster by custom domain spells no database ARN",
                "GetClusterCredentials",
                "Action=GetClusterCredentials&CustomDomainName=db.example.com&DbUser=audit_viewer",
                vec![question(&credentials, None, false)],
            ),
            (
                "every other operation is judged over the resource it addresses",
                "FailoverPrimaryCompute",
                "Action=FailoverPrimaryCompute&ClusterIdentifier=warehouse",
                vec![question(
                    &format!("{VENDOR}:FailoverPrimaryCompute"),
                    Some(&arn("cluster:warehouse")),
                    false,
                )],
            ),
        ];
        for (case, operation, body, expected) in rows {
            let action = iam::iam_action(VENDOR, operation);
            let actual = requirements_in_body(&action, operation, VENDOR, REGION, body.as_bytes());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the questions {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the refusal names the principal, the action, the resource the request was made on
    /// and which of IAM's rules withheld the grant — and names no resource for a request that
    /// addressed none.
    #[test]
    fn the_refusal_is_iams_own_sentence() {
        let caller = principal(&[]);
        let action = "redshift:FailoverPrimaryCompute";
        let cluster = format!(
            "arn:aws:redshift:{REGION}:{}:cluster:warehouse",
            ::engine::emulator_account_id()
        );
        let reason = iam::no_identity_policy_allows(action);
        let over_resource = caller.refused(action, Some(&cluster), &reason);
        assert_eq!(
            over_resource.message(),
            format!(
                "User: {} is not authorized to perform: {action} on resource: {cluster} {reason}",
                caller.arn
            ),
            "expected IAM's wording over the resource the request named, got {:?}",
            over_resource.message()
        );
        let over_everything = caller.refused(action, None, &reason);
        assert_eq!(
            over_everything.message(),
            format!(
                "User: {} is not authorized to perform: {action} {reason}",
                caller.arn
            ),
            "expected IAM's wording with no resource clause, got {:?}",
            over_everything.message()
        );
    }
}
