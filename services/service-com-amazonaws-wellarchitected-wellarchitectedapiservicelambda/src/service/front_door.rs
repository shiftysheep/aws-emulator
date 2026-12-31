// SPDX-License-Identifier: CC0-1.0

//! What this service answers from the REQUEST LINE alone, before a request is routed to the
//! operation its URI names.
//!
//! One refusal is decided here rather than behind the door, because it is not a statement
//! about a value the model declares: a request path longer than [`MAX_REQUEST_PATH_BYTES`]
//! is answered [`URI_TOO_LONG_STATUS`] ([`URI_TOO_LONG_MESSAGE`], under
//! [`URI_TOO_LONG_SHAPE`]) whatever route it addresses and whatever the operation behind
//! that route would have made of it. A member whose value travels in the PATH therefore
//! reaches that ceiling before the store is asked to resolve it, which is why a request
//! carrying an ARN at the top of its member's own `@length` is answered here and not as a
//! resource that is not there.
//!
//! The ORDER is the whole of what the rule says: the path's length is read before anything
//! is parsed out of it, so an over-long path is reported as a request that cannot be served
//! at all rather than as a missing resource — 404 tells a reconciling client to retry or
//! recreate, and reflects a multi-kilobyte identifier back at it, where this condition is a
//! transport-level refusal.
//!
//! # The identity it answers under
//!
//! Not a shape this service's model declares, and that is the point: an over-long request
//! path is the HTTP layer's own class ([`URI_TOO_LONG_SHAPE`]), the same one the front door
//! in front of a sibling service and this emulator's API Gateway endpoint report that
//! condition under. The answer is built here rather than through the protocol's renderer
//! because the status is the HTTP layer's: no refusal the protocol renders carries it.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::service_common::error_type_locator::ERROR_TYPE_HEADER;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The media type a JSON answer of this `restJson1` service announces.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The longest request PATH this service's front door serves, in bytes.
///
/// RECORDED: a `CreateProfileShare` whose path carries a `ProfileArn` at the top of that
/// member's own `@length` (2084, `smithy_query(query="operation",
/// operation="CreateProfileShare")`) is answered [`URI_TOO_LONG_STATUS`], while every profile
/// ARN this emulator mints — and every other route it serves — is well under a hundred
/// characters and is served, so the ceiling sits between them and at the round number the
/// recorded pair brackets.
///
/// It is the PATH that is measured, not the whole request target: a `ClientRequestToken` one
/// byte past its own `@length(max: 2048)` travels in the QUERY, and the recorded answer to
/// that request is the member-length violation its own `@length` states rather than this
/// refusal — so a long query does not reach this ceiling while a long path does. A
/// path-bound member therefore cannot reach its own `@length` maximum through the URI, and
/// that is the behaviour rather than an accident of it: the front door answers first.
///
/// It is a per-service ceiling: the door in front of another service admits what THAT door
/// admits (`service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice`'s edge admits
/// CloudFront's 8,192, `service-com-amazonaws-networkflowmonitor-networkflowmonitor`'s the
/// same 2,048 as this one), so only the reading of a request's path is shared
/// ([`::service_common::request_path`]).
pub const MAX_REQUEST_PATH_BYTES: usize = 2048;

/// The status a request path longer than [`MAX_REQUEST_PATH_BYTES`] is answered with: the
/// HTTP status for exactly that condition.
pub const URI_TOO_LONG_STATUS: u16 = 414;

/// The whole sentence that answer carries — fixed text, naming nothing of the target it
/// refused.
pub const URI_TOO_LONG_MESSAGE: &str = "Request URI too long";

/// The identity it names: the exception class an AWS front end reports an over-long request
/// URI in — the same one the API Gateway endpoint of this emulator answers that condition
/// with (`service-com-amazonaws-apigateway-backplanecontrolservice`, over the same fixed
/// sentence and the same 414) rather than a second name for one HTTP-layer condition.
pub const URI_TOO_LONG_SHAPE: &str = "RequestURITooLongException";

/// Whether this door refuses a request for the length of its path alone.
///
/// Read by the seam that claims a request before it is dispatched
/// ([`Service::override_operation`]) and by the one that answers a request which reached NO
/// operation of this model ([`Service::override_routing_error`]), so the door cannot be shut
/// for the routes the model binds and open for a method it does not: the path's length is
/// decided before any route is looked at.
#[must_use]
pub fn over_long_request_target(uri: &str) -> bool {
    ::service_common::request_path(uri).len() > MAX_REQUEST_PATH_BYTES
}

