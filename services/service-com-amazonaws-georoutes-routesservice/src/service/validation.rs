// SPDX-License-Identifier: CC0-1.0

//! The two decisions this service takes in front of a handler: IAM's authorization of the
//! action, and how a request refused on a MODELLED constraint is stated.
//!
//! This service models `ValidationException` with three members — `Message`, `Reason` and
//! `FieldList`, the last two `@required`
//! (`smithy_query(query="shape", shape="com.amazonaws.georoutes#ValidationException")`) — so
//! no refusal it serves may carry fewer. Its handlers already build all three; the framework's
//! pre-handler refusal renderer cannot, because [`smithy_server_runtime::Refused`] is an error
//! code and a message and has nowhere to put a `reason` or a `fieldList`. A request refused on
//! a `@range`, `@length`, `@pattern`, `@uniqueItems` or enumerated-value rule never reaches a
//! handler, so it was answered with the message alone.
//!
//! The shared plumbing for exactly that gap is
//! [`::service_common::restated_refusal::CompletedRefusalOperation`]: the refusal seam
//! ([`crate::service::EmulatedService::override_refusal`]) states the whole modelled shape for
//! the request being served, and the wrapper below replaces the body the framework rendered
//! for this service's error code when that body states no `fieldList`. So the framework keeps
//! the whole deserialize -> validate -> handle -> serialize walk, every refusal is read from
//! the violations that walk already collected — nothing is read or validated twice — and the
//! answer is the model's OWN shape, serialized through the same `serialize_error` a
//! handler-returned `ValidationException` goes through, rather than member names written into
//! the rendered JSON by hand.
//!
//! # Which rules a refusal states
//!
//! A value may break more than one rule at once, and the two recorded shapes of that differ:
//! a one-character country code breaks both the `@length` and the `@pattern` of the element
//! shape it is, and both are reported; a list longer than its `@length` maximum whose elements
//! repeat is reported by the length rule alone. [`boundary_exception`] states the rule behind
//! that: a collection whose own size rule is broken is stated by that rule and nothing else,
//! because `@uniqueItems` and the elements' own rules describe what the collection CONTAINS,
//! which is not examined for a collection whose size is already wrong.
//!
//! # Why the authorization decision is taken here
//!
//! The first statement of every handler of this crate is IAM's decision — "AWS decides
//! authorization at the IAM layer, ahead of the service looking at the request's own input"
//! ([`crate::state::identity_authorization`]) — and the framework's walk judges the input
//! before any handler runs. A principal no policy allows would therefore be told which member
//! of its body is invalid instead of being refused, so the decision is taken HERE, in front of
//! the walk, on the same engine and through the same module the handlers use. A refused
//! request reaches neither the walk nor the handler, and an allowed one takes exactly the path
//! it took before this layer existed — the handlers keep their own decision, which is what
//! makes it theirs rather than this layer's to remember.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::restated_refusal::{CompletedRefusalOperation, StatedRefusal};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, Service, ServerHttpProtocol, Violation,
    ViolationKind,
};

use crate::ops::types::{AccessDeniedException, ValidationException, ValidationExceptionField};

/// The wire error code `ValidationException` is named by, which is the shape's own name: the
/// code the refusal seam answers with, and the one whose rendered body this layer completes.
pub(super) const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// The `jsonName` of `ValidationException`'s `FieldList` member — the member whose absence
/// marks a body the framework's refusal renderer produced rather than one a handler
/// serialized from the model's own shape.
const FIELD_LIST_MEMBER: &str = "fieldList";

/// The HTTP status an `AccessDeniedException` carries: the `@httpError 403` the model declares
/// on it, restated here because this layer serializes that error itself rather than returning
/// it through an operation's error channel.
const ACCESS_DENIED_STATUS: u16 = 403;

/// The modelled `ValidationException` for the constraints the framework found a request
/// violated, or `None` when it found none to state.
///
/// One `FieldList` entry per violated RULE this refusal states, in the order the walk found
/// them: `name` is the request path of the element at fault — [`crate::state::member_of_path`],
/// so a rule broken by one element of a list names that element by its position — and
/// `message` is that one rule's own sentence. A value that breaks two rules of the shape it is
/// (a country code both shorter than its minimum and unlike its expression) is two entries,
/// because a caller fixing the request has to satisfy both.
///
/// Which rules are STATED is [`states_contents`]: a collection whose own size rule is broken
/// is stated by that rule alone.
///
/// `Message` is the FIRST stated rule's sentence and nothing else: it is the sentence of one
/// rule, not a digest of every rule, so a client that shows it to a user shows one requirement
/// and a client that matches it matches a rule's own text. The enumeration of the rest is what
/// `FieldList` is for.
///
/// The `Reason` is each violation's own ([`crate::state::violation_reason`]) while they agree,
/// and the field-validation one as soon as they do not: a request that both left a member out
/// and broke a declared bound has broken a field's rule.
pub(super) fn boundary_exception(violations: &[Violation]) -> Option<ValidationException> {
    let stated: Vec<&Violation> = violations
        .iter()
        .filter(|violation| !states_contents(violation, violations))
        .collect();
    let field_list: Vec<ValidationExceptionField> = stated
        .iter()
        .map(|violation| ValidationExceptionField {
            name: crate::state::member_of_path(&violation.path),
            message: crate::state::violation_message(violation),
        })
        .collect();
    let message = field_list.first()?.message.clone();
    let reason = stated
        .iter()
        .map(|violation| crate::state::violation_reason(violation))
        .reduce(|held, next| {
            if held == next {
                held
            } else {
                crate::state::REASON_FIELD_VALIDATION_FAILED
            }
        })?;
    Some(ValidationException {
        message,
        reason: reason.to_string(),
        field_list,
    })
}

