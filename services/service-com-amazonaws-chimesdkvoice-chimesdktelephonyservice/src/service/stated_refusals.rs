// SPDX-License-Identifier: CC0-1.0

//! The clause a constraint broken by a COLLECTION's elements is stated at, and the value it
//! quotes.
//!
//! # The rule
//!
//! The framework's own walk reports a constraint an element of a list broke once per offending
//! ELEMENT, at `<member>.<position>.member`, naming only the constraint that element broke.
//! AWS states ONE clause at the MEMBER: the value half is the whole list as the caller
//! submitted it, the path carries no position, and the requirement is the element shape's
//! WHOLE declared constraint set nested inside the member's own —
//!
//! ```text
//! 1 validation error detected: Value '[<element>, <element>]' at '<member>' failed to satisfy
//! constraint: Member must satisfy constraint: [Member must satisfy enum value set: [<values>]]
//! ```
//!
//! — so one list breaking an element constraint is ONE validation error about one member,
//! however many of its elements broke it.
//!
//! # Why a layer and not the refusal seam
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE, and the list a grouped clause quotes is carried by no violation: only
//! the REQUEST holds it. So the refusal is stated here, around the operation, which still has
//! it — exactly as the value half of a single clause has to be
//! ([`super::quoted_values`], the chain this layer is one link of).
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and the
//! submitted lists come from the tree's one collecting walk
//! ([`service_common::validation::refusing_violations_with_mapped_echoes`], which runs the
//! protocol's own deserializer and the framework's own `constraints::validate` and owns every
//! bound on what one clause may quote), the value half is restored by the shared step this
//! service's refusals already passed through
//! ([`service_common::quoted_refusals::restored_keeping_withheld`]), and the grouping, the
//! element sets, the nested requirement and the envelope are
//! [`service_common::validation_message`]'s, each clause is the framework's own
//! `Violation::message`, and the status and the wire envelope come from the framework's refusal
//! channel. A request that breaks no modelled constraint is handed straight to the operation
//! behind this layer.
//!
//! What this layer does NOT take from the shared wrapper is its STRUCTURE
//! ([`service_common::quoted_refusals::QuotedRefusals`]): that wrapper words a refusal through
//! `Service::override_refusal`, which is handed the violations alone, so it cannot state a clause
//! about a collection at all. A mode of it that hands the collections to the wording seam is the
//! shared home this layer should move onto once it exists; until then the three lines of
//! wrapping are here and the RULES stay shared.
//!
//! # What this service states, and what it does not
//!
//! Three renderings are this service's own, and they are the same three its refusal seam
//! states, so a refusal this layer words and one that seam words cannot differ:
//!
//! * a `@pattern` requirement quotes the expression this API PUBLISHES for the member's shape
//!   ([`crate::service::published_pattern`]);
//! * an enumerated type's value set is listed in the order the layer in front of this service
//!   walks its own table of the admissible values
//!   ([`service_common::validation_message::in_hashed_enum_order`], the shared home for that
//!   order) — which is neither the order the model declares them in nor a sorted one;
//! * the value half of a clause is the value the caller submitted, however long, restored where
//!   the framework's walk elided it — and left WITHHELD where that walk withheld it, for a
//!   member the model marks `@sensitive`.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::{ProtocolError, ViolationKind};
use ::service_common::quoted_refusals::restored_keeping_withheld;
use ::service_common::validation::refusing_violations_with_mapped_echoes;
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, element_constraint_set, element_set_requirement,
    hashed_enum_order, in_hashed_enum_order, requirement,
};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Service, Violation,
};

/// One already-wrapped operation of this service, served so that a constraint refusal states
/// the clause above.
///
/// The operation behind it is held ERASED and the refusal-stating walk as a function POINTER,
/// so this layer is ONE type rather than one per operation: nothing in the body below is about
/// which type carried the request, and a body compiled once per operation of every service is
/// what the test binary linking every service cannot afford.
pub(super) struct StatedRefusals {
    operation: Box<dyn ErasedOperation>,
    state: StateOfOne,
}

