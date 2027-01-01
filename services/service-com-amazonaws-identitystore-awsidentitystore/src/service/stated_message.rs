// SPDX-License-Identifier: CC0-1.0

//! WHICH member of an exception body this service states a refusal's text in.
//!
//! This service answers a refused request from two layers, and the member a caller reads the
//! text out of is the answering layer's:
//!
//! * the request FRAMEWORK's own refusal — an absent `@required` member, a value outside a
//!   declared `@length`, `@pattern` or `@range` — carries its text in the member of the
//!   synthetic shape that renderer builds a pre-handler refusal from, the Smithy default
//!   spelling ([`RENDERED_MESSAGE_MEMBER`]);
//! * a refusal one of THIS service's own checks raised carries it in the member its model
//!   declares on every exception shape ([`MODELLED_MESSAGE_MEMBER`]), which is what the
//!   `awsJson1_1` renderer writes for every exception a handler of this service builds.
//!
//! The checks this service applies BEFORE the framework's walk
//! (`crate::state::applied_constraints`) are of the second kind and are answered through the
//! first kind's renderer, which is the one seam that can answer before a handler runs. So
//! their text arrives in the framework's member and [`with_modelled_message_member`] moves it
//! to the modelled one, which is the one renaming `service-common` states for every service
//! whose wire member differs from the one a layer wrote
//! ([`service_common::error_detail_member::with_renamed_detail_member`]): which responses it
//! owns and which it leaves byte for byte — a success, a streamed body, a body whose `__type`
//! names no shape of this model, a body that already carries the modelled member — is stated
//! there, once, for every service.

use ::aws_smithy_runtime_api::http::Response as RtResponse;

/// The member this service's model declares for an exception's message, on every one of its
/// exception shapes (`smithy_query(query="shape",shape="ValidationException")`), and so the
/// member a client of this service reads a service-raised refusal's text from.
const MODELLED_MESSAGE_MEMBER: &str = "Message";

/// The member the FRAMEWORK's own refusal renderer writes that text in: the member of the
/// synthetic shape it builds a pre-handler refusal from.
const RENDERED_MESSAGE_MEMBER: &str = "message";

/// Every error shape this model declares, by the wire code (`__type`) it renders under
/// (`smithy_query(query="operation",operation="CreateUser,UpdateIdentityStore")` plus the
/// service's own `common_errors`), which is where this list comes from and the only thing
/// that may extend it.
///
/// A hand-maintained restatement of a model fact drifts, so it is not left to review:
/// `tests/all/error_message_rules.rs` derives the same set from the model's own `@error`
/// shapes and fails when the two disagree, which is why this is `pub`.
pub const MODELLED_ERROR_SHAPES: &[&str] = &[
    "AccessDeniedException",
    "ConflictException",
    "InternalServerException",
    "ResourceNotFoundException",
    "ServiceQuotaExceededException",
    "ThrottlingException",
    "ValidationException",
];

/// `resp` as this service answers it: a modelled error body whose text is in the member this
/// service's own exceptions state it in.
///
/// For a refusal one of this service's checks raised and the framework's renderer wrote. A
/// response the rule does not own is returned untouched, status, headers and every byte of
/// the body as the renderer wrote them.
#[must_use]
pub fn with_modelled_message_member(resp: RtResponse) -> RtResponse {
    ::service_common::error_detail_member::with_renamed_detail_member(
        resp,
        MODELLED_ERROR_SHAPES,
        RENDERED_MESSAGE_MEMBER,
        MODELLED_MESSAGE_MEMBER,
    )
}
