// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the decision
//! taken in front of EVERY operation this model binds, before a handler reads or writes
//! anything.
//!
//! RULE: AWS decides authorization at the IAM layer, ahead of the service, so a call is
//! served only where the identity-based policies in force on the principal its credential
//! names ALLOW `datazone:<OperationName>` on the resource the request addresses — the
//! DOMAIN a domain-scoped route is scoped to, the resource ARN a tagging call names, and
//! otherwise no resource of this service at all. Every other call is refused
//! `AccessDeniedException` at HTTP 403 — the shape this model declares on every operation
//! (`smithy_query(query="service_info")` lists `AccessDeniedException` under
//! `common_errors`) — and performs nothing: no project is created, no membership is
//! recorded, no status moves.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read through this
//!    crate's one resolution of that question ([`crate::state::caller_principal_arn`], the
//!    same one the service decides project ownership with): the session the token service
//!    minted the key for, else the IAM user that holds the long-term key, else the
//!    account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives — so a document `iam:PutRolePolicy` wrote takes effect on
//!    the next call and deleting it lifts it again;
//! 3. **the decision and the sentence** — [`::service_common::iam_authorization`], the one
//!    shared evaluation of those documents against `(action, resource)` and the one wording
//!    of the refusal, so nothing of IAM's rule or its prose is spelled here: an explicit
//!    `Deny` wins, otherwise an `Allow` about the request grants it, and with neither the
//!    request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here. They stay in this service crate because the IAM crate
//! depends on `service-common`, so the shared crate cannot read IAM's store without a
//! dependency cycle.
//!
//! ## The action and the resource
//!
//! The action is `<signing name>:<OperationName>` — this service's `arnNamespace`, which is
//! also its `sigv4Name` — read off the request's own resolved identity and the routing key
//! the protocol named, rather than restated per operation, so one statement scoped to this
//! service's actions covers every operation of it and nothing outside it.
//!
//! The resource is read off the ROUTE, because this model binds the resource a call acts on
//! into its URI: every domain-scoped operation carries the domain as the `@httpLabel`
//! `domainIdentifier` of `/v2/domains/{domainIdentifier}/…`
//! (`smithy_query(query="operation", operation="CreateProject")`), and the tagging plane
//! carries `/tags/{resourceArn}`. A DataZone permission is held ON a domain, so the ARN the
//! decision is made against is that domain's own
//! ([`crate::state::ARN_NAMESPACE`] + the Region the caller signed for), built by the same
//! ARN builder `CreateDomain` mints a domain's `arn` with — so a statement written about the
//! ARN a domain reports is about every call inside that domain. The identifier is taken as
//! the request CARRIED it rather than resolved from a stored record, so the decision does
//! not depend on whether the domain exists, which is also what keeps a refused call from
//! telling an unauthorized caller whether it does.
//!
//! A request whose route names no resource of this service — the domain collection itself
//! (`CreateDomain`, `ListDomains`) — is judged against [`ANY_RESOURCE`], the resource IAM
//! writes for a call that addresses none of its own. For those the GRANT question is the
//! weaker one `iam_authorization` states for a gate that does not know the resource ARN:
//! whether any readable `Allow` covers the action at all. Refusing them on the resource
//! element instead would deny calls AWS permits.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither the
//!   token service nor IAM holds a record for resolves to
//!   [`sts_store::ambient_identity`], which is not a principal the IAM store holds policies
//!   for — the position AWS account root credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to the account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//! * **The data portal page a domain publishes**, which is no modelled operation and so
//!   names no IAM action; the router authenticates its caller before it is served
//!   ([`super::data_portal`]).
//!
//! LOCK ORDER: the caller is resolved first (the token service's store, then IAM's), and
//! both guards are released before the operation behind the gate runs; this service's own
//! store is never read here.

use std::collections::HashMap;
use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
};

use crate::ops::types::AccessDeniedException;

/// The resource IAM writes for a request that addresses no resource of its own.
pub const ANY_RESOURCE: &str = "*";

