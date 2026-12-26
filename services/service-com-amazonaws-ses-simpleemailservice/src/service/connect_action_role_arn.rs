// SPDX-License-Identifier: CC0-1.0

//! The modelled member constraints this service does NOT apply at the wire: the ones declared
//! on the IAM role a receipt rule's `ConnectAction` is carried out under.
//!
//! # The rule
//!
//! `ConnectAction$IAMRoleARN` targets `IAMRoleARN`, declared `@length` 20..2048 and `@pattern`
//! for a role ARN (`smithy_query(query="shape",shape="ConnectAction")`). Amazon SES does not
//! hold that member to either requirement at the request layer: it READS the value itself and
//! refuses one naming no role IAM could hold with the parameter fault its receipt-rule
//! parameters carry — `InvalidParameterValue` and
//! [`crate::state::invalid_connect_action_role_arn_message`], one sentence naming the rejected
//! value — rather than with the structural refusal every other constrained member of this API
//! earns ([`super::validation`]). A value is therefore judged by whether it names a role, not
//! by how long it is: the two requirements the model declares for the member cannot decide the
//! answer, because a value that satisfies both and still names no role IAM could hold is
//! refused in that same sentence ([`crate::state::is_iam_role_arn`], this service's one reading
//! of the member).
//!
//! Nothing else is relaxed. The member's `@required` keeps the walk's refusal — a request
//! carrying no role at all states no value for the reading to be about — and so does every
//! other constrained member of these two operations, the sibling `S3Action$IamRoleArn` included:
//! that member's own `@pattern` IS applied at the wire, which is why the exemption is keyed on
//! the `ConnectAction`'s member rather than on the shape both target.
//!
//! The rule belongs to the member, so it holds wherever the member arrives: at ANY position of
//! a rule's action list, and on BOTH operations that store a receipt rule — `CreateReceiptRule`
//! and `UpdateReceiptRule`, which carry the same `ReceiptRule` shape.
//!
//! # Why a layer in front of the handler
//!
//! The walk that holds a request to the model's declared constraints is model-driven and runs
//! inside the framework's own deserialize -> validate -> handle -> serialize sequence, before
//! any handler is reached, so no handler can admit a value that walk rejects. The layer that
//! can is one in FRONT of that sequence: a request the walk refuses, and refuses for NOTHING
//! BUT this member's length or expression, is read, handled and serialized by the same three
//! steps that sequence runs with the walk between the read and the handler left out
//! (`service_common::past_the_walk`, this workspace's one way of doing it). Every other request
//! is handed to the generated [`ErasedOperation::run`], which owns the full sequence and every
//! modelled refusal.
//!
//! The wrapper stands OUTSIDE the audit recorder and inside nothing else
//! ([`super::management_events`] files it with the audited operation within), so a call served
//! past the walk is recorded as the management event every other call of this service is.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::{Violation, ViolationKind};
use smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

/// The input member a receipt rule arrives in, as both operations that store one declare it
/// (`CreateReceiptRuleRequest$Rule`, `UpdateReceiptRuleRequest$Rule`).
const RULE_MEMBER: &str = "Rule";

/// The rule member carrying its actions (`ReceiptRule$Actions`).
const ACTIONS_MEMBER: &str = "Actions";

/// The action that starts an email contact in Amazon Connect (`ReceiptAction$ConnectAction`).
const CONNECT_ACTION_MEMBER: &str = "ConnectAction";

/// That action's role member, the one this service reads itself
/// (`ConnectAction$IAMRoleARN`).
const ROLE_MEMBER: &str = "IAMRoleARN";

/// Whether `violation` is one of the requirements a `ConnectAction`'s role is served past: the
/// `@length` bounds and the `@pattern` the model declares for the member.
///
/// Keyed on the member POSITION and the CLASS of violation alone, so the member's `@required`,
/// every other member of these operations and the same classes anywhere else keep the refusal
/// the walk raises for them.
pub(super) fn unapplied_connect_role_requirement(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) | ViolationKind::Pattern(_)
    ) && is_connect_action_role(&violation.path)
}

/// Whether `reported` is the path of the role member of ONE action of a receipt rule — at any
/// position of the action list, which is where the validating walk puts the element's index.
///
/// Every segment is spelled by the framework's own path writer
/// (`aws_smithy_schema_server::constraints::path`), the one speller both the deserializer and
/// the walk go through, so this comparison cannot drift from the paths they build: a member
/// names itself in lowerCamel and a list element names its 1-based position followed by the
/// collection step.
fn is_connect_action_role(reported: &str) -> bool {
    let prefix = format!(
        "{}.{}.",
        path::member(RULE_MEMBER),
        path::member(ACTIONS_MEMBER)
    );
    let suffix = format!(
        ".{}.{}",
        path::member(CONNECT_ACTION_MEMBER),
        path::member(ROLE_MEMBER)
    );
    let Some(rest) = reported.strip_prefix(&prefix) else {
        return false;
    };
    let Some(element) = rest.strip_suffix(&suffix) else {
        return false;
    };
    // What is left is the list's own step into one element. It is read back as the position it
    // states and compared against the step the writer builds for that position, so a path
    // naming anything else between the list and the action does not match.
    let Some((position, _)) = element.split_once('.') else {
        return false;
    };
    position
        .parse::<usize>()
        .is_ok_and(|position| element == path::element(position))
}

