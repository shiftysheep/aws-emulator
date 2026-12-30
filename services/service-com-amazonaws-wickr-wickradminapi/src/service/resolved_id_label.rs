// SPDX-License-Identifier: CC0-1.0

//! How this API turns down a resource id a request names in its PATH.
//!
//! # What the wire shows
//!
//! The ids this API addresses a bot and a user by are modelled as digits with a length bound
//! (`BotId` and `UserId`: `@length` 1..10, `@pattern ^[0-9]+$`), and both travel as
//! `@httpLabel`. The recorded wire does NOT answer a label outside that bound at the model's
//! constraint boundary: an id built of DIGITS is resolved like any other id — the resource it
//! names is not there, so the read or the delete answers the resource's own not-found class
//! (`ResourceNotFoundError` at HTTP 404, with this API's fixed sentence for that resource) —
//! while an id built of anything else is turned down by the service itself, as
//! `BadRequestError` at HTTP 400 with the fixed sentence `Invalid <member>`.
//!
//! The framework's request walk runs the other way round: the model's constraint traits are
//! checked before any handler runs, so without a seam BOTH classes are answered with the
//! boundary's aggregate refusal — one status (400), one error shape (the one
//! [`crate::service::EmulatedService::override_refusal`] names) and a message that is a
//! violation count plus the member name. A client branching on the error class then reads a
//! missing bot as a malformed request, and a client that displays the message gets an
//! internal constraint tally instead of the sentence the class states.
//!
//! # What this seam decides, and what it does not
//!
//! [`ResolvedIdLabel`] fronts ONE operation whose path label is such an id. It asks the
//! framework's own walk which values would refuse the request
//! ([`service_common::validation::refusing_violations`] — the framework's deserializer
//! followed by the model's constraint traits, in the framework's order), and takes over ONLY
//! when every violation is about that one label: a request refused for anything else — its
//! `networkId`, a body member — is left to the framework, which states it in its own
//! envelope, and a request the model accepts is delegated untouched to the operation this
//! value fronts.
//!
//! Which of the two answers a taken-over request gets is a function of the SUBMITTED value
//! alone: a label of digits can name a resource, and names none here, because every id this
//! store mints is inside the modelled bound — so no resource of any network carries an id
//! outside it, and the resolution needs no store access to reach its answer. A label that is
//! not digits names no resource at all and is the bad-request class.
//!
//! The rules checked are therefore exactly the model's; only the ANSWER is this API's. The
//! answer is serialized through the service's own protocol, exactly as a handler-returned one
//! is, and finished exactly as that operation's own answers are
//! ([`crate::service::finished_answer`]) — so a refusal taken here and one taken by the
//! handler carry the same envelope, and the same wire form.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

use crate::service::finished_answer::Finish;

/// The wire error code (`__type`, and the `x-amzn-errortype` header `restJson1` resolves an
/// error shape from) of the modelled `BadRequestError` — the same name a handler-returned one
/// carries.
const BAD_REQUEST_ERROR: &str = "BadRequestError";

/// The status that shape declares (`@httpError(400)`).
const BAD_REQUEST_ERROR_STATUS: u16 = 400;

/// The wire error code of the modelled `ResourceNotFoundError`.
const RESOURCE_NOT_FOUND_ERROR: &str = "ResourceNotFoundError";

/// The status that shape declares (`@httpError(404)`).
const RESOURCE_NOT_FOUND_ERROR_STATUS: u16 = 404;

/// How this API words the refusal of a label that is no id at all: the member it arrived on,
/// and nothing of the value.
#[must_use]
pub fn invalid_id_message(member: &str) -> String {
    format!("Invalid {member}")
}

/// One modelled operation, fronted so that the refusal of its id path label is the service's
/// own rather than the model's constraint boundary's.
///
/// Holds no operation instance and no engine: it carries the operation TYPE, which is all the
/// check needs (the input shape to read the request into and the input `Schema` to validate
/// against), and delegates a request that passes to `Inner` — the wrapper the service serves
/// that operation's requests through, which runs the operation the generated routing table
/// built from the shared engine. There is therefore no second instance of any operation and
/// no second store.
pub struct ResolvedIdLabel<Op, Inner> {
    operation: PhantomData<fn() -> Op>,
    inner: Inner,
    /// The member the fronted operation's id label arrives on, as a violation names it
    /// (`botId`, `userId`).
    label: &'static str,
    /// This API's fixed sentence for the resource that label addresses, answered when the
    /// label is an id no resource carries.
    gone_message: &'static str,
    /// How the fronted operation's answers are finished — the same step the operation's own
    /// answers get, so a refusal taken here is indistinguishable in form from one its handler
    /// takes.
    finish: Finish,
}

