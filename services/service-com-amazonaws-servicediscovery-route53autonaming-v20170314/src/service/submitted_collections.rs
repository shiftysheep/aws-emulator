// SPDX-License-Identifier: CC0-1.0

//! What THIS service states about its own constraint clauses, and which of its operations
//! are served through the layer that states them.
//!
//! The rule, the wrapper and every guard around it are the tree's shared ones
//! (`service_common::submitted_collections`, the one home for the half of a constraint
//! refusal the framework's walk cannot state — the COLLECTION a clause about a collection
//! member is about). This file supplies only the facts that are this service's own: the
//! error code its constraint refusals carry, the member an error body reports its text in
//! ([`super::error_message_member`]), the order it states a map's entries in
//! ([`super::submitted_map`]), and the three ways it serves an operation: [`quoting`] for
//! one whose model declares a BOUNDED COLLECTION member — the only kind that can produce a
//! clause about a collection, and the only kind that pays for re-reading the request to
//! state it — [`answering`] for every other operation of the main endpoint, whose body is
//! read once, and [`at_the_data_endpoint`] for the operations the model hosts on an endpoint
//! of their own, whose constraint refusals the validation in front of that endpoint words
//! instead ([`super::data_endpoint`]). Which operation is served which way is stated once,
//! where the table is built ([`super::management_events::audited_table`]).
//!
//! Every operation is served BEHIND one more layer of the same kind
//! ([`super::modelled_patterns`]): the other half of a constraint refusal that walk cannot
//! state — a modelled `@pattern` its engine cannot compile, and the order two clauses about
//! one member are stated in.
//!
//! Each wrapper below is handed an operation that is ALREADY behind the audit recorder
//! ([`super::management_events`], which owns the table this service routes from and names
//! which operation is served through which of these layers), so a constraint refusal this
//! file words is recorded as the very refusal the caller was answered with.

use service_common::submitted_collections::{
    AnsweringAs, QuotingSubmittedCollections, StatedClause,
};
use smithy_server_runtime::{ErasedOperation, Operation};

use super::data_endpoint::AtTheDataEndpoint;
use super::modelled_patterns::ApplyingEveryModelledPattern;

/// The error code a constraint refusal of this service carries, which is the one
/// [`super::EmulatedService::override_refusal`] picks for the same class: the restated
/// message travels with the code it would have travelled with, because a client branches
/// on the code.
const INVALID_INPUT: &str = "InvalidInput";

/// What this service states about one of its constraint clauses: the modelled error code,
/// the member an error body reports its text in, and the order a quoted map's entries are
/// stated in.
fn stated_clause() -> StatedClause {
    StatedClause::under(INVALID_INPUT)
        .ordering_entries(super::submitted_map::in_iteration_order)
        .answered(super::error_message_member::with_modelled_message_member)
}

/// Serve one operation with a constraint clause about a collection member QUOTING the
/// collection the request submitted — for an operation whose model declares a bounded
/// collection member, which is the only kind that can produce such a clause.
pub(super) fn quoting<O: Operation + ErasedOperation + 'static>(
    operation: O,
) -> ApplyingEveryModelledPattern {
    applying_every_modelled_pattern::<O>(Box::new(QuotingSubmittedCollections::new(
        operation,
        stated_clause(),
    )))
}

/// Serve one operation with its responses answered as this service answers them and no
/// collection pass at all.
pub(super) fn answering<O: Operation + ErasedOperation + 'static>(
    operation: O,
) -> ApplyingEveryModelledPattern {
    applying_every_modelled_pattern::<O>(Box::new(AnsweringAs::new(
        operation,
        stated_clause().answered_as,
    )))
}

/// Serve one already-wrapped operation behind the layer that applies the modelled
/// `@pattern`s the boundary validator declares and cannot apply
/// ([`super::modelled_patterns`]) — which every operation of this service's main endpoint is
/// served through, because which of them declare such an expression is read off their own
/// input schemas rather than listed here.
fn applying_every_modelled_pattern<O: Operation>(
    served: Box<dyn ErasedOperation>,
) -> ApplyingEveryModelledPattern {
    ApplyingEveryModelledPattern::new::<O>(
        served,
        INVALID_INPUT,
        super::error_message_member::with_modelled_message_member,
    )
}

/// Serve `operation` at the data endpoint: a request outside the constraints the model
/// declares is refused as that endpoint's validation refuses one, and its responses are
/// answered as this service answers them — the same `AnsweredAs` every other operation above
/// is served with.
pub(super) fn at_the_data_endpoint<O: Operation + ErasedOperation + 'static>(
    operation: O,
) -> AtTheDataEndpoint<O> {
    AtTheDataEndpoint::new(
        operation,
        super::error_message_member::with_modelled_message_member,
    )
}