/// The answer to a request path this door will not serve: the HTTP layer's own status,
/// class and fixed sentence.
///
/// The envelope is the one every JSON failure of this service carries — the media type, the
/// sentence under `Message` (the key this service's wire spells an error's text under, the
/// casing its own modelled error shapes carry), and the class in both of the places such a
/// failure names one.
#[must_use]
pub fn uri_too_long_response() -> RtResponse {
    let body =
        ::serde_json::json!({ "__type": URI_TOO_LONG_SHAPE, "Message": URI_TOO_LONG_MESSAGE });
    let status = StatusCode::try_from(URI_TOO_LONG_STATUS)
        .expect("the front door's refusal status is a constant");
    let mut response = RtResponse::new(status, SdkBody::from(body.to_string()));
    let headers = response.headers_mut();
    headers.insert("content-type", JSON_CONTENT_TYPE);
    headers.insert(ERROR_TYPE_HEADER, URI_TOO_LONG_SHAPE);
    response
}

/// The route that answers an over-long request target, claimed through
/// [`Service::override_operation`] so the refusal is decided before the request is dispatched
/// to the operation its URI names.
///
/// Zero-sized: the answer depends on nothing but the request line, and nothing of this
/// service's state is reached for it.
pub struct UriTooLongRoute;

impl ErasedOperation for UriTooLongRoute {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        _req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move { uri_too_long_response() })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` keeps the framework's own decision for this service: nothing here weakens
        // what the model requires of a request.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which request paths this door refuses, measured in bytes of the request line.
    ///
    /// The rows span what the rule generalises over: a short path, a path at the ceiling, one
    /// byte past it, far past it, and a QUERY long enough to put the whole target past the
    /// ceiling while the path is inside it — which the door serves, because what it measures
    /// is the path.
    #[test]
    fn the_door_refuses_a_path_past_its_ceiling_and_measures_the_path_alone() {
        // (case, the request target, whether the door refuses it)
        let rows: &[(&str, String, bool)] = &[
            ("a short path", "/profiles".to_string(), false),
            (
                "a path exactly at the ceiling",
                format!("/{}", "q".repeat(MAX_REQUEST_PATH_BYTES - 1)),
                false,
            ),
            (
                "a path one byte past the ceiling",
                format!("/{}", "q".repeat(MAX_REQUEST_PATH_BYTES)),
                true,
            ),
            (
                "a path far past the ceiling",
                format!("/{}", "q".repeat(MAX_REQUEST_PATH_BYTES * 2)),
                true,
            ),
            (
                "a short path with a query past the ceiling",
                format!(
                    "/profiles?ClientRequestToken={}",
                    "q".repeat(MAX_REQUEST_PATH_BYTES)
                ),
                false,
            ),
            (
                "a path past the ceiling carrying a query too",
                format!(
                    "/{}?ClientRequestToken=abc",
                    "q".repeat(MAX_REQUEST_PATH_BYTES)
                ),
                true,
            ),
        ];
        for (case, target, expected) in rows {
            let refused = over_long_request_target(target);
            assert_eq!(
                refused,
                *expected,
                "case {case:?}: a path of {} bytes — expected refused={expected}, got {refused}",
                ::service_common::request_path(target).len()
            );
        }
    }

    /// The answer itself: the status, the sentence and the class, in each place it is named.
    #[test]
    fn the_answer_states_the_http_layers_own_class_and_sentence() {
        let response = uri_too_long_response();
        assert_eq!(
            response.status().as_u16(),
            URI_TOO_LONG_STATUS,
            "expected HTTP {URI_TOO_LONG_STATUS}, got {}",
            response.status().as_u16()
        );
        assert_eq!(
            response.headers().get(ERROR_TYPE_HEADER),
            Some(URI_TOO_LONG_SHAPE),
            "expected the header to name {URI_TOO_LONG_SHAPE:?}, got {:?}",
            response.headers().get(ERROR_TYPE_HEADER)
        );
        let body: ::serde_json::Value = ::serde_json::from_slice(
            response.body().bytes().expect("the refusal body is in memory"),
        )
        .expect("the refusal body is JSON");
        assert_eq!(
            body.get("Message").and_then(::serde_json::Value::as_str),
            Some(URI_TOO_LONG_MESSAGE),
            "expected the sentence {URI_TOO_LONG_MESSAGE:?}, got {body}"
        );
        assert_eq!(
            body.get("__type").and_then(::serde_json::Value::as_str),
            Some(URI_TOO_LONG_SHAPE),
            "expected the body to name {URI_TOO_LONG_SHAPE:?}, got {body}"
        );
    }
}
