// SPDX-License-Identifier: CC0-1.0

//! The ONE judgement every mutating operation of this service owes an idempotency token it
//! has already served: whether the request repeating it is the SAME request.
//!
//! Every mutating operation of this service binds `clientToken` to `ClientToken`, the member
//! the model marks `@idempotencyToken` and documents as "A unique, case-sensitive identifier
//! to ensure that the API request completes no more than one time. … If this token matches a
//! previous request, the service ignores the request, but doesn't return an error." A token
//! therefore binds to the request it was first served for, and two things follow:
//!
//! * a repeat of that request performs no second mutation and is answered from what the
//!   first call left behind — which each operation answers from its own plane's record of
//!   what the token produced (`crate::state`'s `replayed_*` readings); and
//! * a repeat carrying the same token with DIFFERENT parameters asks for a mutation this
//!   service never performed under that token. "The service ignores the request" would
//!   apply one request under another's token, so it is refused instead — which is this
//!   module.
//!
//! # Why the service layer
//!
//! The judgement is the same for every operation that takes a token, and it is about the
//! REQUEST rather than about any one resource: nothing of the operation is needed beyond
//! its name, whether its input binds `clientToken`, and the bytes the caller sent. Taking it
//! here means one statement of it rather than one per operation, and it is taken where the
//! request is still in hand — the handler is handed the built input, from which the body as
//! sent cannot be recovered. [`crate::state::client_token_requests`] holds the record; this
//! module reads the request and words the refusal.
//!
//! What is remembered is a digest of the request and never the request itself, taken by the
//! tree's one stable digest (`service_common::document_fingerprint`), and only for a call
//! this service ANSWERED SUCCESSFULLY: a request that was refused performed no mutation, so
//! its token binds to nothing.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_types::Document;
use ::serde_json::Value;

/// The member every operation of this service carries its idempotency token in, both as a
/// body member and — on the deletes the model binds it as `@httpQuery` on — as a query
/// parameter (`smithy_query(query="operation", operation="DeleteBrowserProfile")`).
const CLIENT_TOKEN_MEMBER: &str = "clientToken";

/// The error a repeat under one token with other parameters is refused with, and the status
/// the protocol gives it.
///
/// `ConflictException` (HTTP 409) is modelled by every operation of this service that binds
/// `clientToken`, and the collision IS a conflict: the token already stands for another
/// request.
const CONFLICT_EXCEPTION: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The operation whose recorded refusal of this collision is the modelled
/// `ValidationException` (HTTP 400) instead: `DeleteDatasetExamples`, whose reuse of a token
/// against another set of example ids the issue's recording reports as a validation failure.
const VALIDATION_EXCEPTION_OPERATIONS: &[&str] = &["DeleteDatasetExamples"];
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// What a refused repeat is told: this service family's own sentence for an idempotency
/// token spent on another request, around the resource the token already stands for — the
/// one thing a client catching the conflict can resolve it against.
///
/// Fixed text around that one variable part, which is taken from this service's STATE (the
/// record the token's first call left, [`crate::state`]'s `client_token_resource`) or, for an
/// operation that keeps no such record, from the resource the request's own route addresses
/// ([`addressed_resource`]). The token itself is not echoed and nothing else of the earlier
/// request is disclosed. The AgentCore DATA plane states the same sentence for the same
/// collision (`client_token_conflict_message` in its own state), so one endpoint's two planes
/// word it alike.
fn mismatch_message(resource_id: &str) -> String {
    format!(
        "Same client token used with different request parameters for resource id: {resource_id}"
    )
}

/// What a repeat is told when neither the token's own record nor the route names a resource
/// — an operation that keeps no record of what its token produced and whose route addresses
/// no resource of its own (`CreateWorkloadIdentity`, `CreateConsentPortal` and the token
/// vault's credential-provider creates are this service's only such operations). The clause
/// a sentence has no value for is left off rather than filled with an invented one.
const MISMATCH_WITHOUT_RESOURCE: &str =
    "Same client token used with different request parameters";

