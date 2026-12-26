// SPDX-License-Identifier: CC0-1.0

//! How this service NAMES, in the `x-amzn-errortype` response header, the error shape a refused
//! call is refused with.
//!
//! # The rule
//!
//! A `restJson1` client resolves the error shape from that header, and what this service's wire
//! carries is the shape's NAME and nothing else: no namespace in front of it, and no locator of
//! the namespace that declares the shape behind it —
//!
//! ```text
//! HTTP/1.1 400 Bad Request
//! x-amzn-errortype: ValidationException
//!
//! {"__type":"ValidationException","Message":"Invalid value for 'sseConnectId': must match sse-connect-<17hex>"}
//! ```
//!
//! so the whole value a client reads is the token it resolves the shape from, and the body names
//! that same shape in its `__type` discriminator. A value carrying anything else — a namespace a
//! renderer wrote in front of the name (`com.amazonaws.networkmanager#ValidationException`), a
//! service-stack locator appended behind it
//! (`ValidationException:http://internal.amazon.com/coral/com.amazonaws.networkmanager/`) — names
//! a shape no client resolves from the WHOLE value, and would leave the two places a failure
//! names its shape disagreeing.
//!
//! # Where this service takes it
//!
//! At the one seam every answer of every operation passes through
//! ([`super::error_detail_member::ServedAnswers`]), beside the member rule that seam also
//! states, so one answer cannot have its body corrected and its header left. The reading itself
//! is [`service_common::error_type_locator`]'s, which is where this wire family's one rule for
//! the header lives: the shape is read back out of whatever the header carries and written back
//! bare, so the value is NEVER composed from the request or from state, and an answer that
//! already names the bare shape keeps every byte.
//!
//! Nothing else about an answer changes: the status, the body, the detail member
//! ([`super::error_detail_member`]) and every other header stay with the renderer that wrote
//! them, a success is returned untouched, and a failure whose renderer named no shape gains no
//! header.

use aws_smithy_runtime_api::http::Response as RtResponse;

/// The header a `restJson1` client resolves a failure's error shape from.
const ERROR_TYPE_HEADER: &str = ::service_common::error_type_locator::ERROR_TYPE_HEADER;

/// The lowest status a failure is answered under: below it an answer is a success and names no
/// error shape at all.
const FIRST_ERROR_STATUS: u16 = 400;

/// `resp` as this service names it: the bare error SHAPE in [`ERROR_TYPE_HEADER`], whatever form
/// the renderer that wrote it used.
///
/// IDEMPOTENT, and a no-op for everything this rule does not own: a success, a failure whose
/// renderer named no shape, and a header that already carries the bare name are all returned as
/// they arrived.
#[must_use]
pub(crate) fn with_bare_error_shape(mut resp: RtResponse) -> RtResponse {
    if resp.status().as_u16() < FIRST_ERROR_STATUS {
        return resp;
    }
    let Some(named) = resp.headers().get(ERROR_TYPE_HEADER) else {
        return resp;
    };
    let bare = ::service_common::error_type_locator::header_shape_named(named);
    if bare.is_empty() || bare == named {
        return resp;
    }
    let bare = bare.to_string();
    // A header value the HTTP layer will not carry is left as it was rather than turned into a
    // transport failure, which on an error path would replace a modelled 4xx with a 500 an SDK
    // retries.
    let _ = resp.headers_mut().try_insert(ERROR_TYPE_HEADER, bare);
    resp
}

#[cfg(test)]
mod tests {
    use ::std::sync::Arc;

    use ::serde_json::{json, Value};
    use ::smithy_server_runtime::MultiServiceRouter;
    use aws_smithy_types::body::SdkBody;

    use super::*;

    /// The endpoint host, which is what routes a request to this service.
    const HOST: &str = "networkmanager.us-west-2.amazonaws.com";

    /// A connect id of the form the model admits, so a refusal below is the one the request
    /// states rather than one about the id.
    const WELL_FORMED_ID: &str = "sse-connect-00000000000000999";

    /// A response at `status` naming `shape` in the header, or naming none.
    fn response(status: u16, shape: Option<&str>) -> RtResponse {
        let mut resp = RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(r#"{"__type":"ValidationException","Message":"refused"}"#),
        );
        if let Some(shape) = shape {
            resp.headers_mut().insert(ERROR_TYPE_HEADER, shape.to_string());
        }
        resp
    }

    /// The error shape `resp` names in the header, or `None` for one naming none.
    fn named_shape(resp: &RtResponse) -> Option<String> {
        resp.headers()
            .get(ERROR_TYPE_HEADER)
            .map(ToString::to_string)
    }

