// SPDX-License-Identifier: CC0-1.0

//! The ROUTE that answers at the address `GetPriceListFileUrl` publishes for a price-list
//! file.
//!
//! `GetPriceListFileUrl$Url` is "The URL to download your Price List file from" — the whole
//! result of that operation, because a client calls it only in order to fetch the file. The
//! Price List API publishes those files on its OWN endpoint, under the offer-file tree
//! (`crate::state::OFFER_FILE_TREE_SEGMENT`), so this emulator answers them there too: the
//! URL the operation hands back is rooted at the endpoint the CALL arrived on
//! (`crate::state::announced_file_base_url`) and this module is the other half of that
//! address — the claim that says a fetch of it is this service's to answer, and the answer
//! itself.
//!
//! WHY IT ASKS FOR NO CREDENTIAL, which is a property of the surface rather than of this
//! catalog: a price-list FILE is a public bulk download, and the API hands its address out as
//! one. The file set a published URL addresses is the offer document — the same bytes
//! `GetProducts` reports, laid out as the published file tree — which a client fetches with a
//! plain `GET` and no signature. Requiring one here would make the URL the operation just
//! handed its caller unusable by that caller. The CONTROL-PLANE operation that hands the URL
//! out is the authenticated surface, and the framework authenticates it like every other
//! modelled operation. This surface says so where the framework reads it, rather than by
//! omission: [`PriceListFileDownload`] is served through the service's operation seam and
//! declares its auth schemes as the EMPTY set, which is how the framework is told an
//! operation is served unsigned — so it also passes the router's cross-site browser check
//! like any other served operation.
//!
//! What this surface does NOT do, so that serving it anonymously discloses nothing beyond
//! those published files:
//!
//! * it answers ONLY a path the catalog itself PUBLISHES. The published set is checked at
//!   this boundary ([`serves`], through `crate::state::publishes_price_list_file`, which
//!   reads the stored paths and nothing else) BEFORE the request is accepted for serving, so
//!   an unpublished path is never handed to the renderer at all and is answered 404
//!   ([`refusal`], which reads the same published set and nothing more);
//! * a request target carrying a `.` or `..` segment is refused before any lookup, so no
//!   caller can write a path of its own into the identity that is resolved;
//! * it interpolates no request value into a filesystem path — it reads no filesystem at
//!   all, rendering each file from the in-memory catalog;
//! * it serves `GET` and `HEAD` alone, so nothing a caller sends can change what a later
//!   caller sees.
//!
//! What a fetch COSTS is the catalog's and not the caller's: the path selects WHICH published
//! file is rendered and no request field multiplies its size. The state lock is held only for
//! the lookup and the copy the render reads from (`crate::state::price_list_file_source`), and
//! the render itself — synchronous CPU work over the whole price list — runs on a BLOCKING
//! worker (`tokio::task::spawn_blocking`, the runtime's bounded blocking pool), never on the
//! async runtime, so one download cannot make every other caller of this emulator wait behind
//! it.

use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use smithy_server_runtime::{http, BoxFuture, ErasedOperation};

use crate::state::{
    price_list_file_source, publishes_price_list_file, render_price_list_file_source, PricingState,
    OFFER_FILE_TREE_SEGMENT,
};

/// The type a refusal of this surface reports its one-line reason in: not a modelled API
/// envelope, because a fetch of a published file is not a call of a modelled operation.
const REFUSAL_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// What a fetch of a path inside the offer-file tree that the catalog publishes no file at
/// is answered with.
const NOT_PUBLISHED: &[u8] = b"no price-list file at this path";

/// What a fetch of a published path this catalog renders no file for is answered with: the
/// path IS published, so this is the service's own fault rather than a missing file.
const NOT_RENDERED: &[u8] = b"the price-list file could not be rendered";

/// Whether `parts` addresses the offer-file tree: a `GET` (or the `HEAD` that asks only
/// what is there) of a path inside the tree, carrying no dot segment.
///
/// Claimed by the TREE rather than by the one path, so a fetch of a file the catalog does
/// not publish is answered by this service with a 404 ([`refusal`]) instead of by the router
/// with `UnknownService` — the tree is this API's surface either way. WHICH paths are
/// actually served is the narrower question ([`serves`]).
pub fn claimed(parts: &http::request::Parts) -> bool {
    if parts.method != http::Method::GET && parts.method != http::Method::HEAD {
        return false;
    }
    addresses_the_offer_file_tree(parts.uri.path())
}

/// Whether `path` is inside the published offer-file tree: its first segment is the tree's
/// own, by exact segment equality, and it carries no `.` or `..` segment.
fn addresses_the_offer_file_tree(path: &str) -> bool {
    use ::service_common::data_plane_addressing::{carries_a_dot_segment, first_segment};
    !carries_a_dot_segment(path)
        && first_segment(path).is_some_and(|(first, _)| first == OFFER_FILE_TREE_SEGMENT)
}

