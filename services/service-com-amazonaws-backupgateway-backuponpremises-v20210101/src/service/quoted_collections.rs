// SPDX-License-Identifier: CC0-1.0

//! The one half of a constraint refusal of this service that [`super::override_refusal`]
//! cannot state: the COLLECTION a clause about a collection member is about.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, over
//! one clause per violation, each naming the value that was rejected, the member path it sat
//! at and the requirement it failed. The value is the only place a refusal reports the
//! request's own input back, so a client comparing it against what it sent has to see that
//! input.
//!
//! A `@length` on a collection is checked ON THE MEMBER, before the validating walk descends
//! into its elements, so the only rendering the framework has for the rejected value there is
//! a SUMMARY of the collection's SIZE — `<n> items` for a list
//! (`vendor/smithy-schema-server/src/constraints.rs`) — which is not a value any caller sent.
//! The value such a clause states is the collection itself: its elements in request order,
//! comma-separated, in brackets, each structure element as
//! `<ShapeName>(<member>=<value>, …)`.
//!
//! # Why a per-operation layer
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations alone and never the request they were found in, so the elements cannot be
//! recovered there. This layer is where they can: a per-operation wrapper, which has the
//! request and can re-read it.
//!
//! The tree's TURNKEY wrapper for that
//! (`service_common::submitted_collections::StatedClauseTable` over
//! `QuotingSubmittedCollections`) states each clause with the FRAMEWORK's own sentence. This
//! service does not word its clauses that way — it states a `@pattern` as the character class
//! a value must satisfy rather than as the anchored expression the model writes
//! ([`super::constraint_clause`]) — and the shared pass would drop that from any refusal
//! that also carries a quoted collection. So the whole refusal is worded through this
//! service's own seam, reached from here, exactly as the sibling services with their own
//! clause wording do (`service-com-amazonaws-codebuild-codebuild-20161006`,
//! `service-com-amazonaws-apiportal-apiportalcontrolservice`).
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and the
//! rendered collections come from the tree's shared collecting walk
//! (`service_common::validation::refusing_violations_with_rendered_collections_and_echoes_up_to`,
//! which runs the protocol's own deserializer and the framework's own `constraints::validate`
//! and owns every bound on what one clause may quote), the restoring rule is
//! `service_common::validation_message::quoting_the_submitted_collection`, each clause and the
//! envelope over them are the ones [`super::constraint_envelope`] words every other
//! constraint refusal of this service with, and the status and the wire envelope come from
//! the framework's own refusal channel. A refusal with no such clause is left to that channel
//! untouched, so a request this layer changes nothing about is answered exactly as before.
//!
//! # Which clauses quote their collection, and which keep the framework's summary
//!
//! Every clause stated at a member the shared walk could render the submitted collection of,
//! the EMPTY collection a request carried nothing in included (`[]`). Two classes keep the
//! framework's own count summary, both the fail-safe direction: a member whose value that walk
//! WITHHELD — one the model marks `@sensitive`, where a clause quoting the collection would be
//! the one place the value could still be disclosed — and a collection past the walk's own
//! position and byte bounds. The clause still names the member, the requirement and the bound
//! that was broken.
//!
//! A clause about a constraint one ELEMENT broke is NOT moved: this service states it at the
//! element's own path, as the framework's walk reports it
//! (`tests/all/element_position_counts_from_one.rs` pins that), so only the value half of a
//! clause stated at a COLLECTION member differs from what the framework's channel renders.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use service_common::validation::{
    modelled_instant, refusing_violations_with_rendered_collections_and_echoes_up_to,
    PrintedStructures, SubmittedEcho, MAX_RESTORED_ECHO,
};
use service_common::validation_message::{float_value_text, quoting_the_submitted_collection};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refused,
    ServerHttpProtocol, Service, Violation,
};