/// Whether `violation` is about what a collection CONTAINS while that collection's own size
/// rule is already broken — the rules a refusal does not state.
///
/// A collection's `@length` is about its size; its `@uniqueItems` and its elements' own rules
/// are about its contents, which are not examined once the size itself is wrong. So a
/// violation is dropped when a `@length` violation sits at the same path and this one is the
/// uniqueness rule, or when it sits at a path BELOW that collection's (an element of it, or a
/// member of an element).
///
/// A scalar's own rules are never dropped: `@length` and `@pattern` on a string both describe
/// the one value, which is there to measure either way, so both are stated.
fn states_contents(violation: &Violation, violations: &[Violation]) -> bool {
    violations
        .iter()
        .filter(|held| matches!(held.kind, ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)))
        .any(|sized| {
            let same = sized.path == violation.path;
            let beneath = violation
                .path
                .strip_prefix(sized.path.as_str())
                .is_some_and(|below| below.starts_with('.'));
            beneath || (same && matches!(violation.kind, ViolationKind::UniqueItems))
        })
}

/// The ANSWER one refusal is stated with: the modelled `ValidationException`, serialized
/// through the protocol the request is served in, at the status the framework answered with.
///
/// Handed to [`::service_common::restated_refusal::note_stated_refusal`] by the refusal seam,
/// which is the only place that sees the violations; `None` from the serializer leaves the
/// body the framework rendered, which already carries the same code and message.
pub(super) fn stated_refusal(exception: ValidationException) -> StatedRefusal {
    Box::new(move |protocol: &dyn ServerHttpProtocol, status: u16| {
        protocol
            .serialize_error(
                &exception,
                &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                VALIDATION_EXCEPTION_CODE,
                status,
            )
            .ok()
    })
}

/// The answer for a refusal of this service's code that reached the wire with no `FieldList`
/// and that the seam stated nothing for — a body no violation of the input explains.
///
/// The shape's two other members are still `@required`, so the message is restated as the
/// shape with no field named and the reason that names exactly that: a refusal this service
/// reports for something other than a member of the request.
fn unstated_refusal(message: String) -> StatedRefusal {
    stated_refusal(ValidationException {
        message,
        reason: crate::state::REASON_OTHER.to_string(),
        field_list: Vec::new(),
    })
}

/// Serves every modelled operation behind IAM's decision, and completes a refusal the
/// framework rendered without the `FieldList` the model requires.
///
/// ONE instance for the whole service: neither decision is about which operation was asked —
/// the authorization decision is a property of the request's identity and the action it names,
/// and a modelled constraint is a shape fact — so this layer holds no operation type and
/// resolves the routed one from the request, as
/// [`::service_common::restated_refusal::CompletedRefusalOperation`] does.
pub(super) struct ModelledRefusal<Eng> {
    /// The shared engine, so the decision reads the principal's policies from the one store
    /// every service of this emulator shares.
    engine: Arc<Eng>,
    /// The shared completion of a refusal body this service's error shape requires more of.
    completed: CompletedRefusalOperation,
}

impl<Eng> ModelledRefusal<Eng> {
    /// This layer, over the shared engine.
    pub(super) fn new(engine: Arc<Eng>) -> Self {
        Self {
            engine,
            completed: CompletedRefusalOperation::new(
                VALIDATION_EXCEPTION_CODE,
                FIELD_LIST_MEMBER,
                unstated_refusal,
            ),
        }
    }
}

impl<Eng: Send + Sync + 'static> ModelledRefusal<Eng> {
    /// The answer this layer gives before the walk runs, and `None` when the request is to be
    /// served.
    ///
    /// Computed in one call that reads, uses and drops the service definition: that borrow is
    /// not `Sync`, so holding it across an await would make the future non-`Send`.
    fn decided(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<RtResponse> {
        let protocol = svc.definition().wire_protocol(req).protocol();
        // Unreachable while this layer is claimed only for a request the routing table can
        // serve; answered as the framework answers an unroutable request rather than guessed
        // at.
        let Ok(operation) = protocol.routing_key(req) else {
            return Some(svc.definition().routing_error_response(req));
        };
        // IAM's decision, taken before anything of the request's own input is read: a caller
        // whose identity-based policies do not allow this action is refused, and nothing of
        // its input is judged or reported on. Serialized through the same `serialize_error` a
        // handler-returned `AccessDeniedException` goes through, so a refusal taken here and
        // the same refusal taken in a handler are indistinguishable on the wire.
        let denial = crate::state::identity_authorization::refusal(&*self.engine, ctx, operation)?;
        Some(
            protocol
                .serialize_error(
                    &AccessDeniedException { message: denial },
                    &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
                    AccessDeniedException::shape_name(),
                    ACCESS_DENIED_STATUS,
                )
                .unwrap_or_else(|e| svc.definition().framework_error_response(e, req)),
        )
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for ModelledRefusal<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        match self.decided(svc, req, ctx) {
            Some(response) => service_common::served_future::answered(response),
            // The shared wrapper serves the routed operation and completes the refusal body
            // the walk rendered, if it rendered one.
            None => self.completed.run(svc, req, ctx),
        }
    }

    /// `None` is "defer to the modelled operation the routing key names", so standing in front
    /// of an operation changes nothing about which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}
