// SPDX-License-Identifier: CC0-1.0

//! The half of a constraint clause that only the REQUEST can state: the value a clause quotes,
//! and which of this service's endpoints quote one at all.
//!
//! # The rule
//!
//! Whether a clause names the value the request carried is a property of the ENDPOINT the
//! request reached rather than of the member, the depth it sits at or the requirement it broke:
//!
//! * the endpoints of the CONNECTOR feature and of the THIRD-PARTY TELEMETRY ENRICHMENT
//!   feature state a refused member by its position alone, `Value at '<member path>'`,
//!   whatever the member and whatever the requirement — a page size outside a `@range`, a
//!   token outside an enum's value set, an over-long identifier nested inside a selector and
//!   an empty list nested inside a manifest are all stated that way;
//! * every other endpoint states the value with it, `Value '<value>' at '<member path>'` — a
//!   page size of its own input shape, a tag map, a nested enumerated member — so a body
//!   carrying several members of one type says WHICH of them was refused.
//!
//! Two members of one name and one shape are answered differently at two endpoints (a page
//! size below the same `@range` minimum is stated with its value at one and by position at
//! another), so the decision can be keyed on nothing of the member: [`quotes_the_value`] keys
//! it on the OPERATION, over the whole set of operations each of the two features above
//! declares, so every endpoint of a feature is worded the way the rest of it is rather than
//! only the ones a report happened to name.
//!
//! A member the endpoint HAS no value of the caller's for is stated by position at either kind
//! of endpoint, because there is nothing to quote: one the request carried no value at, one
//! whose value the validating walk withheld (`@sensitive`), and a COLLECTION the walk could
//! only summarise as a size. That last one is why this layer exists at all: a collection's
//! `@length` is checked ON THE MEMBER, before the walk descends into the entries, so the only
//! text the walk has for the rejected value is `<n> items` / `<n> entries`
//! (`vendor/smithy-schema-server/src/constraints.rs`) — text no caller ever sent and which a
//! caller cannot read its own input back out of. The collection itself is read back here and
//! rendered the way AWS renders one, a map as `{<key>=<value>, …}` and a list as
//! `[<element>, …]`.
//!
//! # Why a layer in front of the operation
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) — the seam
//! this endpoint words its clauses in — is handed the violations ALONE: not the request they
//! were found in, and not the operation that was asked. Neither the value a clause quotes nor
//! the endpoint that decides whether to quote it can be recovered there, and this layer is the
//! one place in front of an operation that holds both. Both paths word the refusal through the
//! ONE renderer behind every operation ([`super::constraint_refusal`]), so a member refused on
//! either reads identically.
//!
//! Nothing here is re-derived and no check is repeated in other words: the violations and the
//! rendering of each submitted value come from the tree's one collecting walk
//! ([`::service_common::validation::refusing_violations_with_mapped_echoes`], which runs the
//! protocol's own deserializer and the framework's own `constraints::validate` and owns every
//! bound on what one clause may quote), the restoring of a summarised collection is the shared
//! restoring rule's
//! ([`::service_common::validation_message::quoting_the_submitted_collection`], which touches
//! ONLY a `@length` clause whose stored value is that size summary), each clause is the
//! framework's own `Violation::message`, and the envelope, the status and the wire shape come
//! from the framework's own refusal channel. What is stated here is only WHICH endpoints quote
//! a value and which members they hold one for.
//!
//! The tree's shared wrapper for this layer position
//! (`::service_common::submitted_collections::QuotingSubmittedCollections`) is not what serves
//! it, for the one reason it cannot: it states a value half for a COLLECTION alone, which is
//! neither of the two halves this endpoint divides its clauses by. What that wrapper owns —
//! the collecting walk, the restoring rule, the bounds — is reached directly here instead.
//!
//! A refusal this layer states no value for is left untouched: the request is handed to the
//! layers behind this one, which answer it exactly as they always did, stating every member by
//! its position.
//!
//! # Where it sits in the order
//!
//! In front of the door that states every absence ([`super::input_refusal`]) and behind the
//! authorization pre-check the definition takes ([`super::front_door`]), which is where the
//! framework's own boundary walk refuses too. Every modelled operation is served through it,
//! for the reason the door is wired in front of all of them: which members can carry a value a
//! clause quotes is a property of the INPUT SHAPES at every depth, so an operation left out
//! would silently state a member by its position at an endpoint that quotes it.
//!
//! The cost is the one the door documents for its own placement: the request's body is read
//! again here, because the framework hands no already-built input to an operation. An endpoint
//! that quotes nothing never reads it at all — the decision is taken before the read.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::constraints::ViolationKind;
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::{quoting_the_submitted_collection, submitted_collection};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Service, Violation,
};

