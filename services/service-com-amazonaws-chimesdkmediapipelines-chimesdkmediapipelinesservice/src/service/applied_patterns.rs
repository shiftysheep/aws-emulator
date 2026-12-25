// SPDX-License-Identifier: CC0-1.0

//! The class this service's request validator holds a member to where it is NARROWER than
//! the `@pattern` the model publishes for it, applied before any handler runs.
//!
//! ## The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value outside it is refused as
//! a constraint violation — the boundary's `ValidationException` envelope naming the member
//! and quoting the expression this service publishes for it — before any state this service
//! holds is looked at.
//!
//! The framework's constraint walk applies such an expression the way Smithy specifies one, a
//! FIND: the expression must match SOMEWHERE in the value
//! (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here). The validator in
//! front of this service measures the OPEN expression this model gives its opaque members
//! against the whole value instead, with a `.` matching no line terminator — so a value
//! carrying one is refused there and admitted here, since `.*` finds its empty match in any
//! string at all. Such a value then travelled into the handler and was answered from the
//! token store: a different error class, under a different error type, reporting a malformed
//! value as a merely unrecognized one.
//!
//! ## Where the rule lives
//!
//! In the tree's one home for it: `::service_common::unapplied_patterns`, whose
//! [`violations_outside_the_applied_class`] is the entry point for exactly this case — a
//! validator holding a member to a class the model does not publish, because the published
//! expression merely GENERALISES it. What is stated here is only WHICH class that validator
//! applies to WHICH declared expression ([`applied_class`]), as that seam takes it: a
//! predicate over the value, keyed by the expression the MODEL declares, so no member and no
//! operation is named here and a model refresh needs no edit. The positions of an operation's
//! input the class reaches, the reading of the request, the bounds on it and the violation it
//! reports (the member's DECLARED expression) are all that module's.
//!
//! What is this service's OWN stays where it already is: the clause's value half is
//! [`super::quoted_values`]'s, the expression a clause quotes is
//! [`super::published_patterns`]'s through this service's one
//! [`super::EmulatedService::override_refusal`], and the envelope, the code and the status are
//! the framework's refusal channel's — so a refusal taken here reads exactly like one the
//! boundary itself took.
//!
//! ## Why a wrapper
//!
//! [`::smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so a class cannot be applied there: it has to be applied to the
//! REQUEST, against the input schema of the operation the request named. A per-operation
//! wrapper has both, which is why this is one.
//!
//! Every operation of this service is served behind it, inside the authorization gate and in
//! front of the quoting layer ([`super::authorization::Gated`], [`super::quoted_values`]), so
//! the chain is gate, class, quoted refusal, operation: IAM's decision about the action is
//! still taken before the request is read for constraints at all. Which operations carry a
//! member the class speaks for is read off their own input schemas before the request is read,
//! so an operation the rule has nothing to say about pays for no second reading.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::unapplied_patterns::{
    stated_together_keeping_clause_order, violations_outside_the_applied_class, AdmittedValues,
};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, ServerHttpProtocol, Service,
    Violation,
};

/// The expression this model gives a member whose value is OPAQUE to the service — the
/// `NextToken` every listing of this service takes and hands back
/// (`smithy_query(query="operation", operation="ListMediaCapturePipelines")`: `NextToken`
/// targets `String` with `@length` 0..4096 and `@pattern` `.*`) — which publishes no grammar
/// at all.
const OPEN_EXPRESSION: &str = ".*";

/// The characters a `.` does not match: the line terminators of the expression grammar the
/// validator in front of this service measures a value with — the line feed and carriage
/// return, the next-line character, and the line and paragraph separators.
const LINE_TERMINATORS: [char; 5] = ['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'];

/// What the open expression ADMITS where it is measured against the whole value: a value of
/// any length carrying no line terminator, since every character of it has to be matched by a
/// `.` and a `.` matches none of them.
fn carries_no_line_terminator(value: &str) -> bool {
    !value.contains(LINE_TERMINATORS)
}

/// The class this service's validator applies to a member, keyed by the expression the MODEL
/// declares for that member, and `None` for an expression it applies as published.
///
/// The ONE entry is the open expression above: every other expression this model declares
/// states a grammar of its own, which the boundary's own walk applies as written.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    (declared == OPEN_EXPRESSION).then_some(carries_no_line_terminator as AdmittedValues)
}

/// One modelled operation of this service, served behind the class its validator applies.
///
/// It makes no routing decision and holds no state of its own: `served` is the operation as
/// this service otherwise serves it — the quoting layer around the generated operation, built
/// from the SAME shared engine — and a request this wrapper has nothing to say about is handed
/// to it untouched, so every status, shape and message this service answers with is unchanged.
///
/// The operation it stands in front of is carried as two FUNCTION POINTERS and its input
/// schema rather than as a type parameter, so this wrapper is ONE body however many operations
/// are served behind it: a body compiled once per operation of every service is what the test
/// binary linking every service crate cannot afford, which is the reason
/// `::service_common::quoted_refusals::QuotedRefusals` is one type too.
pub(super) struct ApplyingTheClass {
    /// The operation as this service otherwise serves it.
    served: Box<dyn ErasedOperation>,
    /// The input schema of the operation behind this wrapper: what the clauses of one refusal
    /// are placed against.
    schema: &'static Schema,
    /// The values of one request the applied class refuses, read against that operation's own
    /// input shape.
    outside: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
    /// The violations the framework's own walk collects for that operation, each already
    /// quoting the value the request carried — the same collection the quoting layer behind
    /// this one words its refusal from.
    walked: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
}

