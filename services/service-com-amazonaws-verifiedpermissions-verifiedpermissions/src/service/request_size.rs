// SPDX-License-Identifier: CC0-1.0

//! The bound on how large an AUTHORIZATION request's body may be.
//!
//! An authorization call carries its whole input in the request body — the
//! triple, the context and the entity slice — and the published Verified
//! Permissions quota bounds that body rather than any one of those members
//! ([`MAX_AUTHORIZATION_REQUEST_BYTES`]). A body past it is refused with the
//! `ValidationException` every operation of this service models, before the body
//! is deserialized into an input at all.
//!
//! WHY IT IS DECIDED HERE. The size is a property of the BYTES the request
//! carried, and a handler is handed the input the framework already built from
//! them; the request itself — with its body — is reached one layer out, where an
//! operation is looked up ([`crate::service`]). So the bound lives in that layer,
//! as a wrapper around the operation it bounds, and the operations that carry
//! none of the API's caller-sized payloads are not wrapped: every one of this
//! service's bounded members is already judged by its own modelled constraint.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
};

/// How many bytes an authorization request's body may carry, from the published
/// Verified Permissions quota *Authorization request size*
/// (<https://docs.aws.amazon.com/verifiedpermissions/latest/userguide/quotas.html>):
/// 1 MiB. A body of exactly this many bytes is evaluated; one byte more is
/// refused.
pub const MAX_AUTHORIZATION_REQUEST_BYTES: usize = 1024 * 1024;

/// The sentence such a refusal carries.
///
/// A CONSTANT, and entirely fixed text: the size the request carried and the
/// quota it crossed are both things the caller already knows, and neither the
/// request's own bytes nor any member of it enters the message.
pub const REQUEST_TOO_LARGE_MESSAGE: &str = "Request too large";

/// One operation, served only for a request whose body is within
/// [`MAX_AUTHORIZATION_REQUEST_BYTES`].
///
/// Wraps another [`ErasedOperation`] rather than an [`Operation`](::smithy_server_runtime::Operation):
/// the bound is on the request, so it is decided in front of everything the inner
/// operation does — including the authorization decision
/// ([`super::authorization::Gated`]) — and the inner operation is served
/// untouched for every request inside the bound.
pub struct Bounded<Inner> {
    inner: Inner,
}

impl<Inner> Bounded<Inner> {
    /// Put `inner` behind the request-size bound.
    pub fn new(inner: Inner) -> Self {
        Self { inner }
    }
}

impl<Inner: ErasedOperation> ErasedOperation for Bounded<Inner> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The body is already buffered by the time an operation is looked up, so
        // its length is read rather than measured: a streamed body reports no
        // length and is served, since there is nothing to weigh.
        let over_the_bound = req
            .body()
            .bytes()
            .is_some_and(|bytes| bytes.len() > MAX_AUTHORIZATION_REQUEST_BYTES);
        if !over_the_bound {
            return self.inner.run(svc, req, ctx);
        }
        Box::pin(async move {
            // The `&dyn ErasedServiceDefinition` is read, used and dropped before
            // anything is awaited, for the reason `Gated::run` states.
            let refusal = {
                let definition = svc.definition();
                refusal_response(definition.protocol())
            };
            refusal
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed as the
        // MODEL says for the operation it names.
        self.inner.auth_schemes()
    }
}

/// The error code a client resolves this refusal's class from, and the status the
/// model gives that shape (`httpError: 400`).
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The media type this `awsJson1_0` service renders a fault in, for the one case
/// the protocol's own serializer cannot ([`hand_built`]).
const JSON_CONTENT_TYPE: &str = "application/x-amz-json-1.0";

/// The wire answer to a request past the bound, serialized through the SAME
/// protocol a handler-returned `ValidationException` goes through, so a refusal
/// taken in this layer and one taken in a handler are indistinguishable to a
/// client.
///
/// It carries the sentence ALONE and no `fieldList`: the request is too large as
/// a whole, so there is no member of it to name
/// ([`crate::ops::InvalidInput::worded_alone`]).
#[must_use]
fn refusal_response(protocol: &dyn ServerHttpProtocol) -> RtResponse {
    let refusal = crate::ops::validation_exception([crate::ops::InvalidInput::new(
        crate::ops::paths::ENTITIES,
        REQUEST_TOO_LARGE_MESSAGE,
    )
    .worded_alone(REQUEST_TOO_LARGE_MESSAGE)]);
    protocol
        .serialize_error(
            &refusal,
            &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION_CODE,
            VALIDATION_EXCEPTION_STATUS,
        )
        .unwrap_or_else(|_| hand_built())
}

/// The one case the serializer can fail — a value it cannot render — answered as
/// the refusal it is, carrying the three things a client branches on: the status,
/// the shape in `x-amzn-errortype` and the prose member this service's model
/// declares.
#[must_use]
fn hand_built() -> RtResponse {
    let body = ::serde_json::json!({
        "__type": VALIDATION_EXCEPTION_CODE,
        "message": REQUEST_TOO_LARGE_MESSAGE,
    });
    let mut response = RtResponse::new(
        StatusCode::try_from(VALIDATION_EXCEPTION_STATUS)
            .expect("the status is a constant of this module"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", VALIDATION_EXCEPTION_CODE);
    response
}
