// SPDX-License-Identifier: CC0-1.0

//! The value half of a constraint refusal's clause: the bytes the caller submitted, however
//! long they were.
//!
//! # The rule
//!
//! An AWS constraint clause is built FROM THE REQUEST — `1 validation error detected: Value
//! '<value>' at '<member path>' failed to satisfy constraint: <requirement>` — and the value
//! between the quotes is the caller's own, in full: the message is the only place the server
//! reports the offending input back, so a client that reads which member it must shorten, or
//! compares the echo against what it sent, has to find its own bytes there. That holds for
//! every operation carrying a member whose modelled bound a request can overrun, whatever the
//! constraint that fired and whatever the member's own maximum, which the clause quotes beside
//! the value.
//!
//! # Why the boundary does not state it
//!
//! The framework's constraint walk renders the value into the clause through a ceiling of its
//! own — a byte-bounded prefix followed by `... [<n> bytes]`
//! (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here) — which is wire text
//! AWS never emits. Undoing it needs the REQUEST, and this service's wording seam
//! ([`Service::override_refusal`](::smithy_server_runtime::Service::override_refusal)) is handed
//! the violations alone: by then the elided bytes are gone. So the restoring happens where the
//! request still is — around the operation, in this layer.
//!
//! # What this layer is
//!
//! The one place a refusal of an operation this service does NOT word its own input validation
//! for quotes the whole submitted value. It re-reads the request through the framework's OWN
//! machinery (the collecting walk of [`::service_common::validation`], which owns every bound on
//! what one clause may quote), restores the value half of each clause the framework elided
//! ([`::service_common::validation_message::quoting_the_whole_submitted_value`]) and hands the
//! violations to this service's own wording
//! ([`super::glue_constraint_refusal`]) and the protocol's own envelope, exactly as the walk
//! behind it would have. The envelope, the error code, the clause count, the member paths, the
//! requirement sentences and the stated value-set orders are therefore all unchanged.
//!
//! ONE clause is touched, and only its value half: the one whose stored text IS the framework's
//! elision of the value the request carried. A clause the framework wrote from something else —
//! the `<n> items` summary of a collection whose own `@length` was broken, a value with no text
//! rendering — keeps the framework's own text, because what AWS quotes there is that
//! operation's own recorded fact rather than this rule. A request whose clauses the framework
//! wrote in full is not claimed here at all ([`refuses`]), so its refusal is rendered by the
//! layers behind this one byte for byte as before.
//!
//! The operations this service serves through [`super::GlueInputValidation`] reach the same
//! restoring from inside that wrapper (`super::as_submitted`), under the same ceiling, so no
//! operation of this service is left quoting an elided value and the order of the two layers is
//! kept.
//!
//! # What it costs
//!
//! A request is READ here to decide whether this layer restores anything, and read again by the
//! operation that serves it, because the framework hands no already-built input to an operation
//! — the same cost [`super::GlueInputValidation`] and [`super::declared_patterns`] pay, bounded
//! by the body limits the framework already enforces. A request this layer does not claim is
//! served exactly as before: nothing is reordered, re-worded or re-rendered for it.

use std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, Refusal, ServerHttpProtocol, Service, Violation,
};

use super::declared_patterns::{judged, Judged};

/// The largest `@length` maximum this model declares for a member a REQUEST carries:
/// `SchemaDefinitionString`, the definition a schema version is registered with
/// (`smithy_query(query="shape",shape="SchemaDefinitionString")` gives `@length` 1..170000).
const LARGEST_DECLARED_LENGTH: usize = 170_000;

