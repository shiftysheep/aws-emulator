// SPDX-License-Identifier: CC0-1.0

//! The error this service answers for a request the FRAMEWORK refused before any handler ran.
//!
//! RULE: a request this service will not read as sent is refused with the ONE 400 its model
//! binds — `BadRequestException`, whose `Code` and `Message` are both `@required`
//! (`smithy_query(query="shape",shape="BadRequestException",model_path="services/service-com-amazonaws-schemas-schemas/smithy-model/com-amazonaws-schemas-schemas.json")`)
//! — whichever layer refuses it. The model declares no other client-input error and no
//! `ValidationException` at all, so a refusal named anything else is an error no client
//! generated from this model can resolve: the modelled `BadRequestException` catch never
//! fires, and a client branching on the error code reads no `Code` member.
//!
//! A refusal raised by a HANDLER already answers that shape ([`crate::state::bad_request`]).
//! The refusals that do not come from a handler are the ones the framework raises while
//! reading and validating the request — a member absent that the shape requires, a value
//! outside a declared `@length` or enumerated set, or a body the codec cannot read as the
//! operation's input at all. None of those reaches a handler, and the seam a service has for
//! them (`smithy_server_runtime::Service::override_refusal`) chooses an error code and a
//! sentence and nothing else, so the body reached the caller as
//! `{"__type":"ValidationException","message":"1 validation error detected: …"}`: an error
//! type outside this service's model, with the member at fault, the rule it broke and the
//! rejected value — an idempotency token among them — written into the sentence.
//!
//! WHAT IS ANSWERED INSTEAD: [`crate::state::malformed_request`], serialized through the same
//! `serialize_error` every modelled error of this service goes through, at the status the
//! framework already answered with. So the refusal carries `Code` =
//! [`crate::state::CODE_MALFORMED_REQUEST`], `Message` =
//! [`crate::state::MALFORMED_REQUEST_MESSAGE`] and the shape's own name in
//! `x-amzn-errortype`, exactly as a handler's refusal does. The sentence is fixed text: this
//! service names neither the member, nor the limit, nor the value in it.
//!
//! WHERE IT IS APPLIED. The plumbing — the wrapper that serves the routed operation, the
//! inspection of the body the framework rendered, and the protocol the answer is rendered in
//! — is the tree's one implementation of it (`::service_common::restated_refusal`), so none
//! of it is spelled here; this module is only this service's half: WHICH body is replaced and
//! WITH WHAT. A body of the framework's refusal code that already carries `Code` is a
//! handler's own refusal and is left untouched, as is every success, every other status and
//! every failure answered before an operation is served (a request naming no modelled
//! operation, a transport-level failure, an authentication refusal).

use ::service_common::restated_refusal::{CompletedRefusalOperation, StatedRefusal};

use crate::ops::types::{BadRequestException, SCHEMA_BAD_REQUEST_EXCEPTION};

/// The error code the framework names a refusal it rendered itself by, and so the `__type` of
/// the body this module replaces.
///
/// It is NOT a shape of this service's model — which is the whole defect being corrected —
/// so it is spelled here rather than taken from a generated constant.
const FRAMEWORK_REFUSAL_CODE: &str = "ValidationException";

/// The `@required` member of `BadRequestException` a framework-rendered refusal arrives
/// without, which is what marks a body to replace: every refusal a handler of this crate
/// returns carries it ([`crate::state::bad_request`]).
const CODE_MEMBER: &str = "Code";

/// The wire name of the error shape every refusal of this service is answered as — the shape's
/// own name, which is what `x-amzn-errortype` and the body's `__type` carry.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// `refusal` as the ANSWER it is stated with: serialized through the protocol this service
/// renders in, under the status the framework answered with and the shape's own name — the
/// same path every modelled error of this service takes, so one refused request answers one
/// shape whichever layer refused it.
fn answering_with(refusal: BadRequestException) -> StatedRefusal {
    Box::new(move |protocol, status| {
        protocol
            .serialize_error(
                &refusal,
                &SCHEMA_BAD_REQUEST_EXCEPTION,
                BAD_REQUEST_EXCEPTION,
                status,
            )
            .ok()
    })
}

