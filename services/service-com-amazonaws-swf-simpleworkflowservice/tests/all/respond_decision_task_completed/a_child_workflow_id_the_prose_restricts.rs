// SPDX-License-Identifier: CC0-1.0

//! The `workflowId` a decision carries for the run it starts or addresses — a module of
//! THIS suite rather than a second suite beside it, so it drives the operation through the
//! same harness and the same seeding helpers.
//!
//! The rule every case here asserts: this operation does not refuse a decision for the
//! `workflowId` it carries. That id is the decider's own handle on a run rather than one of
//! the service's registry keys; the service accepts whatever handle a starter supplies for
//! a run, and what a decision cannot be acted on with is reported as that decision's own
//! `*Failed` event carrying a modelled cause in the run's history — never as a synchronous
//! refusal, which this operation models no error class for at all (its modelled errors are
//! `OperationNotPermittedFault` and `UnknownResourceFault`,
//! `smithy_query(query="operation",operation="RespondDecisionTaskCompleted")`). So a
//! `StartChildWorkflowExecution` decision whose `workflowId` holds a character the member's
//! prose restriction names is ACCEPTED: the parent records
//! `StartChildWorkflowExecutionInitiated` and `ChildWorkflowExecutionStarted` under that
//! exact id, the child is a run of its own, and a later decision addressed to that same id
//! reaches it.
//!
//! The rows vary what the rule generalises over: which part of the prose restriction the
//! id breaks (each forbidden character, whitespace at either end, the literal reserved
//! string), where in the id it breaks it, and an id the restriction allows beside them.

use serde_json::{json, Value};

use super::{
    describe, event_of_type, event_types, poll_token, respond, seed, start, DECIDER_LIST,
    WORKFLOW_TYPE,
};
use crate::workflow_execution_lifecycle::{i64_at, string_at, Emulator};

/// The task list the parent runs of this suite wait for their deciders on, so a parent's
/// decision task is told apart from its child's.
const PARENT_LIST: &str = "naming-parent-deciders";

/// The task list the children of this suite wait on.
const CHILD_LIST: &str = "naming-child-deciders";

/// One child-starting decision, named by the clause of the `workflowId` prose restriction
/// its id breaks.
struct ChildId {
    case: &'static str,
    workflow_id: &'static str,
}

/// One row per clause of the restriction stated on `workflowId` ("The specified string must
/// not start or end with whitespace. It must not contain a `:` (colon), `/` (slash), `|`
/// (vertical bar), or any control characters ... Also, it must not be the literal string
/// `arn`",
/// `smithy_query(query="doc",shape="StartChildWorkflowExecutionDecisionAttributes",member="workflowId")`),
/// plus an id the restriction allows: none of them is a reason to refuse the decision.
fn child_ids() -> Vec<ChildId> {
    vec![
        ChildId {
            case: "a colon separator, as a sharded child id carries",
            workflow_id: "orders-child:1",
        },
        ChildId {
            case: "a slash separator",
            workflow_id: "orders/child",
        },
        ChildId {
            case: "a vertical bar",
            workflow_id: "orders|child",
        },
        ChildId {
            case: "a control character",
            workflow_id: "orders\u{1}child",
        },
        ChildId {
            case: "leading whitespace",
            workflow_id: " orders-child",
        },
        ChildId {
            case: "trailing whitespace",
            workflow_id: "orders-child ",
        },
        ChildId {
            case: "the literal reserved string",
            workflow_id: "arn",
        },
        ChildId {
            case: "an id the restriction allows",
            workflow_id: "orders-child_1.0",
        },
    ]
}

/// The one `StartChildWorkflowExecution` decision a row takes.
fn child_decision(workflow_id: &str) -> Value {
    json!([{
        "decisionType": "StartChildWorkflowExecution",
        "startChildWorkflowExecutionDecisionAttributes": {
            "workflowType": { "name": WORKFLOW_TYPE.0, "version": WORKFLOW_TYPE.1 },
            "workflowId": workflow_id,
            "childPolicy": "TERMINATE",
            "taskList": { "name": CHILD_LIST },
            "tagList": ["orders"],
        },
    }])
}