/// The largest single value one constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request carried
/// it, and a value that BREAKS a declared maximum is longer than that maximum — so a ceiling
/// able to quote the refusal of this model's longest member has to sit above
/// [`LARGEST_DECLARED_LENGTH`]. Twice it: a value some way past that member's bound is still
/// quoted whole while one clause can never carry request-sized content, which makes this a MODEL
/// constant rather than a request-sized one. Past it the framework's own bounded rendering
/// stands, which is the fail-safe direction.
///
/// Read by the collecting walk every refusal of this service runs
/// ([`super::refusing_violations_of`]), so a clause stated by this layer and one stated by the
/// wrapper that words an operation's own input validation are held to one ceiling.
pub(super) const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// The violations refusing `req` with the value half of every clause the framework ELIDED
/// restored to the bytes the request carried, or `None` when there is nothing to restore —
/// which is every request this layer leaves to the layers behind it.
///
/// `None` covers both a request that breaks no modelled constraint at all and one whose clauses
/// the framework's own walk already wrote in full, so claiming a request here is exactly the
/// statement that one of its clauses quoted something the caller never sent.
fn quoted(
    judged: &Judged,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<Vec<Violation>> {
    let echoed = (judged.walk)(protocol, req);
    if echoed.is_empty() {
        return None;
    }
    let quoted: Vec<Violation> = echoed
        .iter()
        .map(|(violation, echo)| {
            ::service_common::validation_message::quoting_the_whole_submitted_value(
                violation.clone(),
                echo,
            )
        })
        .collect();
    quoted
        .iter()
        .zip(echoed.iter())
        .any(|(restored, (walked, _))| restored != walked)
        .then_some(quoted)
}

/// Whether this layer states `req`'s refusal: one of its clauses carries the framework's
/// elision of a value the request itself carried, which this layer quotes whole.
///
/// `false` for every other request — one that breaks no modelled constraint, and one whose
/// clauses already quote what was sent — which the layers behind this one answer exactly as they
/// did before.
pub(super) fn refuses<Eng: Send + Sync + 'static>(
    key: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> bool {
    judged::<Eng>(key).is_some_and(|judged| quoted(&judged, protocol, req).is_some())
}

/// Serves the request [`refuses`] claimed: this service's own refusal of it, with every clause
/// quoting the value the request carried.
///
/// Zero-sized — it holds no engine and no operation instance, exactly as
/// [`super::declared_patterns::DeclaredPatterns`] does. The engine TYPE is all it carries,
/// because that is what names the generated operation types the walk is read off; a request it
/// finds nothing to restore in is handed to the generated operation in the routing table, which
/// remains the only thing that serves one.
pub(super) struct QuotedValues<Eng> {
    service: PhantomData<fn() -> Eng>,
}

impl<Eng> QuotedValues<Eng> {
    /// The one instance this service holds.
    pub(super) const fn new() -> Self {
        Self {
            service: PhantomData,
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for QuotedValues<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let started = std::time::Instant::now();
            // The definition is read, used and dropped inside this one block:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused = {
                let definition = svc.definition();
                let protocol: &dyn ServerHttpProtocol = definition.protocol();
                protocol
                    .routing_key(req)
                    .ok()
                    .and_then(judged::<Eng>)
                    .and_then(|judged| {
                        let violations = quoted(&judged, protocol, req)?;
                        Some((
                            judged.operation,
                            stated(svc, req, judged.operation, violations),
                        ))
                    })
            };
            if let Some((operation, response)) = refused {
                // The row the framework sequence would have recorded for this request, so a
                // refused one is not a hole in the telemetry series.
                super::record_input_refusal(operation, ctx, started.elapsed());
                return response;
            }
            // Nothing to restore: the request is served by the generated operation, which runs
            // the whole framework sequence (deserialize, validate, handle, serialize) plus its
            // telemetry over the same bytes. Reached through the routing table rather than
            // through `override_operation`, which would route straight back here.
            match svc
                .definition()
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| svc.definition().routing_table().get(key))
            {
                Some(served) => served.run(svc, req, ctx).await,
                // Unreachable in practice: this layer is only reached for a request whose
                // routing key names a modelled operation. Answer the framework's own
                // no-such-operation response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the request's routing
    /// key names (the generated table's instance), which is what the model bakes them on, so
    /// answering a refusal here cannot change which schemes sign a request.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// `violations` rendered as this service's refusal of `req`.
///
/// Nothing of the WORDING is this layer's: the clauses go to this service's own refusal seam
/// ([`Service::override_refusal`](::smithy_server_runtime::Service::override_refusal), which is
/// [`super::glue_constraint_refusal`]) and the answer is rendered by the protocol the request is
/// served in, which is the same pair the framework's own failure tail runs for a refusal it
/// renders itself. So a refusal stated here and one stated by the walk behind this layer differ
/// in nothing but the clause's value half.
///
/// The envelope is the protocol's rather than the service definition's, because the request id
/// this answer names is DECIDED before the request is served
/// ([`super::served_request_id`]) and reported on the way out; minting a second one here would
/// name the request twice.
///
/// The one element an operation served by the REST/JSON front end states differently is stated
/// here too ([`super::REST_JSON_MEDIA_TYPE_OPERATIONS`]), so a refusal of one of those keeps the
/// media type its successes carry.
fn stated(
    svc: &dyn Service,
    req: &RtRequest,
    operation: &'static str,
    violations: Vec<Violation>,
) -> RtResponse {
    let chosen = svc.override_refusal(&Refusal::Invalid(violations.clone()));
    let response = svc
        .definition()
        .wire_protocol(req)
        .refusal_response(ProtocolError::Invalid(violations), chosen);
    if super::REST_JSON_MEDIA_TYPE_OPERATIONS.contains(&operation) {
        return super::in_rest_json_media_type(response);
    }
    response
}
