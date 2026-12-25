// SPDX-License-Identifier: CC0-1.0

//! The one constraint clause of this service whose wording depends on WHICH operation the
//! request named: a value outside a modelled `@range` the request body carried.
//!
//! # The rule
//!
//! DataZone words a `@range` violation two ways, and which one it words depends on the
//! operation that was called:
//!
//! * the searches over a domain's USER and GROUP profiles state the rejected value in the
//!   clause, exactly as the request sent it: `Value '<v>' at '<member>' failed to satisfy
//!   constraint: Member must have value less than or equal to <max>`;
//! * every other operation of this service names the member alone: `Value at '<member>'
//!   failed to satisfy constraint: …`.
//!
//! The same member of the same shape is recorded BOTH ways, which is what rules out every
//! narrower reading of it: `maxResults` targets `MaxResults` (`@range` min 1, max 50) in each
//! operation that takes it, and the live wire states the value for the search over user
//! profiles, which carries the member in the request body, while withholding it both for the
//! search over types, which carries that member in the request body too, and for the
//! data-source listing, which binds the same member `@httpQuery("maxResults")`. So the
//! BINDING the value arrived in decides nothing: the operation does. Every other clause of
//! this service — a length bound, an enum value set, repeated items — names the member alone
//! whichever operation took the member and wherever the value arrived
//! ([`super::validation_message`]), so this is the one place the operation decides a
//! sentence.
//!
//! # Why a front is needed for it
//!
//! The framework validates the built input against the model BEFORE any handler runs and
//! renders what it refuses through
//! [`smithy_server_runtime::Service::override_refusal`], which is handed the violations and
//! nothing else: a violation carries the member PATH and the constraint it broke, never the
//! operation that was named, so the two wordings above cannot be told apart there.
//! [`RangedBodyMembers`] closes that gap. The operations whose clause states the value are
//! the ones served through it — WHICH they are is the registration in [`super`], which keys
//! each front by the operation's own `Operation::NAME` rather than by a name spelled out
//! here — and a request it finds a value out of range in is answered with the value stated;
//! every other operation falls through to the generated walk, where its range refusal names
//! the member alone like every other clause.
//!
//! The violations come from the tree's shared collector
//! ([`service_common::validation::refusing_violations`], which drives the protocol's own
//! deserializer and the framework's constraint walk over the built input) and the sentence
//! from [`super::validation_message::worded`], so this front cannot refuse a different set of
//! requests than the walk behind it, nor word any other clause differently — only state the
//! one clause above as the service states it.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Service, Violation, ViolationKind,
};

/// Whether the clause about `violation` STATES the value it refused: a violation of a
/// modelled `@range`, and nothing else.
///
/// Read off the VIOLATION alone, so it holds for every member of every operation served
/// through this front and is keyed to no member, bound or value. A member the framework
/// marked `@sensitive` keeps its value withheld whatever constraint it broke, and a violation
/// carrying no value has none to state.
fn states_its_value(violation: &Violation) -> bool {
    if violation.sensitive || violation.value.is_none() {
        return false;
    }
    matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    )
}

/// Serves `O` with its `@range` clause stating the value the request carried, and hands every
/// other refusal and every served request to the generated walk.
///
/// Generic over the OPERATION, not over this service: the input shape to read, the schema to
/// validate against and the key the generated table holds the operation under are the
/// operation's own, taken from its `impl Operation` (`O::INPUT_SCHEMA`, `O::NAME`) rather
/// than spelled out here, so this front validates exactly what the generated walk would and
/// cannot drift from the model.
pub(crate) struct RangedBodyMembers<O>(pub(crate) PhantomData<O>);

impl<O: Operation> ErasedOperation for RangedBodyMembers<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol the service answers in — its own `override_protocol`, which reads
            // this service's codec, falling back to the model's for a service that overrides
            // none.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
            let violations = refusing_violations::<O>(protocol, req);
            if violations.iter().any(states_its_value) {
                // The envelope, the status and every header stay the framework's: this is
                // the same refusal the walk behind this front would render, worded as the
                // service words it.
                let chosen = super::validation_message::worded(&violations, &states_its_value);
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    chosen,
                    req,
                );
            }
            // Nothing this front states: run the generated deserialize -> validate ->
            // handle -> serialize walk, which also renders a refusal this front declined
            // through `override_refusal`.
            super::served_by_the_generated_walk::<O>(svc, req, ctx).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::states_its_value;
    use smithy_server_runtime::{Violation, ViolationKind};

    /// One row: the case, the violation the walk found, and whether the clause about it
    /// states the value it refused.
    type Row = (&'static str, Violation, bool);

    /// A violation of `kind` at `path`, carrying `value` as the request sent it.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: in an operation served through this front, a `@range` clause states the value it
    /// refused and the clause about every other constraint does not.
    ///
    /// The rows differ along what the rule generalises over: which bound of the range broke,
    /// how far past it the value was, how deep in the input the member sits, which constraint
    /// was broken, and whether the member is `@sensitive`. WHICH operations are served
    /// through this front is the registration in `src/service.rs`, driven over the wire by
    /// `tests/all/constraint_clause_values.rs`.
    #[test]
    fn only_a_range_clause_states_the_value_it_refused() {
        let rows: Vec<Row> = vec![
            (
                "the recorded case: above the maximum",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".to_string()),
                    "51",
                ),
                true,
            ),
            (
                "below the minimum",
                violation("maxResults", ViolationKind::MinValue("1".to_string()), "0"),
                true,
            ),
            (
                "far above the maximum",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".to_string()),
                    "1000",
                ),
                true,
            ),
            (
                "a range member nested inside another member",
                violation(
                    "match.1.member.relationPattern.maxPathLength",
                    ViolationKind::MinValue("1".to_string()),
                    "0",
                ),
                true,
            ),
            (
                "a length bound broken by the same member path",
                violation("searchText", ViolationKind::MaxLength(512), "s"),
                false,
            ),
            (
                "an enum value set broken by the same request",
                violation(
                    "searchScope",
                    ViolationKind::EnumValue(vec!["ASSET_TYPE".to_string()]),
                    "TABLE_TYPE",
                ),
                false,
            ),
            (
                "a member the framework marked sensitive",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("50".to_string()),
                    value: None,
                    sensitive: true,
                },
                false,
            ),
        ];

        for (case, violation, states) in rows {
            let actual = states_its_value(&violation);
            assert_eq!(
                actual, states,
                "case {case:?}: expected stating the value to be {states:?}, got {actual:?} \
                 for {violation:?}"
            );
        }
    }
}
