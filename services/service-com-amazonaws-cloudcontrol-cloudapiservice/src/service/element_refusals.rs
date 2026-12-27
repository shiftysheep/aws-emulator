// SPDX-License-Identifier: CC0-1.0

//! A constraint a LIST's ELEMENTS break, stated the way this service states it: at the list
//! member, quoting the list the request sent — and, beside it, the requirement an expression
//! whose `.` reaches a line terminator states, which no engine of this tree applies from the
//! expression's text ([`super::applied_patterns`]), the ORDER a member's clauses are stated
//! in, and the VALUE each of them quotes.
//!
//! ## The rules
//!
//! The framework's constraint walk reports such a violation at the ELEMENT it found it on —
//! `'<list>.<1-based position>.member'`, quoting that one element — because that is where the
//! value is. Cloud Control API reports it at the list MEMBER: the subject is the value that
//! member holds, which is the WHOLE list as the request sent it, and the requirement is the
//! element shape's own declared constraint set nested inside
//! `Member must satisfy constraint: [ … ]`. So a client that matches or reports the refusal
//! sees the member it submitted and the value it submitted for it.
//!
//! Beside it, two rules about EVERY clause of this service's constraint envelope:
//!
//! * the clauses about ONE member state the EXPRESSION that member's value has to match
//!   before the bounds on that value's length, where the framework's walk states a broken
//!   bound first ([`in_pattern_first_order`]) — the expression is the shape of the value and
//!   every bound is a measure of it;
//! * the value a clause quotes is the one the REQUEST carried, whole, whatever its length,
//!   where the framework's walk stores an elision of it past a ceiling of its own
//!   (`<prefix>... [<n> bytes]`, which is wire text AWS never emits): the echoed value is how
//!   a caller tells WHICH of its inputs was rejected, so it has to round-trip. The one value
//!   no clause quotes is a `@sensitive` member's, which stays out of the message and leaves
//!   the clause naming the member and the requirement alone.
//!
//! Those are rules about every member of every operation, not about one filter, so they are
//! applied over the violations the framework's OWN walk found rather than in any handler:
//! nothing here re-checks anything, and a request the framework would accept is never refused
//! by this.
//!
//! The grouping, the nesting, the ordering and the envelope are the tree's shared ones
//! (`service_common::validation_message`). What is this service's own is how it quotes a
//! `@pattern` — without the pair of anchors a model writes around a whole-value expression —
//! the ORDER its front door lists an enumerated type's value set in, and the list itself,
//! which no violation carries and only the request can answer
//! (`service_common::validation::refusing_violations_with_lists_withholding_sensitive`).
//!
//! ## Where it is applied
//!
//! In [`super::StatedPerOperation`], the wrapper the operations whose input declares such a
//! list — or a member whose expression this tree's engines read too widely, or one whose value
//! can outrun the framework's echo ceiling — are served through, because every one of those
//! halves needs the REQUEST: `Service::override_refusal` is handed the violations alone, so
//! neither the value a clause states at a list member, nor a value no walk of the boundary
//! refused, nor the bytes the framework elided is among them. A refusal that reaches the
//! centralized walk anyway is stated through the SAME function, so the two paths cannot word
//! one refusal differently — that one just has only the violations to state from.

use ::std::collections::HashMap;

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_common::unapplied_patterns::{
    stated_together, violations_outside_the_applied_class,
};
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, element_constraint_set, element_set_requirement,
    hashed_enum_order, in_hashed_enum_order, in_pattern_first_order, requirement,
};
use ::smithy_server_runtime::{
    Operation, Refusal, Refused, ServerHttpProtocol, Violation, ViolationKind,
};

/// The shapes whose own members carry the element constraints a grouped clause nests.
///
/// A violation path names the member the model constrained in its last segment, and a member
/// schema carries its own traits rather than the members of the shape it targets — so the
/// shapes listed here are the ones DECLARING this model's list members: both criteria of
/// `ResourceRequestStatusFilter` (`Operations` and `OperationStatuses`), which are the only
/// lists of scalar values any input of this service declares
/// (`smithy_query(query="shape",shape="ResourceRequestStatusFilter")`). An operation this
/// model grows a list member in needs the shape declaring it added here, or its clause keeps
/// the framework's own.
const SHAPES_DECLARING_A_LIST_MEMBER: &[&::aws_smithy_schema::Schema] =
    &[&crate::ops::types::ResourceRequestStatusFilter::SCHEMA];

/// The member whose declared FORM this service states a clause about only for a value that
/// READS as an ARN, as a violation path spells it (the member name in lowerCamel).
///
/// The value is a role for this service to perform authorization on rather than a datum the
/// request describes a resource with, and which of the two steps judges it is decided by
/// whether it reads as an Amazon Resource Name at all
/// ([`crate::state::resolved_by_the_authorization_step`]): a value that reads as one names an
/// identity, so whether that identity is a role is a question about the value's FORM and is
/// answered here, by the aggregate constraint report naming the member, the requirement and the
/// expression the member declares; a value that reads as none names no identity to state such a
/// clause about and is refused by the role-authorization step, in its own sentence
/// ([`crate::state::failed_authorization`]).
///
/// The one requirement of this member the door applies whichever of the two the value is, is
/// its `@length` MAXIMUM — the ceiling on how much input this service reads for it — which is
/// refused with that one clause like any other member's.
///
/// One name covers every operation of this service that declares the member, because a
/// violation names the member rather than the operation.
const ROLE_MEMBER_PATH: &str = "roleArn";

