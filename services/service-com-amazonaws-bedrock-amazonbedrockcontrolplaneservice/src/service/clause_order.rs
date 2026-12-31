// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service states the clauses of ONE `ValidationException` in.
//!
//! A request may break several modelled constraints at once, and the refusal states one clause
//! per offending member in a single message ([`super::validation::envelope`]). The order those
//! clauses appear in is NOT the order the framework's validating walk collected them in — that
//! order is the input shape's member order, which is a fact about the model rather than about
//! the request. Two orders are decided here, over the clauses the walk hands over:
//!
//! * ACROSS members, every clause about a value outside the SET its member admits is stated
//!   first: this endpoint's refusals are recorded stating an enumerated-value-set clause ahead
//!   of the `@pattern` clause of a member the model declares EARLIER and at a deeper place in
//!   the same request, which no re-ordering of one member's own clauses can produce.
//! * WITHIN one member, the `@length` bound a value broke and the `@pattern` the same value
//!   broke are stated in the order THIS OPERATION is recorded stating them for THAT member.
//!   Which of the two leads is a property of the OPERATION together with the member the clause
//!   names, and of neither the constraint classes nor the shape the member targets: the SAME
//!   member of the same shape, carrying a value both past its ceiling and outside its
//!   expression, is recorded both ways on two operations — a build workflow id states the
//!   expression first on the READ of a workflow and its ceiling first on the CANCEL of one, and
//!   a prompt-optimization job identifier states the expression first on the read of a job and
//!   its ceiling first on the STOP of one, though
//!   `AutomatedReasoningPolicyBuildWorkflowId` and `AdvancedPromptOptimizationJobIdentifier`
//!   each declare the very same two constraint classes wherever they are carried
//!   (`smithy_query(query="operation")` for those four operations).
//!
//! So the operation a request named and the member a clause names are the key the second order
//! is held by, as data ([`LENGTH_CEILING_STATED_BEFORE_THE_EXPRESSION`] for the pairs whose
//! recorded refusals state the ceiling first), with the floor-first order as what every pair in
//! neither takes: the floor is the one bound a value can fail by carrying too little for the
//! expression to be read as a measure of it, so it leads where a ceiling trails. A pair is
//! listed only where its OWN refusals are recorded in that order; nothing is inferred from a
//! neighbouring operation or a neighbouring member, and a key that explained every order from
//! the model would replace the table rather than extend it.
//!
//! Only the ORDER is decided here, and none of it is written here: each order is the fleet's own
//! (`service_common::validation_message::in_length_floor_first_order` and
//! `in_length_ceiling_first_order`), which makes this module a GATE on those orders rather than
//! a further copy of either. Each clause, its member path, the subject it opens with and its
//! requirement sentence are built by the one renderer in [`super::validation`], so a refusal
//! this order is applied to cannot word a constraint differently from one it is not, and the
//! COUNT the envelope states is unchanged — the same clauses in another order.

use service_common::validation_message::{
    in_length_ceiling_first_order, in_length_floor_first_order,
};
use smithy_server_runtime::{Violation, ViolationKind};

/// One member of one operation, the key the table below is listed by: a pair whose recorded
/// refusals state that member's clauses in an order other than the one every unlisted pair
/// takes.
#[derive(Debug)]
struct OperationMember {
    /// The operation, as the model names it and the routing table keys it.
    operation: &'static str,
    /// The member, as a validation path's last segment spells it (lowerCamel) — so a member
    /// nested in a list element is matched by the member it is, whatever position the element
    /// sat at.
    member: &'static str,
}