/// How many member POSITIONS the collecting walk records from one request.
///
/// A composite renders only when every one of its children was walked, so a clause quoting a
/// collection of structures needs a position for each element and for each member of each
/// element. Derived from the MODEL rather than from the request: the longest collection any
/// input of this service declares is `BandwidthRateLimitIntervals`, and a request ONE element
/// past its bound presents that many elements of an interval's members plus the days each
/// interval names, so nothing about this ceiling is sized by the caller. The shared walk's
/// flat default stops short of that, which would answer a count no clause could quote for the
/// very member the refusal is about.
const RECORDED_POSITIONS: usize = (crate::state::MAX_BANDWIDTH_RATE_LIMIT_INTERVALS + 1)
    * (INTERVAL_MEMBERS + crate::state::MAX_INTERVAL_DAYS_OF_WEEK + 1)
    + 64;

/// How many members `BandwidthRateLimitInterval` declares —
/// `AverageUploadRateLimitInBitsPerSec`, `StartHourOfDay`, `EndHourOfDay`,
/// `StartMinuteOfHour`, `EndMinuteOfHour` and `DaysOfWeek`
/// (`smithy_query(query="shape",shape="BandwidthRateLimitInterval")`) — each a position of the
/// walk above.
const INTERVAL_MEMBERS: usize = 6;

/// How one wrapper reads one request: the framework's own walk, bound to one operation's input
/// shape, and this service's wording over what it found.
///
/// A function POINTER, so the wrapper below is ONE type and one compiled `run` for every
/// operation served through it rather than one per operation.
type Refuse = fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<(Vec<Violation>, String)>;

/// One modelled operation, served so that a constraint clause about a collection member states
/// the collection the request carried.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is the
/// one the generated routing table names for the same key, built from the SAME shared engine,
/// and a request it does not refuse is handed to it untouched — so the framework still owns
/// the whole deserialize -> validate -> handle -> serialize sequence and every status, shape
/// and message it answers with.
///
/// The cost is DELIBERATE: the body of a request to such an operation is read twice, here and
/// in the operation's own sequence, because the framework hands no already-built input to an
/// operation. Which operations pay it is stated by [`quoting_submitted_collections`].
struct QuotingSubmittedCollections {
    operation: Box<dyn ErasedOperation>,
    refuse: Refuse,
}

impl QuotingSubmittedCollections {
    /// How this service answers `req`, or `None` when nothing about its refusal is this
    /// layer's to state and the wrapped operation is the one to serve it.
    ///
    /// The whole answer is decided — and the borrow of the definition it is rendered through
    /// taken and dropped — BEFORE any await: `&dyn ErasedServiceDefinition` is not `Sync`, so
    /// holding one across one would make the future below non-`Send`.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        // The codec the request is SERVED in, resolved the way the framework's own dispatch
        // resolves it: this service declares two protocols and serves each request in the one
        // it names, so a pass reading the body with the other codec would find a different
        // violation set, or none at all.
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| definition.wire_protocol(req).protocol());
        let (violations, message) = (self.refuse)(protocol, req)?;
        // Rendered through the framework's own refusal channel, so the status, the envelope
        // and the wire form are the protocol's and only the value half of a clause about a
        // collection differs from what that channel would have rendered on its own.
        Some(definition.refusal_response(
            ProtocolError::Invalid(violations),
            Some(Refused {
                code: super::VALIDATION_EXCEPTION.to_string(),
                message,
            }),
            req,
        ))
    }
}

impl ErasedOperation for QuotingSubmittedCollections {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        match self.refusal(svc, req) {
            Some(refused) => ::service_common::served_future::answered(refused),
            None => self.operation.run(svc, req, ctx),
        }
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The refusal `req` earns against `Op`'s own modelled constraints when at least one of its
/// clauses can state a collection the request submitted — the violations as this service
/// states them and the whole message over them — or `None`, which is every other request,
/// including one those constraints refuse only by clauses this changes nothing about.
///
/// Only the READ of the request is per operation: the operation's own deserializer and the
/// `Schema` its violations are found against. What the read yields is stated by one body
/// shared by every operation of the pass ([`quoting_refusal_of`]).
fn quoting_refusal<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, String)> {
    // The mode that RENDERS each collection the walk reached and pairs it with the violation
    // it belongs to: a collection of STRUCTURES is quoted as well as one of scalars, which is
    // what a clause about this service's one bounded collection member has to state.
    let (violations, _collections, echoes) =
        refusing_violations_with_rendered_collections_and_echoes_up_to::<Op>(
            protocol,
            req,
            RECORDED_POSITIONS,
            // One LEAF value is quoted up to the shared ceiling: no member this service
            // declares admits a longer one (the longest is the 180-character `GatewayArn`),
            // so this service states no ceiling of its own.
            MAX_RESTORED_ECHO,
            // A structure is printed over the members the request SET, which is the form the
            // recorded clauses of this service quote.
            PrintedStructures::MembersSubmitted,
            // No member of this service's inputs is a timestamp or a floating-point number,
            // so both renderings are the tree's shared ones.
            modelled_instant,
            float_value_text,
        );
    quoting_refusal_of(violations, echoes)
}

