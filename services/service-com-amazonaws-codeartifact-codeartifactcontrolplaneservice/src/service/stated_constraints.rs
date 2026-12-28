// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint refusal states the
//! two halves the wording seam alone cannot: the value the caller SUBMITTED, and a
//! constraint broken by one of a MAP's VALUES stated at the MAP MEMBER.
//!
//! # Why a wrapper
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations ALONE — never the request they were found in. Two facts about a clause
//! cannot be recovered from a violation:
//!
//! * the value the caller sent, which the framework's walk stores through a byte-bounded
//!   ceiling of its own (a prefix plus `... [<n> bytes]`, wire text no AWS service emits);
//!   and
//! * the MAP a clause grouped at a map member quotes, which is the whole value that member
//!   held and not the one entry that broke the constraint.
//!
//! So both are stated here, where the request still is. Nothing is re-checked and no
//! constraint is enforced twice: the violations come from the framework's OWN machinery
//! through the shared collecting walk
//! ([`::service_common::validation::refusing_violations`] — the protocol's deserializer and
//! `constraints::validate` over the built input, the same walk that follows this layer), so
//! this layer can neither refuse a request the framework would accept nor accept one it
//! would refuse. The WORDS stay with [`super::request_validation`], which this hands the
//! grouped clauses to, so a refusal this layer renders and one the wording seam renders
//! differ in nothing but those two halves.
//!
//! # The grouping rule
//!
//! A constraint declared on a COLLECTION's element shape is checked on each position or
//! entry, so the framework reports it there — a list element at
//! `<member>.<1-based position>.member`, a map value at `<map member>.<key>` — with the one
//! constraint that failed. AWS reports it at the COLLECTION MEMBER: the clause quotes the
//! whole collection the request carried (`[<element>, …]` for a list, `{<key>=<value>, …}`
//! for a map) and nests the element shape's WHOLE declared constraint set inside `Member must
//! satisfy constraint: [ … ]` for a list and `Map value must satisfy constraint: [ … ]` for a
//! map, so one offending collection is ONE validation error however many of its positions or
//! entries — or of one element's constraints — were broken.
//!
//! A LIST's half of that rule is the shared renderer's throughout: the set is read off the
//! wrapped operation's own input schema, where codegen attaches a collection member's element
//! constraints, and the list a clause quotes is the one the REQUEST carried
//! ([`::service_common::validation::submitted_request_lists`], which renders it under the
//! bounds that walk collects leaves under and offers nothing at all for a list it could not
//! read in full). The MAP's half needs the clause built here, because the set it nests is
//! this service's: The sentence, the set read off the
//! operation's input schema, the dedupe and every bound on what one clause may quote are the
//! tree's own ([`::service_common::submitted_collections::stated_map_value_clauses`]); what
//! this crate states is only that this service's recordings show that clause, and the
//! `@pattern` rendering it nests, which is the one this service ADVERTISES for the value shape
//! ([`super::request_validation::published_map_value_expression`], the same text a clause about
//! a member carrying one such value advertises).
//!
//! The entries are quoted in the order the REQUEST wrote them
//! ([`::service_common::submitted_collections::in_submitted_order`]), which is the order a
//! front door holding them in a map that keeps its insertion order states them in. The nested
//! SET is stated as this service states one
//! ([`::service_common::submitted_collections::StatedValueSet`]): the constraints the value
//! shape DECLARES — an enumerated value shape's admissible values in the order this service
//! lists one everywhere else (rule 5 of [`super::request_validation`]) — closed, where that
//! shape is judged by BOUNDS or an EXPRESSION rather than by a declared value SET, with the
//! presence requirement an entry of a map that is not `@sparse` carries
//! ([`::service_common::submitted_collections::presence_beside_declared_bounds`]): this
//! service's recordings show it after a bounded string's set and show an enumerated type's set
//! stated alone. So a set nested in a grouped clause reads exactly like one stated at a member
//! the walk reported.
//!
//! The wrapper is ONE type rather than one per operation — the operation is held ERASED and
//! the two per-operation readings as function POINTERS — because a body compiled once for
//! every operation of every service that wraps one is what the test binary linking every
//! service cannot afford. That is the same shape the shared quoting wrapper this replaces
//! takes ([`::service_common::quoted_refusals::QuotedRefusals`]), and the walk it runs is
//! that wrapper's own mode: the submitted value stated at every position the walk can render
//! one for.