/// The PATH of a request target, however it was written: an absolute-form target carries the
/// endpoint in the URI, and a query string is no part of the address a file is published at.
///
/// The reading is the workspace's one (`::service_common::uri_path`), the same path
/// `Service::can_handle` is handed off the request's parts, so the claim and the answer
/// cannot read one request two ways.
fn request_path(uri: &str) -> &str {
    ::service_common::uri_path(uri)
}

/// Whether `req` is a fetch of a price-list file this catalog PUBLISHES — the check the
/// service's operation seam makes before it accepts the request for serving.
///
/// The published set itself (`crate::state::publishes_price_list_file`, which reads the
/// stored paths only) over the method and path shape [`fetches_the_offer_file_tree`] decides,
/// so an identity the catalog does not publish never reaches the renderer or any other state.
fn serves(
    req: &aws_smithy_runtime_api::http::Request,
    catalog: &::engine::ServiceState<PricingState>,
) -> bool {
    fetches_the_offer_file_tree(req) && publishes_price_list_file(catalog, request_path(req.uri()))
}

/// How a fetch of the offer-file tree that names no published file is refused: 404, with
/// the published set read from the stored paths only and no other state touched, and no
/// body of any caller's own.
///
/// `None` for a request that addresses no part of the tree, and for one that names a file
/// the catalog DOES publish — which [`serves`] accepts, so it is answered by the download
/// surface rather than here.
fn refusal(
    req: &aws_smithy_runtime_api::http::Request,
    catalog: &::engine::ServiceState<PricingState>,
) -> Option<RtResponse> {
    if !fetches_the_offer_file_tree(req) || publishes_price_list_file(catalog, request_path(req.uri()))
    {
        return None;
    }
    Some(file_response(
        404,
        REFUSAL_MEDIA_TYPE,
        NOT_PUBLISHED.to_vec(),
        req.method() == "GET",
    ))
}

/// Serves the price-list files of the published offer-file tree, at the endpoint this
/// service is reached on.
///
/// An operation rather than a routing-error answer, for two reasons the module docs state:
/// the framework is TOLD this surface is served unsigned ([`ErasedOperation::auth_schemes`]
/// answering the empty set) instead of being bypassed, and `run` is ASYNC, so the render runs
/// on a blocking worker rather than on the async runtime.
pub struct PriceListFileDownload {
    /// The shared engine, which is where this service's catalog lives. Held as the ENGINE
    /// and not as a state handle, exactly as every modelled operation of this crate holds it:
    /// `engine.state::<T>()` constructs the catalog on first touch, so taking a handle while
    /// the service is being BUILT would seed and copy the whole seeded catalog for every
    /// process that merely mounts this service. The store is reached per request instead
    /// ([`Self::catalog`]), which is the same one the operations read.
    engine: ::std::sync::Arc<::engine::InMemoryEngine>,
}

impl PriceListFileDownload {
    /// Build the download surface over the shared engine this service was mounted with.
    pub fn new(engine: ::std::sync::Arc<::engine::InMemoryEngine>) -> Self {
        Self { engine }
    }

    /// This service's catalog, reached the way its handlers reach it.
    fn catalog(&self) -> ::engine::ServiceState<PricingState> {
        self.engine.state::<PricingState>()
    }

    /// Whether this surface serves `req` ([`serves`]): the service's operation seam asks
    /// this before routing a request here.
    ///
    /// The method and the shape of the path are read BEFORE the catalog is reached, which is
    /// not redundant with the reading inside [`serves`]: `engine.state::<T>()` CONSTRUCTS the
    /// store on first touch, so asking for the catalog on every request this seam is offered
    /// would seed the whole price-list catalog for a process that never calls this service.
    pub fn serves(&self, req: &aws_smithy_runtime_api::http::Request) -> bool {
        if !fetches_the_offer_file_tree(req) {
            return false;
        }
        serves(req, &self.catalog())
    }

    /// How a fetch of the tree this surface does NOT serve is refused ([`refusal`]): the
    /// service's routing-error seam asks this for a request it was handed. The catalog is
    /// reached only for a fetch of the tree, for the reason [`Self::serves`] states.
    pub fn refusal(&self, req: &aws_smithy_runtime_api::http::Request) -> Option<RtResponse> {
        if !fetches_the_offer_file_tree(req) {
            return None;
        }
        refusal(req, &self.catalog())
    }
}

/// Whether `req` is a FETCH of the offer-file tree at all: one of the two methods a file is
/// fetched with, and a target inside the tree. Decided without reading any state, so a
/// request that is not such a fetch never reaches the catalog.
fn fetches_the_offer_file_tree(req: &aws_smithy_runtime_api::http::Request) -> bool {
    (req.method() == "GET" || req.method() == "HEAD")
        && addresses_the_offer_file_tree(request_path(req.uri()))
}

