// SPDX-License-Identifier: CC0-1.0

//! Every constraint of a route's published contract judged at the SAME boundary, including
//! the ones this service's own copy of the model omits.
//!
//! # The rule
//!
//! A constraint the published contract of a route declares on an input member is judged at
//! the request boundary, before any handler of that route runs, and ONE request's violations
//! of those constraints are stated together in one envelope, in the order the model declares
//! the members. That is a property of the ROUTE, so it holds whichever endpoint of the route
//! answers: a caller reads the same clauses from either.
//!
//! # The gap this closes
//!
//! The framework's boundary walk judges the constraints THIS service's copy of the model
//! carries. Where a route is published by another copy of the model, a constraint that copy
//! declares may be missing from this one — and a check this service makes up for it with
//! inside a handler is not at the same point: the walk refuses a request for a constraint
//! this copy DOES carry before any handler of the route runs, so the handler never executes
//! and the constraint it would have taken is never stated. The caller is then told about one
//! of the two members it miswrote, and told about the other only once it has fixed the
//! first — while the endpoint whose own copy carries both states both at once.
//!
//! This is that gap closed, for the one route of this service another copy of the model
//! publishes (`GET /revocations`): the constraints that copy declares and this one omits
//! ([`crate::state::omitted_published_constraint_violations`]) are collected from the same
//! request the walk collected its own violations from, and the two sets are stated as one
//! refusal, each clause where its member is declared
//! ([`::service_common::unapplied_patterns::stated_together_keeping_clause_order`], the one
//! place in this tree that merge is written).
//!
//! Nothing of the words is this module's: every clause is the framework's own
//! ([`::aws_smithy_schema_server::Violation::message`]), the refusal is worded through this
//! service's own refusal seam exactly as the walk words one
//! ([`::smithy_server_runtime::Service::override_refusal`]) and rendered in the generated
//! envelope, and which constraints this copy omits is the state module's one statement of
//! them. So a refusal carrying a clause this gate contributed and one carrying only the
//! walk's cannot differ in anything but the clauses.
//!
//! # Why a wrapper, and where it sits
//!
//! [`::smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE —
//! the request is out of reach there, so a constraint about a VALUE cannot be judged at that
//! seam. A wrapper in front of the operation has the request, which is why this is one.
//!
//! It sits INSIDE the reading of a query-bound timestamp
//! (`service_common::query_timestamps`), so the request it reads is the one the layers behind
//! it read, and OUTSIDE the layer that quotes a refused value
//! (`service_common::quoted_refusals`), which renders the walk's own refusal for every
//! request this gate hands on untouched.
//!
//! A request whose published constraints this copy of the model carries are all satisfied is
//! handed on: its own constraints are then judged by the handler before anything it decides,
//! which is the same point in the order, and the refusal keeps the modelled error channel it
//! has always been answered through.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::unapplied_patterns::stated_together_keeping_clause_order;
use ::smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, OperationContext, Refusal,
    ServerHttpProtocol, Service, Violation,
};

/// How the violations of ONE request are collected: the framework's own collecting walk
/// bound to one operation (`service_common::validation::refusing_violations`), or the
/// constraints the route's published contract declares that this copy of the model omits.
///
/// A function POINTER rather than a type parameter, so the body below is compiled once
/// however many operations are served behind it.
type Violations = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// One modelled operation, served so that every constraint of its route's published contract
/// one request broke is stated in the ONE refusal the boundary states.
///
/// It makes no routing decision and holds no state: `served` is the operation as this service
/// otherwise serves it, and a request whose clauses the layers behind already state in full
/// is handed to it untouched.
pub(super) struct JudgingThePublishedContract {
    /// The operation as this service otherwise serves it.
    served: Box<dyn ErasedOperation>,
    /// The violations the framework's boundary walk finds in a request — the constraints
    /// THIS copy of the model carries.
    walked: Violations,
    /// The violations of the published constraints this copy of the model OMITS.
    omitted: Violations,
    /// The input schema whose member order the clauses of one refusal are stated in.
    schema: &'static Schema,
}

