// SPDX-License-Identifier: CC0-1.0

//! WHERE in a request's life the RESOURCE it addresses is resolved: ahead of the request
//! boundary's own report of the member that carries it.
//!
//! # The rule
//!
//! A WAFv2 request addresses the resource it acts on either by an ARN member or by the
//! name and id an ARN is composed from ([`crate::state::resource_arn`]), and WAF resolves
//! that reference to an ARN BEFORE it reports the modelled `@length` or `@pattern` of the
//! member carrying it. A reference that is no usable wafv2 resource ARN is therefore the
//! modelled `WAFInvalidParameterException` — `Field` RESOURCE_ARN, `Reason` the
//! malformed-ARN sentence and `Parameter` the ARN exactly as the request sent it, or no
//! `Parameter` at all when the request sent no ARN
//! ([`crate::state::judge_resource_arn`], [`crate::state::judge_composed_reference`]) —
//! and not the request validator's constraint clause about that member. So a client that
//! catches the modelled error catches every unusable identifier, whatever its length, and
//! is never told its ARN is too short for a value that is no ARN at any length.
//!
//! A request that also names a `Scope` has that namespace judged FIRST — it is about the
//! endpoint the request reached rather than about anything the request names
//! ([`super::scope_gate`]) — so an operation taking both preconditions is wrapped ONCE,
//! in this gate, with the two judgements composed in that order by the service wiring.
//!
//! What this gate does NOT take over is anything the reference RESOLVES TO: which
//! namespace, account or resource kind it names, and whether that resource exists, are
//! readings each operation makes for itself after the form holds — exactly as they do
//! today (`crate::ops::get_web_acl`).
//!
//! # Why a gate rather than the service's refusal seam
//!
//! For the same reason the `Scope` precondition is one ([`super::scope_gate`]): the
//! framework's per-request sequence is deserialize -> validate -> handle, so a value
//! outside a modelled `@length` or `@pattern` is refused before any handler runs, and the
//! only seam over that refusal ([`smithy_server_runtime::Service::override_refusal`]) is
//! handed the violations ALONE — it can answer with a code and a message
//! ([`smithy_server_runtime::Refused`]) but not with a modelled shape carrying
//! `Field`/`Parameter`/`Reason`. A wrapper is handed the request, so it can take WAF's own
//! judgement first and answer it the way the operation's error channel does.
//!
//! Nothing is re-implemented and nothing moves out of the handlers: the input is read by
//! the framework's own deserializer, the judgement is the same function the handler calls,
//! and a request this gate does not refuse is handed to the operation it wraps, whose
//! [`ErasedOperation::run`] owns deserialize -> validate -> handle -> serialize and every
//! modelled error — including the same ARN refusal, for a handler reached any other way.
//!
//! # What is NOT gated
//!
//! * An ARN a request carries in its PAYLOAD rather than as the identifier of its target
//!   (`PutManagedRuleSetVersions`' published `AssociatedRuleGroupArn`): WAF resolves the
//!   target the call acts on before it judges the body, so that reference is reported by
//!   the handler, in its own order.
//! * An identifying member that is merely outside its modelled form (an id that is no
//!   UUID, a name past its length ceiling): such a value still composes an ARN, so the
//!   request boundary reports it against the member it was sent in — as does a member the
//!   request does not carry at all, which the framework's own deserializer refuses before
//!   this gate can read an input to judge.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationContext, Service,
};

use crate::ops::types::{WAFInvalidParameterException, SCHEMA_WAF_INVALID_PARAMETER_EXCEPTION};

/// The HTTP status `WAFInvalidParameterException` is answered with
/// (`smithy_query(query="operation",operation="GetRuleGroup")`: `errorKind` client,
/// `httpError` 400) — restated here because serializing a modelled error takes its status
/// as an argument.
pub(super) const INVALID_PARAMETER_STATUS: u16 = 400;

/// The wire error code (`__type`) of that shape, as every operation's error channel
/// renders it.
pub(super) const INVALID_PARAMETER_CODE: &str = "WAFInvalidParameterException";

