// SPDX-License-Identifier: CC0-1.0

//! The one modelled `@pattern` this service does NOT apply: the expression on the
//! `parentTargetArn` a deployment LISTING filters by.
//!
//! # The rule
//!
//! `ListDeployments$parentTargetArn` is a FILTER the request carries in the query string:
//! it selects the subdeployments recorded under that parent and nothing else. Greengrass
//! does not hold such a filter to the `ThingGroupARN` expression its model declares for the
//! member — a value naming a resource of another kind is accepted, and the listing simply
//! reports the deployments stored under it, which for a value no subdeployment names as its
//! parent is none at all. The member's expression is a requirement of the deployments the
//! filter can match, not of the request.
//!
//! The same model binds that member's expression on `CreateDeployment`, where the ARN names
//! the parent a subdeployment is CREATED under rather than a filter, and it is applied there
//! exactly as the model declares it: this module reaches one member of one operation.
//!
//! # Why a per-operation layer
//!
//! The walk that holds a request to the model's declared constraints is model-driven and
//! runs inside the framework's own deserialize -> validate -> handle -> serialize sequence,
//! before any handler is reached, so no handler can admit such a value. The layer that can
//! is one in FRONT of that sequence: a request the walk refuses, and refuses for NOTHING
//! BUT this expression, is read, handled and serialized by the same three steps that
//! sequence runs with the walk between the read and the handler left out
//! (`service_common::past_the_walk`, the workspace's one way of doing it). Every other
//! request — including one that breaks any other modelled requirement, this member's
//! expression on any other operation included — is handed to the generated
//! [`ErasedOperation::run`], which owns the full sequence and every modelled refusal.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::ViolationKind;
use aws_smithy_schema_server::Violation;
use smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

/// One modelled operation served in front of the framework's constraint walk.
///
/// `answered_here` is asked of each violation that walk found; when it holds for every one
/// of them the request is served past the walk, and otherwise the walk's own refusal stands.
pub(super) struct ServedPastTheWalk<O> {
    /// The operation this stands in front of, already built from the shared engine.
    operation: O,
    /// Whether one violation is a requirement this service does not apply.
    answered_here: fn(&Violation) -> bool,
}

impl<O> ServedPastTheWalk<O> {
    /// Wrap one operation, already constructed from the shared engine, together with the
    /// requirements it is served past.
    pub(super) fn new(operation: O, answered_here: fn(&Violation) -> bool) -> Self {
        Self {
            operation,
            answered_here,
        }
    }
}

impl<O: Operation + ErasedOperation> ErasedOperation for ServedPastTheWalk<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Judged in one call that reads, uses and drops the protocol: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await below
            // would make this future non-`Send`.
            if self.serves_past_the_walk(svc, req) {
                // `None` is a body that does not read as this operation's input at all,
                // which the framework's own sequence answers in this service's envelope.
                if let Some(served) = ::service_common::past_the_walk::served_past_the_walk(
                    &self.operation,
                    svc,
                    req,
                    ctx,
                )
                .await
                {
                    return served;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

impl<O: Operation> ServedPastTheWalk<O> {
    /// Whether the walk refuses `req` and everything it found is a requirement this service
    /// does not apply — the request the three steps above serve.
    ///
    /// The violations come from the framework's OWN deserializer and constraint walk,
    /// through the one shared judgement (`service_common::past_the_walk`), so this and the
    /// walk behind it cannot find a different set.
    fn serves_past_the_walk(&self, svc: &dyn Service, req: &RtRequest) -> bool {
        let protocol = svc.definition().protocol();
        ::service_common::past_the_walk::only_unapplied_requirements::<O>(
            protocol,
            req,
            self.answered_here,
        )
    }
}

/// Whether `violation` is the one requirement a deployment listing is served past: the
/// `@pattern` declared on the ARN it filters subdeployments by.
///
/// Only that expression and only at that member: a `@length`, a `@range` or an enumerated
/// set this listing declares — `maxResults`, `historyFilter` — and the expression on the
/// `targetArn` it filters by are each applied exactly as the model declares them.
pub(super) fn unapplied_parent_target_pattern(violation: &Violation) -> bool {
    violation.path == crate::state::PARENT_TARGET_ARN_MEMBER
        && matches!(violation.kind, ViolationKind::Pattern(_))
}

#[cfg(test)]
mod tests {
    //! Which violations the layer is entered for, as a pure judgement over violations: the
    //! end-to-end half — that such a request is answered `200` with the deployments stored
    //! under the filter — is in `tests/all/deployment_history_and_tag_removal.rs`.

    use super::*;

    /// One violation at `path`, as the framework's walk records one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("arn:aws:iot:us-west-2:000000000000:thing/Probe".to_string()),
            sensitive: false,
        }
    }

    /// RULE: the parent filter's own expression is the one requirement served past; every
    /// other requirement of this listing, and the same expression at any other member, keeps
    /// the refusal the walk raises for it.
    #[test]
    fn only_the_parent_filters_expression_is_unapplied() {
        // (case, violation, served past the walk)
        let rows: [(&str, Violation, bool); 6] = [
            (
                "the parent filter outside its expression",
                violation(
                    "parentTargetArn",
                    ViolationKind::Pattern(
                        "^arn:[^:]*:iot:[^:]*:[0-9]+:thinggroup/.+$".to_string(),
                    ),
                ),
                true,
            ),
            (
                "the target filter outside its expression",
                violation(
                    "targetArn",
                    ViolationKind::Pattern(
                        "^arn:[^:]*:iot:[^:]*:[0-9]+:(thing|thinggroup)/.+$".to_string(),
                    ),
                ),
                false,
            ),
            (
                "the parent filter past a length bound",
                violation("parentTargetArn", ViolationKind::MaxLength(16)),
                false,
            ),
            (
                "the page size outside its range",
                violation("maxResults", ViolationKind::MaxValue("100".to_string())),
                false,
            ),
            (
                "the history filter outside its value set",
                violation(
                    "historyFilter",
                    ViolationKind::EnumValue(vec!["ALL".to_string(), "LATEST_ONLY".to_string()]),
                ),
                false,
            ),
            (
                "a member of a nested structure named the same way",
                violation(
                    "components.parentTargetArn",
                    ViolationKind::Pattern("^arn:.+$".to_string()),
                ),
                false,
            ),
        ];

        for (case, violation, expected) in rows {
            let actual = unapplied_parent_target_pattern(&violation);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} for {violation:?}"
            );
        }
    }
}