/// [`quoting_refusal`] once the request has been READ: the violations as the walk found them,
/// each paired with how a clause may state the value it is about.
///
/// Takes the read's results rather than the operation TYPE, so the whole statement of such a
/// refusal is compiled once for this service instead of once per operation.
fn quoting_refusal_of(
    violations: Vec<Violation>,
    echoes: Vec<SubmittedEcho>,
) -> Option<(Vec<Violation>, String)> {
    let mut quoted_a_collection = false;
    let mut stated: Vec<Violation> = Vec::with_capacity(violations.len());
    for (violation, echo) in violations.into_iter().zip(echoes) {
        // The ONE restoring rule, which touches only a clause whose stored value is the
        // framework's summary of a collection's SIZE and leaves every other clause — and every
        // value that walk withheld — exactly as it found it.
        let restated = quoting_the_submitted_collection(violation.clone(), echo);
        quoted_a_collection |= restated.value != violation.value;
        stated.push(restated);
    }
    if !quoted_a_collection {
        return None;
    }
    // Every clause and the envelope over them are the ones this service words every other
    // constraint refusal with, so the only difference from the refusal the framework's own
    // channel would have rendered is the collection a clause about a collection quotes.
    let message = super::constraint_envelope(&stated)?;
    Some((stated, message))
}