impl<Op, Inner> ResolvedIdLabel<Op, Inner> {
    /// The one value a service holds for `Op`, fronting `inner`.
    pub const fn new(
        inner: Inner,
        label: &'static str,
        gone_message: &'static str,
        finish: Finish,
    ) -> Self {
        Self {
            operation: PhantomData,
            inner,
            label,
            gone_message,
            finish,
        }
    }
}

impl<Op: Operation, Inner: ErasedOperation> ErasedOperation for ResolvedIdLabel<Op, Inner> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let started = std::time::Instant::now();
            let protocol = svc.definition().wire_protocol(req).protocol();
            if let Some(submitted) = refused_label::<Op>(protocol, req, self.label) {
                // A label of digits is an id, and names a resource this store cannot hold;
                // anything else is no id at all. The value itself reaches neither answer:
                // both sentences are entirely fixed text.
                let (code, status, serialized) = if names_a_resource(&submitted) {
                    (
                        RESOURCE_NOT_FOUND_ERROR,
                        RESOURCE_NOT_FOUND_ERROR_STATUS,
                        protocol.serialize_error(
                            &crate::ops::types::ResourceNotFoundError {
                                message: Some(self.gone_message.to_string()),
                            },
                            &crate::ops::types::SCHEMA_RESOURCE_NOT_FOUND_ERROR,
                            RESOURCE_NOT_FOUND_ERROR,
                            RESOURCE_NOT_FOUND_ERROR_STATUS,
                        ),
                    )
                } else {
                    (
                        BAD_REQUEST_ERROR,
                        BAD_REQUEST_ERROR_STATUS,
                        protocol.serialize_error(
                            &crate::ops::types::BadRequestError {
                                message: Some(invalid_id_message(self.label)),
                            },
                            &crate::ops::types::SCHEMA_BAD_REQUEST_ERROR,
                            BAD_REQUEST_ERROR,
                            BAD_REQUEST_ERROR_STATUS,
                        ),
                    )
                };
                match serialized {
                    Ok(response) => {
                        record_refusal(ctx, Op::NAME, started.elapsed(), status, code);
                        return (self.finish)(response);
                    }
                    // A modelled error that will not serialize leaves the request to the
                    // framework, which refuses it in the generic envelope — the very
                    // divergence this check removes, so it is logged rather than passed over
                    // silently.
                    Err(error) => tracing::warn!(
                        operation = Op::NAME,
                        label = self.label,
                        %error,
                        "the modelled refusal of this id label would not serialize; it falls \
                         back to the framework's own refusal"
                    ),
                }
            }
            // Nothing for this seam to answer: the request is served by the operation this
            // value fronts, which runs the whole framework sequence (deserialize, validate,
            // handle, serialize) over the same bytes.
            self.inner.run(svc, req, ctx).await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // Transparent, exactly as `run` is: whatever the operation this value fronts
        // declares is what this route declares. The framework reads the MODELLED
        // operation's schemes first and falls back to the registered operation's only
        // where the model names none, so delegating here is what keeps a wrapper from
        // reporting fewer schemes than the operation it stands in front of.
        self.inner.auth_schemes()
    }
}

/// The value `req` carries on `label` when THAT member is the only reason the model would
/// refuse the request, and `None` otherwise — a request the model accepts, one refused for
/// another member as well, and one whose label was not submitted at all (an absent
/// `@required` member is the answer that request gets, which is the framework's).
///
/// The walk is the shared one every service that words its own pre-handler refusal uses, so
/// the decision of WHICH requests this seam answers is the framework's own, and the value is
/// the one the caller submitted rather than the walk's elided rendering of it.
fn refused_label<Op: Operation>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
    label: &str,
) -> Option<String> {
    let violations = service_common::validation::refusing_violations::<Op>(protocol, req);
    if violations.is_empty() || !violations.iter().all(|violation| violation.path == label) {
        return None;
    }
    violations
        .iter()
        .find_map(|violation| violation.value.clone())
}

/// Whether `submitted` is an id at all — a string of digits, which is what every id of this
/// API's resources is built from (`^[0-9]+$`).
fn names_a_resource(submitted: &str) -> bool {
    !submitted.is_empty() && submitted.chars().all(|c| c.is_ascii_digit())
}