/// Every member of every operation whose recorded refusals state the `@length` CEILING a value
/// broke BEFORE the `@pattern` clause the same value broke.
///
/// Each row comes from a recorded refusal of that operation's member:
///
/// * the STOP of an advanced prompt optimization job, whose refusal of a `jobIdentifier` past
///   `AdvancedPromptOptimizationJobIdentifier`'s ceiling states that ceiling and then the
///   expression;
/// * the CANCEL of an automated reasoning policy build workflow, whose refusal of a
///   `buildWorkflowId` past `AutomatedReasoningPolicyBuildWorkflowId`'s ceiling states that
///   ceiling and then the expression.
///
/// Every other member of every other operation — the READS of those same two resources
/// included — states the expression ahead of the ceiling, with the floor ahead of the
/// expression.
const LENGTH_CEILING_STATED_BEFORE_THE_EXPRESSION: &[OperationMember] = &[
    OperationMember {
        operation: "StopAdvancedPromptOptimizationJob",
        member: "jobIdentifier",
    },
    OperationMember {
        operation: "CancelAutomatedReasoningPolicyBuildWorkflow",
        member: "buildWorkflowId",
    },
];

/// The member a validation path names: its LAST segment, so a member at any depth is decided by
/// the member it is rather than by the position it sat at.
fn member_of(path: &str) -> &str {
    path.split('.').next_back().unwrap_or(path)
}

/// Whether a refusal of `operation` states the `@length` ceiling the member at `path` broke
/// ahead of the expression the same value broke.
///
/// A refusal the framework reached with the violations ALONE names no operation, and is stated
/// in the order every unlisted pair takes.
fn states_the_length_ceiling_first(operation: Option<&str>, path: &str) -> bool {
    let Some(operation) = operation else {
        return false;
    };
    let member = member_of(path);
    LENGTH_CEILING_STATED_BEFORE_THE_EXPRESSION
        .iter()
        .any(|row| row.operation == operation && row.member == member)
}

/// The violations of one refusal of `operation` in the order this service states them.
///
/// Within one member the clauses run ceiling, expression, then the rest on the pairs recorded
/// that way, and floor, expression, then the rest on every other pair; across members every
/// value-set clause leads and the members themselves are left where the walk found them.
///
/// Both orders state the MEMBERS in the order the walk first reported each and keep one member's
/// clauses together, so the two readings agree on which member each position belongs to and a
/// position is answered from the reading its own member takes. Each is STABLE, so two violations
/// a reading cannot separate keep the order the walk collected them in — the order the input
/// shape declares the members they were reported at, and the element order within one collection
/// — and the walk hands over at most its own ceiling of violations
/// (`service_common::validation::MAX_VIOLATIONS`), so the work is bounded by the framework
/// rather than by one request.
#[must_use]
pub(super) fn as_this_service_states_them<'v>(
    violations: &'v [Violation],
    operation: Option<&str>,
) -> Vec<&'v Violation> {
    let floor_first = in_length_floor_first_order(violations);
    let ceiling_first = in_length_ceiling_first_order(violations);
    let within_each_member: Vec<&Violation> = floor_first
        .iter()
        .zip(ceiling_first.iter())
        .map(|(stated_floor_first, stated_ceiling_first)| {
            if states_the_length_ceiling_first(operation, &stated_floor_first.path) {
                *stated_ceiling_first
            } else {
                *stated_floor_first
            }
        })
        .collect();
    with_the_value_sets_first(within_each_member)
}