/// The shape name a client resolves this refusal's class from, and the status the model
/// gives that shape (`AccessDeniedException`, `httpError: 403`).
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The media type this `restJson1` service renders a fault in, for the one case the
/// protocol's own serializer cannot ([`refusal_response`]).
const JSON_CONTENT_TYPE: &str = "application/json";

/// The first two path segments of every DOMAIN-SCOPED route this model binds:
/// `/v2/domains/{domainIdentifier}/…`, whose third segment is the domain the call is scoped
/// to.
const DOMAIN_PLANE: [&str; 2] = ["v2", "domains"];

/// The first path segment of the TAGGING plane, `/tags/{resourceArn}`, whose second segment
/// is the ARN the call names.
const TAGGING_PLANE: &str = "tags";

/// The resource IAM judges a request to `uri` against, in `region`: the ARN of the domain the
/// route is scoped to, the resource ARN a tagging call carries, or [`ANY_RESOURCE`] for a
/// route that names no resource of this service.
///
/// The label is read off the REQUEST LINE because this layer stands in front of the codec
/// that deserializes the input, through the shared readers of a URI's path and of one
/// percent-escaped label ([`::service_common::uri_path`],
/// [`::service_common::nth_path_segment`],
/// [`::service_common::percent_decode_path_label`]), so no second decoding of a label lives
/// here.
#[must_use]
pub fn addressed_resource(region: &str, uri: &str) -> String {
    let path = ::service_common::uri_path(uri);
    let segment = |index: usize| ::service_common::nth_path_segment(path, index);
    let named = |index: usize| {
        segment(index)
            .filter(|value| !value.is_empty())
            .map(::service_common::percent_decode_path_label)
    };
    if segment(0) == Some(DOMAIN_PLANE[0]) && segment(1) == Some(DOMAIN_PLANE[1]) {
        return match named(2) {
            Some(domain) => ::engine::emulator_arn(
                crate::state::ARN_NAMESPACE,
                region,
                &format!("domain/{domain}"),
            ),
            None => ANY_RESOURCE.to_string(),
        };
    }
    if segment(0) == Some(TAGGING_PLANE) {
        return named(1).unwrap_or_else(|| ANY_RESOURCE.to_string());
    }
    ANY_RESOURCE.to_string()
}

