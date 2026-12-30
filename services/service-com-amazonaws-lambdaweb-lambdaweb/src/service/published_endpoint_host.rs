// SPDX-License-Identifier: CC0-1.0

//! The requests this service claims for a PUBLISHED WEB FUNCTION ENDPOINT HOST: a request
//! addressed to the name an endpoint publishes as its `domainName`, arriving at the one
//! endpoint this emulator serves its whole surface at.
//!
//! RULE: `domainName` is "the domain name assigned to the endpoint" and that name is the whole
//! DATA PLANE of a web function endpoint — a client reads it off the endpoint and sends its
//! HTTP request there. The name carries no port (`DomainName` admits none, and the core
//! cannot bind the port a scheme is served on), so a client that resolves it reaches the
//! interface this emulator binds on and dials a port of this emulator: either the endpoint's
//! OWN listener (`crate::state::endpoint_plane`, which admits the published name as the host
//! a request is addressed by) or this emulator's own endpoint, which is the port every client
//! of this emulator already has. This module is the second of those: a request whose host is
//! a name this store publishes an endpoint under is THAT endpoint's, so the front door serves
//! it instead of answering `404 UnknownService` for a name this service itself told the
//! caller to use.
//!
//! Such a request names no modelled operation — its path is the application's own and its
//! host's first label names no service, so the front door can resolve no routing key from it
//! — which is why it is claimed in `Service::can_handle` and served through
//! `Service::override_operation`, the way an emulated data plane is mounted. The claim is
//! narrowed to an endpoint this store HOLDS, read from the one shared store the control-plane
//! operations write, so one request keeps one claimant.
//!
//! What it ANSWERS is the endpoint's own decision and nothing of this module's:
//! [`crate::state::endpoint_plane::serve_presenting`] — the same decision, over the same store,
//! that the endpoint's own listener serves — so the endpoint's `authType`, the revision one
//! request routes to, the run of that revision's code and every answer and log record of it
//! are the same whichever address the request arrived at.
//!
//! THE CALLER IS AUTHENTICATED HERE, not admitted by routing. The host match above is a
//! routing predicate only; what a request to a published endpoint must PRESENT is the stored
//! endpoint's `authType`, and both halves of that decision are taken on this path before the
//! request is served: whether the request presents a credential this service's endpoints admit
//! is read from the request itself
//! ([`crate::state::endpoint_plane::presented_credential`] — a verified SigV4 signature where
//! this process verifies signatures, and a complete SigV4 presentation for this service where
//! it verifies none), and which of the two authorization types the addressed endpoint carries
//! is read from its stored record by the decision it is handed to. An `IamAuth` endpoint
//! ("requests ... must be signed with Signature Version 4") answers a request presenting none
//! with its own `403 Forbidden` page; only an `ApplicationManaged` endpoint ("your application
//! handles authorization") is served anonymously, which is how AWS serves one. That is why this
//! operation declares no auth scheme of its own: a framework-level signature requirement would
//! refuse the anonymous endpoint AWS serves and could not express the per-endpoint rule.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{http, BoxFuture, ErasedOperation, OperationContext, Service};

use crate::state::{endpoint_plane, service_state, FunctionKey};

/// The status an answer this plane could not frame for the wire is reported with: the request
/// reached an endpoint of this emulator, and what it came to could not be rendered.
const UNRENDERABLE_ANSWER_STATUS: u16 = 500;

/// Which endpoint a request addresses: the web function's own key and the endpoint's name
/// within it, which is the identity [`endpoint_plane::serve_request`] answers from.
type Addressed = (FunctionKey, String);

/// The endpoint the host `host` publishes, or `None` when this store publishes no endpoint
/// under it — the ONE resolution both the claim and the answer take
/// (`crate::state::ComAmazonawsLambdawebLambdawebState::endpoint_published_under`).
fn addressed_endpoint<Eng: Send + Sync + 'static>(engine: &Eng, host: &str) -> Option<Addressed> {
    let state = service_state(engine)?;
    let addressed = state.lock().endpoint_published_under(host);
    addressed
}

/// Whether this plane serves the request these `parts` came from — read by
/// `Service::can_handle`, so a request addressed to the name an endpoint of this service
/// published reaches this service instead of the front door's `UnknownService`.
pub fn claims_parts<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &http::request::Parts,
) -> bool {
    let host = ::service_common::data_plane_addressing::addressed_authority_of(
        parts.uri.authority().map(http::uri::Authority::as_str),
        parts
            .headers
            .get("host")
            .and_then(|host| host.to_str().ok()),
    );
    host.is_some_and(|host| addressed_endpoint(engine, host).is_some())
}

/// [`claims_parts`] for the runtime-API request the serving seam is handed, resolved by the
/// same rule and reading the host the same way, so the claim and the answer cannot resolve
/// two different endpoints.
fn addressed_by_request<Eng: Send + Sync + 'static>(
    engine: &Eng,
    req: &RtRequest,
) -> Option<Addressed> {
    let host = ::service_common::data_plane_addressing::addressed_authority(
        req.uri(),
        req.headers().get("host"),
    )?;
    addressed_endpoint(engine, host)
}

