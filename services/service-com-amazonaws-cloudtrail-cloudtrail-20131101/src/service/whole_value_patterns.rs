// SPDX-License-Identifier: CC0-1.0

//! The class CloudTrail's request validator holds a member to where it is NARROWER than the
//! `@pattern` the model publishes for it, applied before any handler of this service runs.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value outside it is refused as
//! a constraint violation — this service's `ValidationException` envelope naming the member
//! and quoting the expression — before any state this service holds is looked at.
//!
//! The framework's constraint walk applies such an expression the way Smithy specifies one, a
//! FIND: the expression must match SOMEWHERE in the value
//! (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here). The validator in
//! front of CloudTrail measures the open expression this model gives its opaque members
//! (`PaginationToken`, `Source`) against the WHOLE value instead, with a `.` matching no line
//! terminator — so a value carrying one is refused there and admitted here: `.*` finds its
//! empty match in any string at all. The recorded `ListChannels` refusal of a `NextToken`
//! carrying a line break is that very clause, quoting that very expression, and this emulator
//! answered it from the token store instead — a different error class, and a malformed value
//! reported as a merely stale one.
//!
//! # Where the rule lives
//!
//! In the tree's one home for it: `::service_common::unapplied_patterns`, whose
//! [`violations_outside_the_applied_class`] is the entry point for exactly this case — a
//! validator holding a member to a class the model does not publish, because the published
//! expression merely GENERALISES it. What is stated here is only WHICH class that validator
//! applies to WHICH declared expression ([`applied_class`]), as that seam takes it: a
//! predicate over the value, keyed by the expression the MODEL declares, so no member and no
//! operation is named and a model refresh needs no edit here. The positions of an operation's
//! input the class reaches, the reading of the request, the bounds on it, and the violation it
//! reports (the member's DECLARED expression) are all that module's.
//!
//! What is this service's OWN stays where it already is: the words such a refusal is stated in
//! are [`super::value_free_envelope`]'s — the one clause rendering every constraint refusal of
//! this service carries — and the code and status are the ones the framework's own boundary
//! answers an input-constraint violation with.
//!
//! # Why it sits in the pre-handling seam
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so a class cannot be applied there: it has to be applied to the
//! REQUEST, against the input schema of the operation the request named.
//! [`super::refused_before_handling`] has both, which is why this is read from there.
//!
//! WHICH operations are served through that seam is stated where every refusal it carries is
//! wired (`super::management_events::audited_table`), and for the same reason: reading a
//! request a second time is one more copy of that operation's own deserializer in every
//! binary this service is linked into, so the seam is put in front of the operations whose
//! input carries a member the class speaks for — `ListChannels` and `ListEventDataStores`
//! (`NextToken`, a `PaginationToken`) and `CreateChannel` (`Source`), which are every member
//! of this model's inputs the open expression is declared on. The class itself is still read
//! off the schema, so none of them names a member here.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::service_common::unapplied_patterns::{
    stated_together, violations_outside_the_applied_class, AdmittedValues,
};
use ::smithy_server_runtime::{Operation, ServerHttpProtocol, Violation};

/// The HTTP status the framework's refusal channel answers a refused input with, which is
/// also the status every client error of this service carries.
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The expression this model gives a member whose value is OPAQUE to the service — a
/// pagination token, a channel source — which publishes no grammar at all
/// (`smithy_query(query="shape", shape="PaginationToken")` / `shape="Source"`).
const OPEN_EXPRESSION: &str = ".*";

/// The characters a `.` does not match: the line terminators of the expression grammar AWS
/// validates with — the line feed and carriage return, the next-line character, and the line
/// and paragraph separators.
const LINE_TERMINATORS: [char; 5] = ['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'];

/// What the open expression ADMITS where it is measured against the whole value: a value of
/// any length carrying no line terminator, since every character of it has to be matched by a
/// `.` and a `.` matches none of them.
fn carries_no_line_terminator(value: &str) -> bool {
    !value.contains(LINE_TERMINATORS)
}

/// The class CloudTrail's validator applies to a member, keyed by the expression the MODEL
/// declares for that member, and `None` for an expression it applies as published.
///
/// The ONE entry is the open expression above: every other expression this model declares
/// states a grammar of its own, which the boundary's own walk applies.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    (declared == OPEN_EXPRESSION).then_some(carries_no_line_terminator as AdmittedValues)
}

/// Every value of `req` this service's validator refuses for the class it applies to the
/// member's declared expression, and which the boundary's own walk therefore never states.
///
/// Empty for an operation none of whose positions carries such an expression, which the shared
/// walk decides off the SCHEMA before it reads the request at all — so an operation this rule
/// has nothing to say about pays for no second reading of its request.
pub(super) fn violations_outside_the_class_applied<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    // `&[]`: every member this class reaches is a member of an operation's own input shape,
    // so no nested body shape has to be named for the walk to reach it.
    violations_outside_the_applied_class::<O>(protocol, req, applied_class, &[])
        .into_iter()
        // The ECHO is what a clause quoting the value would state; every clause of this
        // service states the member and the requirement alone, so only the violation is kept.
        .map(|(violation, _echo)| violation)
        .collect()
}

/// The refusal those violations earn, stated together with the ones the framework's own walk
/// collected (`walked`) so that a request breaking both is ONE counted refusal with a clause
/// for each.
///
/// `None` only where nothing can be stated at all. The clauses are this service's own
/// ([`super::value_free_envelope`]: the member and the requirement, quoting no value), and the
/// body is the framework's `ValidationException` shape, so a refusal taken here reads exactly
/// like one the boundary itself took.
///
/// `schema` rather than a type parameter: the body is about the violations and the response,
/// not about the operation, and one copy of it per operation of every service an emulator
/// links is what a generic body costs.
pub(super) fn refusal(
    protocol: &dyn ServerHttpProtocol,
    schema: &'static Schema,
    walked: Vec<Violation>,
    outside: Vec<Violation>,
) -> Option<RtResponse> {
    let violations = stated_together(schema, walked, outside);
    let message = super::value_free_envelope(&violations)?;
    protocol
        .serialize_error(
            &crate::scaffolded::ValidationException::new(message),
            &crate::scaffolded::VALIDATION_EXCEPTION_SCHEMA,
            super::VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION_STATUS,
        )
        .ok()
}