/// How this layer states the refusal of ONE request, bound to the input schema of the operation
/// behind it.
type StateOfOne = fn(&dyn Service, &RtRequest) -> Option<RtResponse>;

impl StatedRefusals {
    /// Serve `operation` — already wrapped in the layers this service wraps every operation in,
    /// so it is an [`ErasedOperation`] and no longer an [`Operation`] — naming the operation
    /// `O` whose input schema its violations are collected and grouped against.
    pub(super) fn over<O: Operation>(operation: Box<dyn ErasedOperation>) -> Self {
        Self {
            operation,
            state: stated_refusal::<O>,
        }
    }
}

impl ErasedOperation for StatedRefusals {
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
            if let Some(refused) = (self.state)(svc, req) {
                return refused;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// How this service refuses `req` against `O`'s own constraints — or `None` when `req` breaks
/// none of them, which leaves it to the operation behind the layer.
///
/// Only the COLLECTING half names the operation; the deciding and the stating are
/// [`stated_over`], one compiled body for every operation of this service, for the reason
/// [`StatedRefusals`] is one type rather than one per operation.
fn stated_refusal<O: Operation>(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    stated_over(
        svc,
        req,
        refusing_violations_with_mapped_echoes::<O>(svc.definition().protocol(), req),
        O::INPUT_SCHEMA,
    )
}

/// [`stated_refusal`] over violations already collected against the input schema `schema`:
/// the half of it that names no operation.
fn stated_over(
    svc: &dyn Service,
    req: &RtRequest,
    collected: (
        Vec<(Violation, ::service_common::validation::SubmittedEcho)>,
        ::std::collections::HashMap<String, String>,
    ),
    schema: &'static ::aws_smithy_schema::Schema,
) -> Option<RtResponse> {
    let definition = svc.definition();
    let (refusing, submitted_lists) = collected;
    if refusing.is_empty() {
        return None;
    }
    // The value half restored where the framework's walk ELIDED it, and left as that walk
    // recorded it where it WITHHELD it (a `@sensitive` member's) — the shared restoring step
    // this service already served its refusals through
    // (`service_common::quoted_refusals::restored_keeping_withheld`), so the rule is not spelled
    // a second time here.
    let violations: Vec<Violation> = refusing
        .into_iter()
        .map(|(violation, echo)| in_hashed_enum_order(&restored_keeping_withheld(violation, &echo)))
        .collect();
    let chosen = aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(violations.clone()),
        crate::service::published_pattern,
        |member| submitted_lists.get(member).cloned(),
        |member| stated_element_set(schema, member),
    );
    Some(definition.refusal_response(ProtocolError::Invalid(violations), chosen, req))
}

/// The requirement a clause states at the collection member `member` for a constraint its
/// ELEMENTS broke: the element shape's whole declared set, each requirement as the framework
/// words it and an enumerated set listed the way the layer in front lists one, nested inside
/// the wrapper that owns the sentence.
///
/// The set itself is read off `schema` — the refusing operation's own input schema — by the
/// shared reader
/// ([`element_constraint_set`]) rather than off the violations, which carry only the
/// constraints that FAILED; the wrapper and every requirement sentence are the shared home's,
/// so the only thing stated here is the ORDER an enumerated set is listed in. `None` for a
/// member that declares no element constraint set, which keeps the framework's own per-element
/// clause.
fn stated_element_set(
    schema: &'static ::aws_smithy_schema::Schema,
    member: &str,
) -> Option<String> {
    let declared = element_constraint_set(&[schema], member)?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| requirement(as_this_service_lists_it(kind)))
        .collect();
    Some(element_set_requirement(&requirements))
}

/// `kind` with an enumerated type's value set in the order the layer in front of this service
/// lists one, and any other constraint unchanged — the same order
/// [`in_hashed_enum_order`] states for a violation's own set, so a set nested inside a
/// collection's clause and one stated at a scalar member cannot be listed two ways.
fn as_this_service_lists_it(kind: ViolationKind) -> ViolationKind {
    match kind {
        ViolationKind::EnumValue(declared) => ViolationKind::EnumValue(
            hashed_enum_order(&declared)
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
        other => other,
    }
}