/// One request that carries an idempotency token: the token, the digest of everything else
/// the request asked for, and the resource its route addresses.
pub(super) struct TokenedRequest {
    /// The token the request carried, as the caller spelled it — `ClientToken` is "a unique,
    /// case-sensitive identifier", so it is compared exactly.
    token: String,
    /// The digest of the request under that token: its method, the resource its route
    /// addressed, the query it carried and the body it carried, with the token itself left
    /// out of the mixing on both sides.
    digest: String,
    /// The resource the route addresses, for an operation whose own record does not name
    /// what its token produced ([`addressed_resource`]).
    addressed: Option<String>,
}

/// `req`'s idempotency token and request digest, or `None` when the operation whose input is
/// `input_schema` binds no `clientToken` at all or this request carries none — in which case
/// there is nothing for a later request to repeat.
pub(super) fn tokened(req: &RtRequest, input_schema: &Schema) -> Option<TokenedRequest> {
    if !binds_client_token(input_schema) {
        return None;
    }
    let query = ::service_common::request_query(req.uri());
    let body: Option<Value> = ::serde_json::from_slice(req.body().bytes().unwrap_or_default()).ok();
    let token = query
        .and_then(|query| ::service_common::query_parameter(query, CLIENT_TOKEN_MEMBER))
        .map(ToString::to_string)
        .or_else(|| {
            body.as_ref()
                .and_then(|body| body.get(CLIENT_TOKEN_MEMBER))
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })?;
    Some(TokenedRequest {
        token,
        digest: digest_of(req.method(), req.uri(), query, body.as_ref()),
        addressed: addressed_resource(req.uri(), input_schema),
    })
}

/// The resource the request's ROUTE addresses: the path segment at the LAST `@httpLabel` of
/// the operation's modelled `@http` URI, which for every route of this service that carries
/// one is the resource the call is about — the child for a route that names a parent and a
/// child, the resource itself for a route that names one. `None` for a route that carries no
/// label at all (a create addressed at its family's collection), which addresses no resource
/// of its own.
///
/// Read off the template and the request together, so no handler has to pass it: the
/// template says WHICH segment names the resource and the request carries the value.
fn addressed_resource(uri: &str, input_schema: &Schema) -> Option<String> {
    let template = input_schema.http().map(|http| http.uri())?;
    let index = template
        .split('/')
        .enumerate()
        .filter(|(_, segment)| segment.starts_with('{') && segment.ends_with('}'))
        .map(|(index, _)| index)
        .last()?;
    ::service_common::uri_path(uri)
        .split('/')
        .nth(index)
        .map(::service_common::percent_decode_path_label)
        .filter(|carried| !carried.is_empty())
}

/// How this service answers `req` when the token it carries already stands for a DIFFERENT
/// request to `operation`, and `None` when it stands for this one or for nothing yet.
pub(super) fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operation: &'static str,
    request: &TokenedRequest,
) -> Option<RtResponse> {
    let state = crate::state::service_state(engine)?;
    let (differs, resource) = {
        let store = state.lock();
        (
            store.client_token_requests.differs(
                operation,
                Some(request.token.as_str()),
                &request.digest,
            ),
            store.client_token_resource(operation, &request.token),
        )
    };
    differs.then(|| refused(operation, resource.or_else(|| request.addressed.clone())))
}

/// Record the request `request`'s token was served for, once `operation` ANSWERED it: a
/// refused call performed no mutation, so its token binds to nothing and a later request may
/// still use it.
pub(super) fn remember<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operation: &'static str,
    request: &TokenedRequest,
    status: u16,
) {
    if !(200..300).contains(&status) {
        return;
    }
    let Some(state) = crate::state::service_state(engine) else {
        return;
    };
    state.lock().client_token_requests.remember(
        operation,
        Some(request.token.as_str()),
        &request.digest,
    );
}