#[tokio::test]
async fn a_child_decision_is_accepted_whatever_workflow_id_it_carries() {
    for (index, row) in child_ids().iter().enumerate() {
        let emulator = Emulator::new();
        let domain = format!("child-ids-{index}");
        seed(&emulator, &domain).await;
        let parent_id = format!("parent-{index}");
        let parent = start(
            &emulator,
            row.case,
            &domain,
            &parent_id,
            json!({ "taskList": { "name": PARENT_LIST } }),
        )
        .await;
        let token = poll_token(&emulator, row.case, &domain, PARENT_LIST).await;

        // The call itself: 200 with the modelled empty output, not a refusal.
        respond(
            &emulator,
            row.case,
            &token,
            child_decision(row.workflow_id),
            json!({}),
        )
        .await;

        // The parent's history records the child under the id the decision asked for,
        // and records no failure for it.
        let initiated = event_of_type(
            &emulator,
            row.case,
            &domain,
            &parent_id,
            &parent,
            "StartChildWorkflowExecutionInitiated",
        )
        .await;
        let started = event_of_type(
            &emulator,
            row.case,
            &domain,
            &parent_id,
            &parent,
            "ChildWorkflowExecutionStarted",
        )
        .await;
        assert_eq!(
            (
                string_at(
                    &initiated,
                    "/startChildWorkflowExecutionInitiatedEventAttributes/workflowId"
                ),
                string_at(
                    &started,
                    "/childWorkflowExecutionStartedEventAttributes/workflowExecution/workflowId"
                ),
                i64_at(
                    &started,
                    "/childWorkflowExecutionStartedEventAttributes/initiatedEventId"
                ),
            ),
            (
                row.workflow_id.to_string(),
                row.workflow_id.to_string(),
                i64_at(&initiated, "/eventId"),
            ),
            "case {:?}: both events name the child the decision asked for, got \
             {initiated:?} and {started:?}",
            row.case
        );
        let seen = event_types(&emulator, &domain, &parent_id, &parent).await;
        assert!(
            !seen
                .iter()
                .any(|event| event == "StartChildWorkflowExecutionFailed"),
            "case {:?}: the child started, so nothing failed, got {seen:?}",
            row.case
        );

        // The child is a run of its own, open, with this run as its parent.
        let child_run = string_at(
            &started,
            "/childWorkflowExecutionStartedEventAttributes/workflowExecution/runId",
        );
        let described = describe(
            &emulator,
            row.case,
            &domain,
            row.workflow_id,
            &child_run,
        )
        .await;
        assert_eq!(
            (
                string_at(&described, "/executionInfo/executionStatus"),
                string_at(&described, "/executionInfo/execution/workflowId"),
                string_at(&described, "/executionInfo/parent/workflowId"),
                string_at(&described, "/executionInfo/parent/runId"),
            ),
            (
                "OPEN".to_string(),
                row.workflow_id.to_string(),
                parent_id.clone(),
                parent.clone(),
            ),
            "case {:?}: the child reads back open under its own id with the parent set, \
             got {described:?}",
            row.case
        );

        // The child has its own decision task waiting, which is what makes it a run the
        // service drives rather than a record of one.
        let child_token = poll_token(&emulator, row.case, &domain, CHILD_LIST).await;
        assert!(
            !child_token.is_empty(),
            "case {:?}: the child waits for its own decider in {CHILD_LIST:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_signal_decision_reaches_the_child_whose_id_the_restriction_names() {
    // The same rule on the other decision member that carries a `workflowId`: a run the
    // service accepted under such an id must be addressable by it, so a
    // `SignalExternalWorkflowExecution` decision naming it delivers the signal instead of
    // being refused.
    let case = "a signal addressed to a child id holding a colon";
    let child_id = "orders-child:1";
    let emulator = Emulator::new();
    let domain = "child-id-signals";
    seed(&emulator, domain).await;
    let parent_id = "signalling-parent";
    let parent = start(
        &emulator,
        case,
        domain,
        parent_id,
        json!({ "taskList": { "name": PARENT_LIST } }),
    )
    .await;

    let token = poll_token(&emulator, case, domain, PARENT_LIST).await;
    respond(&emulator, case, &token, child_decision(child_id), json!({})).await;
    let started = event_of_type(
        &emulator,
        case,
        domain,
        parent_id,
        &parent,
        "ChildWorkflowExecutionStarted",
    )
    .await;
    let child_run = string_at(
        &started,
        "/childWorkflowExecutionStartedEventAttributes/workflowExecution/runId",
    );

    // The child's start got the parent a decision task of its own: the signal is decided
    // in that one.
    let token = poll_token(&emulator, case, domain, PARENT_LIST).await;
    respond(
        &emulator,
        case,
        &token,
        json!([{
            "decisionType": "SignalExternalWorkflowExecution",
            "signalExternalWorkflowExecutionDecisionAttributes": {
                "workflowId": child_id,
                "signalName": "keep-going",
                "input": "now",
            },
        }]),
        json!({}),
    )
    .await;

    let delivered = event_of_type(
        &emulator,
        case,
        domain,
        child_id,
        &child_run,
        "WorkflowExecutionSignaled",
    )
    .await;
    assert_eq!(
        (
            string_at(&delivered, "/workflowExecutionSignaledEventAttributes/signalName"),
            string_at(&delivered, "/workflowExecutionSignaledEventAttributes/input"),
        ),
        ("keep-going".to_string(), "now".to_string()),
        "case {case:?}: the signal reached the child the decision named, got {delivered:?}"
    );
    let seen = event_types(&emulator, domain, parent_id, &parent).await;
    assert!(
        seen.iter()
            .any(|event| event == "ExternalWorkflowExecutionSignaled")
            && !seen
                .iter()
                .any(|event| event == "SignalExternalWorkflowExecutionFailed"),
        "case {case:?}: the parent is told the signal was delivered, got {seen:?}"
    );
}

/// The suite's own lists are not the seeded default, so a poll on one never answers for
/// the other.
#[test]
fn the_parent_and_child_lists_are_not_the_seeded_default() {
    assert!(
        PARENT_LIST != DECIDER_LIST && CHILD_LIST != DECIDER_LIST,
        "the parent and child lists must differ from the seeded default {DECIDER_LIST:?}"
    );
}
