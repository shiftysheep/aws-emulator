// SPDX-License-Identifier: CC0-1.0

//! Which member of an error body this service reports a failure's text in: `Message`.
//!
//! # The rule
//!
//! Every error shape this model declares carries its detail text in a member spelled `Message`,
//! and none of them declares a `@jsonName`
//! (`smithy_query(query="shape",shape="AccessDeniedException,ConflictException,CoreNetworkPolicyException,InternalServerException,ResourceNotFoundException,ServiceQuotaExceededException,ThrottlingException,ValidationException")`);
//! a `restJson1` member with no `@jsonName` goes on the wire under its Smithy name. So
//! `Message` is where one of this service's errors carries its text, WHATEVER layer produced
//! it:
//!
//! ```json
//! HTTP/1.1 400 Bad Request
//! content-type: application/json
//!
//! {"__type":"ValidationException","Message":"Invalid value for 'sseConnectId': must match sse-connect-<17hex>"}
//! ```
//!
//! An error a HANDLER returns is serialized from the model's own shape, so it already carries
//! that member. The body the FRAMEWORK renders for a request it refused BEFORE any handler ran
//! does not: that body is built from a synthetic shape whose own member is spelled `message`,
//! and the JSON error renderer writes that spelling even when the service names one of its
//! MODELLED error shapes as the code — which `crate::service::EmulatedService::override_refusal`
//! does for every constraint refusal, naming `ValidationException`. A client, or an SDK
//! deserializing the modelled exception that code names, then finds no `Message` member at all
//! and surfaces the refusal with no text, though its status and its code are right.
//!
//! This layer therefore reports that text in `Message` on every error body one of this service's
//! operations answers whose `__type` names one of those shapes, wherever it was produced. The
//! renaming itself is `service-common`'s, so this file states only the two member names and the
//! shapes the rule covers.
//!
//! # What is deliberately left alone
//!
//! The status, the `__type` discriminator, the `x-amzn-errortype` header, every other member and
//! the whole success path; a body that already carries `Message` — every error a handler
//! serialized — is returned untouched; and a failure whose class this model does NOT declare
//! keeps the member the framework wrote its text in, because the rename is keyed on the modelled
//! shapes. That last part is what the FRONT DOOR's own refusal depends on: it answers
//! `UnauthorizedException`, a shape this model declares nowhere, under a lowercase `message`
//! member, and which member carries the sentence is part of what tells a client which layer
//! answered ([`super::front_door`]). The scaffold's 501 and a transport failure detected up
//! front are outside the set for the same reason.
//!
//! # Where this service takes it
//!
//! The structural home for the rule is the framework's error renderer, which writes the
//! synthetic shape's `message` for every service; that renderer is in the agent-immutable
//! `vendor/` tree, so this service states it at the one seam that can see a whole rendered
//! response — the operation `Service::override_operation` hands back, which is also where this
//! service already serves the page-size fronts, so [`ServedAnswers`] is the one place every
//! answer of every operation passes through.

use std::collections::HashMap;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The body member this service's errors carry their text in — the member name every error
/// shape in the model declares; see the module header for the `smithy_query` call it comes
/// from.
const MODELLED_MESSAGE_MEMBER: &str = "Message";

/// The body member the FRAMEWORK's own refusal renderer writes that text in: the member of the
/// synthetic shape it builds a pre-handler refusal from.
const RENDERED_MESSAGE_MEMBER: &str = "message";

/// Every error shape this model declares, by the wire code (`__type`) it renders under — the
/// same `smithy_query` call the module header cites, which is where this list comes from and
/// the only thing that may extend it.
///
/// The rename is keyed on THIS set rather than on the status, so a failure whose class this
/// service does not model keeps the member the layer that answered it wrote its text in.
const MODELLED_ERROR_SHAPES: [&str; 8] = [
    "AccessDeniedException",
    "ConflictException",
    "CoreNetworkPolicyException",
    "InternalServerException",
    "ResourceNotFoundException",
    "ServiceQuotaExceededException",
    "ThrottlingException",
    "ValidationException",
];

/// `resp` as this service answers it: a modelled error body whose text is in its `Message`
/// member, through the one renaming `service-common` states for every service whose wire
/// member differs from the one a layer wrote.
#[must_use]
pub(crate) fn with_modelled_message_member(resp: RtResponse) -> RtResponse {
    ::service_common::error_detail_member::with_renamed_detail_member(
        resp,
        &MODELLED_ERROR_SHAPES,
        RENDERED_MESSAGE_MEMBER,
        MODELLED_MESSAGE_MEMBER,
    )
}

