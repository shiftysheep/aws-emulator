// SPDX-License-Identifier: CC0-1.0

//! The ROUTE that answers at the address a browser session's LIVE VIEW is announced at.
//!
//! `StartBrowserSession` announces `liveViewStream.streamEndpoint` as the address a client
//! "establish[es] a connection to … to receive visual updates from the browser session"
//! (source: smithy_query query="shape" shape="LiveViewStream", member `streamEndpoint`), and
//! this emulator announces it on an endpoint of its OWN
//! ([`crate::state::dialled_stream_host`]) because no AgentCore stream of AWS's is reachable
//! from here. This module is the other half of that address: a `GET` (or the `HEAD` that asks
//! only what is there) answers the session's screen as it stands — the surface its viewport
//! fixes, with the pointer where the OS-level actions performed on it left it
//! ([`crate::state::browser_live_view_frame`]) — so the address the start handed out is one
//! the client that received it can really connect to.
//!
//! Serving the frame is a READ: it reports the session and writes nothing, so two clients
//! opening the live view of one session are answered alike, and a `GET` of it neither starts
//! nor extends anything.
//!
//! An address no live session of this emulator stands behind — one it never started, one whose
//! session has been stopped or whose time-to-live has run out — is answered with the sentence
//! naming that session alone ([`crate::state::browser_live_view_no_session`]), so a fetch
//! reports nothing of a session it did not address.
//!
//! The model binds no operation to that path — a live view is not an API call, it is the
//! stream an API call points at — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table, and `can_handle` claims the path beside this service's modelled ones, exactly
//! as the resource-token consent page is claimed ([`super::resource_token_auth_consent`]).
//!
//! ## How this surface authenticates its caller
//!
//! Through the emulator's own front door, like every other surface this service serves: the
//! router resolves the operation and then verifies the request against the schemes that
//! operation declares before running it. [`BrowserLiveView::auth_schemes`] names this service's
//! own SigV4 scheme, because the routing key of such a request names no modelled operation to
//! read the schemes from.

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{http, BoxFuture, ErasedOperation, OperationContext, Service};

use crate::state::BrowserStream;

/// The scheme a request to this surface is verified under: this service's own, as the model
/// declares it for every operation of it, named here because the routing key of such a request
/// names no modelled operation to read it from.
const LIVE_VIEW_AUTH_SCHEMES: &[&str] = &["aws.auth#sigv4"];

/// The status a frame of a live session is served under.
const FRAME_SERVED: u16 = 200;

/// The status an address no live session of this emulator stands behind is answered under.
const NO_LIVE_SESSION: u16 = 404;

/// Whether `parts` addresses a session's live view: one of the two methods a stream is read
/// with, on exactly a live view address of this plane, for a request whose resolved routing key
/// names THIS endpoint (`route_keys`) or that resolves no key at all.
///
/// Used by `can_handle`, so a request to that address reaches this service — and is refused by
/// the router's authentication when it carries no credential — rather than being answered as an
/// unknown service for an address this service announced. A request whose key names ANOTHER
/// endpoint is left to that endpoint, so claiming this address cannot make two services claim
/// one request.
pub fn claimed(parts: &http::request::Parts, route_keys: &[&str]) -> bool {
    if !serves_method(parts.method.as_str()) || !addresses_a_live_view(&parts.uri.to_string()) {
        return false;
    }
    smithy_server_runtime::resolve_route_key(parts).is_none()
        || service_common::routes_to_any(parts, route_keys)
}

/// Whether `method` is one a live view is read with: the two a stream of images is opened with,
/// and neither of the ones that would change something.
fn serves_method(method: &str) -> bool {
    matches!(method, "GET" | "HEAD")
}

/// Whether `uri` is the address of a session's LIVE VIEW, read through the one reader of a
/// stream address this crate has ([`crate::state::addressed_browser_stream`]).
fn addresses_a_live_view(uri: &str) -> bool {
    crate::state::addressed_browser_stream(uri)
        .is_some_and(|addressed| addressed.stream == BrowserStream::LiveView)
}

/// Serves the live view of one browser session.
///
/// Owns the shared engine, as an operation does, because the session it renders is the one the
/// modelled operations report: nothing is copied aside, so the screen this address serves and
/// the screenshot `InvokeBrowser` answers with cannot disagree.
pub struct BrowserLiveView<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> BrowserLiveView<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// Whether `req` addresses this plane, and so a request this route serves rather than one
    /// the routing table resolves.
    pub fn serves(req: &RtRequest) -> bool {
        serves_method(req.method()) && addresses_a_live_view(req.uri())
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for BrowserLiveView<Eng> {
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // Naming this service's own scheme is what makes the router verify the request before
        // this route runs. NEVER an empty list: that would let anyone who can reach the
        // emulator watch a session it holds.
        Some(LIVE_VIEW_AUTH_SCHEMES)
    }

    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let answer = match req.method() {
            "GET" => self.frame(req, true),
            "HEAD" => self.frame(req, false),
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named no
            // operation rather than guessed at.
            _ => None,
        };
        let answer = answer.unwrap_or_else(|| svc.definition().routing_error_response(req));
        Box::pin(async move { answer })
    }
}

impl<Eng: Send + Sync + 'static> BrowserLiveView<Eng> {
    /// The frame the session `req` addresses is showing, with the body omitted for the `HEAD`
    /// that asks only what is there (`body_wanted` false).
    ///
    /// A READ of the session: the screen is rendered from what the session already carries, so
    /// serving it neither moves the session's status nor records a visit.
    fn frame(&self, req: &RtRequest, body_wanted: bool) -> Option<RtResponse> {
        let now = SystemTime::now();
        let addressed = crate::state::addressed_browser_stream(req.uri())?;
        // What the frame is OF is read under the store's guard; the image itself is encoded
        // after it is dropped, so rendering a screen of up to the largest viewport the model
        // publishes holds no lock on the sessions every other operation of this service reads.
        let screen = crate::state::service_state(&*self.engine).and_then(|state| {
            let store = state.lock();
            store
                .browser_session(&addressed.browser_identifier, &addressed.session_id)
                // Only a session that can still be used has a view to receive: a stopped
                // session and one whose time-to-live has run out are `TERMINATED`, and this
                // reading is the one every report of the session makes
                // (`BrowserSessionRecord::status_as_of`).
                .filter(|session| {
                    session.status_as_of(now) == crate::state::BROWSER_SESSION_READY
                })
                .map(crate::state::browser_live_view_screen)
        });
        let rendered = screen.and_then(crate::state::browser_live_view_frame);
        match rendered {
            Some(frame) => super::served_document::served_document(
                FRAME_SERVED,
                crate::state::BROWSER_LIVE_VIEW_MEDIA_TYPE,
                &frame,
                body_wanted,
            ),
            None => super::served_document::served_document(
                NO_LIVE_SESSION,
                crate::state::BROWSER_LIVE_VIEW_REFUSAL_MEDIA_TYPE,
                crate::state::browser_live_view_no_session(&addressed.session_id).as_bytes(),
                body_wanted,
            ),
        }
    }
}