/// `stated` with every clause about a value outside the SET its member admits ahead of every
/// other clause, each member's own clauses left in the order they arrived in.
///
/// STABLE, and over the constraint class alone, so the clauses on one side of that split keep
/// the order [`as_this_service_states_them`] put them in and only the value sets move.
fn with_the_value_sets_first(stated: Vec<&Violation>) -> Vec<&Violation> {
    let mut ordered = stated;
    ordered.sort_by_key(|violation| !matches!(violation.kind, ViolationKind::EnumValue(_)));
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` reported at `path`, as the framework's walk reports one.
    fn reported(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// The paths of `violations`, each with the class of its clause, in the order a refusal of
    /// `operation` states them.
    fn stated<'v>(operation: Option<&str>, violations: &'v [Violation]) -> Vec<(&'v str, &'v str)> {
        as_this_service_states_them(violations, operation)
            .into_iter()
            .map(|violation| {
                let class = match violation.kind {
                    ViolationKind::EnumValue(_) => "set",
                    ViolationKind::Pattern(_) => "expression",
                    ViolationKind::MaxLength(_) => "ceiling",
                    ViolationKind::MinLength(_) => "floor",
                    _ => "other",
                };
                (violation.path.as_str(), class)
            })
            .collect()
    }

    /// One row of the table below: a case, the operation the request named, the violations as
    /// the walk collected them, and the classes the clauses are stated in.
    type Case = (
        &'static str,
        Option<&'static str>,
        Vec<Violation>,
        Vec<&'static str>,
    );

    /// A value past its ceiling AND outside its expression is stated expression-first on every
    /// pair the ceiling-first table does not list, and ceiling-first on the pairs it does —
    /// whichever order the walk reported the two in.
    #[test]
    fn the_ceiling_leads_the_expression_only_on_the_pairs_recorded_that_way() {
        let workflow_id = || {
            vec![
                reported("buildWorkflowId", ViolationKind::MaxLength(36)),
                reported(
                    "buildWorkflowId",
                    ViolationKind::Pattern("^[a-f0-9]{8}$".to_string()),
                ),
            ]
        };
        let job_identifier = || {
            vec![
                reported(
                    "jobIdentifier",
                    ViolationKind::Pattern("^[a-z0-9]{12}$".to_string()),
                ),
                reported("jobIdentifier", ViolationKind::MaxLength(1011)),
            ]
        };
        // (case, the operation the request named, the violations as the walk collected them,
        // the classes the clauses are stated in)
        let cases: Vec<Case> = vec![
            (
                "the READ of a build workflow, the walk reporting the ceiling first",
                Some("GetAutomatedReasoningPolicyBuildWorkflow"),
                workflow_id(),
                vec!["expression", "ceiling"],
            ),
            (
                "the CANCEL of the same workflow, the same member and the same two classes",
                Some("CancelAutomatedReasoningPolicyBuildWorkflow"),
                workflow_id(),
                vec!["ceiling", "expression"],
            ),
            (
                "the READ of a prompt optimization job, the walk reporting the expression first",
                Some("GetAdvancedPromptOptimizationJob"),
                job_identifier(),
                vec!["expression", "ceiling"],
            ),
            (
                "the STOP of the same job",
                Some("StopAdvancedPromptOptimizationJob"),
                job_identifier(),
                vec!["ceiling", "expression"],
            ),
            (
                "a listed operation reporting a member it is not listed for",
                Some("CancelAutomatedReasoningPolicyBuildWorkflow"),
                job_identifier(),
                vec!["expression", "ceiling"],
            ),
            (
                "a refusal reached with the violations alone, naming no operation",
                None,
                workflow_id(),
                vec!["expression", "ceiling"],
            ),
        ];

        for (case, operation, violations, expected) in cases {
            let actual: Vec<&str> = stated(operation, &violations)
                .into_iter()
                .map(|(_, class)| class)
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The `@length` FLOOR leads the expression of the member that broke both, whichever
    /// operation was named: the floor is the one bound stated ahead of the expression on every
    /// pair, the ceiling-first ones included.
    #[test]
    fn the_floor_leads_the_expression_whichever_operation_was_named() {
        let violations = vec![
            reported(
                "clientRequestToken",
                ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_string()),
            ),
            reported("clientRequestToken", ViolationKind::MinLength(1)),
        ];
        for operation in [
            Some("CreatePromptRouter"),
            Some("StopAdvancedPromptOptimizationJob"),
            None,
        ] {
            let actual: Vec<&str> = stated(operation, &violations)
                .into_iter()
                .map(|(_, class)| class)
                .collect();
            assert_eq!(
                actual,
                vec!["floor", "expression"],
                "case {operation:?}: the floor leads the expression, got {actual:?}"
            );
        }
    }

    /// Across MEMBERS: every value-set clause is stated first, at whatever depth its member sits
    /// and wherever the walk reported it, and the other members keep the walk's own order.
    #[test]
    fn the_value_sets_are_stated_ahead_of_every_other_member() {
        let violations = vec![
            reported(
                "inputDataConfig.s3InputDataConfig.s3Uri",
                ViolationKind::Pattern("^s3://.*$".to_string()),
            ),
            reported("jobName", ViolationKind::MaxLength(63)),
            reported(
                "jobName",
                ViolationKind::Pattern(r"^[a-zA-Z0-9]{1,63}$".to_string()),
            ),
            reported("outputDataConfig", ViolationKind::MissingRequiredMember),
            reported(
                "modelInvocationType",
                ViolationKind::EnumValue(vec!["InvokeModel".to_string()]),
            ),
        ];
        let actual = stated(Some("CreateModelInvocationJob"), &violations);
        let expected = vec![
            ("modelInvocationType", "set"),
            ("inputDataConfig.s3InputDataConfig.s3Uri", "expression"),
            ("jobName", "expression"),
            ("jobName", "ceiling"),
            ("outputDataConfig", "other"),
        ];
        assert_eq!(
            actual, expected,
            "case every class at once: expected {expected:?}, got {actual:?}"
        );
    }

    /// Clauses of ONE class keep the order the walk collected them in, however many of them one
    /// request produces — the elements of one collection included.
    #[test]
    fn clauses_of_one_class_keep_the_walks_order() {
        let pattern = r"^[a-zA-Z0-9\s._:/=+@-]*$";
        let elements = vec![
            reported(
                "tagKeys.1.member",
                ViolationKind::Pattern(pattern.to_string()),
            ),
            reported(
                "tagKeys.2.member",
                ViolationKind::Pattern(pattern.to_string()),
            ),
            reported(
                "tagKeys.3.member",
                ViolationKind::Pattern(pattern.to_string()),
            ),
        ];
        let actual: Vec<&str> = stated(Some("UntagResource"), &elements)
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        assert_eq!(
            actual,
            vec!["tagKeys.1.member", "tagKeys.2.member", "tagKeys.3.member"],
            "the clauses of one class keep the walk's order, got {actual:?}"
        );

        let ceilings = vec![
            reported("buildWorkflowId", ViolationKind::MaxLength(36)),
            reported("testCaseId", ViolationKind::MaxLength(12)),
        ];
        let actual: Vec<&str> = stated(Some("GetAutomatedReasoningPolicyTestResult"), &ceilings)
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        assert_eq!(
            actual,
            vec!["buildWorkflowId", "testCaseId"],
            "two ceilings keep the walk's order, got {actual:?}"
        );
    }

    /// The order moves clauses and changes nothing else: the same violations come back, each as
    /// the walk reported it, and none is dropped or duplicated.
    #[test]
    fn nothing_but_the_order_changes() {
        let violations = vec![
            reported("testCaseId", ViolationKind::MaxLength(12)),
            reported(
                "testCaseId",
                ViolationKind::Pattern("^[0-9A-Z]{12}$".to_string()),
            ),
            reported(
                "buildWorkflowType",
                ViolationKind::EnumValue(vec!["INGEST_CONTENT".to_string()]),
            ),
        ];
        for operation in [
            Some("GetAutomatedReasoningPolicyTestCase"),
            Some("CancelAutomatedReasoningPolicyBuildWorkflow"),
            None,
        ] {
            let mut messages: Vec<String> = as_this_service_states_them(&violations, operation)
                .into_iter()
                .map(Violation::message)
                .collect();
            messages.sort();
            let mut reported_messages: Vec<String> =
                violations.iter().map(Violation::message).collect();
            reported_messages.sort();
            assert_eq!(
                messages, reported_messages,
                "case {operation:?}: the same violations come back, got {messages:?}"
            );
        }
    }

    /// A refusal of at most one clause is left exactly as it is.
    #[test]
    fn a_refusal_of_at_most_one_clause_is_untouched() {
        let none: Vec<Violation> = Vec::new();
        assert!(
            stated(Some("GetAutomatedReasoningPolicyTestCase"), &none).is_empty(),
            "no violation, no clause to order, got {:?}",
            stated(Some("GetAutomatedReasoningPolicyTestCase"), &none)
        );
        let one = vec![reported("testCaseId", ViolationKind::MaxLength(12))];
        let actual = stated(Some("GetAutomatedReasoningPolicyTestCase"), &one);
        assert_eq!(
            actual,
            vec![("testCaseId", "ceiling")],
            "one violation is stated as it was reported, got {actual:?}"
        );
    }
}