/// Whether the operation whose input is `input_schema` binds `clientToken` at all.
fn binds_client_token(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .any(|member| member.member_name() == Some(CLIENT_TOKEN_MEMBER))
}

/// The digest two requests are told apart by: the method, the resource the route addressed,
/// the query as sent and the body as sent — with the token left out of both, since the token
/// is what the digest is keyed BY and not part of what it keyed.
///
/// The mixing is the tree's one stable document digest, so a body's member ORDER and the
/// whitespace the wire carried are no part of it: two spellings of one request digest alike,
/// which is what makes a retried call a replay rather than a conflict.
fn digest_of(method: &str, uri: &str, query: Option<&str>, body: Option<&Value>) -> String {
    let path = ::service_common::uri_path(uri).to_string();
    let query = query.map(without_token).unwrap_or_default();
    let document = body.map_or(Document::Null, |body| {
        // The crate's ONE reading of a JSON value as a document, so the digest of a request
        // body and the storage of a dataset example cannot disagree about a number's kind.
        crate::state::datasets::json_to_document(&without_token_member(body))
    });
    ::service_common::document_fingerprint::document_fingerprint(
        &[method, &path, &query],
        &document,
    )
}

/// `query` with the `clientToken` parameter dropped, the remaining parameters in the order
/// the request wrote them.
fn without_token(query: &str) -> String {
    query
        .split('&')
        .filter(|pair| {
            pair.split_once('=')
                .map_or(*pair != CLIENT_TOKEN_MEMBER, |(name, _)| {
                    name != CLIENT_TOKEN_MEMBER
                })
        })
        .collect::<Vec<&str>>()
        .join("&")
}

/// `body` with its top-level `clientToken` member dropped, and every other value untouched.
fn without_token_member(body: &Value) -> Value {
    let Value::Object(members) = body else {
        return body.clone();
    };
    Value::Object(
        members
            .iter()
            .filter(|(name, _)| name.as_str() != CLIENT_TOKEN_MEMBER)
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    )
}

/// The refusal itself, in this service's ONE `restJson1` error envelope
/// ([`super::mcp::aws_error`]): the `__type` a client branches on, the header the protocol
/// carries it in, and the sentence naming the resource the token already stands for.
fn refused(operation: &str, resource_id: Option<String>) -> RtResponse {
    let (code, status) = if VALIDATION_EXCEPTION_OPERATIONS.contains(&operation) {
        (VALIDATION_EXCEPTION, VALIDATION_STATUS)
    } else {
        (CONFLICT_EXCEPTION, CONFLICT_STATUS)
    };
    let message = resource_id.map_or_else(
        || MISMATCH_WITHOUT_RESOURCE.to_string(),
        |resource_id| mismatch_message(&resource_id),
    );
    super::mcp::aws_error(status, code, &message)
}

#[cfg(test)]
mod tests {
    //! The digest's own rule, read off requests built here rather than over HTTP: the
    //! end-to-end half — which operation refuses which repeat — is
    //! `tests/all/client_token_parameter_mismatch.rs`.

    use super::*;

    use ::aws_smithy_types::body::SdkBody;

    /// One request as it arrives at this layer.
    fn request(method: &str, uri: &str, body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.set_method(method).expect("a valid method");
        req.set_uri(uri).expect("a valid uri");
        req
    }

    /// The digest of one request, read the way [`tokened`] reads it.
    fn digest(method: &str, uri: &str, body: &str) -> String {
        let req = request(method, uri, body);
        let query = ::service_common::request_query(req.uri());
        let parsed: Option<Value> = ::serde_json::from_str(body).ok();
        digest_of(req.method(), req.uri(), query, parsed.as_ref())
    }

