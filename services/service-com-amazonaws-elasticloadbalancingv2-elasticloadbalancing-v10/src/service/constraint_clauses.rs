// SPDX-License-Identifier: CC0-1.0

//! The CLAUSES this service states when it refuses a request's arguments: what each one
//! quotes, and the member each one is stated at.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, with
//! one clause per violation — `Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>`. The clause is the only place the server reports the offending
//! input back, so two things about it are facts of the API rather than of the framework's
//! walk:
//!
//! * the value between the quotes is the one the request SENT, rendered the way that value
//!   renders: a string as its own bytes however long they are, and a collection as its
//!   elements (`[<element>, …]`, each structure element as
//!   `<ShapeName>(<member>=<value>, …)`). The framework's own walk states neither — it
//!   renders a long value through a ceiling of its own (a byte-bounded prefix plus
//!   `... [<n> bytes]`) and a collection, whose `@length` is checked ON THE MEMBER before the
//!   walk descends into the elements, as a size summary (`<n> items`, `<n> entries`,
//!   `vendor/smithy-schema-server/src/constraints.rs`). Both are wire text AWS never emits.
//! * a constraint broken by one of a LIST's ELEMENTS is reported ONCE at the LIST MEMBER —
//!   the whole list as the quoted value, the member named with neither a position nor the
//!   collection step, and the element shape's WHOLE declared constraint set nested inside
//!   `Member must satisfy constraint: [ … ]`. The framework's walk states it at the offending
//!   element instead (`<list>.<position>.member`) and names only the constraint that element
//!   happened to break, so a caller is told to correct a member path the request does not
//!   have and is never told the rest of the set the element has to satisfy. Two offending
//!   elements of one list, and two constraints of one element, are therefore ONE validation
//!   error about one member.
//!
//! Nothing else about the refusal moves: the 400, the `ValidationError` code
//! ([`crate::scaffolded::VALIDATION_ERROR`]), the envelope, the clause count, the member paths
//! and every requirement sentence stay the framework's.
//!
//! None of those renderings is this service's own invention: each lives in `service_common`
//! ([`service_common::validation_message`]), shared with every other emulated service whose
//! recordings show it, so the envelope, the member paths, the requirement sentences and the
//! element sets read off the model cannot drift per crate. What is this service's own is the
//! error CODE those clauses travel under and the ORDER an enumerated member's clause STATES a
//! value set in ([`super::enum_value_sets`]).
//!
//! # Why a per-operation wrapper
//!
//! Both renderings need the REQUEST, and
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE: by then the value the walk elided is gone, the list a grouped clause
//! quotes was never carried on a violation at all, and nothing says which operation's input
//! the element sets are to be read off. [`StatedConstraintClauses`] is the layer that has all
//! three — a per-operation wrapper, which re-reads the request through the framework's OWN
//! deserializer and constraint walk
//! ([`service_common::validation::refusing_violations_with_mapped_echoes`], which owns every
//! bound on what one clause may quote), so it cannot find a different set of violations from
//! the walk behind it. A request it does not refuse is handed to the operation untouched, so
//! the framework still owns the whole deserialize -> validate -> handle -> serialize sequence
//! and every status, shape and message it answers with.
//!
//! The refusal itself is worded in ONE place for both layers ([`stated`]): the wrapper asks it
//! with the request's own element sets and lists, and [`refused`] — the whole
//! `Service::override_refusal` body — asks it with neither, which is all a seam holding no
//! request can state.
//!
//! # Which operations
//!
//! EVERY modelled operation, through the one table that already constructs them
//! ([`super::management_events::audited_table`]), because this model constrains string
//! members across its whole surface — a name, an ARN, a tag key or value, an attribute key, a
//! pool id, a page marker — and bounds collections, and the element shapes of collections, on
//! inputs of every kind. An operation whose request breaks no modelled constraint pays nothing
//! for it: the walk finds no violation and the request is handed straight to the operation
//! behind the wrapper.

use std::collections::HashMap;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::ProtocolError;
use service_common::validation::{refusing_violations_with_mapped_echoes, SubmittedEcho};
use service_common::validation_message::aws_validation_refusal_over_elements_quoting;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused, ServerHttpProtocol,
    Service, Violation,
};

/// How this layer reads ONE request: the shared collecting walk, bound to one operation's
/// input schema, answering the violations that refuse it, how a clause can state the value
/// each one is about, and every list the request carried keyed by the member path a clause is
/// stated at.
///
/// Held as a function POINTER rather than reached through a type parameter, exactly as the
/// shared quoting wrapper holds its own
/// ([`service_common::quoted_refusals::QuotedRefusals`]): everything else about stating a
/// refusal is the same work for every operation, so the body below is compiled ONCE instead of
/// once per operation this service serves — which is what keeps the test binary that links
/// every service inside the size an x86-64 release can link.
type Collect = fn(
    &dyn ServerHttpProtocol,
    &RtRequest,
) -> (
    Vec<(Violation, SubmittedEcho)>,
    HashMap<String, String>,
);

