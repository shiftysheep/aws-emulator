// SPDX-License-Identifier: CC0-1.0

//! What this data plane answers a request whose METHOD and URI it binds to no operation.
//!
//! # The rules
//!
//! A request line this plane routes nowhere — a method the URI does not bind, or a path no
//! route of the service covers — is a CLIENT's mistake about the API's shape, and the front
//! door answers it HTTP 404: the URI/method combination does not exist, so there is nothing
//! for the caller to retry. Two surfaces, each with its own sentence:
//!
//! * the REST surface rooted at [`REST_API_SUBTREE`] states which URI and which method it
//!   found nothing for ([`uri_not_found`]), so a client that reached the right path with the
//!   wrong verb is told exactly that;
//! * every other route of this plane states the fixed [`NOT_FOUND`], naming nothing of the
//!   request.
//!
//! Both are completed in the envelope this plane writes every failure in — `message` beside
//! the per-request `traceId` it mints ([`crate::state::new_trace_id`]) — and both report the
//! shape the model binds to that status in the header a `restJson1` client resolves one from,
//! while the BODY names no shape at all: that is the envelope this plane's front door answers
//! in, the same one its refused-by-IAM answer carries
//! ([`crate::service::authorization::refusal_response`]).
//!
//! One request line reaches no operation for a different reason, and is not a mistake about
//! the API's shape at all: one that addresses a route of this plane with an EMPTY path label
//! ([`LABELLED_ROUTES`]). The route exists and the request named it; what the caller sent for
//! the name that route addresses a resource by is a value the member's modelled `@length`
//! minimum does not admit. So it is refused as that member's own constraint violation — the
//! status, the error shape and the sentence this plane states for that member, which is the
//! one place that wording lives ([`crate::service::input_validation`]) — rather than as a
//! route that does not exist. A label the model bounds by no minimum length is not that: the
//! member admits the empty value, so a request line carrying one names no route and is the
//! 404 above.
//!
//! # Why this seam
//!
//! The framework asks the service for this answer at `Service::override_routing_error`, the
//! one seam reached for a request that arrived at this service and named no operation —
//! neither `Service::override_operation` nor the generated routing table resolved it. Left
//! to the framework, a REST service's default is 501 `NotImplemented`, which says the
//! emulator has a gap where AWS says the caller named something that does not exist, and
//! which SDK retry classifiers read as a server fault.
//!
//! An empty label is answered at the same seam for the same reason: the framework's route
//! matcher reads a path segment that is empty as no segment at all
//! (`vendor/smithy-schema-server/src/rest_xml.rs` trims and splits the path), so the request
//! reaches no operation and the constraint walk that would have weighed the label never runs.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;

/// The status a request this plane routes nowhere is answered under, and the error shape the
/// model binds to that status — the shape a `restJson1` client resolves from
/// [`ERROR_TYPE_HEADER`], since a request line that names no operation names no resource of
/// this service either.
///
/// Source: `smithy_query(query="shape", shape="ResourceNotFoundException")` — `httpError`
/// 404. The BODY names no shape: this plane's front-door answers carry `message` and
/// `traceId` alone, as its refused-by-IAM answer does
/// ([`crate::service::authorization::refusal_response`]).
const NOT_FOUND_STATUS: u16 = 404;
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The header a `restJson1` client resolves the error shape of a failure from.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The media type this restJson1 service renders a body in.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The sentence this plane states for a request line it routes nowhere: entirely fixed
/// text, carrying neither the path nor the method nor the operation the caller may have
/// meant.
pub const NOT_FOUND: &str = "Not Found";

/// The REST surface whose 404 states the request line it found nothing for: the subtree the
/// shadow REST API is rooted at.
///
/// Source: `smithy_query(query="digest")` — `ListNamedShadowsForThing` is
/// `GET /api/things/shadow/ListNamedShadowsForThing/{thingName}`, the only URI of this
/// service under this prefix, and this surface is the one recorded to state the URI and the
/// method back.
const REST_API_SUBTREE: &str = "/api/";

/// The sentence the [`REST_API_SUBTREE`] surface states for a request line it routes
/// nowhere: fixed text apart from the path and the method the request itself carried.
#[must_use]
pub fn uri_not_found(path: &str, method: &str) -> String {
    format!("URI: {path} by HTTP method: {method} is not found")
}

/// The wire answer to a request this plane binds to no operation: HTTP 404 in this plane's
/// envelope, stating the sentence the surface the request addressed states
/// ([`stated_sentence`]).
#[must_use]
pub fn not_found_response(req: &RtRequest) -> RtResponse {
    envelope(
        NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        &stated_sentence(
            ::service_common::request_path(req.uri()),
            req.method(),
        ),
    )
}