    /// RULE: two calls digest alike exactly when they ask for the same thing. The token
    /// itself is no part of the digest, member order and whitespace are no part of a
    /// JSON value, and everything a caller chose — the route, the query, each member's
    /// value and an array's own order — is.
    #[test]
    fn two_requests_digest_alike_exactly_when_they_ask_for_the_same_thing() {
        let baseline = digest(
            "POST",
            "/harnesses",
            r#"{"clientToken":"a","harnessName":"one","hooks":["x","y"],"maxTokens":4}"#,
        );
        // (case, the request, whether it asks for the same thing as the baseline)
        let rows: [(&str, (&str, &str, &str), bool); 8] = [
            (
                "the very same bytes",
                (
                    "POST",
                    "/harnesses",
                    r#"{"clientToken":"a","harnessName":"one","hooks":["x","y"],"maxTokens":4}"#,
                ),
                true,
            ),
            (
                "another token, every other member the same",
                (
                    "POST",
                    "/harnesses",
                    r#"{"clientToken":"zz","harnessName":"one","hooks":["x","y"],"maxTokens":4}"#,
                ),
                true,
            ),
            (
                "the members in another order, with whitespace",
                (
                    "POST",
                    "/harnesses",
                    "{ \"maxTokens\" : 4 , \"hooks\" : [ \"x\" , \"y\" ] , \
                     \"harnessName\" : \"one\" , \"clientToken\" : \"a\" }",
                ),
                true,
            ),
            (
                "one member's value changed",
                (
                    "POST",
                    "/harnesses",
                    r#"{"clientToken":"a","harnessName":"two","hooks":["x","y"],"maxTokens":4}"#,
                ),
                false,
            ),
            (
                "a member dropped",
                (
                    "POST",
                    "/harnesses",
                    r#"{"clientToken":"a","harnessName":"one","hooks":["x","y"]}"#,
                ),
                false,
            ),
            (
                "an array's own order reversed",
                (
                    "POST",
                    "/harnesses",
                    r#"{"clientToken":"a","harnessName":"one","hooks":["y","x"],"maxTokens":4}"#,
                ),
                false,
            ),
            (
                "a number sent as the text of itself",
                (
                    "POST",
                    "/harnesses",
                    r#"{"clientToken":"a","harnessName":"one","hooks":["x","y"],"maxTokens":"4"}"#,
                ),
                false,
            ),
            (
                "another route, the same body",
                (
                    "POST",
                    "/harnesses/other",
                    r#"{"clientToken":"a","harnessName":"one","hooks":["x","y"],"maxTokens":4}"#,
                ),
                false,
            ),
        ];
        for (case, (method, uri, body), same) in rows {
            let actual = digest(method, uri, body);
            assert_eq!(
                actual == baseline,
                same,
                "case {case:?}: expected the digest to {} the baseline, got {actual:?} \
                 against {baseline:?}",
                if same { "match" } else { "differ from" }
            );
        }
    }

    /// RULE: a token carried in the QUERY is read there and left out of the digest too, so
    /// a delete that repeats its token with another resource is told apart from one that
    /// repeats the very same call.
    #[test]
    fn a_query_token_is_read_and_left_out_of_the_digest() {
        let rows: [(&str, &str, bool); 3] = [
            (
                "the same resource under another token",
                "/browser-profiles/p-0123456789?clientToken=second",
                true,
            ),
            (
                "the same resource with the token first in the query",
                "/browser-profiles/p-0123456789?clientToken=first",
                true,
            ),
            (
                "another resource under the same token",
                "/browser-profiles/q-0123456789?clientToken=first",
                false,
            ),
        ];
        let baseline = digest("DELETE", "/browser-profiles/p-0123456789?clientToken=first", "");
        for (case, uri, same) in rows {
            let actual = digest("DELETE", uri, "");
            assert_eq!(
                actual == baseline,
                same,
                "case {case:?}: expected the digest to {} the baseline, got {actual:?} \
                 against {baseline:?}",
                if same { "match" } else { "differ from" }
            );
        }
    }
}