use ::std::collections::HashMap;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service,
    Violation,
};

/// One modelled operation, served with its constraint refusal stated as this service states
/// one.
///
/// Nothing else is re-implemented: a request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error.
pub struct StatedConstraints {
    /// The generated operation this layer serves, held erased so the body below is compiled
    /// once for every operation rather than once per operation.
    operation: Box<dyn ErasedOperation>,
    /// The shared collecting walk, bound to the wrapped operation's input schema: the
    /// violations one request breaks, each quoting the value the caller submitted.
    refusing: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
    /// The clause a constraint one of a MAP's VALUES broke is stated with, keyed by the
    /// violation's own member path ([`grouped_map_clauses`]).
    grouped: fn(&[Violation], &RtRequest) -> HashMap<String, String>,
    /// Every list of scalar elements the request carried, keyed by the member path the
    /// validating walk reports that list at and rendered as the value a clause stated at that
    /// member quotes.
    lists: fn(&dyn ServerHttpProtocol, &RtRequest) -> HashMap<String, String>,
    /// The wrapped operation's input schema, which a LIST member's element constraint set is
    /// read off: the refusal carries only the constraints that FAILED, so the whole set a
    /// grouped clause nests can come from nowhere else.
    input_schema: &'static Schema,
    /// The wrapped operation's wire name, which decides the side of a member's modelled
    /// clauses a requirement this service enforces itself is stated on (rule 3 of
    /// [`super::request_validation`]): the operation that MINTS the resource an identifier
    /// names states it behind them, the ones that ADDRESS a resource by it state it first.
    operation_name: &'static str,
}

impl StatedConstraints {
    /// Wrap one operation, already constructed from the shared engine.
    pub fn new<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self {
            operation: Box::new(operation),
            refusing: ::service_common::validation::refusing_violations::<O>,
            grouped: grouped_map_clauses::<O>,
            lists: ::service_common::validation::submitted_request_lists::<O>,
            input_schema: <O as Operation>::INPUT_SCHEMA,
            operation_name: <O as Operation>::NAME,
        }
    }

    /// How this service refuses `req`, or `None` when `req` breaks no modelled constraint,
    /// which leaves it to the wrapped operation.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        let violations = (self.refusing)(definition.protocol(), req);
        if violations.is_empty() {
            return None;
        }
        // The map a grouped clause quotes is read from the request only for a refusal that
        // names a map ENTRY at all: the reading itself answers nothing for every other
        // violation, and it is bounded per member path by the layer that owns it.
        let grouped = (self.grouped)(&violations, req);
        // The same for the lists a grouped clause quotes: read from the request only for a
        // refusal that names a list POSITION at all, since nothing else can be stated at a
        // collection member.
        let lists = if violations
            .iter()
            .any(|violation| ::service_common::validation::list_of_element(&violation.path).is_some())
        {
            (self.lists)(definition.protocol(), req)
        } else {
            HashMap::new()
        };
        let chosen = super::request_validation::stated_refusal_over_collections(
            self.operation_name,
            &violations,
            &grouped,
            &[self.input_schema],
            &lists,
        );
        Some(definition.refusal_response(ProtocolError::Invalid(violations), chosen, req))
    }
}

/// The grouped clause each violation of `violations` earns as a MAP VALUE's, keyed by the
/// violation's own member path — and nothing at all for a violation that is not one, which
/// keeps the per-violation clause the wording seam states anyway.
fn grouped_map_clauses<O: Operation>(
    violations: &[Violation],
    req: &RtRequest,
) -> HashMap<String, String> {
    ::service_common::submitted_collections::stated_map_value_clauses_stating(
        violations,
        req,
        &[<O as Operation>::INPUT_SCHEMA],
        super::request_validation::published_map_value_expression,
        ::service_common::submitted_collections::in_submitted_order,
        ::service_common::submitted_collections::StatedValueSet::declared()
            .listing(::service_common::submitted_collections::in_hashed_value_order)
            .stating_presence_beside_bounds(),
    )
}

impl ErasedOperation for StatedConstraints {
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