/// Serves the operation this service names for a request exactly as it would be served
/// otherwise, then states the two rules this service's answers carry over the one the framework
/// rendered: the member a failure's text travels in ([`with_modelled_message_member`]) and the
/// form its error shape is named in ([`super::error_shape_locator`]).
///
/// It holds no operation of its own and makes no routing decision: the operation it delegates
/// to is the page-size front this service serves that listing through
/// ([`super::page_size_bounds`]) where there is one, and otherwise the one the service's own
/// routing table names, so the framework keeps owning the whole deserialize -> validate ->
/// handle -> serialize sequence and every status, shape and sentence it answers with. ONE
/// wrapper covers every operation, and it is the one place each of their responses passes
/// through — a success included, which the renaming returns byte for byte.
pub(crate) struct ServedAnswers {
    /// The front that answers a page size outside the bound its listing enforces in the
    /// modelled `ValidationException`, one per listing whose page-size refusal this service
    /// words itself — see [`super::page_size_bounds`]. Held here because this wrapper is what
    /// serves every operation, so the front has to be reachable from it.
    page_size_front: HashMap<&'static str, Box<dyn ErasedOperation>>,
}

impl ServedAnswers {
    /// Serve every operation, with the listings in `page_size_front` served through their own
    /// front first.
    pub(crate) fn new(page_size_front: HashMap<&'static str, Box<dyn ErasedOperation>>) -> Self {
        Self { page_size_front }
    }
}

impl ErasedOperation for ServedAnswers {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let definition = svc.definition();
            let Some(routing_key) = super::named_operation(definition, req) else {
                // Unreachable through an `override_operation` that claims a request only when
                // this service names an operation for it; answered as the framework answers an
                // unroutable request rather than guessed at.
                return definition.routing_error_response(req);
            };
            let serving = self
                .page_size_front
                .get(routing_key)
                .map(::std::convert::AsRef::as_ref)
                .or_else(|| definition.routing_table().get(routing_key));
            let served = match serving {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => definition.routing_error_response(req),
            };
            let answered = with_modelled_message_member(served);
            super::error_shape_locator::with_bare_error_shape(answered)
        })
    }

    /// `None` is "defer to the modelled operation the routing key names" — which is the
    /// operation this wrapper delegates to, so its model-declared schemes decide and wrapping
    /// cannot weaken them.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

#[cfg(test)]
mod tests {
    use aws_smithy_types::body::SdkBody;
    use serde_json::Value;

    use super::*;

    /// A response at `status` carrying `body`.
    fn response(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body),
        )
    }

    /// The body of `resp` as JSON.
    fn decoded(resp: &RtResponse) -> Value {
        serde_json::from_slice(resp.body().bytes().expect("an in-memory body"))
            .expect("the body is JSON")
    }

    /// RULE: one row per error shape this model declares — a refusal the framework rendered
    /// under each of the codes this service can name — so the member is a property of the
    /// error envelope rather than of one recorded body.
    #[test]
    fn every_modelled_error_body_reports_its_text_in_the_message_member() {
        for code in MODELLED_ERROR_SHAPES {
            let text = format!("{code} states its own sentence");
            let body = format!(r#"{{"__type":"{code}","message":"{text}"}}"#);
            let answered = with_modelled_message_member(response(400, &body));
            let document = decoded(&answered);
            assert_eq!(
                document.get(MODELLED_MESSAGE_MEMBER).and_then(Value::as_str),
                Some(text.as_str()),
                "case {code:?}: expected the text in {MODELLED_MESSAGE_MEMBER}, got {document}"
            );
            assert!(
                document.get(RENDERED_MESSAGE_MEMBER).is_none(),
                "case {code:?}: the text must be carried under ONE member, got {document}"
            );
            assert_eq!(
                document.get("__type").and_then(Value::as_str),
                Some(code),
                "case {code:?}: the discriminator must survive the rename, got {document}"
            );
        }
    }

    /// RULE: a body this rule does not own is answered byte for byte as its renderer wrote it —
    /// a success, the front door's own refusal, the scaffold's 501, and a body that already
    /// carries the modelled member.
    #[test]
    fn a_body_this_rule_does_not_own_is_answered_unchanged() {
        // (case, status, the body)
        let rows: &[(&str, u16, &str)] = &[
            (
                "a success whose own members are not an error's",
                200,
                r#"{"SseConnect":{"SseConnectId":"sse-connect-0123456789abcdef0"}}"#,
            ),
            (
                "the front door's refusal, a class this model does not declare",
                401,
                r#"{"message":"Unauthorized"}"#,
            ),
            (
                "the scaffold's 501, another class this model does not declare",
                501,
                r#"{"__type":"NotImplemented","message":"not implemented in this emulator"}"#,
            ),
            (
                "a modelled error a handler already serialized",
                404,
                r#"{"__type":"ResourceNotFoundException","Message":"SSE connect not found.","ResourceId":"sse-connect-0123456789abcdef0"}"#,
            ),
        ];

        for (case, status, body) in rows {
            let answered = with_modelled_message_member(response(*status, body));
            assert_eq!(
                answered.body().bytes().expect("an in-memory body"),
                body.as_bytes(),
                "case {case:?}: expected the body unchanged"
            );
        }
    }
}
