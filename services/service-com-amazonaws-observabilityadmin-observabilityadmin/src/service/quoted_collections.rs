// SPDX-License-Identifier: CC0-1.0

//! The one half of a constraint clause of this service that is not the member's POSITION:
//! the COLLECTION a clause about a collection member's own `@length` quotes.
//!
//! # The rule
//!
//! A clause of this endpoint states the member's position alone
//! ([`super::constraint_refusal`]) — with ONE exception, which is a property of the SHAPE the
//! clause is about rather than of any one member or operation: where the refused member is a
//! LIST or a MAP held to its own `@length`, the clause quotes the collection the request
//! carried, a map as `{<key>=<value>, …}` and a list as `[<element>, …]`.
//!
//! Why the two are not the same question: the position-alone clauses are about a SCALAR the
//! caller sent, and naming the position is what identifies it, while the value half of a
//! clause about a collection member is the collection itself — and the framework's validating
//! walk has no rendering for it there. A collection's `@length` is checked ON THE MEMBER,
//! before that walk descends into the entries, so the only text it has for the rejected value
//! is a SUMMARY of its size (`<n> items`, `<n> entries`,
//! `vendor/smithy-schema-server/src/constraints.rs`), which is text no caller ever sent and
//! which a caller cannot read its own rejected input back out of.
//!
//! # Why a layer in front of the operation
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) — the seam
//! this endpoint words its clauses in — is handed the violations ALONE and never the request
//! they were found in, so the collection cannot be recovered there: the request is what holds
//! it, and this layer is the one place in front of an operation that has the request. Both
//! paths word the refusal through the ONE renderer behind every operation
//! ([`super::constraint_refusal`]), so a member refused on either reads identically.
//!
//! Nothing here is re-derived and no check is repeated in other words: the violations and the
//! rendering of each submitted value come from the tree's one collecting walk
//! ([`::service_common::validation::refusing_violations_with_mapped_echoes`], which runs the
//! protocol's own deserializer and the framework's own `constraints::validate` and owns every
//! bound on what one clause may quote), which clause a rendering may fill is the shared
//! restoring rule's
//! ([`::service_common::validation_message::quoting_the_submitted_collection`], which touches
//! ONLY a `@length` clause whose stored value is that size summary), each clause is the
//! framework's own `Violation::message`, and the envelope, the status and the wire shape come
//! from the framework's own refusal channel. What is stated here is only that this endpoint
//! quotes such a collection at all.
//!
//! The tree's shared wrapper for this layer position
//! (`::service_common::submitted_collections::QuotingSubmittedCollections`) is not what serves
//! it, for the one reason it cannot: it states every OTHER clause of the same refusal with the
//! framework's own value half, which is the half this endpoint withholds
//! ([`super::constraint_refusal`]) — so a request breaking a collection's bound AND a scalar
//! member's would be answered with a value this endpoint states nowhere. What that wrapper
//! owns — the collecting walk, the restoring rule, the bounds — is reached directly here
//! instead, and only the choice of which clause quotes its value is this module's.
//!
//! A refusal with no such clause is left untouched: the request is handed to the layers behind
//! this one, which answer it exactly as they always did. A collection the shared walk declined
//! to render — one past the bounds that walk states on what a message may quote — keeps the
//! position-alone clause rather than a size no caller sent.
//!
//! # Where it sits in the order
//!
//! In front of the door that states every absence ([`super::input_refusal`]) and behind the
//! authorization pre-check the definition takes ([`super::front_door`]), which is where the
//! framework's own boundary walk refuses too. Every modelled operation is served through it,
//! for the reason the door is wired in front of all of them: which members can carry a
//! collection over its bound is a property of the INPUT SHAPES at every depth, so an operation
//! left out would silently keep the position-alone clause for a member that has a collection
//! to quote.
//!
//! The cost is the one the door documents for its own placement: the request's body is read
//! again here, because the framework hands no already-built input to an operation.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::quoting_the_submitted_collection;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Service, Violation,
};

