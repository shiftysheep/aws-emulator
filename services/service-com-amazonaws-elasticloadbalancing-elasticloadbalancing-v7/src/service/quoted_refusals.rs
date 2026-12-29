// SPDX-License-Identifier: CC0-1.0

//! WHAT the clause of a constraint refusal of this service QUOTES: the value the request
//! carried, in full.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, with one
//! clause per violation — `Value '<value>' at '<member path>' failed to satisfy constraint:
//! <requirement>`, inside the `N validation error(s) detected:` envelope. That clause is the only
//! place the server reports the offending input back, so the value between the quotes is a fact
//! of the API: it is the value the request SENT, however long it was. The framework's own walk
//! renders it through a ceiling of its own instead — a byte-bounded prefix followed by
//! `... [<n> bytes]` (`vendor/smithy-schema-server/src/constraints.rs`) — which is wire text
//! Elastic Load Balancing never emits, so a caller comparing the echo against what it sent
//! cannot find its own value in it and a caller fixing the parameter from the clause is shown a
//! value it never submitted.
//!
//! Nothing else about any refusal moves. The `400`, the `ValidationError` code, the envelope, the
//! clause count, the member paths and every requirement sentence stay the framework's, and a
//! refusal in which NOTHING was elided is not answered by this layer at all: it is handed to the
//! operation behind it and the framework's own sequence refuses it exactly as before, under the
//! code that sequence answers it with (an absent required member reaches its deserializer, not
//! its constraint walk, and keeps `MalformedInput`).
//!
//! # Why it is a wrapper rather than `Service::override_refusal`
//!
//! That seam is handed the violations ALONE, and by then the value the walk elided is gone and
//! the request it came from is out of reach. Restoring it takes the request, so it happens where
//! the request still is: around the operation. The wrapper is the one every emulated service
//! whose recordings show this clause shares
//! ([`::service_common::quoted_refusals::QuotedRefusals`], which re-reads the request through the
//! framework's OWN deserializer and constraint walk and owns every bound on what one clause may
//! quote) in the mode that restores the elided value and answers nothing else
//! (`over_restoring_only_elided_values`). This module is only where THIS service joins it: WHICH
//! of its operations are served that way, and the `<RequestId>` its `awsQuery` envelope carries
//! reported on whatever the wrapper answered.
//!
//! # Which operations
//!
//! The ones whose INPUT declares a string member the model BOUNDS — the only clause the
//! framework's walk can elide a value into, since it elides a rendered value past its ceiling and
//! only a string member's value can reach it. This model bounds exactly two shapes
//! (`smithy_query(query="shape",shape="AdditionalAttribute,Tag,TagKeyOnly")`):
//!
//! * `AdditionalAttribute$Key` / `$Value` (`@length` 0..256, `@pattern`), reached by
//!   `ModifyLoadBalancerAttributes`;
//! * `Tag$Key` (`@length` 1..128, `@pattern`), `Tag$Value` (`@length` 0..256, `@pattern`) and
//!   `TagKeyOnly$Key`, reached by `AddTags`, `RemoveTags` and `CreateLoadBalancer`'s `Tags`.
//!
//! Every other operation of this model carries no bounded string on its input, so no request to
//! it can earn an elided clause and wrapping it would cost the binary that links every service a
//! copy of this wiring for nothing. An operation whose request breaks no modelled constraint pays
//! nothing for it either way: the walk finds no violation and the request is handed straight to
//! the operation behind the wrapper.

use ::service_common::query_error_envelope::{with_request_id, RequestIdReportingOperation};
use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, Operation, OperationRoutingTable};
use ::std::sync::Arc;

/// Put one operation in `table` under its own routing key, served so that a constraint refusal of
/// it quotes the value the request carried and so that every error it answers carries the
/// `<RequestId>` this front door's `awsQuery` envelope states.
macro_rules! quoting {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(RequestIdReportingOperation::reported(
                    QuotedRefusals::over_restoring_only_elided_values::<
                        crate::ops::$module::$operation<Eng>,
                    >(::std::boxed::Box::new(
                        crate::ops::$module::$operation::new(Arc::clone($engine)),
                    )),
                    with_request_id,
                )),
            );
        )*
    }};
}

/// The operations of this service whose input carries a member the model bounds (see the module
/// docs), each constructed from the shared engine and served behind the shared quoting wrapper.
pub fn quoting_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting!(
        table, engine,
        add_tags::AddTags,
        create_load_balancer::CreateLoadBalancer,
        modify_load_balancer_attributes::ModifyLoadBalancerAttributes,
        remove_tags::RemoveTags,
    );
    table
}

/// The operation `table` serves for `routing_key`, or `None` for a key it names none for —
/// which is every request the generated routing table answers for itself.
pub fn operation<'t>(
    table: &'t OperationRoutingTable,
    routing_key: &str,
) -> Option<&'t dyn ErasedOperation> {
    table.get(routing_key)
}
