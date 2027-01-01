// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller of a route whose `AuthorizationType` is `AWS_IAM` INVOKE it.
//!
//! `Route$AuthorizationType` gives `AWS_IAM` "for using AWS IAM permissions", and AWS takes
//! TWO decisions for such a request: it AUTHENTICATES the SigV4 credential — the emulator's
//! own check, never a service's ([`super::sigv4_authentication`]) — and then AUTHORIZES
//! `execute-api:Invoke` on the ROUTE the request addressed, for the principal that credential
//! speaks for. Authorization is per route: the resource a statement names is that route's own
//! `execute-api` ARN, so a caller whose policies allow the invoke of ONE route reaches that
//! route and no other of the same api.
//!
//! Without the second decision an authenticated but unprivileged caller is served, which is
//! the one answer AWS never gives — a least-privilege policy would then isolate nothing, and
//! the side effects of the routes it does not name (a message enqueued, a function run) would
//! happen anyway.
//!
//! The three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, and the identity-based
//!    documents and permissions boundary in force on it: this crate's one reading of that
//!    question ([`crate::service::authorization::caller`], asked of the stores themselves
//!    through [`crate::service::authorization::caller_in`] by a surface that holds no engine
//!    handle);
//! 2. **which resource** — the route's own `execute-api` ARN
//!    ([`super::request_authorizer::execute_api_route_arn`] for an HTTP route, naming the
//!    method and the path within the stage, and
//!    [`super::request_authorizer::websocket_route_arn`] for a WebSocket route, naming its
//!    `RouteKey`), which is the SAME ARN a Lambda authorizer's own policy document is
//!    evaluated against — so the gateway and an authorizer function decide about one
//!    resource;
//! 3. **the decision and its order** — [`crate::service::authorization::withheld`], the one
//!    evaluation order this crate takes over a caller's documents, which the control-plane
//!    gate beside it takes too.
//!
//! What the gate ANSWERS is the sentence IAM words the failure in — the principal that
//! signed, `execute-api:Invoke`, the resource it asked for and which of IAM's rules withheld
//! the grant — with the resource named as an `execute-api` endpoint reports it: the route ARN
//! with its account masked ([`reported_resource`]), while the ARN the DECISION rests on
//! carries the account itself, because that is the ARN a policy statement names the resource
//! by.
//!
//! WHO reads that sentence is each plane's own. A WEBSOCKET opening handshake refused by this
//! decision carries it as the body of its `403`
//! ([`crate::service::websocket::connect_authorization`]), which is what lets a client — or an
//! operator debugging a grant — tell WHICH principal was refused WHICH route, so the common
//! "granted one route but not the connection request's" misconfiguration is told apart from
//! every other `403`; an HTTP api's invoke is answered that plane's own one-word refusal
//! ([`super::super::data_plane::forbidden`]) with the sentence written to this emulator's log
//! instead. Either way the classes that are about the caller's CREDENTIAL rather than about
//! its permissions carry no sentence of IAM's, because no decision of IAM's was taken for
//! them.
//!
//! That is where this gate and the control-plane one differ in SHAPE: a control-plane call is
//! answered the modelled `AccessDeniedException` carrying the sentence, while this endpoint
//! carries it in the `{"message": …}` body its own taxonomy answers with.
//!
//! The callers this gate does not bound are the ones that module names: the account's own
//! published credential, which holds no IAM policies and is what every in-process caller of
//! this emulator signs with, a principal holding an attachment this emulator cannot read, and
//! an engine carrying no STS or IAM store.

/// The IAM action an invoke of an api's route asks for: AWS publishes the `execute-api`
/// endpoint's invoke permission as `execute-api:Invoke`.
///
/// The same constant a Lambda authorizer's returned policy document is evaluated against
/// ([`super::request_authorizer::INVOKE_ACTION`]), so the action the gateway decides and the
/// action an authorizer's statements name are one value.
const INVOKE_ACTION: &str = super::request_authorizer::INVOKE_ACTION;

/// The sentence IAM refuses an invoke of `route_arn` with, or `None` when the policies in
/// force on the caller of `req` allow it.
///
/// `ctx` is the context the request is being served under, which is where the credential
/// store the access key id is resolved in comes from; `engine` is the shared engine holding
/// the STS and IAM records. What the surface asking DOES with the sentence — answer it, or log
/// it and refuse in its own words — is that plane's own (see the module docs).
pub(crate) fn withheld<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    req: &::aws_smithy_runtime_api::http::Request,
    route_arn: &str,
) -> Option<String> {
    let stores = crate::service::authorization::PrincipalStores::of(engine);
    let access_key_id = presented_access_key_id(req);
    withheld_in(&stores, ctx.credential_store(), &access_key_id, route_arn)
}

/// [`withheld`] asked of the two stores themselves and the credential store, for a surface
/// that holds no engine handle and no request context of its own — the socket a WEBSOCKET
/// api's data plane is served on, which was opened with both.
///
/// The question, the resource and the order are [`withheld`]'s; only how the records are
/// reached differs ([`crate::service::authorization::caller_in`]), so one credential decides
/// the same thing whichever surface the request arrived on.
pub(crate) fn withheld_in(
    stores: &crate::service::authorization::PrincipalStores,
    credential_store: &::emulator_server::CredentialStore,
    access_key_id: &str,
    route_arn: &str,
) -> Option<String> {
    let caller = crate::service::authorization::caller_in(stores, access_key_id, credential_store);
    crate::service::authorization::withheld_reporting(
        &caller,
        INVOKE_ACTION,
        route_arn,
        &reported_resource(route_arn),
    )
}

/// The resource this gate's sentence NAMES: the route ARN the decision was taken about with
/// its ACCOUNT masked down to the last four digits.
///
/// WHY only the reported one: an `execute-api` endpoint does not publish the whole account id
/// in a sentence it hands a caller it just refused, while the ARN the decision rests on
/// ([`super::request_authorizer::websocket_route_arn`] and its HTTP sibling) carries the
/// account itself, because that is the ARN a policy statement names the resource by. The
/// masking is the shared [`::service_common::iam_authorization::with_masked_account`], so
/// every endpoint of this tree that reports a resource this way words it the same.
fn reported_resource(route_arn: &str) -> String {
    ::service_common::iam_authorization::with_masked_account(route_arn)
}

/// The access key id `req` PRESENTS, read through this plane's one reading of that question
/// ([`super::sigv4_authentication::presented_access_key_id`]), which covers both places a
/// credential travels: the `Authorization` field an SDK signs with and the `X-Amz-Credential`
/// of a presigned URL.
///
/// A request this plane cannot re-present as request parts, and one presenting no credential
/// at all, present the empty key id — which names nobody and resolves to the account's own
/// published credential, exactly as an unheld key id does.
fn presented_access_key_id(req: &::aws_smithy_runtime_api::http::Request) -> String {
    super::sigv4_authentication::parts_of(req)
        .as_ref()
        .and_then(super::sigv4_authentication::presented_access_key_id)
        .unwrap_or_default()
}
