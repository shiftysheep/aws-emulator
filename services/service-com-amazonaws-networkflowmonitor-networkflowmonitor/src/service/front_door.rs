// SPDX-License-Identifier: CC0-1.0

//! What this service answers from the REQUEST LINE alone, before the request is deserialized
//! or routed to the operation its URI names.
//!
//! Two refusals are decided here rather than behind the door, because neither is a statement
//! about a value the model declares:
//!
//! - **An over-long request target.** The front door serves a request target of at most
//!   [`MAX_REQUEST_URI_BYTES`]; a longer one is answered [`URI_TOO_LONG_STATUS`]
//!   ([`URI_TOO_LONG_MESSAGE`], under [`URI_TOO_LONG_SHAPE`]) whatever route it addresses and
//!   whatever the operation behind that route would have made of it. A member whose value
//!   travels in the path therefore reaches that ceiling before its own `@length` does, which
//!   is why a 2049-byte `resourceArn` is answered here and not as a member-length violation.
//! - **A tagging `resourceArn` the layer will not look anything up for.** The ARN-addressed
//!   tagging surface — `TagResource`, `UntagResource` and `ListTagsForResource`, every one of
//!   them bound to `/tags/{resourceArn}` whose only identifier is an `Arn`
//!   (`smithy_query(query="operation",operation="TagResource,UntagResource,ListTagsForResource")`)
//!   — addresses resources of THIS service, so it reads the value's ARN SYNTAX and its VENDOR
//!   field before anything else: a value it cannot read as an ARN, and an ARN naming another
//!   vendor, are faults in the request itself. Both are refused before the member's own
//!   constraints are applied and before the store is asked to resolve anything, under the
//!   tagging layer's bad-request class and in that layer's own wordings
//!   ([`unusable_resource_arn`]), which name the vendor expected and nothing of the ARN they
//!   were handed.
//!
//! The ORDER is what the two rules mean: the target's length is read before anything is
//! parsed out of it, and the ARN's syntax and vendor before any constraint the model puts on
//! the member and before the store is asked to resolve it. So an ARN of another vendor is
//! reported as the wrong ARN (the client's own bug) rather than as a resource that is not
//! there (404, which tells a reconciling client to retry or recreate), and an over-long
//! target as a request that cannot be served at all.
//!
//! # The identities these refusals answer under
//!
//! Neither is a shape this service's model declares, and that is the point: each is the
//! identity of the layer that decided it. An over-long request target is the HTTP layer's own
//! class ([`URI_TOO_LONG_SHAPE`]). The tagging surface's refusals are the TAGGING layer's,
//! which the fleet keeps in one place (`service_common::tagging_refusal`): its bad-request
//! class here, for a value it will not look anything up for, and its not-found class for an
//! ARN that resolves to no resource, which the three handlers raise through the channel that
//! carries it ([`crate::scaffolded::Scaffolded::tagging`]). Nothing of either — no code, no
//! status, no sentence — is spelled in this crate. The distinction is client-visible, because
//! `restJson1` resolves the error SHAPE from `x-amzn-errortype`: an SDK unmarshals a modelled
//! `ResourceNotFoundException` into a typed error and one of these into a generic service
//! error, so a caller's `catch ResourceNotFoundException` fires on a resource read and not on
//! a tag call.
//!
//! The vendor refusal is rendered by the framework's own refusal renderer, with this door
//! supplying the class and the sentence: the envelope, the media type and the header a
//! `restJson1` client resolves a shape from are then the ones every other refused request of
//! this service carries. The over-long target is the one answer built here, because its
//! status is the HTTP layer's rather than the protocol's and no renderer of the protocol
//! answers it. The id of the request is reported on both by the layer that reports it on
//! every answer ([`super::sdk_envelope`]).
use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_schema_server::ProtocolError;
use ::aws_smithy_types::body::SdkBody;
use ::service_common::error_type_locator::ERROR_TYPE_HEADER;
use ::service_common::tagging_refusal::{TAG_BAD_REQUEST_ERROR_CODE, TAG_BAD_REQUEST_MESSAGE};
use ::service_common::validation_message::expected_vendor;
use ::smithy_server_runtime::{Refused, Service};

/// The media type a JSON answer of this `restJson1` service announces.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The longest request target — the path and the query string it carries — this service's
/// front door serves, in bytes.
///
/// RECORDED: a tagging URI carrying a 2049-character `resourceArn` is answered
/// [`URI_TOO_LONG_STATUS`] while every ARN this service mints (a scope's, a monitor's, a
/// performance monitor's: well under a hundred characters) is served, so the ceiling sits
/// between them and at the round number the recorded pair brackets. A path-bound member
/// therefore cannot reach its own `@length` maximum through the URI — `Arn`'s is 2048, which
/// no percent-encoded tagging target can carry inside this ceiling — and that is the
/// behaviour, not an accident of it: the front door answers first.
///
/// It is a per-service ceiling: the front door in front of another service admits what THAT
/// door admits (`service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice`'s edge admits
/// CloudFront's 8,192), so only the measurement is shared
/// ([`::service_common::request_target_bytes`]).
pub const MAX_REQUEST_URI_BYTES: usize = 2048;