impl JudgingThePublishedContract {
    /// Serve `served` behind this gate, judging `req` against `walked` and `omitted` over the
    /// member order `schema` declares.
    pub(super) fn over(
        served: Box<dyn ErasedOperation>,
        walked: Violations,
        omitted: Violations,
        schema: &'static Schema,
    ) -> Self {
        Self {
            served,
            walked,
            omitted,
            schema,
        }
    }

    /// How this service refuses `req` when it violates a published constraint this copy of
    /// the model omits BESIDE one it carries — and `None` for every other request, which the
    /// layers behind this gate answer exactly as they do today.
    ///
    /// The two early answers are what keeps this gate to the one class only it can state:
    ///
    /// * a request that violates none of the omitted constraints has nothing to add to the
    ///   walk's own refusal;
    /// * a request the walk itself admits reaches the handler, which states those same
    ///   clauses before anything it decides
    ///   ([`crate::state::omitted_published_constraint_refusal`]) — the same point in the
    ///   order, in the same words, through the operation's own modelled error channel.
    ///
    /// A request that does not READ as the operation's input at all (a member the protocol
    /// could not fill) has no values to judge, so the walk's own refusal stands.
    ///
    /// The protocol is read, used and dropped inside this one function, so nothing borrowed
    /// from the service definition is held across the caller's await.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        let protocol = definition.protocol();
        let omitted = (self.omitted)(protocol, req);
        if omitted.is_empty() {
            return None;
        }
        let walked = (self.walked)(protocol, req);
        if walked.is_empty() {
            return None;
        }
        // Each clause where its member is declared, held to the ceiling the walk itself
        // collects one refusal under.
        let violations = stated_together_keeping_clause_order(self.schema, walked, omitted);
        // This service's own wording, asked exactly as the framework's walk asks it, so a
        // refusal stating a clause the walk could not see and one stating the walk's clauses
        // alone are the same answer in everything but the clauses themselves.
        let chosen = svc.override_refusal(&Refusal::Invalid(violations.clone()));
        Some(definition.refusal_response(ProtocolError::Invalid(violations), chosen, req))
    }
}

impl ErasedOperation for JudgingThePublishedContract {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across that await would
            // make this future non-`Send`.
            if let Some(refused) = self.refusal(svc, req) {
                return refused;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped layer's modelled auth schemes: standing in front of an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// The published constraints of `GET /revocations` this service's own copy of the model omits,
/// as violations of the request `req` — empty for a request that satisfies them, and for one
/// that does not read as that operation's input at all.
///
/// The VALUES come from the request read through the service's own protocol and nothing else:
/// which constraints the route publishes, and the clause each earns, are
/// [`crate::state::omitted_published_constraint_violations`]'s, and the members they are
/// stated at are the ones the handler states them at
/// ([`crate::ops::get_revocation_status`]), so neither this gate nor that handler can name a
/// member the other does not.
pub(super) fn revocation_read_omitted_constraints(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    let Some(input) = read_input::<crate::ops::types::GetRevocationStatusInput>(
        protocol,
        req,
        crate::ops::types::GET_REVOCATION_STATUS_INPUT_SCHEMA,
    ) else {
        return Vec::new();
    };
    crate::state::omitted_published_constraint_violations(
        crate::ops::get_revocation_status::PLATFORM_ID_QUERY,
        &input.platform_id,
        crate::ops::get_revocation_status::CERTIFICATE_HASHES_QUERY,
        &input.certificate_hashes,
    )
}

/// `req` read into the input shape `T` through the service's own protocol, or `None` when it
/// does not read as that input at all.
///
/// The framework's own deserializer, the one the walk behind this gate reads the same request
/// with, so the values judged here are the values that walk judged. Deliberately NOT
/// validated: the constraints this copy of the model carries are the walk's to find, and the
/// ones it omits are judged on the values themselves.
fn read_input<T: DeserializableStruct>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &'static Schema,
) -> Option<T> {
    let mut deserializer = protocol.deserialize_input(req, schema).ok()?;
    let read = T::deserialize(&mut *deserializer);
    drop(deserializer);
    read.ok()
}