    /// RULE: whatever form a renderer wrote the error shape in, the header this service answers
    /// carries the bare shape name. The rows differ along the form the renderer used (bare, a
    /// namespaced name, a locator-qualified name, both at once), along the status, and along a
    /// response that names no shape at all.
    #[test]
    fn the_header_names_the_bare_error_shape_whatever_the_renderer_wrote() {
        // (case, status, the shape as the renderer wrote it, the shape expected)
        let rows: &[(&str, u16, Option<&str>, Option<&str>)] = &[
            (
                "the bare name, which is already what the wire carries",
                400,
                Some("ValidationException"),
                Some("ValidationException"),
            ),
            (
                "a namespaced name",
                400,
                Some("com.amazonaws.networkmanager#ValidationException"),
                Some("ValidationException"),
            ),
            (
                "a locator-qualified name",
                404,
                Some("ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.networkmanager/"),
                Some("ResourceNotFoundException"),
            ),
            (
                "a namespaced name with a locator behind it",
                409,
                Some("com.amazonaws.networkmanager#ConflictException:http://internal.amazon.com/coral/com.amazonaws.networkmanager/"),
                Some("ConflictException"),
            ),
            ("a failure naming no shape", 500, None, None),
            (
                "a success, which names none either",
                200,
                None,
                None,
            ),
        ];

        for (case, status, written, expected) in rows {
            let answered = with_bare_error_shape(response(*status, *written));
            assert_eq!(
                answered.status().as_u16(),
                *status,
                "case {case:?}: the status is the renderer's own"
            );
            assert_eq!(
                named_shape(&answered).as_deref(),
                *expected,
                "case {case:?}: expected the header to name {expected:?}, got {:?}",
                named_shape(&answered)
            );
        }
    }

    /// This service behind the production dispatch.
    fn router() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// One call through the router: the status, the `x-amzn-errortype` header and the body.
    async fn call(
        router: &MultiServiceRouter,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (u16, String, Value) {
        let payload = body.map_or_else(Vec::new, |value| {
            ::serde_json::to_vec(&value).expect("the request body must serialize")
        });
        let request = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", HOST)
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("the request must build");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get(ERROR_TYPE_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, error_type, parsed)
    }

    /// One row of the dispatch table: the case name, the call it makes, and the status and the
    /// error shape the answer must name.
    struct FailureCase {
        name: &'static str,
        method: &'static str,
        uri: String,
        body: Option<Value>,
        status: u16,
        shape: &'static str,
    }

    /// RULE: driven through the production dispatch, every failure of this service names ONE
    /// shape — the same bare name in the header a client resolves it from and in the body's own
    /// discriminator.
    ///
    /// The rows differ along the class of failure (a member left out, a value outside a declared
    /// pattern, a value outside a declared length, a resource that does not exist) and the
    /// status it is answered under.
    #[tokio::test]
    async fn every_failure_names_one_shape_in_both_places() {
        let router = router();
        let rows: Vec<FailureCase> = vec![
            FailureCase {
                name: "GetSseConnectRoutes without the Region it reads routes in",
                method: "POST",
                uri: format!("/sse-connects/{WELL_FORMED_ID}/routes"),
                body: Some(json!({})),
                status: 400,
                shape: "ValidationException",
            },
            FailureCase {
                name: "GetSseConnect on a connect id outside its pattern",
                method: "GET",
                uri: "/sse-connects/sse-connect-zzz".to_string(),
                body: None,
                status: 400,
                shape: "ValidationException",
            },
            FailureCase {
                name: "UpdateSseConnect naming fewer Regions than the list admits",
                method: "PATCH",
                uri: format!("/sse-connects/{WELL_FORMED_ID}"),
                body: Some(json!({ "SseRegions": ["us-west-2"] })),
                status: 400,
                shape: "ValidationException",
            },
            FailureCase {
                name: "GetSseConnect on a well-formed id naming no connect",
                method: "GET",
                uri: format!("/sse-connects/{WELL_FORMED_ID}"),
                body: None,
                status: 404,
                shape: "ResourceNotFoundException",
            },
        ];

        for row in rows {
            let FailureCase {
                name,
                method,
                uri,
                body,
                status,
                shape,
            } = row;
            let (answered, header, parsed) = call(&router, method, &uri, body).await;
            assert_eq!(
                answered, status,
                "case {name:?}: expected HTTP {status}, got {answered} with {parsed}"
            );
            assert_eq!(
                header, shape,
                "case {name:?}: expected the error type {shape:?}, got {header:?}"
            );
            assert_eq!(
                parsed["__type"].as_str(),
                Some(shape),
                "case {name:?}: both places must name ONE shape, got {header:?} and {parsed}"
            );
        }
    }
}