/// The status a request target longer than [`MAX_REQUEST_URI_BYTES`] is answered with: the
/// HTTP status for exactly that condition.
const URI_TOO_LONG_STATUS: u16 = 414;

/// The whole sentence that answer carries — fixed text, naming nothing of the target it
/// refused.
pub const URI_TOO_LONG_MESSAGE: &str = "Request URI too long";

/// The identity it names: the exception class an AWS front end reports an over-long request
/// URI in, which is the same one the API Gateway endpoint of this emulator answers that
/// condition with
/// (`service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke/gateway_refusal.rs`,
/// over the same fixed sentence and the same 414) rather than a second name for one
/// HTTP-layer condition.
const URI_TOO_LONG_SHAPE: &str = "RequestURITooLongException";

/// The member the ARN-addressed tagging surface takes its resource ARN in, as the model
/// spells it in the URI its three operations share.
const RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// The input schemas of the three operations that surface is: the model's own `@http`
/// bindings — the URI they share and the method each binds — are read off these, so the
/// surface this door recognises is the one the model declares and no path or verb is spelled
/// here.
const TAGGING_SURFACE: [&::aws_smithy_schema::Schema; 3] = [
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
];

/// This front door's answer to `req`, or `None` when the request may reach the operation its
/// route names.
#[must_use]
pub fn refusal(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    if over_long_request_target(req.uri()) {
        return Some(uri_too_long_response());
    }
    let resource_arn = tagging_resource_arn(req)?;
    let sentence = unusable_resource_arn(&resource_arn)?;
    Some(bad_request_response(svc, req, sentence))
}

/// The sentence the tagging layer refuses `resource_arn` with before it looks anything up, or
/// `None` for one it will look up.
///
/// Two things it decides from the value alone: a value it cannot read as an ARN at all earns
/// that layer's syntax sentence, and an ARN whose VENDOR field names another service earns the
/// sentence naming the vendor expected — this service's own ARN namespace — because such an
/// ARN can name no resource of THIS service however the account changes.
///
/// The ARN is read through the fleet's ONE parse ([`::service_common::arn::parse`]), so this
/// service agrees with every other one answering that layer about what an ARN is, and both
/// sentences are that layer's own — the same pair
/// `service-com-amazonaws-cloudextensions-controlplane`'s `foreign_resource_arn` answers,
/// rather than a second reading of either.
fn unusable_resource_arn(resource_arn: &str) -> Option<String> {
    match ::service_common::arn::parse(resource_arn) {
        None => Some(TAG_BAD_REQUEST_MESSAGE.to_string()),
        Some(arn) => (arn.vendor != crate::state::ARN_SERVICE)
            .then(|| expected_vendor(crate::state::ARN_SERVICE)),
    }
}

/// Whether this door would refuse a request for the length of its target alone.
///
/// Read here and by the seam that answers a request which reached NO operation of this model
/// ([`Service::override_routing_error`]), so the door cannot be shut for the routes the model
/// binds and open for a method it does not: the target's length is decided before any route
/// is looked at, which is the whole of what this rule says.
#[must_use]
pub fn over_long_request_target(uri: &str) -> bool {
    ::service_common::request_target_bytes(uri) > MAX_REQUEST_URI_BYTES
}

/// The answer to a request target this door will not serve: the HTTP layer's own status,
/// class and fixed sentence.
///
/// Built here rather than through the framework's renderer because that renderer takes the
/// status from the PROTOCOL, and this status is the HTTP layer's: no refusal the protocol
/// renders carries it. The envelope is the one every JSON failure of this service carries —
/// the media type, the sentence under the member a JSON error states its detail in, and the
/// class in both places such a failure names one.
#[must_use]
pub fn uri_too_long_response() -> RtResponse {
    let body = ::serde_json::json!({ "__type": URI_TOO_LONG_SHAPE, "message": URI_TOO_LONG_MESSAGE });
    let status = StatusCode::try_from(URI_TOO_LONG_STATUS)
        .expect("the front door's refusal status is a constant");
    let mut response = RtResponse::new(status, SdkBody::from(body.to_string()));
    let headers = response.headers_mut();
    headers.insert("content-type", JSON_CONTENT_TYPE);
    headers.insert(ERROR_TYPE_HEADER, URI_TOO_LONG_SHAPE);
    response
}

/// The answer to a tagging `resourceArn` this layer will not look anything up for: that
/// layer's bad-request class, carrying the sentence it decided ([`unusable_resource_arn`]),
/// rendered in this service's own refusal envelope.
///
/// Rendered through the framework's refusal renderer, which this door hands the class and the
/// sentence: a request refused before any handler ran is a refusal the protocol renders, so
/// the status, the envelope, the media type and the header a `restJson1` client resolves a
/// shape from are the ones every other refused request of this service carries — and are not
/// restated here. The violation list is EMPTY because the fault is not one of a constraint
/// the model declares: what is wrong with the value is the ARN's syntax or the resource it
/// names, neither of which any clause of the model states, so the renderer's own wording is
/// replaced whole.
fn bad_request_response(svc: &dyn Service, req: &RtRequest, sentence: String) -> RtResponse {
    svc.definition().refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: TAG_BAD_REQUEST_ERROR_CODE.to_string(),
            message: crate::state::refusal_message(sentence),
        }),
        req,
    )
}

