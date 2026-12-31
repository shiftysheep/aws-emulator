// SPDX-License-Identifier: CC0-1.0

//! The floating-point members of this service's responses, rendered the way AWS renders one
//! on the XML wire: as a decimal carrying a fractional part.
//!
//! # The gap this closes
//!
//! A Smithy `double` leaves an AWS XML response as a decimal — a whole value reads `1.0`,
//! `60.0`, never `1`, `60` — while Rust's own rendering drops the fractional part of a whole
//! value (`1.0_f64.to_string() == "1"`), and the framework's XML writer hands the value
//! straight to `to_string()` (`vendor/smithy-schema-server/src/xml.rs`'s
//! `write_double`/`write_float`). So a whole-valued floating-point member of a response left
//! this service in a form no AWS service answers with: a client whose XML/double binding is
//! strict, or one comparing the echoed document against what it sent, read a different
//! lexical value than AWS returns for the same configuration.
//!
//! The rule is the PROTOCOL's rather than any operation's or shape's, and the writer it
//! belongs in cannot be edited here (`vendor/` is read-only), so it is applied at the one
//! seam a service owns: each operation whose output can reach such a member is served behind
//! [`service_common::query_decimal_floats::DecimalFloatsOperation`], which runs the
//! framework's own deserialize -> validate -> handle -> serialize walk and changes nothing but
//! how a floating-point leaf of the response is written. The rendering itself lives in that
//! shared module — this one is the wiring, and states no rendering of its own.
//!
//! # Which operations are served through it
//!
//! Every operation whose MODELLED OUTPUT can reach a floating-point member, named where this
//! service's operations are served ([`super::management_events::audited_table`]). This model
//! declares ONE floating-point shape — `Threshold`, a `double`
//! (`smithy_query(query="shape",shape="Threshold,CloudWatchAlarmConfiguration")`) — reached
//! through its single member `CloudWatchAlarmConfiguration$Threshold`, and so through every
//! output that carries a `HealthCheck`: the create, the update, both reads of a health check
//! and the two listings whose entries are whole health checks.
//!
//! An operation whose output declares no floating-point member is not served through it,
//! because for such an operation the wrapper is a no-op: the rule reaches a value only where
//! the model puts one. `ListHealthChecksBySource` is served through it for the same reason its
//! siblings are — its output carries whole health checks — even though the checks it lists name
//! a health check SOURCE, which the alarm-reading type cannot: what decides the wiring is the
//! member the OUTPUT declares, not which values this service's own rules let reach it.
//!
//! The audited record of a call is built INSIDE this wrapper
//! (`AuditedTable::serve_behind`), so how a response is rendered on the wire cannot change the
//! document a lookup reports.

use service_common::query_decimal_floats::DecimalFloatsOperation;
use smithy_server_runtime::PreDispatchProtocol;

/// One already-constructed operation, served with every floating-point member of its response
/// rendered as decimal text.
///
/// `pre_dispatch` is the envelope the framework renders a pre-dispatch failure of that
/// operation in, handed over by the table that serves it — this service's own `restXml`
/// envelope ([`super::management_events`]), so wrapping changes nothing about how a refused
/// request is answered either.
///
/// The wrapper is still an operation of the same name, input schema, success status and
/// modelled errors ([`DecimalFloatsOperation`]), which is what lets it sit between the audit
/// recorder and the table row without either knowing about the other.
pub fn rendering_decimals<O>(
    operation: O,
    pre_dispatch: PreDispatchProtocol<'static>,
) -> DecimalFloatsOperation<O> {
    DecimalFloatsOperation::new(operation, pre_dispatch)
}