/// The `@pattern` rendering this service's clauses state: the expression exactly as the MODEL
/// writes it, anchors included, which is what this API's recorded refusals quote back.
fn as_this_service_quotes_it(pattern: &str) -> String {
    pattern.to_string()
}

/// The refusal `violations` earn, under this service's own error code — the ONE place the
/// renderings above are asked for, whether the clauses were built from the request or in the
/// seam that holds none.
///
/// `input_schemas` are the operation input shapes a grouped clause's element set is read off
/// (empty where the operation is not known, which states no set and so groups nothing), and
/// `quoted_collection` is asked for the list a grouped clause quotes by the member path it is
/// stated at (`None` stating no value at all). Everything else — the envelope, the member
/// paths, the requirement sentences and the grouping itself — is
/// [`aws_validation_refusal_over_elements_quoting`]'s.
fn stated(
    violations: &[Violation],
    input_schemas: &[&'static Schema],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    // The value set an enumerated member's clause states is this service's own, and is
    // restated on the VIOLATION so the clause, the member path and the echoed value stay with
    // the one layer that writes them.
    let stated_sets = Refusal::Invalid(super::enum_value_sets::in_stated_order(violations));
    let refused = aws_validation_refusal_over_elements_quoting(
        &stated_sets,
        input_schemas,
        as_this_service_quotes_it,
        quoted_collection,
    )?;
    Some(Refused {
        // Elastic Load Balancing answers EVERY problem with a request's arguments under this
        // one code, which is what a client branches on.
        code: crate::scaffolded::VALIDATION_ERROR.to_string(),
        message: refused.message,
    })
}

/// The whole `Service::override_refusal` body for a constraint refusal of this service: the
/// clauses above, minus what only the request and the operation it was read for can answer.
///
/// A refusal reaching that seam was raised by the walk BEHIND this wrapper, so neither is in
/// reach: the value half of a clause stays whatever that walk rendered, and a constraint one
/// of a list's elements broke keeps the member path it reported the element at. The stated
/// enum value-set order needs neither and is applied.
pub(crate) fn refused(violations: &[Violation]) -> Option<Refused> {
    stated(violations, &[], &|_| None)
}

/// One modelled operation, served so that a constraint refusal of it states both renderings
/// above.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is the
/// one the generated routing table names for the same key, built from the SAME shared engine,
/// and a request this wrapper does not refuse is handed to it untouched.
///
/// The cost is DELIBERATE, and the same one the shared quoting wrapper states: a request that
/// IS refused is read twice, once here and once by the walk, because the framework hands no
/// already-built input to an operation. Both reads are the framework's own, over bytes its
/// body limits already bound.
pub(crate) struct StatedConstraintClauses {
    operation: Box<dyn ErasedOperation>,
    collect: Collect,
    /// The input shape a grouped clause's element set is read off: the wrapped operation's
    /// own, named where the wrapper is filed so it cannot drift from the operation behind it.
    input_schema: &'static Schema,
}

impl StatedConstraintClauses {
    /// Wrap one operation, already constructed and already behind the audit recorder.
    ///
    /// `O` is the modelled operation whose input schema the request is read against, named
    /// explicitly because `operation` arrives erased: the audit wrapper around it is an
    /// [`ErasedOperation`] and no longer an [`Operation`], so the input shape has to be named
    /// rather than inferred.
    pub(crate) fn over<O: Operation>(operation: Box<dyn ErasedOperation>) -> Self {
        Self {
            operation,
            collect: refusing_violations_with_mapped_echoes::<O>,
            input_schema: <O as Operation>::INPUT_SCHEMA,
        }
    }

    /// How this service refuses `req` — or `None` when `req` breaks no modelled constraint,
    /// which leaves it to the wrapped operation.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        let (refusing, submitted_lists) = (self.collect)(definition.protocol(), req);
        if refusing.is_empty() {
            return None;
        }
        // The value half of a clause the framework elided, or summarised a collection into,
        // restored through the one shared step ([`super::quoted_values`]) rather than through
        // a second spelling of it.
        let violations = super::quoted_values::quoting_submitted_values(refusing);
        let chosen = stated(&violations, &[self.input_schema], &|collection| {
            submitted_lists.get(collection).cloned()
        })?;
        Some(definition.refusal_response(ProtocolError::Invalid(violations), Some(chosen), req))
    }
}

impl ErasedOperation for StatedConstraintClauses {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside this one call:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            if let Some(response) = self.refusal(svc, req) {
                return response;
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

/// Serve `operation` — already constructed, and already behind the audit recorder — with
/// every constraint clause of its refusals stated as this module's header describes.
pub(crate) fn stating_the_clauses<O: Operation>(
    operation: Box<dyn ErasedOperation>,
) -> StatedConstraintClauses {
    StatedConstraintClauses::over::<O>(operation)
}