/// The sentence this gate refuses with, or `None` for a request IAM permits (and for every
/// caller it does not bound, see the module docs).
///
/// The decision alone — no store is reached from here, so every lookup it rests on is
/// already in `caller`.
#[must_use]
fn decided(caller: &Caller, namespace: &str, operation: &str, resource: &str) -> Option<String> {
    let action = iam::iam_action(namespace, operation);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, and DataZone publishes no resource-based policy of its own — this model binds
    // no policy operation and carries no policy document member — so the decision rests on
    // the action and the resource.
    let request = iam::Request::new(&action, resource, &caller.principals);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // Taken FIRST, so an explicit `Deny` in a document that CAN be read refuses the request
    // whatever else the principal carries — including a grant this emulator cannot read,
    // which only lifts the DEFAULT deny of a request no readable statement allows.
    if identity_said == Decision::Denied {
        return Some(not_authorized(
            &caller.arn,
            &action,
            resource,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    let granted = iam::is_allowed(identity_said, Decision::NotStated)
        || may_allow(&caller.documents, &action, resource)
        || caller.identity_is_unbounded();
    if !granted {
        return Some(not_authorized(
            &caller.arn,
            &action,
            resource,
            &iam::no_identity_policy_allows(&action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let documents = ::std::slice::from_ref(boundary);
        let boundary_said = iam::identity_decision(documents, &request);
        if boundary_said == Decision::Denied {
            return Some(not_authorized(
                &caller.arn,
                &action,
                resource,
                iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY,
            ));
        }
        let capped =
            boundary_said == Decision::Allowed || may_allow(documents, &action, resource);
        if !capped {
            return Some(not_authorized(
                &caller.arn,
                &action,
                resource,
                &iam::no_permissions_boundary_allows(&action),
            ));
        }
    }
    None
}

/// Whether `documents` could allow `action` at all, asked only for a request judged against
/// [`ANY_RESOURCE`] — one whose route names no resource of this service, and so may still be
/// about a resource a statement is scoped to (see the module docs).
///
/// A request that DOES address a domain is decided against that domain's ARN, where the
/// resource element is what AWS matches it on.
#[must_use]
fn may_allow(documents: &[String], action: &str, resource: &str) -> bool {
    resource == ANY_RESOURCE
        && iam::identity_may_allow_action(&iam::prepare_documents(documents), action)
}

/// The sentence IAM states an authorization failure with: who was refused, which action, on
/// which resource, and which of IAM's rules refused it.
///
/// The wording is the shared one ([`iam::not_authorized_by_identity_policy`]), and every
/// value in it comes from the request and from the stored policies — the principal from the
/// credential the request presented, the action from the operation it named, the resource
/// from the route it addressed. A request that addresses no resource of this service states
/// no resource clause: there is nothing to name in it.
#[must_use]
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    if resource == ANY_RESOURCE {
        return format!(
            "{} {reason}",
            iam::not_authorized_to_perform_action(principal, action)
        );
    }
    iam::not_authorized_by_identity_policy(principal, action, resource, reason)
}

/// The wire answer to a request this gate refused, serialized through the SAME protocol a
/// handler-returned error of the shape goes through, so a refusal taken in this layer and one
/// taken in a handler are indistinguishable to a client.
#[must_use]
fn refusal_response(protocol: &dyn ServerHttpProtocol, message: &str) -> RtResponse {
    protocol
        .serialize_error(
            &AccessDeniedException {
                message: message.to_string(),
            },
            &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_CODE,
            ACCESS_DENIED_STATUS,
        )
        .unwrap_or_else(|_| hand_built(message))
}

/// The one case the serializer can fail — a value it cannot render — answered as the refusal
/// it is, carrying the three things a client branches on: the status, the shape in
/// `x-amzn-errortype` and the prose member this service's model declares. The body carries
/// the shape's own members and no discriminator, which is what every failure of this service
/// carries ([`super::rest_json_error_body`]).
#[must_use]
fn hand_built(message: &str) -> RtResponse {
    let body = ::serde_json::json!({ "message": message });
    let mut response = RtResponse::new(
        StatusCode::try_from(ACCESS_DENIED_STATUS).expect("the status is a constant of this module"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", ACCESS_DENIED_CODE);
    response
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN the token service reports, and the
    /// ARN of the IAM role behind an assumed-role session.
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

/// The principal this request speaks for, with the identity-based policies in force on it.
///
/// WHICH principal is this crate's one resolution of that question
/// ([`crate::state::caller_principal_arn`]), so the identity a refusal blames is the one the
/// caller reads back for the credentials it signed with and the one this service decides
/// project ownership for. Call it with NO store guard of this service held: it takes the
/// locks of the stores that own the answer.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let arn = crate::state::caller_principal_arn(engine, ctx);
    let mut caller = Caller {
        account_credential: arn == sts_store::ambient_identity().arn,
        principals: vec![arn.clone()],
        arn,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    if ::service_common::iam_role::assumed_role_session_role_name(&caller.arn).is_some() {
        // An assumed-role session's permissions are the ROLE's ("the temporary security
        // credentials … have the permissions of the role", `AssumeRole`), and the role is
        // addressed by the ARN the account holds it under — which carries its PATH, where the
        // session ARN does not. Read through this crate's ONE resolution of that
        // ([`crate::state::session_role_arn`], which the attribution path takes too).
        if let Some(role_arn) = crate::state::session_role_arn(&store, &caller.arn) {
            caller.principals.push(role_arn.clone());
            caller.read_policies_of(&store, &role_arn);
        }
    } else if !caller.account_credential
        && ::service_common::iam_role::user_name(&caller.arn).is_some()
    {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

/// Every modelled operation of this service, served behind the decision AWS takes in front of
/// a handler.
///
/// Generic over the ENGINE alone — the shared one the generated entry threads into every
/// operation, which is what the IAM and token-service stores are read through. WHICH
/// operation a request names is the routing key the model's own protocol resolves for it, so
/// ONE compiled body stands in front of every operation this model binds and the request is
/// then served by the instance the generated table already holds: no operation is constructed
/// a second time and no handler can forget the decision.
pub struct Gated<Eng> {
    engine: Arc<Eng>,
    /// The operations this service serves through a front of its OWN, keyed by the routing
    /// key the generated table holds them under: the gate stands in front of those fronts,
    /// because IAM decides a request before anything about its input is examined.
    fronted: HashMap<&'static str, Box<dyn ErasedOperation>>,
}

impl<Eng: Send + Sync + 'static> Gated<Eng> {
    /// Put every operation behind the decision, with `fronted` holding the ones this service
    /// serves through a front of its own (see [`super::ranged_body_members`]).
    pub fn new(engine: Arc<Eng>, fronted: HashMap<&'static str, Box<dyn ErasedOperation>>) -> Self {
        Self { engine, fronted }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Gated<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The operation named and the decision taken before anything is awaited:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across an await
            // would make this future non-`Send`.
            let named = {
                let definition = svc.definition();
                let Ok(operation) = definition.wire_protocol(req).protocol().routing_key(req) else {
                    // Unreachable in practice: this wrapper is reached only for a request the
                    // entry's own protocol resolved a key for. Answer the framework's own
                    // no-such-operation response rather than inventing one.
                    return definition.routing_error_response(req);
                };
                let caller = caller(&*self.engine, ctx);
                let resource = addressed_resource(&crate::state::caller_region(ctx), req.uri());
                match decided(
                    &caller,
                    definition.identity().signing_name(),
                    operation,
                    &resource,
                ) {
                    Some(message) => {
                        // Rendered through the protocol this service answers in — its own
                        // `override_protocol`, which is what gives a failure of this service
                        // its body ([`super::rest_json_error_body`]).
                        let protocol = svc
                            .override_protocol()
                            .unwrap_or_else(|| definition.wire_protocol(req).protocol());
                        return refusal_response(protocol, &message);
                    }
                    None => operation,
                }
            };
            // Nothing this gate refuses: the request is served by the front this service
            // holds for it, or by the operation the generated table already holds — reached
            // through that table rather than through `override_operation`, which would route
            // straight back here.
            if let Some(front) = self.fronted.get(named) {
                return front.run(svc, req, ctx).await;
            }
            match svc.definition().routing_table().get(named) {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed as the MODEL says
        // for the operation it names, so authentication is decided by that operation.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region every row below is signed for.
    const REGION: &str = "us-west-2";

    /// RULE: the action this gate asks about is `<signing name>:<OperationName>`, so a policy
    /// scoped to this service's actions covers every operation of it and nothing outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_namespace() {
        let document =
            r#"{"Statement":[{"Effect":"Allow","Action":"datazone:*","Resource":"*"}]}"#.to_string();
        let documents = [document];
        for operation in [
            "CreateProject",
            "GetProject",
            "ListProjects",
            "CreateDomain",
            "DeleteProjectMembership",
        ] {
            let action = iam::iam_action(crate::state::ARN_NAMESPACE, operation);
            let reached = iam::identity_decision(
                &documents,
                &iam::Request::new(&action, ANY_RESOURCE, &[]),
            );
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected datazone:* to allow {action}, got {reached:?}"
            );
        }
        let outside = iam::identity_decision(
            &documents,
            &iam::Request::new("s3:GetObject", ANY_RESOURCE, &[]),
        );
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected datazone:* to grant nothing outside this \
             service, got {outside:?}"
        );
    }

    /// RULE: the resource a request is judged against is read off the ROUTE — the domain a
    /// domain-scoped route is scoped to, the ARN a tagging call names, and nothing for a route
    /// that addresses no resource of this service.
    ///
    /// The rows differ along what the rule generalises over: which plane the route belongs to,
    /// how deep the path runs, which method-independent label carries the resource, whether
    /// the label is percent-escaped, and whether the request arrived in absolute form (the
    /// form an AWS SDK sends).
    #[test]
    fn the_resource_is_the_one_the_route_addresses() {
        let domain = |id: &str| {
            ::engine::emulator_arn(
                crate::state::ARN_NAMESPACE,
                REGION,
                &format!("domain/{id}"),
            )
        };
        let tagged = ::engine::emulator_arn(
            crate::state::ARN_NAMESPACE,
            REGION,
            "domain/dzd_tagged/project/4jr2ay",
        );
        let rows: Vec<(&str, String, String)> = vec![
            (
                "the project create of the reported call",
                "/v2/domains/dzd_abc123/projects".to_string(),
                domain("dzd_abc123"),
            ),
            (
                "a read deeper inside the same domain",
                "/v2/domains/dzd_abc123/projects/4jr2ay/memberships?maxResults=25".to_string(),
                domain("dzd_abc123"),
            ),
            (
                "the domain's own read",
                "/v2/domains/dzd-other_1".to_string(),
                domain("dzd-other_1"),
            ),
            (
                "an absolute-form request target, the form an AWS SDK sends",
                "https://datazone.us-west-2.amazonaws.com/v2/domains/dzd_abc123/data-sources"
                    .to_string(),
                domain("dzd_abc123"),
            ),
            (
                "the domain collection, which names no domain",
                "/v2/domains".to_string(),
                ANY_RESOURCE.to_string(),
            ),
            (
                "the domain listing with a query string",
                "/v2/domains?maxResults=25".to_string(),
                ANY_RESOURCE.to_string(),
            ),
            (
                // A non-greedy `@httpLabel` carries no `/`, so a client sends the ARN
                // percent-escaped — which is how this model's own tagging routes are
                // addressed.
                "the tagging plane, whose label IS the resource",
                format!("/tags/{}", tagged.replace(':', "%3A").replace('/', "%2F")),
                tagged.clone(),
            ),
            (
                "a tagging label escaped only where it must be",
                format!("/tags/{}", tagged.replace('/', "%2F")),
                tagged.clone(),
            ),
            (
                "the tagging collection with no label",
                "/tags".to_string(),
                ANY_RESOURCE.to_string(),
            ),
            (
                "a path no route of this model binds",
                "/v3/domains/dzd_abc123".to_string(),
                ANY_RESOURCE.to_string(),
            ),
        ];
        for (case, uri, expected) in rows {
            let judged = addressed_resource(REGION, &uri);
            assert_eq!(
                judged, expected,
                "case {case:?} ({uri}): expected the decision to be made against {expected:?}, \
                 got {judged:?}"
            );
        }
    }

    /// RULE: the decision is IAM's — an explicit `Deny` wins, an `Allow` about the request
    /// grants it, and with neither the request falls to the default deny — and the refusal
    /// names the principal, the action, the resource and which of IAM's rules refused.
    ///
    /// The rows differ along what the rule generalises over: the effect stated, whether the
    /// statement's action and resource elements are about the request, whether the grant
    /// arrives through a wildcard, and how many statements the document carries.
    #[test]
    fn an_explicit_deny_refuses_and_only_an_allow_about_the_request_grants() {
        let principal = ::service_common::iam_role::assumed_role_session_arn(
            &::engine::emulator_arn("iam", "", "role/project-author"),
            "a-session",
        );
        let domain = ::engine::emulator_arn(
            crate::state::ARN_NAMESPACE,
            REGION,
            "domain/dzd_abc123",
        );
        let statement = |effect: &str, action: &str, resource: &str| {
            format!(r#"{{"Effect":"{effect}","Action":"{action}","Resource":"{resource}"}}"#)
        };
        let document = |statements: &[String]| {
            format!(
                r#"{{"Version":"2012-10-17","Statement":[{}]}}"#,
                statements.join(",")
            )
        };
        let allow = statement("Allow", "datazone:CreateProject", &domain);
        // (case, the documents in force, the reason clause the refusal carries, or None when
        // the call is served)
        let rows: Vec<(&str, Vec<String>, Option<String>)> = vec![
            (
                "a grant naming the action and the domain",
                vec![document(::std::slice::from_ref(&allow))],
                None,
            ),
            (
                "a grant reaching the action through a wildcard",
                vec![document(&[statement("Allow", "datazone:*", ANY_RESOURCE)])],
                None,
            ),
            (
                "a deny beside that grant, whichever order it is written in",
                vec![document(&[
                    allow.clone(),
                    statement("Deny", "datazone:CreateProject", ANY_RESOURCE),
                ])],
                Some(iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string()),
            ),
            (
                "a deny in a second document in force",
                vec![
                    document(::std::slice::from_ref(&allow)),
                    document(&[statement("Deny", "datazone:*", &domain)]),
                ],
                Some(iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string()),
            ),
            (
                "a grant about another action of this service",
                vec![document(&[statement("Allow", "datazone:CreateDomain", ANY_RESOURCE)])],
                Some(iam::no_identity_policy_allows(
                    "datazone:CreateProject",
                )),
            ),
            (
                "a grant about another domain",
                vec![document(&[statement(
                    "Allow",
                    "datazone:CreateProject",
                    &::engine::emulator_arn(
                        crate::state::ARN_NAMESPACE,
                        REGION,
                        "domain/dzd_elsewhere",
                    ),
                )])],
                Some(iam::no_identity_policy_allows("datazone:CreateProject")),
            ),
            (
                "no document in force at all",
                Vec::new(),
                Some(iam::no_identity_policy_allows("datazone:CreateProject")),
            ),
        ];
        for (case, documents, reason) in rows {
            let caller = Caller {
                arn: principal.clone(),
                principals: vec![principal.clone()],
                documents,
                ..Caller::default()
            };
            let refusal = decided(
                &caller,
                crate::state::ARN_NAMESPACE,
                "CreateProject",
                &domain,
            );
            let expected = reason.map(|reason| {
                iam::not_authorized_by_identity_policy(
                    &principal,
                    "datazone:CreateProject",
                    &domain,
                    &reason,
                )
            });
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// RULE: the account's own published credential holds no IAM policies, so this gate does
    /// not bound it; neither does a principal carrying a grant this emulator cannot read.
    #[test]
    fn the_callers_this_gate_does_not_bound_are_served() {
        let domain = ::engine::emulator_arn(
            crate::state::ARN_NAMESPACE,
            REGION,
            "domain/dzd_abc123",
        );
        let unbounded: [(&str, Caller); 2] = [
            (
                "the account's own published credential",
                Caller {
                    arn: sts_store::ambient_identity().arn,
                    account_credential: true,
                    ..Caller::default()
                },
            ),
            (
                "a principal holding a policy this emulator cannot read",
                Caller {
                    arn: ::engine::emulator_arn("iam", "", "user/analyst"),
                    unreadable_attachment: true,
                    ..Caller::default()
                },
            ),
        ];
        for (case, caller) in unbounded {
            let refusal = decided(
                &caller,
                crate::state::ARN_NAMESPACE,
                "CreateProject",
                &domain,
            );
            assert_eq!(
                refusal, None,
                "case {case:?}: expected the call to be served, got {refusal:?}"
            );
            // An explicit deny in a document that CAN be read still refuses such a caller.
            let denied = Caller {
                documents: vec![
                    r#"{"Statement":[{"Effect":"Deny","Action":"datazone:*","Resource":"*"}]}"#
                        .to_string(),
                ],
                ..caller
            };
            let refusal = decided(
                &denied,
                crate::state::ARN_NAMESPACE,
                "CreateProject",
                &domain,
            );
            assert!(
                refusal.is_some_and(|message| message.contains(iam::IDENTITY_POLICY_EXPLICIT_DENY)),
                "case {case:?}: an explicit deny must still refuse"
            );
        }
    }
}