/// One modelled operation, served so that a clause about a collection member quotes the
/// collection the request carried.
///
/// It makes no routing decision and holds no state: `served` is the operation as this service
/// otherwise serves it (the door of [`super::input_refusal`], which in turn hands every request
/// it does not refuse to the one generated instance in the routing table), and a request this
/// layer does not refuse reaches it untouched — so the framework still owns the whole
/// deserialize -> validate -> handle -> serialize sequence and every answer it renders.
pub(super) struct QuotingSubmittedCollections<Op: Operation> {
    /// The layers behind this one, for every request it does not answer itself.
    served: Box<dyn ErasedOperation>,
    /// The operation this layer stands in front of, carried as a TYPE alone: it is what the
    /// collecting walk reads the request into and validates against.
    operation: ::std::marker::PhantomData<fn() -> Op>,
}

impl<Op: Operation + 'static> QuotingSubmittedCollections<Op> {
    /// `served` — one operation as the service's own table holds it, keyed by
    /// [`Operation::NAME`] — with this layer in front of it, under the same key.
    pub(super) fn serving(
        (key, served): (&'static str, Box<dyn ErasedOperation>),
    ) -> (&'static str, Box<dyn ErasedOperation>) {
        (
            key,
            Box::new(Self {
                served,
                operation: ::std::marker::PhantomData,
            }),
        )
    }
}

impl<Op: Operation> ErasedOperation for QuotingSubmittedCollections<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // Decided in a synchronous function and BEFORE any future is built: the service
        // definition it borrows is not `Sync`, so holding it across an await would make this
        // future non-`Send`, and answering without an `async` block of its own keeps this
        // layer one compiled state machine for every operation it serves
        // (`::service_common::served_future`).
        match quoted_collection_refusal::<Op>(svc, req) {
            Some(response) => ::service_common::served_future::answered(response),
            None => self.served.run(svc, req, ctx),
        }
    }

    /// The served operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// This endpoint's answer to `req` when at least one clause of `Op`'s own constraints is about
/// a collection member whose submitted collection can be stated, and `None` for every other
/// request — including one refused only by clauses this changes nothing about, which the
/// layers behind this one answer exactly as before.
fn quoted_collection_refusal<Op: Operation>(
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    // The codec the request is SERVED in, resolved the way the framework's own dispatch
    // resolves it, so this walk cannot find a different violation set from the sequence
    // behind it.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    let (refusing, _) =
        ::service_common::validation::refusing_violations_with_mapped_echoes::<Op>(protocol, req);
    // Everything from here is one body for the whole service rather than one per operation:
    // what is per operation is the READ above, and this binary links every operation of every
    // service.
    stated_refusal(svc, req, refusing)
}

/// [`quoted_collection_refusal`]'s body, over what one read of the request found.
fn stated_refusal(
    svc: &dyn Service,
    req: &RtRequest,
    refusing: Vec<(Violation, SubmittedEcho)>,
) -> Option<RtResponse> {
    // The member paths whose clause quotes the collection the request carried: the clauses
    // this layer restored a value half for, and no other — everything else states the
    // member's position alone, which is the rule for every clause of this endpoint.
    let mut quoting: Vec<String> = Vec::new();
    let mut violations: Vec<Violation> = Vec::with_capacity(refusing.len());
    for (violation, echo) in refusing {
        let summarised = violation.value.clone();
        let stated = quoting_the_submitted_collection(violation, echo);
        if stated.value != summarised {
            quoting.push(stated.path.clone());
        }
        violations.push(stated);
    }
    if quoting.is_empty() {
        return None;
    }
    let quoting: Vec<&str> = quoting.iter().map(String::as_str).collect();
    let chosen = super::constraint_refusal::constraint_refusal_quoting(
        &Refusal::Invalid(violations.clone()),
        &quoting,
    )?;
    // The envelope and the status stay the framework's refusal channel's, exactly as they are
    // for the refusal that channel would have rendered itself: only the words are this
    // service's.
    Some(::service_common::front_door::worded_rejection(
        svc,
        req,
        violations,
        chosen,
    ))
}

#[cfg(test)]
mod tests;
