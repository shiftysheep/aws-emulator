// SPDX-License-Identifier: CC0-1.0

//! The ROUTE that answers at a domain's data portal address.
//!
//! A domain reports `portalUrl` for a caller to FOLLOW, and this emulator publishes the address
//! it ANSWERS that portal on ([`crate::state::data_portal_url`]). This module is the
//! other half of that address: the
//! claim that says a fetch of it is this service's to answer, and the answer itself — the
//! portal page of the stored domain the address names ([`crate::state::data_portal_page`]),
//! and a not-found page for an address naming a domain this emulator does not hold.
//!
//! TWO addresses reach one page, as the portal module lays them out: the plane PATH on this
//! emulator's own endpoint ([`crate::state::data_portal_route`]), which is what a response
//! publishes and how a client configured with nothing but that endpoint reaches a portal, and
//! the HOST a portal is known by ([`crate::state::data_portal_host_route`]), for a client whose
//! own resolver, hosts file or proxy sends that name here.
//!
//! The fetch names no modelled operation — a portal URL is opened by whatever client holds
//! it, by its address alone — so the claim is on the ADDRESSES this service itself minted and
//! the answer is a web page rather than a modelled API envelope. It is still a request to this
//! emulator like any other, and the page it renders is one tenant's stored domain, so it is
//! served through [`DataPortalRoute`], an operation the service names from
//! [`smithy_server_runtime::Service::override_operation`]: the router resolves the operation
//! first and authenticates the request against the schemes that operation declares before
//! running it, so a fetch of a portal address is verified exactly as a call to a modelled
//! operation is. [`DataPortalRoute::auth_schemes`] names this service's own SigV4 scheme,
//! because the routing key of such a request names no modelled operation to take the schemes
//! from.

use std::sync::Arc;

use smithy_server_runtime::http;

/// The auth scheme a fetch of a portal address is verified under: the one this service's
/// model declares (`smithy_query(query="service_info")` reports `authSchemes: [sigv4]`),
/// restated here because a request addressing this route names no modelled operation for the
/// router to read the schemes off.
const SIGV4: &str = "aws.auth#sigv4";

/// Whether `parts` addresses a data portal this service publishes, for a request that resolved
/// no routing key of its own: a `GET` (or the `HEAD` that asks only what is there) of one of
/// the two addresses the portal module lays out — the root of a published portal HOST, or
/// exactly the plane path [`crate::state::data_portal_path`] mints.
pub fn claimed(parts: &http::request::Parts) -> bool {
    (parts.method == http::Method::GET || parts.method == http::Method::HEAD)
        && addressed_portal(
            &parts.uri.to_string(),
            ::service_common::data_plane_addressing::addressed_authority_of(
                parts.uri.authority().map(::http::uri::Authority::as_str),
                parts
                    .headers
                    .get(::http::header::HOST)
                    .and_then(|host| host.to_str().ok()),
            ),
        )
}

/// [`claimed`] read off the runtime-API request the router resolves an operation from: the
/// same two facts about the same request, so the request this service CLAIMS is exactly the
/// one it names [`DataPortalRoute`] for.
pub fn addressed(req: &aws_smithy_runtime_api::http::Request) -> bool {
    matches!(req.method(), "GET" | "HEAD") && addressed_portal(req.uri(), stated_authority(req))
}

/// The authority a runtime-API request addressed, read the way the shared addressing module
/// reads one: the authority of an absolute-form request target, else the `Host` header.
fn stated_authority(req: &aws_smithy_runtime_api::http::Request) -> Option<&str> {
    ::service_common::data_plane_addressing::addressed_authority(req.uri(), req.headers().get("host"))
}

/// The domain whose portal the request target `uri` and the authority it addressed name, and
/// `None` for every other address: the ROOT of a published portal host, else the plane path
/// this service mints on its own endpoint.
///
/// The host is read first, because a portal host serves nothing but its own root: a request
/// deeper than that on such a host is no portal address at all.
fn addressed_domain<'r>(uri: &'r str, authority: Option<&'r str>) -> Option<&'r str> {
    if let Some(domain_id) = authority.and_then(crate::state::data_portal_host_route) {
        return crate::state::addresses_the_root(uri).then_some(domain_id);
    }
    crate::state::data_portal_route(uri)
}

/// Whether [`addressed_domain`] names a domain at all, which is what both claims above ask.
fn addressed_portal(uri: &str, authority: Option<&str>) -> bool {
    addressed_domain(uri, authority).is_some()
}

/// The data portal plane, as one operation the router can AUTHENTICATE and run.
///
/// Holds the SAME shared engine the generated entry threads into every operation, so the page
/// it renders is read from the one store the modelled operations serve.
pub struct DataPortalRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng> DataPortalRoute<Eng> {
    /// Construct from the shared engine, like every operation in this crate.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> smithy_server_runtime::ErasedOperation for DataPortalRoute<Eng> {
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // A request to a portal address names no modelled operation, so the router has none
        // to read the schemes from and falls back to these: this service's own, as the model
        // declares them for every operation of it. Naming them is what makes the router
        // verify the caller's credential before this route reads any stored domain.
        Some(&[SIGV4])
    }

    fn run<'r>(
        &'r self,
        svc: &'r dyn smithy_server_runtime::Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        _ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> smithy_server_runtime::BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            // Unreachable for any other request: the service names this operation only for an
            // address [`addressed`] admits, and every other request keeps the answer the
            // generated routing resolves for it.
            answer(&*self.engine, req).unwrap_or_else(|| svc.definition().routing_error_response(req))
        })
    }
}

/// The portal page a fetch of `req` renders, or `None` when `req` addresses no data portal of
/// this service — which leaves the request to the answer it would otherwise get.
///
/// A pure READ of the store, apart from the clock-owed domain transitions every reader of this
/// store materialises ([`crate::state::ComAmazonawsDatazoneDatazoneState::settle_clock`]), so
/// opening a portal changes nothing a later caller sees: the page states the status the domain
/// already reports.
pub fn answer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    req: &aws_smithy_runtime_api::http::Request,
) -> Option<aws_smithy_runtime_api::http::Response> {
    let body_wanted = match req.method() {
        "GET" => true,
        "HEAD" => false,
        _ => return None,
    };
    let domain_id = addressed_domain(req.uri(), stated_authority(req))?;
    let state = crate::state::service_state(engine)?;
    let page = {
        let mut store = state.lock();
        store.settle_clock(crate::state::now_ms());
        store
            .domains
            .get(domain_id)
            .map(crate::state::data_portal_page)
    };
    // The portal of a domain this emulator holds, and a page saying there is none for every
    // other address of this shape: nothing is invented for a domain that was never created or
    // whose deletion has completed.
    let status = if page.is_some() { 200u16 } else { 404 };
    let document = page.unwrap_or_else(crate::state::data_portal_not_found_page);
    let body = if body_wanted {
        document.clone().into_bytes()
    } else {
        Vec::new()
    };
    let mut response = aws_smithy_runtime_api::http::Response::new(
        aws_smithy_runtime_api::http::StatusCode::try_from(status).ok()?,
        ::aws_smithy_types::body::SdkBody::from(body),
    );
    let headers = response.headers_mut();
    headers.insert("content-type", crate::state::DATA_PORTAL_MEDIA_TYPE);
    // The size of the page itself, which is what a `HEAD` of it reports with no body.
    headers.insert("content-length", document.len().to_string());
    // The page is served from this emulator's own origin, so the type it announces is the only
    // type it may be treated as.
    headers.insert("x-content-type-options", "nosniff");
    Some(response)
}