/// The `resourceArn` a request to the ARN-addressed tagging surface carries, or `None` for a
/// request to any other route of this service — including one whose METHOD the model binds to
/// no operation of that surface, which stays the framework's own routing failure.
///
/// The route, the methods and the label's position are read off the model's own `@http`
/// bindings — the one URI all three tagging operations are bound to, and the method each of
/// them binds — so the surface this rule covers is the surface the model declares, and the
/// label is decoded exactly as the codec behind the door decodes it
/// ([`::service_common::percent_decode_path_label`]).
fn tagging_resource_arn(req: &RtRequest) -> Option<String> {
    let pattern = TAGGING_SURFACE
        .first()?
        .http()
        .map(::aws_smithy_schema::traits::HttpTrait::uri)?;
    let path = ::service_common::request_path(req.uri());
    if !::service_common::path_matches_http_uri(pattern, path) {
        return None;
    }
    let addressed = TAGGING_SURFACE.iter().any(|schema| {
        schema.http().is_some_and(|binding| {
            binding.uri() == pattern && binding.method().eq_ignore_ascii_case(req.method())
        })
    });
    if !addressed {
        return None;
    }
    let index = label_position(pattern, RESOURCE_ARN_MEMBER)?;
    ::service_common::nth_path_segment(path, index).map(::service_common::percent_decode_path_label)
}

/// Which path segment of `pattern` carries the `@httpLabel` member `member`.
fn label_position(pattern: &str, member: &str) -> Option<usize> {
    let placeholder = format!("{{{member}}}");
    pattern
        .split('?')
        .next()
        .unwrap_or(pattern)
        .trim_matches('/')
        .split('/')
        .position(|segment| segment == placeholder)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which `resourceArn` this layer refuses before any lookup, and with which sentence.
    ///
    /// The rows span what the rule generalises over: a value that is no ARN at all, one
    /// missing a field the form requires, one whose vendor field is empty, ARNs of another
    /// vendor differing in partition and in which fields they leave empty, and ARNs of THIS
    /// vendor — which are looked up rather than refused, whichever partition, Region and
    /// account they name.
    #[test]
    fn the_layer_refuses_only_what_it_decides_from_the_value() {
        let vendor = expected_vendor(crate::state::ARN_SERVICE);
        // (case, the value a caller sent, the sentence the layer answers)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a value that is no ARN at all",
                "not-an-arn-at-all",
                Some(TAG_BAD_REQUEST_MESSAGE),
            ),
            (
                "a value stopping before the fields an ARN carries",
                "arn:aws",
                Some(TAG_BAD_REQUEST_MESSAGE),
            ),
            ("the empty value", "", Some(TAG_BAD_REQUEST_MESSAGE)),
            (
                "an ARN whose vendor field is empty",
                "arn:aws:::::resource/whatever",
                Some(TAG_BAD_REQUEST_MESSAGE),
            ),
            (
                "an ARN naming no resource",
                "arn:aws:networkflowmonitor:us-west-2:000000000000:",
                Some(TAG_BAD_REQUEST_MESSAGE),
            ),
            (
                "another vendor, every optional field empty",
                "arn:aws:nfm:::m/qqq",
                Some(&vendor),
            ),
            (
                "another vendor, fully qualified",
                "arn:aws:ec2:us-west-2:000000000000:vpc/vpc-1",
                Some(&vendor),
            ),
            (
                "another vendor in another partition",
                "arn:aws-cn:ec2:cn-north-1:000000000000:vpc/vpc-1",
                Some(&vendor),
            ),
            (
                "this vendor, fully qualified",
                "arn:aws:networkflowmonitor:us-west-2:000000000000:monitor/m",
                None,
            ),
            (
                "this vendor in another partition",
                "arn:aws-cn:networkflowmonitor:cn-north-1:000000000000:scope/s",
                None,
            ),
            (
                "this vendor with no Region and no account",
                "arn:aws:networkflowmonitor:::monitor/m",
                None,
            ),
        ];
        for (case, value, expected) in rows {
            let read = unusable_resource_arn(value);
            assert_eq!(
                read.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// The label's position is read off the model's own URI pattern, whichever segment the
    /// placeholder sits in.
    #[test]
    fn the_label_is_found_where_the_pattern_puts_it() {
        // (case, the pattern, the segment index the member's value travels in)
        let rows = [
            ("the tagging surface's own URI", "/tags/{resourceArn}", Some(1)),
            ("a leading label", "/{resourceArn}/tags", Some(0)),
            ("a pattern carrying a query", "/tags/{resourceArn}?x=1", Some(1)),
            ("a pattern binding another member", "/monitors/{monitorName}", None),
        ];
        for (case, pattern, expected) in rows {
            let read = label_position(pattern, RESOURCE_ARN_MEMBER);
            assert_eq!(
                read, expected,
                "case {case:?}: expected segment {expected:?}, got {read:?}"
            );
        }
    }
}
