// SPDX-License-Identifier: CC0-1.0

//! The `errorCode` member every error body this service answers carries, whichever layer
//! wrote it.
//!
//! # The rule
//!
//! Every error shape this model declares carries `errorCode` (target `ErrorCode`,
//! `@required`, documented "The error code associated with the exception") beside its
//! `message`
//! (`smithy_query(query="shape",shape="ConflictException,InternalServerException,ResourceNotFoundException,ServiceQuotaExceededException,ThrottlingException,ValidationException",model_path="services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json")`),
//! and the value is the error class itself — the shape's own name, which is what the
//! handlers of this service already state (`crate::state`'s exception constructors). So one
//! of this service's errors reads:
//!
//! ```json
//! HTTP/1.1 400 Bad Request
//! x-amzn-errortype: ValidationException
//!
//! {"__type":"ValidationException","errorCode":"ValidationException","message":"1 validation error detected: …"}
//! ```
//!
//! An error a HANDLER returns is serialized from the model's own shape, so it already
//! carries the member. The body the FRAMEWORK renders for a request it refused before any
//! handler ran does not: that body is built from a synthetic shape carrying an error code
//! and a sentence and nothing else, and the member it writes is `message` alone
//! (`vendor/smithy-server-runtime/src/pre_dispatch.rs`). A client that branches on
//! `errorCode` — rather than on the status or the `x-amzn-errortype` header — then reads
//! null for every constraint refusal and cannot classify it at all, and an SDK
//! deserializing the modelled exception finds a `@required` member missing.
//!
//! This layer therefore writes that member on the error bodies this service answers,
//! wherever they were produced. The rewrite itself is shared
//! (`service_common::error_detail_member`), so this file states only the member, the value
//! each class carries and the shapes the rule covers; the status, the `__type`
//! discriminator, the sentence, every other member and the whole success path stay with the
//! renderer that owns them. A failure whose class this model does not declare — the
//! scaffold's own 501, an authentication refusal — carries no `errorCode`: a value guessed
//! for it would name a class this model does not declare.
//!
//! The structural home for the rule is the framework's own refusal renderer, which has no
//! channel for a modelled member; that renderer is in the agent-immutable `vendor/` tree, so
//! this service states it at the one seam that sees a whole rendered response — the
//! per-operation layer in [`super::stated_error_bodies`].

use aws_smithy_runtime_api::http::Response as RtResponse;

/// The body member an error of this service names its class in — the member every error
/// shape in the model declares; see the module header for the `smithy_query` call it comes
/// from.
const ERROR_CODE_MEMBER: &str = "errorCode";

/// Every error shape this model declares, by the wire code (`__type`) it renders under and
/// the value its `errorCode` carries, which is the shape's own name.
///
/// The write is keyed on THIS set rather than on the status, so a failure whose class this
/// service does not model keeps the body its renderer wrote.
const MODELLED_ERROR_SHAPES: [&str; 6] = [
    "ConflictException",
    "InternalServerException",
    "ResourceNotFoundException",
    "ServiceQuotaExceededException",
    "ThrottlingException",
    "ValidationException",
];

/// `resp` as this service answers it: a modelled error body naming its own class in
/// `errorCode`, through the one write `service-common` states for every service whose error
/// bodies carry a member the layer that rendered one had no value for.
///
/// Per class, and non-destructive: a body that already names an `errorCode` — one a handler
/// serialized from the model's own shape — keeps the value that handler stated, so this
/// cannot overwrite a class the service already chose. The write is offered CLASS BY CLASS
/// because the value is that class's own name: which bodies this rule owns is decided by the
/// shared reader alone, so nothing here re-reads the discriminator to pick one. A response
/// below the first error status and a streamed body are returned before any body is read at
/// all (`service_common::error_detail_member`).
#[must_use]
pub(super) fn with_modelled_error_code(resp: RtResponse) -> RtResponse {
    MODELLED_ERROR_SHAPES.iter().fold(resp, |resp, shape| {
        ::service_common::error_detail_member::with_error_body_members(
            resp,
            &[shape],
            &[(ERROR_CODE_MEMBER, shape)],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;
    use serde_json::Value;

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

    /// RULE: one row per class of error body this service can answer with — a refusal the
    /// framework rendered under each of the codes this model declares — so the member is a
    /// property of the error envelope rather than of one recorded body.
    #[test]
    fn every_modelled_error_body_names_its_own_class() {
        for code in MODELLED_ERROR_SHAPES {
            let text = format!("{code} states its own sentence");
            let body = format!(r#"{{"__type":"{code}","message":"{text}"}}"#);
            let answered = with_modelled_error_code(response(400, &body));
            let document = decoded(&answered);
            assert_eq!(
                document.get(ERROR_CODE_MEMBER).and_then(Value::as_str),
                Some(code),
                "case {code:?}: expected the class in {ERROR_CODE_MEMBER}, got {document}"
            );
            assert_eq!(
                document.get("message").and_then(Value::as_str),
                Some(text.as_str()),
                "case {code:?}: the sentence must survive the write, got {document}"
            );
            assert_eq!(
                document.get("__type").and_then(Value::as_str),
                Some(code),
                "case {code:?}: the discriminator must survive the write, got {document}"
            );
        }
    }

    /// RULE: a body this rule does not own is answered byte for byte as its renderer wrote
    /// it — a success, a failure whose class the model does not declare, and a body that
    /// already names its class.
    #[test]
    fn a_body_this_rule_does_not_own_is_answered_unchanged() {
        // (case, status, the body)
        let rows: &[(&str, u16, &str)] = &[
            (
                "a success whose own members are not an error's",
                200,
                r#"{"fileSystemId":"fs-0123456789abcdef0","lifeCycleState":"creating"}"#,
            ),
            (
                "the scaffold's 501, a class this model does not declare",
                501,
                r#"{"__type":"NotImplemented","message":"not implemented in this emulator"}"#,
            ),
            (
                "a modelled error a handler already serialized",
                404,
                r#"{"__type":"ResourceNotFoundException","errorCode":"ResourceNotFoundException","message":"File system does not exist."}"#,
            ),
        ];

        for (case, status, body) in rows {
            let answered = with_modelled_error_code(response(*status, body));
            assert_eq!(
                answered.body().bytes().expect("an in-memory body"),
                body.as_bytes(),
                "case {case:?}: expected the body unchanged"
            );
        }
    }
}