/// A published endpoint's data plane as the ROUTER serves it: the operation
/// `Service::override_operation` hands back for a request addressed to the name an endpoint of
/// this service published.
///
/// It declares NO auth scheme, because what a request to a published endpoint has to present
/// is the ENDPOINT's own `authType` — a per-endpoint rule the framework's own requirement
/// cannot express, and one that admits the anonymous request AWS itself serves an
/// `ApplicationManaged` endpoint. The decision is taken on this path all the same, before the
/// request is served: see the module documentation.
pub struct PublishedEndpointHost<Eng> {
    /// The ONE shared engine this service's operations read and write, so a request served
    /// here sees exactly the endpoint the control plane persisted.
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> PublishedEndpointHost<Eng> {
    /// Mount the plane over the shared engine.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }

    /// Whether this plane serves `req`, by the one rule the claim uses.
    pub fn claims(&self, req: &RtRequest) -> bool {
        addressed_by_request(&*self.engine, req).is_some()
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for PublishedEndpointHost<Eng> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move { self.serve(req).await })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // A client that sends its request to the name an endpoint published presents whatever
        // that endpoint's own `authType` requires of it, which the endpoint itself decides.
        Some(&[])
    }
}

impl<Eng: Send + Sync + 'static> PublishedEndpointHost<Eng> {
    /// Answer one request addressed to a published endpoint host.
    async fn serve(&self, req: &RtRequest) -> RtResponse {
        let Some(state) = service_state(&*self.engine) else {
            return unrenderable();
        };
        let Some((function, endpoint_name)) = addressed_by_request(&*self.engine, req) else {
            // The claim and this resolution read the same store, so the only way here is an
            // endpoint deleted between the two: nothing is published at that name any more,
            // which is what the endpoint's own listener answers such a request as well.
            return unrenderable();
        };
        let Some(request) = buffered(req) else {
            return unrenderable();
        };
        // The AUTHENTICATION decision this request is served under, taken HERE rather than
        // inherited from the address it arrived at: whether the request presents a credential
        // this service's endpoints admit is read from the request itself, and WHICH of the two
        // authorization types the addressed endpoint carries is read from its stored record by
        // the decision below — an `IamAuth` endpoint answers a request presenting none with its
        // own `403 Forbidden` page, and only an `ApplicationManaged` endpoint is served
        // anonymously.
        let presented = endpoint_plane::presented_credential(&request);
        let answered = endpoint_plane::serve_presenting(
            &state,
            &function,
            &endpoint_name,
            &request,
            presented,
        )
        .await;
        rendered(answered)
    }
}

/// The request as the endpoint's own decision reads it: the method, the target, the headers
/// and the body the router buffered, unchanged.
///
/// `None` for a request the `http` crate will not build — a method or a target it rejects,
/// which is a request no server would have accepted either — and for a body this process does
/// not hold in memory, which is a body the endpoint cannot be handed: an empty one substituted
/// for it would be served as the request the revision's code saw, beside the length the caller
/// stated.
fn buffered(req: &RtRequest) -> Option<http::Request<Vec<u8>>> {
    let mut builder = http::Request::builder()
        .method(req.method())
        .uri(req.uri());
    for (name, value) in req.headers().iter() {
        builder = builder.header(name, value);
    }
    builder.body(req.body().bytes()?.to_vec()).ok()
}

/// One answer of the endpoint's own, rendered for the wire: its status, its headers and its
/// body, unchanged.
fn rendered(answered: http::Response<Vec<u8>>) -> RtResponse {
    let (parts, body) = answered.into_parts();
    let Ok(status) = StatusCode::try_from(parts.status.as_u16()) else {
        return unrenderable();
    };
    let mut response = RtResponse::new(status, SdkBody::from(body));
    for (name, value) in parts.headers.iter() {
        let Ok(value) = value.to_str() else {
            continue;
        };
        if let Err(refused) = response
            .headers_mut()
            .try_append(name.as_str().to_string(), value.to_string())
        {
            // A header the revision's own code answered is a value this emulator did not
            // choose, so one the wire cannot carry is left off the response rather than
            // failing it. APPENDED, not inserted: a name the answer carries more than once is
            // sent more than once, which is how several cookies travel.
            ::tracing::warn!(
                header = %name,
                error = %refused,
                "the header the endpoint answered cannot be sent on the wire and is left off \
                 the response"
            );
        }
    }
    response
}

/// What this plane answers when the endpoint's own answer cannot be rendered for the wire at
/// all: one status, with no body and nothing of the request in it.
fn unrenderable() -> RtResponse {
    RtResponse::new(
        StatusCode::try_from(UNRENDERABLE_ANSWER_STATUS).expect("500 is a status"),
        SdkBody::empty(),
    )
}
