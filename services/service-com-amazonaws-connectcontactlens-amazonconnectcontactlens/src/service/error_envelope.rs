// SPDX-License-Identifier: CC0-1.0

//! What every error answer of this service carries BESIDE the sentence: the numeric HTTP
//! status the answer is carried on, and the name of the error shape it is an answer of.
//!
//! # The rule
//!
//! An error answer of Contact Lens is not the document its error shape declares: every error
//! shape of this model declares `Message` alone (`smithy_query(query="shape",
//! shape="InvalidRequestException,ResourceNotFoundException")`), while every recorded failure
//! of this endpoint states two members beside that sentence — `statusCode`, the status the
//! answer itself is carried on as a NUMBER, and `type`, the error shape's own name. They belong
//! to the error ENVELOPE rather than to the shape, so no handler of this crate can set them and
//! the layer that serialized the shape had no channel for them; they are written here, over the
//! rendered answer:
//!
//! * `statusCode` is read off the response rather than written as a literal, so a client that
//!   branches on it reads the same status the transport does, for whichever class answered;
//! * `type` is the error shape the answer names, which is also the code the `x-amzn-errortype`
//!   header carries, so a client classifying the failure from the envelope reaches the same
//!   class as one reading the header.
//!
//! The rule is the SERVICE's, not one error class's: it is keyed on the set of error shapes
//! this model declares ([`MODELLED_ERROR_SHAPES`]), so every modelled failure — the lookup's
//! 404, a body refused for a modelled constraint, a denied caller — carries the same two
//! members. A failure whose class this model does NOT declare keeps the body its renderer
//! wrote: the front door's own refusal ([`super::unauthorized`]) is answered before the modelled
//! service is reached and states its sentence in the framework's own member, and the recorded
//! evidence of that refusal carries neither of these two.
//!
//! What the NOT-FOUND answer carries in addition — the resource the request addressed — is
//! [`super::not_found_envelope`], which is the one member of the envelope that is a fact about
//! one error class rather than about every one of them.
//!
//! # Where it is applied
//!
//! At [`super::front_door`], the layer every request of this service passes, and over whatever
//! that layer answered — a stage's own refusal, or the handler's modelled failure served either
//! through the framework's sequence or past its constraint walk. The write itself is the shared
//! writer of a member only the service knows
//! ([`::service_common::error_detail_member::with_error_body_json_members`]), so this module
//! states WHICH members this service's envelope carries and nothing about how a body is
//! rewritten. It is non-destructive per member and keyed to the body's own shape discriminator,
//! so a success, a failure of a class this model does not declare and a body that already states
//! one of these members are all left exactly as they were.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::serde_json::Value;

/// Every error shape this model declares, by the wire code (`__type`, and the
/// `x-amzn-errortype` header) it renders under: the errors bound to this service's one
/// operation (`smithy_query(query="operation",
/// operation="ListRealtimeContactAnalysisSegments")`). The envelope is keyed on THIS set, so a
/// failure whose class this service does not model keeps the body its renderer wrote.
pub(super) const MODELLED_ERROR_SHAPES: [&str; 5] = [
    "AccessDeniedException",
    "InternalServiceException",
    "InvalidRequestException",
    "ResourceNotFoundException",
    "ThrottlingException",
];

/// The envelope member carrying the answer's own HTTP status.
const STATUS_CODE_MEMBER: &str = "statusCode";

/// The envelope member carrying the error shape's name.
const TYPE_MEMBER: &str = "type";

/// `resp` as this service answers a failure: whatever its renderer wrote, with the answer's own
/// status and the error shape it names written beside the sentence.
///
/// A success and a failure of a class this model does not declare are returned byte for byte.
#[must_use]
pub(super) fn with_error_envelope(resp: RtResponse) -> RtResponse {
    let Some(shape) = ::service_common::error_type_locator::answered_error_shape(&resp) else {
        // Nothing names a class: a success, or a failure whose renderer named none.
        return resp;
    };
    if !MODELLED_ERROR_SHAPES.contains(&shape.as_str()) {
        return resp;
    }
    let status = resp.status().as_u16();
    ::service_common::error_detail_member::with_error_body_json_members(
        resp,
        &[shape.as_str()],
        &[
            (STATUS_CODE_MEMBER, Value::from(status)),
            (TYPE_MEMBER, Value::from(shape.as_str())),
        ],
    )
}

#[cfg(test)]
mod tests {
    //! The envelope over a rendered answer. WHICH requests reach the wire with it is pinned
    //! over the router in `tests/all/refusal_stages.rs`.