/// The operations this service serves through the quoting pass, each built from the SHARED
/// engine so a wrapped operation reads and writes the one store.
///
/// The set is the operations whose input declares a collection member a clause can be stated
/// AT — one the model gives a `@length`, which is the only way a clause about the collection
/// itself arises. `PutBandwidthRateLimitSchedule` is the one input of this model that declares
/// one: its `BandwidthRateLimitIntervals` is `@length(min: 0, max: 20)` and each interval's
/// `DaysOfWeek` is `@length(min: 1, max: 7)`
/// (`smithy_query(query="shape",shape="PutBandwidthRateLimitScheduleInput,BandwidthRateLimitInterval")`),
/// while every other input carries scalars or an UNBOUNDED list (`Tags`, `TagKeys`,
/// `VmwareToAwsTagMappings`) — so no other operation can produce such a clause and no other
/// request is read twice for nothing.
/// `tests::every_input_declaring_a_bounded_collection_is_served_through_the_pass` rebuilds
/// that set from the Smithy model that ships beside this crate and holds this table against
/// it.
///
/// Keyed by the routing key the protocol resolves — the operation's own modelled name, read
/// off the operation rather than spelled again — so a wrapped operation cannot land under a
/// key the protocol never resolves, and every operation absent from this table is served
/// exactly as before.
pub(super) fn quoting_submitted_collections<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    type Scheduled<Eng> = crate::ops::put_bandwidth_rate_limit_schedule::PutBandwidthRateLimitSchedule<Eng>;
    let mut table = OperationRoutingTable::new();
    table.add_operation(
        <Scheduled<Eng> as Operation>::NAME,
        Box::new(QuotingSubmittedCollections {
            operation: Box::new(Scheduled::<Eng>::new(Arc::clone(engine))),
            refuse: quoting_refusal::<Scheduled<Eng>>,
        }),
    );
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far below an operation's input a member declaring a bounded collection is looked
    /// for: the input's own members, the structures they target, and the elements of the
    /// collections those declare. Deeper than any input of this model nests.
    const MAX_MEMBER_DEPTH: usize = 3;

    /// The Smithy model this crate ships, parsed — the authority on which inputs declare a
    /// bounded collection, read off the model rather than listed beside the table.
    fn model() -> ::serde_json::Value {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "smithy-model/com-amazonaws-backupgateway-backuponpremises-v20210101.json",
        );
        let text = ::std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("the model {path:?} must be readable, got {error}"));
        ::serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("the model {path:?} must be JSON, got {error}"))
    }

    /// The shape map of the model.
    fn shapes(model: &::serde_json::Value) -> ::serde_json::Map<String, ::serde_json::Value> {
        model["shapes"]
            .as_object()
            .unwrap_or_else(|| panic!("the model must hold a shape map"))
            .clone()
    }

    /// The short name of a Smithy shape id: everything after the namespace separator.
    fn short_name(id: &str) -> &str {
        id.split('#').next_back().unwrap_or(id)
    }

    /// Whether `member`'s own traits, or those of the shape it targets, declare a `@length`:
    /// codegen attaches a member's constraints from both, so a clause about that member can
    /// state either.
    fn bounded(
        shapes: &::serde_json::Map<String, ::serde_json::Value>,
        member: &::serde_json::Value,
    ) -> bool {
        if !member["traits"]["smithy.api#length"].is_null() {
            return true;
        }
        member["target"]
            .as_str()
            .and_then(|target| shapes.get(target))
            .is_some_and(|target| !target["traits"]["smithy.api#length"].is_null())
    }

    /// Whether the structure `shape` declares a collection the model BOUNDS — at its own
    /// members, inside the structures they target, or inside the elements of a collection
    /// they target — which is the only kind of member a clause stated AT a collection can
    /// arise on.
    fn declares_a_bounded_collection(
        shapes: &::serde_json::Map<String, ::serde_json::Value>,
        shape: &::serde_json::Value,
        depth: usize,
    ) -> bool {
        if depth == 0 {
            return false;
        }
        let Some(members) = shape["members"].as_object() else {
            return false;
        };
        members.values().any(|member| {
            let Some(target) = member["target"].as_str().and_then(|id| shapes.get(id)) else {
                return false;
            };
            let kind = target["type"].as_str().unwrap_or_default();
            if (kind == "list" || kind == "map") && bounded(shapes, member) {
                return true;
            }
            let element = target["member"]["target"]
                .as_str()
                .and_then(|id| shapes.get(id))
                .is_some_and(|element| {
                    declares_a_bounded_collection(shapes, element, depth - 1)
                });
            element || declares_a_bounded_collection(shapes, target, depth - 1)
        })
    }

    /// RULE applied to the whole model: every operation whose input declares a collection the
    /// model bounds is served through the quoting pass, and no operation that declares none
    /// is — so an input the model gains such a collection on fails here instead of silently
    /// answering a clause with the framework's count summary, and an operation that can never
    /// produce such a clause is not read twice for nothing.
    ///
    /// The table is built over the unit engine: which engine the operations are constructed
    /// from decides nothing about the table's membership.
    #[test]
    fn every_input_declaring_a_bounded_collection_is_served_through_the_pass() {
        let model = model();
        let shapes = shapes(&model);
        let table = quoting_submitted_collections(&Arc::new(()));
        let mut checked = 0usize;
        for (id, shape) in &shapes {
            if shape["type"] != "operation" {
                continue;
            }
            let operation = short_name(id);
            let bounded = shape["input"]["target"]
                .as_str()
                .and_then(|target| shapes.get(target))
                .is_some_and(|input| {
                    declares_a_bounded_collection(&shapes, input, MAX_MEMBER_DEPTH)
                });
            assert_eq!(
                table.get(operation).is_some(),
                bounded,
                "case {operation:?}: an input that declares a collection the model bounds is \
                 served through the pass and one that does not is not; the model says \
                 bounded={bounded}"
            );
            checked += 1;
        }
        assert!(
            checked > 1,
            "case the model: every operation of this service must have been read, checked \
             {checked}"
        );
    }
}