/// Whether `violation` is one the constraint report states nothing about: a requirement of the
/// role member other than the ceiling the door applies ([`ROLE_MEMBER_PATH`]), broken by a
/// value that reads as no ARN at all.
///
/// The value read is the one the clause would quote, which for this member is the value the
/// request carried: the member's declared maximum is well inside the ceiling a clause restores
/// a value up to (`::service_common::validation::MAX_RESTORED_ECHO`), and a value past that
/// maximum is the door's anyway. A violation carrying NO value at all (an absent member, or one
/// the model marks `@sensitive`) is the door's too, so a refusal is never dropped for a value
/// neither step can read.
fn about_the_role(violation: &Violation) -> bool {
    violation.path == ROLE_MEMBER_PATH
        && !matches!(violation.kind, ViolationKind::MaxLength(_))
        && violation
            .value
            .as_deref()
            .is_some_and(crate::state::resolved_by_the_authorization_step)
}

/// The refusal this service states for `violations`.
///
/// `lists` answers the value a clause stated at a list member quotes — the list the request
/// sent, keyed by the member path the walk reports that list at — and is EMPTY on the path
/// that has no request in hand, where such a clause states no value at all rather than one
/// rebuilt from the violations: the subject is the value the member held, which only the
/// request carries.
pub(super) fn stated(violations: &[Violation], lists: &HashMap<String, String>) -> Option<Refused> {
    // The clauses about ONE member in the order this service's front door states them — the
    // expression the value has to match ahead of the bounds on its length — and every
    // enumerated type's value set in the order that front door lists one, whichever clause
    // states it.
    let restated: Vec<Violation> = in_pattern_first_order(violations)
        .into_iter()
        .map(in_hashed_enum_order)
        .collect();
    aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(restated),
        // A `@pattern` is quoted as this service publishes one: without the pair of anchors
        // the model writes around a whole-value expression.
        unanchored,
        // The value a clause stated at a list member quotes: the list the request sent, in
        // the order it sent it.
        |collection| lists.get(collection).cloned(),
        // ...and the requirement it nests: the element shape's whole declared set.
        element_set,
    )
}

/// The requirement a clause stated at `collection` nests: the element shape's whole declared
/// constraint set, with an enumerated type's value set in the order this service lists it.
///
/// The set itself is the shared reading of this model's own schemas
/// ([`element_constraint_set`]) — the constraints the model declares on the element shape,
/// constraint for constraint — so it carries the constraints a value SATISFIED as well as
/// the one it broke, which no violation can. `None` where no handed-over shape declares an
/// element constraint set for that member, which leaves the clause the framework's own.
fn element_set(collection: &str) -> Option<String> {
    // The member the model constrained is the path's last segment, declared by the shape
    // that nests it.
    let member = collection.split('.').next_back()?;
    let declared = element_constraint_set(SHAPES_DECLARING_A_LIST_MEMBER, member)?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| match kind {
            ViolationKind::EnumValue(values) => requirement(ViolationKind::EnumValue(
                hashed_enum_order(&values)
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
            )),
            other => requirement(other),
        })
        .collect();
    Some(element_set_requirement(&requirements))
}

/// The refusal this service states for `req` under the operation `O`, and the violations it
/// is about — or `None` when the request breaks nothing at all, which leaves the operation's
/// own sequence to serve it.
///
/// Every refusal of a wrapped operation is stated HERE, from the request, because every half
/// of its clauses needs the request: a constraint a list's ELEMENTS break, whose clause quotes
/// the list the request sent; the requirement an expression this model writes a `.` in states,
/// which no engine of this tree applies from the expression's text
/// ([`super::applied_patterns`]); and the VALUE every other clause quotes, which this service
/// quotes as the request sent it however long it is, where the framework's own walk stores an
/// elision of it past a ceiling of its own. The two found sets are stated TOGETHER, so a
/// request breaking a constraint the walk found and one it did not is ONE counted refusal with
/// a clause for each — the clauses in the order AWS aggregates them in, each naming the
/// member's own declared expression.
pub(super) fn stated_from_request<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, Refused)> {
    // The value a clause quotes is the one the request carried, with the one exception the
    // model states: a `@sensitive` member's value stays out of the message, so the clause
    // about it names the member and the requirement alone.
    let (walked, lists) =
        ::service_common::validation::refusing_violations_with_lists_withholding_sensitive::<O>(
            protocol, req,
        );
    let outside: Vec<Violation> = violations_outside_the_applied_class::<O>(
        protocol,
        req,
        super::applied_patterns::applied_class,
        &[],
    )
    .into_iter()
    // The violation already carries the value this service's clause quotes, so the echo
    // beside it is dropped.
    .map(|(violation, _echo)| violation)
    .collect();
    let violations = stated_together(O::INPUT_SCHEMA, walked, outside);
    // ...with no clause about a role the role-authorization step is the one to resolve: a value
    // that reads as no ARN at all, which that step states its own sentence about
    // ([`ROLE_MEMBER_PATH`]).
    let violations: Vec<Violation> = violations
        .into_iter()
        .filter(|violation| !about_the_role(violation))
        .collect();
    if violations.is_empty() {
        return None;
    }
    let refused = stated(&violations, &lists)?;
    Some((violations, refused))
}

/// Whether the framework's own constraint walk refuses `req` under the operation `O` and
/// everything it found is about the role member ([`ROLE_MEMBER_PATH`]) — in which case the
/// request is served PAST that walk, so the value reaches the role-authorization step instead
/// of being answered by a constraint report
/// ([`::service_common::past_the_walk`], the shared two steps for a modelled requirement a
/// service does not apply on the wire).
pub(super) fn only_the_role_member<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> bool {
    ::service_common::past_the_walk::only_unapplied_requirements::<O>(protocol, req, about_the_role)
}