/// Every operation of the CONNECTOR feature, whose endpoints state a refused member by its
/// POSITION alone — the creates, reads and writes of a connector, of the telemetry manifest
/// it carries and of the resources it reports.
///
/// The names are the model's own operation names
/// (`smithy_query(query="list_operations")`), listed per feature rather than matched as a
/// substring of one, so an operation of another feature whose name merely embeds the resource
/// cannot be absorbed into this side; the test below reads the model and fails on a name it
/// does not declare.
const CONNECTOR_ENDPOINTS: &[&str] = &[
    "CreateConnector",
    "DeleteConnector",
    "GetConnector",
    "GetConnectorTelemetryManifest",
    "GetConnectorTelemetrySetup",
    "ListConnectors",
    "ListResourcesByConnector",
    "PutConnectorTelemetryManifest",
];

/// Every operation of the THIRD-PARTY TELEMETRY ENRICHMENT feature, whose endpoints state a
/// refused member the same way. The enrichment operations of the service's own telemetry are
/// a different feature and are not among them.
const THIRD_PARTY_ENRICHMENT_ENDPOINTS: &[&str] = &[
    "GetThirdPartyTelemetryEnrichment",
    "ListThirdPartyTelemetryEnrichments",
    "StartThirdPartyTelemetryEnrichment",
    "StopThirdPartyTelemetryEnrichment",
];

/// Whether the endpoint serving `operation` states the value the request carried in its
/// clauses: every one but the endpoints of the two feature areas above (see the module docs).
#[must_use]
fn quotes_the_value(operation: &str) -> bool {
    ![CONNECTOR_ENDPOINTS, THIRD_PARTY_ENRICHMENT_ENDPOINTS]
        .iter()
        .any(|feature| feature.contains(&operation))
}

/// One modelled operation, served so that its clauses quote the value the request carried
/// wherever this endpoint states one.
///
/// It makes no routing decision and holds no state: `served` is the operation as this service
/// otherwise serves it (the door of [`super::input_refusal`], which in turn hands every request
/// it does not refuse to the one generated instance in the routing table), and a request this
/// layer does not refuse reaches it untouched — so the framework still owns the whole
/// deserialize -> validate -> handle -> serialize sequence and every answer it renders.
pub(super) struct QuotingSubmittedValues<Op: Operation> {
    /// The layers behind this one, for every request it does not answer itself.
    served: Box<dyn ErasedOperation>,
    /// The operation this layer stands in front of, carried as a TYPE alone: it is what the
    /// collecting walk reads the request into and validates against.
    operation: ::std::marker::PhantomData<fn() -> Op>,
}

impl<Op: Operation + 'static> QuotingSubmittedValues<Op> {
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

impl<Op: Operation> ErasedOperation for QuotingSubmittedValues<Op> {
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
        match quoted_value_refusal::<Op>(svc, req) {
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

/// This endpoint's answer to `req` when `Op` is served by an endpoint that quotes a value and
/// at least one clause of its own constraints has one to quote, and `None` for every other
/// request — including every request of an endpoint that states a member by its position,
/// which is never read here at all.
fn quoted_value_refusal<Op: Operation>(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    if !quotes_the_value(Op::NAME) {
        return None;
    }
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

/// [`quoted_value_refusal`]'s body, over what one read of the request found.
fn stated_refusal(
    svc: &dyn Service,
    req: &RtRequest,
    refusing: Vec<(Violation, SubmittedEcho)>,
) -> Option<RtResponse> {
    // The member paths whose clause quotes the value the request carried: every one this read
    // holds a value of the caller's for, which is what an endpoint that quotes states.
    let mut quoting: Vec<String> = Vec::new();
    let mut violations: Vec<Violation> = Vec::with_capacity(refusing.len());
    for (violation, echo) in refusing {
        let stated = quoting_the_submitted_collection(violation, echo);
        if holds_a_submitted_value(&stated) {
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

/// Whether this read holds the value the CALLER submitted at `violation`'s member: a member
/// the request carried no value at has none, a `@sensitive` one's was withheld by the
/// validating walk, and a collection nothing read back carries the walk's own summary of its
/// size rather than anything a caller sent.
///
/// The ONE statement of that question: the renderer behind every operation asks it too, of
/// the clauses this layer hands it ([`super::constraint_refusal`]), so the two cannot drift.
#[must_use]
pub(super) fn holds_a_submitted_value(violation: &Violation) -> bool {
    if violation.value.is_none() || violation.sensitive {
        return false;
    }
    let summarised = matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) && submitted_collection(violation).is_some();
    !summarised
}

#[cfg(test)]
mod tests;