impl ErasedOperation for PriceListFileDownload {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn smithy_server_runtime::Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        _ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let body_wanted = req.method() == "GET";
        let path = request_path(req.uri()).to_string();
        Box::pin(async move {
            // The seam only routes a request this surface serves, so the path is inside the
            // tree and names a file the catalog publishes; a request that somehow arrives
            // here otherwise is answered the same 404 as any unpublished path.
            let Some(source) = Some(path.as_str())
                .filter(|path| addresses_the_offer_file_tree(path))
                .and_then(|path| price_list_file_source(&self.catalog(), path))
            else {
                return file_response(404, REFUSAL_MEDIA_TYPE, NOT_PUBLISHED.to_vec(), body_wanted);
            };
            // The catalog was read under the lock and the file is rendered OFF it, on a
            // blocking worker: rendering is synchronous CPU work over the whole price list,
            // so holding the state lock — or the async worker — through it would make every
            // other caller of this service wait behind one download.
            match ::tokio::task::spawn_blocking(move || render_price_list_file_source(&source)).await
            {
                Ok(Some((content_type, body))) => {
                    file_response(200, content_type, body.into_bytes(), body_wanted)
                }
                // The path DOES name a published file, so neither a render that answered
                // nothing (a format no renderer serves) nor one that failed outright is a
                // missing file: both are this service's own fault.
                Ok(None) | Err(_) => {
                    file_response(500, REFUSAL_MEDIA_TYPE, NOT_RENDERED.to_vec(), body_wanted)
                }
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The EMPTY set: this surface is served unsigned, which is how AWS serves the
        // price-list bulk files the control plane hands the addresses of (see the module
        // docs). Said here rather than left to omission, so the framework's own
        // authentication step decides it.
        Some(&[])
    }
}

/// One answer of this surface: the status, the type the bytes are in, and — for a `HEAD`,
/// which asks only what is there — the size of those bytes with none of them.
fn file_response(
    status: u16,
    content_type: &str,
    body: Vec<u8>,
    body_wanted: bool,
) -> RtResponse {
    let length = body.len();
    let body = if body_wanted { body } else { Vec::new() };
    let mut response = RtResponse::new(
        // Every status above is this module's own constant, so the conversion cannot
        // fail; a bare 500 is the answer if one is ever added that does.
        StatusCode::try_from(status)
            .unwrap_or_else(|_| StatusCode::try_from(500).expect("500 is a status code")),
        ::aws_smithy_types::body::SdkBody::from(body),
    );
    let headers = response.headers_mut();
    headers.insert("content-type", content_type.to_string());
    headers.insert("content-length", length.to_string());
    // Served from this emulator's own origin, so the type it announces is the only type it
    // may be treated as.
    headers.insert("x-content-type-options", "nosniff");
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// One fetch of `path` by `method`, as a client holding a published URL sends one: no
    /// credential, no target header, no modelled operation named.
    pub(super) fn fetch(method: &str, path: &str) -> aws_smithy_runtime_api::http::Request {
        let mut req = aws_smithy_runtime_api::http::Request::new(SdkBody::empty());
        req.set_uri(path.to_string()).expect("the test URI is valid");
        req.set_method(method).expect("the test method is valid");
        req
    }

    /// The same fetch as request PARTS, which is what the claim reads.
    fn fetch_parts(method: &str, path: &str) -> http::request::Parts {
        let request = ::http::Request::builder()
            .method(method)
            .uri(path)
            .body(())
            .expect("the test request is valid");
        request.into_parts().0
    }

    /// The seeded catalog, as a handler reaches it.
    pub(super) fn engine() -> ::std::sync::Arc<::engine::InMemoryEngine> {
        ::std::sync::Arc::new(::engine::InMemoryEngine::new())
    }

    /// One published path of the seeded catalog, for the rows that need a file the catalog
    /// really serves.
    pub(super) fn a_published_path() -> String {
        let state = engine().state::<PricingState>();
        let path = state
            .lock()
            .price_lists
            .values()
            .find_map(|record| record.file_paths.values().next().cloned());
        path.expect("the seeded catalog publishes price-list files")
    }

    /// RULE: a fetch of the published offer-file tree is this service's to answer, and
    /// nothing else is — the claim reads the tree's first segment and the two methods a
    /// file is fetched with, and no other path or method is claimed.
    ///
    /// The rows span what the rule generalises over: the method, the depth of the path
    /// inside the tree, a dot segment anywhere in it, a tree segment that only shares a
    /// prefix with it, and the modelled control-plane route this awsJson service is actually
    /// called on.
    #[test]
    fn only_a_fetch_of_the_offer_file_tree_is_claimed() {
        let published = a_published_path();
        // (case, method, path, whether this service claims it)
        let rows: &[(&str, &str, String, bool)] = &[
            ("a published file", "GET", published.clone(), true),
            ("a published file, asked what is there", "HEAD", published.clone(), true),
            (
                "a path in the tree no file is published at",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/aws/AmazonEC2/nope/index.json"),
                true,
            ),
            ("the tree's own root", "GET", format!("/{OFFER_FILE_TREE_SEGMENT}"), true),
            (
                "a parent segment inside the tree",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/../../etc/passwd"),
                false,
            ),
            (
                "a segment that only shares the tree's prefix",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}-archive/v1.0/aws/index.json"),
                false,
            ),
            (
                "the tree one segment deeper than its root",
                "GET",
                format!("/aws/{OFFER_FILE_TREE_SEGMENT}/v1.0/index.json"),
                false,
            ),
            ("the modelled control-plane route", "POST", "/".to_string(), false),
            ("a published file, written to", "PUT", published.clone(), false),
            ("a published file, posted to", "POST", published.clone(), false),
            ("a published file, deleted", "DELETE", published, false),
        ];
        for (case, method, path, claims) in rows {
            let claimed = claimed(&fetch_parts(method, path));
            assert_eq!(
                claimed, *claims,
                "case {case:?}: expected this service to claim {method} {path}: \
                 {claims:?}, got {claimed:?}"
            );
        }
    }

    /// RULE: only a path the catalog PUBLISHES is accepted for serving, and every other
    /// path inside the tree is refused with 404 without the renderer being reached.
    ///
    /// The rows span the forms a fetch takes: both methods, the absolute-form target an
    /// HTTP/2 or SDK-built request carries, a query string that is no part of the address, a
    /// path inside the tree nothing is published at, a dot segment, and the methods a file is
    /// not fetched with.
    #[test]
    fn only_a_published_file_is_accepted_for_serving() {
        let published = a_published_path();
        // (case, method, path, whether this surface serves it)
        let rows: &[(&str, &str, String, bool)] = &[
            ("a published file", "GET", published.clone(), true),
            ("asked what is there", "HEAD", published.clone(), true),
            (
                "the published path in absolute form",
                "GET",
                format!("https://127.0.0.1:9297{published}"),
                true,
            ),
            (
                "the published path with a query string",
                "GET",
                format!("{published}?download=1"),
                true,
            ),
            (
                "a path in the tree no file is published at",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/aws/AmazonEC2/nope/index.json"),
                false,
            ),
            ("the tree's own root", "GET", format!("/{OFFER_FILE_TREE_SEGMENT}"), false),
            (
                "a published file reached through a parent segment",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/..{published}"),
                false,
            ),
            ("a published file, written to", "PUT", published.clone(), false),
            ("a published file, posted to", "POST", published, false),
        ];
        let download = PriceListFileDownload::new(engine());
        for (case, method, path, served) in rows {
            let serves = download.serves(&fetch(method, path));
            assert_eq!(
                serves, *served,
                "case {case:?}: expected {method} {path} to be served: {served:?}, \
                 got {serves:?}"
            );
        }
    }

    /// RULE: the tree refuses every path inside it that names no published file with 404,
    /// and answers NOTHING for a published file (which the download surface serves) or for a
    /// request that addresses no part of the tree — which leaves such a request the answer it
    /// would otherwise get.
    #[test]
    fn an_unpublished_path_in_the_tree_is_refused_and_nothing_else_is_answered() {
        let download = PriceListFileDownload::new(engine());
        let published = a_published_path();
        // (case, method, path, the status the refusal carries, if any)
        let rows: &[(&str, &str, String, Option<u16>)] = &[
            (
                "a path in the tree no file is published at",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/aws/AmazonEC2/nope/index.json"),
                Some(404),
            ),
            (
                "the same path, asked what is there",
                "HEAD",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/aws/AmazonEC2/nope/index.json"),
                Some(404),
            ),
            ("the tree's own root", "GET", format!("/{OFFER_FILE_TREE_SEGMENT}"), Some(404)),
            ("a published file", "GET", published, None),
            (
                "a parent segment inside the tree",
                "GET",
                format!("/{OFFER_FILE_TREE_SEGMENT}/v1.0/../index.json"),
                None,
            ),
            ("the modelled control-plane route", "POST", "/".to_string(), None),
            (
                "a path outside the tree",
                "GET",
                "/describe-services".to_string(),
                None,
            ),
        ];
        for (case, method, path, status) in rows {
            let refused = download.refusal(&fetch(method, path));
            assert_eq!(
                refused.as_ref().map(|response| response.status().as_u16()),
                *status,
                "case {case:?}: expected {status:?}, got {:?}",
                refused.map(|response| response.status().as_u16())
            );
        }
    }
}