/// How one operation's input carries what WAF judges about the request before the request
/// boundary reports anything: the reference its target is addressed by, after the namespace
/// the same request names where it names one. `Ok(())` for a request this gate has nothing
/// to judge — one that addresses its target some other way.
///
/// A judgement rather than an accessor, because the operations differ in how they name what
/// is judged (an ARN member, two ARN members, a name and an id, each beside a `Scope` or
/// not) while answering the one refusal; only the service wiring the gate can name those
/// members, so it composes the judgements WAF takes in the order it takes them.
pub type ReferenceOf<Input> =
    fn(&Input, &OperationContext<'_>) -> Result<(), WAFInvalidParameterException>;

/// One operation, served so what WAF judges about the request itself — the reference its
/// target is addressed by, after the namespace the request names — is judged before the
/// request boundary reports the member that carries it.
///
/// Generic over what it wraps, which is the operation as the service otherwise serves it:
/// `crate::service` wires it around the operation built from the shared engine, so the
/// store a request does reach is the one store. One wrapper per operation, whatever it has
/// to judge: the judgements are composed into the one [`ReferenceOf`] the wiring hands it.
pub struct ReferenceGate<Inner: Operation> {
    operation: Inner,
    /// Judges what this operation's own input carries.
    reference_of: ReferenceOf<Inner::Input>,
}

impl<Inner: Operation> ReferenceGate<Inner> {
    /// Gate `operation` — already constructed from the shared engine — judging what its
    /// request carries with `reference_of`.
    pub fn over(operation: Inner, reference_of: ReferenceOf<Inner::Input>) -> Self {
        Self {
            operation,
            reference_of,
        }
    }

    /// This gate's answer to `req`, or `None` when the request's reference is one WAF can
    /// use — in which case the operation behind it is served.
    ///
    /// `None` as well for a request the framework's own deserializer cannot read at all:
    /// there is no reference to judge, so the refusal is left to the walk behind the gate,
    /// which answers it in its own envelope.
    ///
    /// The service definition is read, used and dropped inside this one function:
    /// `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the caller's
    /// await would make that future non-`Send`.
    fn refusal(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<RtResponse> {
        let protocol = svc.definition().protocol();
        let mut deserializer = protocol.deserialize_input(req, Inner::INPUT_SCHEMA).ok()?;
        let read = <Inner::Input as DeserializableStruct>::deserialize(&mut *deserializer);
        drop(deserializer);
        let input = read.ok()?;
        let refusal = (self.reference_of)(&input, ctx).err()?;
        Some(invalid_parameter_response(
            svc,
            req,
            Inner::NAME,
            &refusal,
            "refused a request whose resource reference WAF cannot use",
        ))
    }
}

/// One of WAF's own parameter refusals on the wire: the modelled shape, its schema, its
/// wire code and its modelled status — the SAME four facts the framework's own error tail
/// renders a modelled failure from, so this is the answer the handler behind the gate
/// gives for the same request.
///
/// Shared by the gates of this module's directory, which answer the same shape for the
/// preconditions WAF takes ahead of the request boundary; `note` is what the record this
/// answer leaves says about the refusal.
pub(super) fn invalid_parameter_response(
    svc: &dyn Service,
    req: &RtRequest,
    operation: &'static str,
    refusal: &WAFInvalidParameterException,
    note: &'static str,
) -> RtResponse {
    // The record the operation's own sequence would have made: this answers ahead of
    // `ErasedOperation::run`, which is where the framework classifies an outcome. Nothing
    // the caller sent is logged — which operation refused, and which class it refused
    // with, are what a reader needs.
    ::tracing::info!(
        operation = operation,
        outcome = INVALID_PARAMETER_CODE,
        status = INVALID_PARAMETER_STATUS,
        "{note}"
    );
    let protocol = svc.definition().protocol();
    match protocol.serialize_error(
        refusal,
        &SCHEMA_WAF_INVALID_PARAMETER_EXCEPTION,
        INVALID_PARAMETER_CODE,
        INVALID_PARAMETER_STATUS,
    ) {
        Ok(response) => response,
        Err(unserializable) => svc
            .definition()
            .framework_error_response(unserializable, req),
    }
}

impl<Inner: Operation + ErasedOperation> ErasedOperation for ReferenceGate<Inner> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // A blob member's base64 text is read the way WAF reads it, by every judgement
            // below and by the operation behind them alike
            // ([`crate::service::blob_text`]).
            let canonical = crate::service::blob_text::with_blob_text_canonical(req);
            let req = canonical.as_ref().unwrap_or(req);
            if let Some(response) = self.refusal(svc, req, ctx) {
                return response;
            }
            // Then the request boundary's own refusal, stated with the halves only the
            // request can answer ([`crate::service::constraint_gate`]): the preconditions
            // this gate carries come first, and everything else about the request is
            // reported after them.
            if let Some(response) =
                crate::service::constraint_gate::stated_refusal::<Inner>(svc, req)
            {
                return response;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}