/// The refusal this service answers for a request the framework refused: its one malformed
/// request error, whatever the framework's own sentence said.
///
/// The sentence the framework rendered is DISCARDED rather than restated: this service's
/// sentence for the class is fixed text and carries nothing of the request (see the module
/// docs), so the member path, the rule and the rejected value the framework wrote into its
/// own message have nowhere to go.
fn malformed(_rendered: String) -> StatedRefusal {
    answering_with(crate::state::malformed_request())
}

/// The wrapper `Service::override_operation` hands back for every routable request: it serves
/// the operation the routing table names and answers a refusal the framework rendered as this
/// service's own modelled 400.
#[must_use]
pub(super) const fn answering_framework_refusals() -> CompletedRefusalOperation {
    CompletedRefusalOperation::new(FRAMEWORK_REFUSAL_CODE, CODE_MEMBER, malformed)
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::serde_json::Value;

    /// RULE: the answer a framework-level refusal is stated with is this service's modelled
    /// 400 — the shape's own name in `x-amzn-errortype` and in `__type`, both `@required`
    /// members on the wire under the names the model declares them by, and the service's
    /// fixed sentence whatever the framework's own message said.
    ///
    /// The rows differ along what the framework wrote into the message it rendered: a
    /// constraint report naming a member and a limit, one quoting a value back, one naming a
    /// collection's size, and an empty one.
    #[test]
    fn a_framework_refusal_is_answered_as_the_services_modelled_bad_request() {
        let protocol = ::aws_smithy_schema_server::RestJsonServerProtocol::new(&[]);
        for (case, rendered) in [
            (
                "a constraint report naming a member and a limit",
                "1 validation error detected: Value 'x' at 'description' failed to satisfy \
                 constraint: Member must have length less than or equal to 256",
            ),
            (
                "a report quoting an idempotency token back",
                "1 validation error detected: Value 'a-token-the-caller-sent' at \
                 'clientTokenId' failed to satisfy constraint: Member must have length less \
                 than or equal to 36",
            ),
            (
                "a report naming a collection's size",
                "1 validation error detected: Value '0 items' at 'events' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1",
            ),
            ("a message the renderer left out", ""),
        ] {
            let answer = malformed(rendered.to_string());
            let answered = answer(&protocol, 400)
                .unwrap_or_else(|| panic!("case {case:?}: the modelled shape must serialize"));
            assert_eq!(
                answered.status().as_u16(),
                400,
                "case {case:?}: expected the status the framework answered with, got {}",
                answered.status().as_u16()
            );
            assert_eq!(
                answered.headers().get("x-amzn-errortype"),
                Some(BAD_REQUEST_EXCEPTION),
                "case {case:?}: expected the modelled shape in x-amzn-errortype, got {:?}",
                answered.headers().get("x-amzn-errortype")
            );
            let bytes = answered
                .body()
                .bytes()
                .unwrap_or_else(|| panic!("case {case:?}: the error body is built in memory"));
            let body: Value = ::serde_json::from_slice(bytes)
                .unwrap_or_else(|error| panic!("case {case:?}: the body must be JSON: {error}"));
            assert_eq!(
                body["__type"].as_str(),
                Some(BAD_REQUEST_EXCEPTION),
                "case {case:?}: expected the body to name the modelled shape, got {body}"
            );
            assert_eq!(
                body[CODE_MEMBER].as_str(),
                Some(crate::state::CODE_MALFORMED_REQUEST),
                "case {case:?}: expected Code {:?}, got {body}",
                crate::state::CODE_MALFORMED_REQUEST
            );
            assert_eq!(
                body["Message"].as_str(),
                Some(crate::state::MALFORMED_REQUEST_MESSAGE),
                "case {case:?}: expected the service's fixed sentence, got {body}"
            );
            // Nothing the framework wrote into its own message survives into the answer.
            let message = body["Message"].as_str().unwrap_or_default();
            assert!(
                !message.contains("validation error detected"),
                "case {case:?}: the framework's constraint report must not reach the wire, \
                 got {message:?}"
            );
        }
    }
}
