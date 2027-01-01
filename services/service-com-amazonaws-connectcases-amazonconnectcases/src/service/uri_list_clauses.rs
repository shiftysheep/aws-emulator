// SPDX-License-Identifier: CC0-1.0

//! Where a constraint broken by one ELEMENT of a list the request carries OUTSIDE its body is
//! stated.
//!
//! # The rule
//!
//! The framework's validating walk reports such a constraint at the offending ELEMENT —
//! `<list>.<1-based position>.member`, echoing that one element and naming only the bound it
//! broke — while AWS states it once at the LIST MEMBER: it quotes the whole collection the
//! request carried, in the bracketed form a list is rendered in, names the containing member,
//! and states every requirement the ELEMENT shape declares nested inside
//! `Member must satisfy constraint: [ … ]` — a `@length` maximum followed by its minimum, which
//! is `0` where the model declares none.
//!
//! # Why this is a layer and not a wording seam
//!
//! The collection a clause quotes is the value no violation carries: the walk reports one
//! element, and [`::smithy_server_runtime::Service::override_refusal`] is handed the violations
//! alone. Only a layer that still has the REQUEST can answer it, so the operations whose lists
//! travel outside the body are served behind the shared wrapper that owns that re-read and
//! every bound on what one clause may quote ([`QuotedRefusals`]), which asks this service for
//! the whole refusal with those collections beside it. The grouping, the element sets and the
//! envelope are the shared ones ([`::service_common::validation_message`]), so nothing about
//! the sentence is restated here.
//!
//! # Which operations
//!
//! The two whose model binds a LIST outside the request body: `ListFieldOptions`, whose
//! `values` is `@httpQuery("values")` over elements `@length(max 100)`, and `UntagResource`,
//! whose `tagKeys` is `@httpQuery("tagKeys")` over elements `@length(1..128)` with a
//! `@pattern` (`smithy_query(query="operation", operation="ListFieldOptions,UntagResource")`).
//! Every other list of this model travels in a request BODY, which is refused by the layer
//! ahead of the handlers under one fixed sentence that names no member at all
//! ([`crate::service`]), so no clause is stated for it — and each of these two is still served
//! behind that same door, since the door is what fronts whatever body they carry.

use ::aws_smithy_schema::Schema;
use ::service_common::front_door::FrontDoor;
use ::service_common::quoted_refusals::QuotedRefusals;
use ::service_common::validation::MAX_RESTORED_ECHO;
use ::smithy_server_runtime::{Operation, OperationRoutingTable, Refusal, Refused};
use ::std::sync::Arc;

/// The shapes a refused COLLECTION's element set is looked up in: the inputs of the operations
/// served behind this layer.
///
/// A member schema carries its target shape's TYPE and not the members of the shape it targets,
/// so a collection is found under the shape that DECLARES it; both of these declare theirs at
/// the top level of the operation input.
const DECLARING_SHAPES: &[&Schema] = &[
    crate::ops::types::LIST_FIELD_OPTIONS_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
];

/// `refusal` as this service states it, with `quoted_collection` asked for the collection a
/// clause stated at a list member quotes.
///
/// A `@pattern` is quoted as the MODEL declares it, which is the rendering this service's
/// refusals already state everywhere else: the framework's own clause quotes the expression
/// verbatim and this service rewords none of them.
fn stated(refusal: &Refusal, quoted_collection: &dyn Fn(&str) -> Option<String>) -> Option<Refused> {
    ::service_common::validation_message::aws_validation_refusal_over_elements_quoting(
        refusal,
        DECLARING_SHAPES,
        str::to_string,
        quoted_collection,
    )
}

/// Serve the operations whose lists travel outside the request body behind the layer that
/// states such a refusal, each still in front of this service's own front door.
///
/// The largest value one clause may quote is the shared ceiling: the longest member either
/// operation declares is `nextToken` at `@length(0..9000)`, far below it, so no clause of
/// either is elided and none is sized by the request.
pub fn serve<Eng: Send + Sync + 'static>(table: &mut OperationRoutingTable, engine: &Arc<Eng>) {
    type Options<Eng> = crate::ops::list_field_options::ListFieldOptions<Eng>;
    type Untag<Eng> = crate::ops::untag_resource::UntagResource<Eng>;
    table.add_operation(
        <Options<Eng> as Operation>::NAME,
        Box::new(QuotedRefusals::over_grouping_elements_quoting_up_to::<
            MAX_RESTORED_ECHO,
            Options<Eng>,
        >(
            Box::new(FrontDoor::new(Options::new(Arc::clone(engine)))),
            stated,
        )),
    );
    table.add_operation(
        <Untag<Eng> as Operation>::NAME,
        Box::new(QuotedRefusals::over_grouping_elements_quoting_up_to::<
            MAX_RESTORED_ECHO,
            Untag<Eng>,
        >(
            Box::new(FrontDoor::new(Untag::new(Arc::clone(engine)))),
            stated,
        )),
    );
}