/// One modelled operation served in front of the framework's constraint walk.
///
/// A request the walk refuses for nothing but [`unapplied_connect_role_requirement`] is served
/// past it; every other request is handed to the operation this stands in front of, whose own
/// `run` drives the framework's full sequence.
pub(super) struct ServedPastTheWalk<O> {
    /// The operation this stands in front of, already built from the shared engine and already
    /// behind the audit recorder.
    operation: O,
}

impl<O> ServedPastTheWalk<O> {
    /// Stand in front of `operation`.
    pub(super) fn new(operation: O) -> Self {
        Self { operation }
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
            if serves_past_the_walk::<O>(svc, req) {
                // `None` is a body that does not read as this operation's input at all, which
                // the framework's own sequence answers in this service's envelope.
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

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's modelled schemes: standing in front of an operation must not
        // change which credentials sign its requests.
        self.operation.auth_schemes()
    }
}

/// Whether the walk refuses `req` and everything it found is a requirement this service does
/// not apply — the request the three steps above serve.
///
/// The violations come from the framework's OWN deserializer and constraint walk, through the
/// one shared judgement (`service_common::past_the_walk`), so this and the walk behind it
/// cannot find a different set.
fn serves_past_the_walk<O: Operation>(svc: &dyn Service, req: &RtRequest) -> bool {
    let protocol = svc.definition().protocol();
    ::service_common::past_the_walk::only_unapplied_requirements::<O>(
        protocol,
        req,
        unapplied_connect_role_requirement,
    )
}

#[cfg(test)]
mod tests {
    //! Which violations the layer is entered for, as a pure judgement over violations. The
    //! end-to-end half — that such a request is answered with this service's own parameter
    //! fault instead of a structural refusal — is in
    //! `tests/all/ses_receipt_action_role_arn.rs`.

    use super::unapplied_connect_role_requirement;
    use aws_smithy_schema_server::{Violation, ViolationKind};

    /// The expression the model declares for a role ARN
    /// (`smithy_query(query="shape",shape="IAMRoleARN")`), as the walk carries it.
    fn role_pattern() -> ViolationKind {
        ViolationKind::Pattern(
            r"^arn:[\w-]+:iam::[0-9]+:role(\u002F)([\u0021-\u007E]+\u002F)?([\w+=,.@-]+)$"
                .to_string(),
        )
    }

    /// One violation at `path` of class `kind`, as the framework's walk records one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("arn:aws:iam::000000000000:role/Contacts".to_string()),
            sensitive: false,
        }
    }

    /// RULE: the length bounds and the expression on a `ConnectAction`'s role go unapplied, at
    /// any position of the action list; the member's `@required`, the sibling action's role
    /// member and every other member keep the refusal the walk raises.
    #[test]
    fn only_the_connect_actions_role_bounds_and_expression_are_unapplied() {
        // (case, violation, served past the walk)
        let rows: Vec<(&str, Violation, bool)> = vec![
            (
                "the first action's role shorter than the member's minimum",
                violation(
                    "rule.actions.1.member.connectAction.iAMRoleARN",
                    ViolationKind::MinLength(20),
                ),
                true,
            ),
            (
                "the first action's role longer than the member's maximum",
                violation(
                    "rule.actions.1.member.connectAction.iAMRoleARN",
                    ViolationKind::MaxLength(2048),
                ),
                true,
            ),
            (
                "the first action's role outside the member's expression",
                violation(
                    "rule.actions.1.member.connectAction.iAMRoleARN",
                    role_pattern(),
                ),
                true,
            ),
            (
                "a later action's role outside the member's expression",
                violation(
                    "rule.actions.7.member.connectAction.iAMRoleARN",
                    role_pattern(),
                ),
                true,
            ),
            (
                "the role member absent altogether",
                violation(
                    "rule.actions.1.member.connectAction.iAMRoleARN",
                    ViolationKind::MissingRequiredMember,
                ),
                false,
            ),
            (
                "the sibling action's role outside the same expression",
                violation("rule.actions.1.member.s3Action.iamRoleArn", role_pattern()),
                false,
            ),
            (
                "the Amazon Connect instance outside its expression",
                violation(
                    "rule.actions.1.member.connectAction.instanceARN",
                    ViolationKind::Pattern("^arn:(aws|aws-us-gov):connect:.+$".to_string()),
                ),
                false,
            ),
            (
                "a role member of another request shape entirely",
                violation(
                    "eventDestination.kinesisFirehoseDestination.iAMRoleARN",
                    role_pattern(),
                ),
                false,
            ),
            (
                "an action list step naming no position",
                violation(
                    "rule.actions.member.connectAction.iAMRoleARN",
                    role_pattern(),
                ),
                false,
            ),
            (
                "the same member reached without the rule it belongs to",
                violation("connectAction.iAMRoleARN", role_pattern()),
                false,
            ),
        ];

        for (case, violation, expected) in rows {
            let actual = unapplied_connect_role_requirement(&violation);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} for {violation:?}"
            );
        }
    }
}