/// Record a refusal answered outside the framework sequence as the operation row that
/// sequence would have recorded, so such a request is not a hole in the telemetry series: the
/// same classification (from the status and error shape the refusal carries), the same folded
/// handle (this service's signing name and the operation's own name), and the same already
/// sanitized request metadata. Everything is gated on a client collecting, exactly as the
/// framework gates it.
///
/// Shared by every seam of this service that answers a request itself
/// ([`crate::service::network_ownership`] is the other), so two of them cannot record one
/// kind of answer differently.
pub(crate) fn record_refusal(
    ctx: &OperationContext<'_>,
    operation: &'static str,
    latency: std::time::Duration,
    status: u16,
    code: &'static str,
) {
    if !emulator_telemetry::recording_active() {
        return;
    }
    let handle =
        emulator_telemetry::OperationHandle::folded(ctx.identity().signing_name_static(), operation);
    emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(emulator_telemetry::OperationFailure::classify(status, code)),
        smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers).into_metadata(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
    use aws_smithy_types::body::SdkBody;

    /// The schemes a fronted operation declares, which this wrapper must report as its own.
    const SIGNED: &[&str] = &["aws.auth#sigv4"];

    /// An operation that declares `SIGNED`, standing in for the wrapper this value fronts.
    struct SignedInner;

    impl ErasedOperation for SignedInner {
        fn run<'r>(
            &'r self,
            _svc: &'r dyn Service,
            _req: &'r RtRequest,
            _ctx: &'r OperationContext<'r>,
        ) -> BoxFuture<'r, RtResponse> {
            Box::pin(async {
                RtResponse::new(
                    StatusCode::try_from(200).expect("200 is a status"),
                    SdkBody::empty(),
                )
            })
        }

        fn auth_schemes(&self) -> Option<&'static [&'static str]> {
            Some(SIGNED)
        }
    }

    /// What the wrapper does to an answer it did not take over, which this suite does not
    /// exercise: nothing.
    fn unchanged(resp: RtResponse) -> RtResponse {
        resp
    }

    /// RULE: the wrapper is transparent for `auth_schemes` as it is for `run`, so fronting an
    /// operation cannot drop the schemes it declares.
    #[test]
    fn the_wrapper_reports_the_schemes_of_the_operation_it_fronts() {
        let fronted: ResolvedIdLabel<
            crate::ops::get_user::GetUser<::engine::InMemoryEngine>,
            SignedInner,
        > = ResolvedIdLabel::new(
            SignedInner,
            "userId",
            crate::state::USER_GONE_MESSAGE,
            unchanged,
        );
        assert_eq!(
            fronted.auth_schemes(),
            SignedInner.auth_schemes(),
            "case \"a signed operation\": expected the fronted operation's schemes, got {:?}",
            fronted.auth_schemes()
        );
    }

    /// RULE: a label of digits can name a resource; anything else is no id at all. The rows
    /// span the classes a label can belong to: ids inside the modelled bound, ids past it
    /// (the case the model's `@length` refuses), and values of other character classes.
    #[test]
    fn only_a_string_of_digits_names_a_resource() {
        // (case, the submitted label, whether it names a resource)
        let rows: &[(&str, &str, bool)] = &[
            ("the first id a store mints", "1", true),
            ("an id inside the modelled bound", "1234567890", true),
            ("an id one digit past the bound", "12345678901", true),
            ("an id far past the bound", "9999999999999999999999999999999999999999", true),
            ("a leading zero", "007", true),
            ("letters", "nope", false),
            ("digits and letters", "12ab34", false),
            ("a negative number", "-1", false),
            ("a decimal", "1.0", false),
            ("padding around digits", " 1 ", false),
            ("the empty label", "", false),
            ("a digit of another script", "١٢٣", false),
        ];

        for (case, submitted, expected) in rows {
            let named = names_a_resource(submitted);
            assert_eq!(
                named, *expected,
                "case {case:?}: expected names_a_resource {expected}, got {named}"
            );
        }
    }

    /// RULE: the refusal of a label that is no id names the member and nothing of the value.
    #[test]
    fn the_bad_request_sentence_names_the_member_alone() {
        for (case, member, expected) in [
            ("a bot id", "botId", "Invalid botId"),
            ("a user id", "userId", "Invalid userId"),
        ] {
            let message = invalid_id_message(member);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
