// SPDX-License-Identifier: CC0-1.0

//! The seam a request whose only faults are requirements Config does NOT apply at the wire
//! is served through.
//!
//! A model may declare a bound the real service does not enforce. No handler can admit such
//! a value: the walk that refuses it is model-driven and runs inside the framework's own
//! deserialize -> validate -> handle -> serialize sequence, before any handler is reached, so
//! the only layer that can admit it is one in FRONT of that sequence —
//! [`super::WithSubmittedValues`], the door this service already takes its pre-handler
//! decisions at. The two steps taken there are the shared ones
//! ([`service_common::past_the_walk`]).
//!
//! This module holds only the HANDLE on those two steps, so every unapplied-requirement rule
//! of this service hangs off one seam rather than one per rule: which requirements a given
//! operation leaves unapplied is stated by the module that owns that rule
//! ([`super::unapplied_name_count`], [`super::wire_rule_name_bound`]), and nothing about a
//! model is decided here.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, OperationContext, ServerHttpProtocol, Service};
use std::sync::Arc;

/// Serving one request past the walk: the judgement over the violations the walk finds, and
/// the steps that serve the request when every one of them goes unapplied.
///
/// Held by the operations whose rule says so and by no other
/// ([`super::WithSubmittedValues`] carries `None` everywhere else), so no other operation
/// pays a walk for a requirement it cannot break.
pub(super) struct PastTheWalk {
    /// Whether the walk refuses this request and everything it found goes unapplied, read
    /// off the operation's own input ([`service_common::past_the_walk`]).
    judge: Judge,
    /// The same read -> handle -> serialize the framework's own sequence runs, with the walk
    /// between the read and the handler left out, over the operation built from the shared
    /// engine.
    serve: Arc<Serving>,
}

/// [`PastTheWalk::judge`]: a function POINTER, because the judgement depends on the
/// operation type alone and carries nothing of the request or the engine.
pub(super) type Judge = fn(&dyn ServerHttpProtocol, &RtRequest) -> bool;

/// [`PastTheWalk::serve`]'s answer for one request: `None` for a body that does not read as
/// the operation's input at all, which the framework's own sequence answers.
pub(super) type Serving = dyn for<'r> Fn(
        &'r dyn Service,
        &'r RtRequest,
        &'r OperationContext<'r>,
    ) -> BoxFuture<'r, Option<RtResponse>>
    + Send
    + Sync;

impl PastTheWalk {
    /// The seam over one operation's judgement and one operation's serving, both built by
    /// the module that owns the rule.
    pub(super) fn of(judge: Judge, serve: Arc<Serving>) -> Self {
        Self { judge, serve }
    }

    /// Whether this request is one to serve past the walk.
    pub(super) fn judges(&self, protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> bool {
        (self.judge)(protocol, req)
    }

    /// The operation's own answer to a request served past the walk.
    pub(super) fn serving<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, Option<RtResponse>> {
        (self.serve)(svc, req, ctx)
    }
}
