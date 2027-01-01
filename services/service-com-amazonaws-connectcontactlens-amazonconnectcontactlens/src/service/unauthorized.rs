// SPDX-License-Identifier: CC0-1.0

//! The refusal Amazon Connect's front door answers a request whose identifiers resolve to no
//! resource with — the ONE answer both identifier stages give, so neither can word it its own
//! way.
//!
//! # The rule
//!
//! Contact Lens is reached through Amazon Connect's own front door, which resolves the
//! identifiers a request names — the Amazon Connect instance ([`super::instance_id`]) and the
//! contact under it ([`super::contact_id`]) — to the resource the call addresses before
//! anything else looks at the request. An identifier that no resource of its type can be
//! addressed by resolves to nothing, and such a request is refused `UnauthorizedException`
//! carrying the fixed text `Unauthorized` — not as a statement about the body's `@length` or
//! `@pattern` clauses, which are never reached, and not as a statement about whether the
//! contact has a live analysis session, which is the stage behind those two.
//!
//! The refusal names NEITHER which identifier failed to resolve nor the value it carried: the
//! caller was refused, and a front door that answered which half of the address it could not
//! resolve would report what it declined to look at.

use ::aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;

/// The wire error code of that refusal. It is not a shape of this service's model — the front
/// door refuses the call before the modelled service is reached — so it is named here rather
/// than built from a modelled error.
pub(super) const UNAUTHORIZED_CODE: &str = "UnauthorizedException";

/// The whole message it carries: fixed text, interpolating nothing from the request and
/// nothing from stored state, so no identifier a caller submitted is echoed back by it.
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The status it is answered on.
///
/// The recorded evidence pins the CODE and the MESSAGE of this refusal and not its status, so
/// the status is read off the code's own class: `UnauthorizedException` carrying the fixed
/// `Unauthorized` is the refusal an AWS REST front door's authorizer answers, which is HTTP
/// 401 — the caller was refused, rather than the request's body (400), its permissions (403)
/// or the resource it named (404). It is deliberately none of the five statuses this model's
/// own errors declare, because this refusal is not one of them.
pub(super) const UNAUTHORIZED_STATUS: u16 = 401;

/// The media type this restJson1 service renders an error in
/// (`smithy_query(query="service_info")` names `restJson1` as its only protocol).
const JSON_CONTENT_TYPE: &str = "application/json";

/// The wire answer to a request whose identifiers resolved to no resource: the front door's
/// own refusal, in this service's JSON envelope, carrying the code a client branches on in
/// `x-amzn-errortype` and in the body's `__type` and the fixed message beside it.
///
/// Built here rather than through the framework's refusal renderer because that renderer takes
/// the status from the protocol (400 for a constraint refusal), and this refusal is answered on
/// [`UNAUTHORIZED_STATUS`]. It carries the message under the member the framework's own
/// renderers write it in (`message`), since the class is one no shape of this model declares —
/// which is also why this service's error envelope ([`super::error_envelope`]) does not state
/// itself over it.
#[must_use]
pub(super) fn unauthorized_response() -> RtResponse {
    let body = ::serde_json::json!({
        "__type": UNAUTHORIZED_CODE,
        "message": UNAUTHORIZED_MESSAGE,
    });
    let mut response = RtResponse::new(
        StatusCode::try_from(UNAUTHORIZED_STATUS).expect("the status is a constant of this module"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", UNAUTHORIZED_CODE);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal carries the fixed message, the code a client branches on, and the
    /// front door's status — and echoes nothing a caller submitted.
    #[test]
    fn the_refusal_is_fixed_text_on_the_front_doors_status() {
        let response = unauthorized_response();
        assert_eq!(
            response.status().as_u16(),
            UNAUTHORIZED_STATUS,
            "case \"the status\": expected {UNAUTHORIZED_STATUS}, got {}",
            response.status().as_u16()
        );
        assert_eq!(
            response
                .headers()
                .get("x-amzn-errortype")
                .unwrap_or_default(),
            UNAUTHORIZED_CODE,
            "case \"the discriminator\": expected {UNAUTHORIZED_CODE:?}, got {:?}",
            response.headers().get("x-amzn-errortype")
        );
        let body = response.body().bytes().unwrap_or_default().to_vec();
        let parsed: ::serde_json::Value =
            ::serde_json::from_slice(&body).expect("the refusal body is JSON");
        assert_eq!(
            parsed.get("message").and_then(::serde_json::Value::as_str),
            Some(UNAUTHORIZED_MESSAGE),
            "case \"the message\": expected {UNAUTHORIZED_MESSAGE:?}, got {parsed:?}"
        );
    }
}