impl ApplyingTheClass {
    /// Serve `served` — the operation `Op` as this service otherwise serves it — behind the
    /// class.
    pub(super) fn new<Op: Operation>(served: Box<dyn ErasedOperation>) -> Self {
        Self {
            served,
            schema: Op::INPUT_SCHEMA,
            outside: outside_the_applied_class::<Op>,
            walked: super::quoted_values::quoted_violations::<Op>,
        }
    }

    /// How this service refuses `req` when one of its values is outside the class its
    /// validator holds that member to — `None` when every value satisfies it, which leaves the
    /// request to the layer behind this one, refusal and all.
    ///
    /// The protocol is read, used and dropped inside this one function, so nothing borrowed
    /// from the service definition is held across the caller's await.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        let protocol = definition.protocol();
        let outside = (self.outside)(protocol, req);
        if outside.is_empty() {
            return None;
        }
        // The constraints the boundary DOES apply, collected exactly as the layer behind this
        // one collects them, so a request breaking both classes is ONE counted refusal with a
        // clause for each — and so the clause the walk states is worded identically whichever
        // layer rendered it.
        let walked = (self.walked)(protocol, req);
        let violations = stated_together_keeping_clause_order(self.schema, walked, outside);
        // The service's own wording, asked exactly as the framework's walk asks it, so a
        // refusal rendered here and one the walk renders cannot differ in anything but which
        // clauses they carry.
        let chosen = svc.override_refusal(&Refusal::Invalid(violations.clone()));
        Some(definition.refusal_response(ProtocolError::Invalid(violations), chosen, req))
    }
}

impl ErasedOperation for ApplyingTheClass {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across that await would
            // make this future non-`Send`.
            if let Some(refused) = self.refusal(svc, req) {
                return refused;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// The values of one request this service's validator refuses for the class it applies to the
/// member's declared expression, and which the boundary's own walk therefore never states.
///
/// `&[]`: every member this class reaches is a member of an operation's own input shape, so no
/// nested body shape has to be named for the walk to reach it.
fn outside_the_applied_class<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    violations_outside_the_applied_class::<Op>(protocol, req, applied_class, &[])
        .into_iter()
        // The violation already carries the value the caller submitted, which is what every
        // clause of this service quotes ([`super::quoted_values`]), so the echo collected
        // beside it is not read again.
        .map(|(violation, _echo)| violation)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the class the validator applies to the open expression admits a value of any
    /// length and any content EXCEPT one carrying a line terminator, and every other
    /// expression this model declares is applied as published.
    ///
    /// The rows span what the rule generalises over: each line terminator of the grammar, where
    /// in the value it sits, values the class admits (empty, long, multi-byte, the blanks that
    /// are not line terminators), and an expression the class says nothing about.
    #[test]
    fn the_applied_class_admits_every_value_carrying_no_line_terminator() {
        // (case, the value, whether the class admits it)
        let rows: [(&str, String, bool); 12] = [
            ("the empty token", String::new(), true),
            ("an ordinary token", "0123456789abcdef".to_string(), true),
            (
                "a token at the member's modelled maximum",
                "a".repeat(4096),
                true,
            ),
            ("a token of multi-byte characters", "tökén".to_string(), true),
            ("a token carrying a tab", "first\tsecond".to_string(), true),
            ("a token carrying a space", "first second".to_string(), true),
            ("a line feed inside the token", "first\nsecond".to_string(), false),
            ("a line feed ending the token", "token\n".to_string(), false),
            ("a line feed opening the token", "\ntoken".to_string(), false),
            (
                "a carriage return inside the token",
                "first\rsecond".to_string(),
                false,
            ),
            (
                "the next-line character inside the token",
                "first\u{0085}second".to_string(),
                false,
            ),
            (
                "a paragraph separator inside the token",
                "first\u{2029}second".to_string(),
                false,
            ),
        ];
        let class = applied_class(OPEN_EXPRESSION)
            .expect("the open expression is the one this validator applies a class to");
        for (case, value, admitted) in rows {
            assert_eq!(
                class(&value),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {:?}",
                class(&value)
            );
        }
        for declared in [
            r"^arn[\/\:\-\_\.a-zA-Z0-9]+$",
            r"^[0-9a-zA-Z._-]+$",
            r"\S",
            r"^[-_a-zA-Z0-9]*$",
        ] {
            assert!(
                applied_class(declared).is_none(),
                "case {declared:?}: an expression stating a grammar of its own is applied as \
                 published, got a class"
            );
        }
    }
}
