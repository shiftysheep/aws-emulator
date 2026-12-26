// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern`s of this model held to the WHOLE submitted value, applied before any
//! handler of this service runs.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST, decided at the boundary before any
//! resource the request names is resolved, and it is read the way the engine AWS validates with
//! reads it: the expression has to account for the WHOLE value, with a `.` matching every
//! character except a line terminator. So the dot repetition this model writes for a
//! description admits a value only while that value stays on ONE line
//! ([`super::single_line_values`]), and a description carrying a terminator is refused
//! `ValidationException` (HTTP 400) naming the member and quoting the expression.
//!
//! The framework's constraint walk reads that same text differently: it compiles a `@pattern`
//! with the `regex` crate and SEARCHES the value with it, and the tree's shared evaluation of
//! an expression compiles a `.` to reach a line terminator too
//! (`::service_common::unapplied_patterns`, whose module header states why). Under either
//! reading `.*` admits every value there is, so the requirement the model states for such a
//! member reached no request: a value AWS refuses as invalid input instead travelled into a
//! handler and was answered from a state lookup — a different error class, naming a resource
//! the caller never got wrong, and, where that resource did exist, a value real EventBridge
//! never stores.
//!
//! Every OTHER expression this model declares pins both of its own ends (`^…$`), so searching
//! for one and matching the whole value against it are the same question, and the boundary's
//! own reading of those is left exactly as it was.
//!
//! # What is stated here
//!
//! The APPLICATION alone. Neither a member nor an expression is named: which positions of an
//! operation's input declare one is read off that operation's own input schema by the tree's
//! one statement of this rule
//! (`::service_common::unapplied_patterns::violations_outside_the_applied_class`), which this
//! module calls, and which values each expression admits is
//! [`super::single_line_values`]'s. So the requirement reaches whatever member of whatever
//! operation declares the expression, and a model refresh needs no edit here.
//!
//! Nothing about the WORDING is here either: the clause such a violation is stated in, the
//! expression it quotes (`crate::state::pattern_requirement`), the order two clauses of one
//! member take ([`super::clause_order`]) and the envelope counting them are
//! [`super::constraint_envelope`]'s, so a refusal taken here reads exactly like one the
//! framework's own boundary took.
//!
//! # Why it is asked here
//!
//! [`::smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so a requirement cannot be applied there: it has to be applied to
//! the REQUEST, against the input schema of the operation the request named. The wrapper this
//! service serves every modelled operation through ([`super::QuotingSubmittedValues`]) has
//! both, which is where this is called from.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Operation, Service, Violation};

/// Every value of `req` whose member's expression does not account for it end to end, as
/// clauses for the refusal this service words — empty for a request whose values the boundary
/// and this front door read the same way, which leaves that request, and every refusal the
/// framework's own boundary states, exactly where they were.
///
/// Each violation arrives beside the value as the caller submitted it, so a clause about it
/// quotes those bytes exactly as a clause restored from the framework's own walk does.
///
/// The protocol is read, used and dropped inside this one call, so nothing borrowed from the
/// service definition is held across the caller's await.
pub(super) fn outside_the_applied_class<Op: Operation>(
    svc: &dyn Service,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    // The codec the request is SERVED in, resolved the way the framework's own dispatch
    // resolves it: a layer that read the request with a different codec from the operation
    // behind it would find a different violation set, or none at all.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    // No nested shape is named: the expression this class is about is declared by the
    // descriptions of this API, every one of which is a member of the request itself.
    ::service_common::unapplied_patterns::violations_outside_the_applied_class::<Op>(
        protocol,
        req,
        super::single_line_values::admitted_values,
        &[],
    )
}