/// An answer of this plane's front door: `status`, the error shape `code` in the header a
/// `restJson1` client resolves one from, and the envelope this plane writes every failure in —
/// `message` beside the per-request `traceId` it mints.
fn envelope(status: u16, code: &str, message: &str) -> RtResponse {
    let body = ::serde_json::json!({
        "message": message,
        "traceId": crate::state::new_trace_id(),
    });
    let mut response = RtResponse::new(
        StatusCode::try_from(status).expect("a status from this module's own table"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    response.headers_mut().insert(ERROR_TYPE_HEADER, code.to_string());
    response
}

/// The name each route of this plane addresses a resource by whose modelled target admits no
/// EMPTY value, as a violation's path spells that member.
///
/// Source: `smithy_query(query="digest")` for the routes and
/// `smithy_query(query="shape", shape="ClientId,ThingName")` for the bounds: every URI of this
/// service carries exactly one `@httpLabel`, and these are the ones whose target declares a
/// `@length` minimum of 1 — so for them the empty label is a value the model does not admit.
/// The `topic` label of `POST /topics/{topic}` and `GET /retainedMessage/{topic}` targets
/// `Topic`, which declares no length at all, so it is deliberately absent.
const LABELLED_ROUTES: &[(&str, &str)] = &[
    ("DeleteConnection", "clientId"),
    ("DeleteThingShadow", "thingName"),
    ("GetConnection", "clientId"),
    ("GetThingShadow", "thingName"),
    ("ListNamedShadowsForThing", "thingName"),
    ("ListSubscriptions", "clientId"),
    ("SendDirectMessage", "clientId"),
    ("UpdateThingShadow", "thingName"),
];

/// The value an empty label carried, which is the empty string: the member was bound, and what
/// it was bound to is a value its modelled bounds do not admit.
const EMPTY_LABEL: &str = "";

/// A path segment standing in for an empty label while the request line is routed. Any
/// non-empty segment does: route matching weighs a label's PRESENCE and never its value
/// (`vendor/smithy-schema-server/src/rest_xml.rs`), so the operation this resolves is the one
/// the caller addressed.
const PLACEHOLDER_LABEL: &str = "-";

/// `req` with every empty path segment filled by [`PLACEHOLDER_LABEL`], so the route the caller
/// addressed can be resolved from the request line, and `None` when the path has no empty
/// segment to fill or the request cannot be rebuilt.
#[must_use]
pub fn request_with_filled_labels(req: &RtRequest) -> Option<RtRequest> {
    let filled = filled_target(req.uri())?;
    let mut rebuilt = req.try_clone()?;
    rebuilt.set_uri(filled).ok()?;
    Some(rebuilt)
}

/// The request target `uri` names with every empty path segment filled, or `None` when its path
/// carries none.
fn filled_target(uri: &str) -> Option<String> {
    let (target, query) = match uri.find('?') {
        Some(at) => uri.split_at(at),
        None => (uri, ""),
    };
    let path = ::service_common::request_path(target);
    let origin = target.strip_suffix(path)?;
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if !segments.iter().any(|segment| segment.is_empty()) {
        return None;
    }
    let filled: Vec<&str> = segments
        .into_iter()
        .map(|segment| {
            if segment.is_empty() {
                PLACEHOLDER_LABEL
            } else {
                segment
            }
        })
        .collect();
    Some(format!("{origin}/{}{query}", filled.join("/")))
}

/// The answer this plane states for a request that named `operation`'s route with an EMPTY
/// label, and `None` for a route that addresses no resource by a name the model bounds
/// ([`LABELLED_ROUTES`]).
///
/// The words and the error shape are the ones this plane states for that member wherever a
/// value of it is outside what the model admits
/// ([`crate::service::input_validation::stated_value_refusal`]), under the status the model
/// binds to that shape — so the same request is answered the same way whether the value broke a
/// bound the constraint walk weighed or was the empty label that reached no walk at all.
#[must_use]
pub fn empty_label_refusal(operation: &str) -> Option<RtResponse> {
    let (_operation, member) = LABELLED_ROUTES
        .iter()
        .find(|(named, _member)| *named == operation)?;
    let refused = crate::service::input_validation::stated_value_refusal(
        Some(operation),
        member,
        Some(EMPTY_LABEL),
    )?;
    let status = crate::service::input_validation::status_of_modelled_error(&refused.code)?;
    Some(envelope(status, &refused.code, &refused.message))
}

/// The wire answer to a request that reached this plane and named no operation: the refusal the
/// route it addressed with an EMPTY label states, where it addressed one, and this plane's 404
/// for every other request line.
///
/// `filled_operation` is the operation the request line names once its empty labels are filled
/// ([`request_with_filled_labels`]), which only the service entry can resolve — it owns the
/// generated routing table.
#[must_use]
pub fn unrouted_response(req: &RtRequest, filled_operation: Option<&str>) -> RtResponse {
    filled_operation
        .and_then(empty_label_refusal)
        .unwrap_or_else(|| not_found_response(req))
}

/// The sentence stated for a request line this plane routes nowhere: the REST surface's own,
/// which names the path and the method, and the fixed [`NOT_FOUND`] everywhere else.
fn stated_sentence(path: &str, method: &str) -> String {
    if path.starts_with(REST_API_SUBTREE) {
        return uri_not_found(path, method);
    }
    NOT_FOUND.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::Value;

    /// A request for `uri`, as the router hands one to this seam.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("a method the test states");
        req.set_uri(uri).expect("a target the test states");
        req
    }

    /// RULE: a request line this plane routes nowhere is 404, stating the path and the
    /// method on the REST surface and the fixed sentence everywhere else. The rows span
    /// both surfaces, the routes of each, the methods the URIs do not bind, a path no route
    /// covers at all, and a request line written in absolute form.
    #[test]
    fn a_request_line_this_plane_routes_nowhere_is_not_found() {
        // (case, method, the target, the sentence stated)
        let rows: Vec<(&str, &str, &str, String)> = vec![
            (
                "an unbound method on the publish URI",
                "PUT",
                "/topics/fleet%2Ftelemetry",
                NOT_FOUND.to_string(),
            ),
            (
                "an unbound method on the retained-message URI",
                "DELETE",
                "/retainedMessage/fleet%2Fstatus",
                NOT_FOUND.to_string(),
            ),
            (
                "an unbound method on the shadow document URI",
                "PUT",
                "/things/thing-1/shadow",
                NOT_FOUND.to_string(),
            ),
            (
                "an unbound method on the connection URI",
                "POST",
                "/connections/client-1",
                NOT_FOUND.to_string(),
            ),
            (
                "a path no route of this plane covers",
                "GET",
                "/nothing/here",
                NOT_FOUND.to_string(),
            ),
            (
                "an unbound method on the named-shadow listing URI",
                "POST",
                "/api/things/shadow/ListNamedShadowsForThing/thing-1",
                uri_not_found("/api/things/shadow/ListNamedShadowsForThing/thing-1", "POST"),
            ),
            (
                "an unbound method on the listing URI, with its query dropped",
                "DELETE",
                "/api/things/shadow/ListNamedShadowsForThing/thing-1?pageSize=10",
                uri_not_found(
                    "/api/things/shadow/ListNamedShadowsForThing/thing-1",
                    "DELETE",
                ),
            ),
            (
                "a path under the REST surface that no route covers",
                "GET",
                "/api/things/shadow/Unknown",
                uri_not_found("/api/things/shadow/Unknown", "GET"),
            ),
            (
                "an absolute-form request line states its path alone",
                "POST",
                "https://data.iot.example/api/things/shadow/ListNamedShadowsForThing/t",
                uri_not_found("/api/things/shadow/ListNamedShadowsForThing/t", "POST"),
            ),
        ];

        for (case, method, uri, expected) in rows {
            let answered = not_found_response(&request(method, uri));
            assert_eq!(
                answered.status().as_u16(),
                NOT_FOUND_STATUS,
                "case {case:?}: expected {NOT_FOUND_STATUS}, got {}",
                answered.status().as_u16()
            );
            assert_eq!(
                answered.headers().get(ERROR_TYPE_HEADER),
                Some(RESOURCE_NOT_FOUND_EXCEPTION),
                "case {case:?}: expected the shape the model binds to this status, got {:?}",
                answered.headers().get(ERROR_TYPE_HEADER)
            );
            let body: Value = ::serde_json::from_slice(
                answered.body().bytes().expect("a body built in memory"),
            )
            .expect("a JSON body");
            let stated = body.get("message").and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the sentence {expected:?}, got {stated:?}"
            );
            let trace_id = body.get("traceId").and_then(Value::as_str).unwrap_or_default();
            assert!(
                !trace_id.is_empty(),
                "case {case:?}: expected the envelope's traceId, got {body}"
            );
        }
    }

    /// Two answers to the same request line carry two different correlation ids: the id
    /// identifies the call, not the route.
    #[test]
    fn each_answer_carries_its_own_correlation_id() {
        let req = request("PUT", "/topics/telemetry");
        let read = |resp: RtResponse| -> String {
            let body: Value =
                ::serde_json::from_slice(resp.body().bytes().expect("a body built in memory"))
                    .expect("a JSON body");
            body.get("traceId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let first = read(not_found_response(&req));
        let second = read(not_found_response(&req));
        assert_ne!(
            first, second,
            "expected a fresh correlation id per answer, got {first:?} twice"
        );
    }

    /// RULE: a request line whose path carries an EMPTY segment is rebuilt with that segment
    /// filled, so the route the caller addressed can be resolved from it, and one that carries
    /// none is left alone. The rows span an empty segment at the end of a path, in the middle
    /// of it, more than one of them, a request line written in absolute form, a query carried
    /// beside the empty segment, and paths with nothing to fill.
    #[test]
    fn a_request_line_with_an_empty_segment_is_rebuilt_with_it_filled() {
        // (case, the target, the target with its empty segments filled)
        let rows: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "an empty segment at the end of a path",
                "/connections/",
                Some("/connections/-"),
            ),
            (
                "an empty segment in the middle of a path",
                "/connections//subscriptions",
                Some("/connections/-/subscriptions"),
            ),
            (
                "two empty segments at once",
                "/things///shadow",
                Some("/things/-/-/shadow"),
            ),
            (
                "an empty segment beside a query",
                "/things//shadow?name=sensor",
                Some("/things/-/shadow?name=sensor"),
            ),
            (
                "an absolute-form request line",
                "https://data.iot.example/connections/?cleanSession=true",
                Some("https://data.iot.example/connections/-?cleanSession=true"),
            ),
            ("a path with nothing to fill", "/connections/client-1", None),
            (
                "a path with nothing to fill, beside a query",
                "/topics/fleet%2Ftelemetry?qos=1",
                None,
            ),
        ];

        for (case, target, expected) in rows {
            let filled = filled_target(target);
            assert_eq!(
                filled.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {filled:?}"
            );
        }
    }

    /// What this plane answers one operation's EMPTY label with: the status, the error shape
    /// and the sentence it states.
    #[derive(Debug, PartialEq, Eq)]
    struct StatedRefusal {
        status: u16,
        code: String,
        message: String,
    }

    impl StatedRefusal {
        /// The refusal stated in `status`, `code` and `message`, as a row writes one.
        fn of(status: u16, code: &str, message: &str) -> Self {
            Self {
                status,
                code: code.to_string(),
                message: message.to_string(),
            }
        }

        /// The refusal `answered` states, with the per-call correlation id its envelope
        /// carries asserted on the way past — the one member no row may state, since it is
        /// minted per answer.
        fn of_answer(case: &str, answered: RtResponse) -> Self {
            let body: Value =
                ::serde_json::from_slice(answered.body().bytes().expect("a body built in memory"))
                    .expect("a JSON body");
            let member = |name: &str| {
                body.get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            assert!(
                !member("traceId").is_empty(),
                "case {case:?}: expected the envelope's traceId, got {body}"
            );
            Self {
                status: answered.status().as_u16(),
                code: answered
                    .headers()
                    .get(ERROR_TYPE_HEADER)
                    .unwrap_or_default()
                    .to_string(),
                message: member("message"),
            }
        }
    }

    /// RULE: the refusal an empty label is answered with is the one this plane states for the
    /// member that label binds — the client-id sentence under the client-input error for a
    /// `clientId`, and the thing-name sentence under the absent-resource error for a
    /// `thingName` on the shadow-document route — while a route that addresses no resource by
    /// a name the model bounds has no such refusal and stays this plane's 404. The rows span
    /// every operation of both members and the operations the rule leaves alone.
    #[test]
    fn each_route_refuses_an_empty_label_as_the_member_it_binds() {
        let client_id = |operation| {
            (
                operation,
                Some(StatedRefusal::of(
                    400,
                    crate::service::input_validation::INVALID_REQUEST_EXCEPTION,
                    crate::state::CLIENT_ID_NOT_VALID,
                )),
            )
        };
        let absent_thing = |operation| {
            (
                operation,
                Some(StatedRefusal::of(
                    404,
                    RESOURCE_NOT_FOUND_EXCEPTION,
                    crate::state::INVALID_THING_NAME,
                )),
            )
        };
        let rows = vec![
            client_id("DeleteConnection"),
            client_id("GetConnection"),
            client_id("ListSubscriptions"),
            client_id("SendDirectMessage"),
            absent_thing("GetThingShadow"),
            absent_thing("UpdateThingShadow"),
            absent_thing("DeleteThingShadow"),
            (
                // The listing route weighs the name rather than addressing a resource by it,
                // so it states its own sentence, which names the name it was given.
                "ListNamedShadowsForThing",
                Some(StatedRefusal::of(
                    400,
                    crate::service::input_validation::INVALID_REQUEST_EXCEPTION,
                    &crate::state::malformed_thing_name(""),
                )),
            ),
            // The `topic` label is bounded by no minimum length, so an empty one is a value
            // the member admits and the request line simply names no route.
            ("Publish", None),
            ("GetRetainedMessage", None),
        ];

        for (operation, expected) in rows {
            let stated = empty_label_refusal(operation)
                .map(|answered| StatedRefusal::of_answer(operation, answered));
            assert_eq!(
                stated, expected,
                "case {operation:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