    use super::*;
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    /// One rendered answer: the body this service's protocol wrote for `shape`, on `status`,
    /// with the discriminator header a restJson1 renderer writes beside it.
    fn rendered(status: u16, shape: &str, sentence: &str) -> RtResponse {
        let body = ::serde_json::json!({ "__type": shape, "Message": sentence });
        let mut resp = RtResponse::new(
            StatusCode::try_from(status).expect("a status of this test"),
            SdkBody::from(body.to_string()),
        );
        resp.headers_mut()
            .insert("x-amzn-errortype", shape.to_string());
        resp
    }

    /// The parsed body of `resp`.
    fn body_of(resp: &RtResponse) -> Value {
        ::serde_json::from_slice(resp.body().bytes().unwrap_or_default())
            .expect("the answer's body is JSON")
    }

    /// RULE: every error class this model declares states the answer's own status as a NUMBER
    /// and its own shape name, keeping the sentence the renderer wrote.
    ///
    /// The rows span what the rule generalises over: the error class and the status it is
    /// carried on — one per shape this model declares, at that shape's own `@httpError`.
    #[test]
    fn every_modelled_error_class_states_the_status_and_the_class() {
        // (case, the class, its modelled status)
        let rows: [(&str, &str, u16); 5] = [
            ("a denied caller", "AccessDeniedException", 403),
            ("the service's own failure", "InternalServiceException", 500),
            ("a refused body", "InvalidRequestException", 400),
            ("a contact with no session", "ResourceNotFoundException", 404),
            ("a throttled caller", "ThrottlingException", 429),
        ];

        for (case, shape, status) in rows {
            let sentence = "A sentence the renderer wrote.";
            let answered = with_error_envelope(rendered(status, shape, sentence));
            let body = body_of(&answered);
            assert_eq!(
                body.get(STATUS_CODE_MEMBER),
                Some(&Value::from(status)),
                "case {case:?}: expected the numeric status {status}, got {body:?}"
            );
            assert_eq!(
                body.get(TYPE_MEMBER).and_then(Value::as_str),
                Some(shape),
                "case {case:?}: expected the answering shape's own name, got {body:?}"
            );
            assert_eq!(
                body.get("Message").and_then(Value::as_str),
                Some(sentence),
                "case {case:?}: the sentence must be kept, got {body:?}"
            );
        }
    }

    /// RULE: the envelope belongs to the classes this model declares — an answer of any other
    /// class keeps the body its renderer wrote, and a member the renderer already stated is
    /// never overwritten.
    #[test]
    fn an_answer_of_another_class_keeps_what_its_renderer_wrote() {
        // (case, the rendered answer, whether the envelope is written)
        let rows: [(&str, RtResponse, bool); 4] = [
            (
                "the front door's own refusal",
                rendered(401, "UnauthorizedException", "Unauthorized"),
                false,
            ),
            (
                "the scaffold's own refusal",
                rendered(501, "NotImplementedException", "Not implemented."),
                false,
            ),
            (
                "a modelled refusal",
                rendered(400, "InvalidRequestException", "Bad request."),
                true,
            ),
            // A success is not an error body whatever it carries.
            (
                "a served page",
                rendered(200, "ResourceNotFoundException", "not an error"),
                false,
            ),
        ];

        for (case, resp, expected) in rows {
            let answered = with_error_envelope(resp);
            let body = body_of(&answered);
            let written = body.get(TYPE_MEMBER).is_some();
            assert_eq!(
                written, expected,
                "case {case:?}: expected the envelope written == {expected}, got {body:?}"
            );
        }
    }

    /// RULE: a member the renderer already stated keeps the value IT holds, so the envelope
    /// cannot overwrite what an answer already said about itself.
    #[test]
    fn a_member_the_renderer_stated_is_kept() {
        let body = ::serde_json::json!({
            "__type": "InvalidRequestException",
            "Message": "Bad request.",
            "statusCode": 499,
            "type": "SomethingElse",
        });
        let mut resp = RtResponse::new(
            StatusCode::try_from(400u16).expect("a status of this test"),
            SdkBody::from(body.to_string()),
        );
        resp.headers_mut()
            .insert("x-amzn-errortype", "InvalidRequestException");
        let answered = with_error_envelope(resp);
        let answered = body_of(&answered);
        assert_eq!(
            answered.get(STATUS_CODE_MEMBER),
            Some(&Value::from(499)),
            "case \"a stated status\": expected the renderer's own value, got {answered:?}"
        );
        assert_eq!(
            answered.get(TYPE_MEMBER).and_then(Value::as_str),
            Some("SomethingElse"),
            "case \"a stated class\": expected the renderer's own value, got {answered:?}"
        );
    }
}
