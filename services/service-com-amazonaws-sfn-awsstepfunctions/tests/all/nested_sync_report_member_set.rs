// SPDX-License-Identifier: CC0-1.0

//! The MEMBERS of the report a nested-execution run-a-job (`.sync`) task puts out, over
//! both workflow types a child can be and both revisions of the pattern.
//!
//! The RULE under test: **the result a `states:startExecution.sync` task reports is the
//! `DescribeExecution`-shaped report of the child it ran, so it carries exactly the
//! members that report answers for that child and no member that belongs only to the call
//! this emulator happened to run the child with.** An EXPRESS child has no
//! execution-scoped read for the pattern to poll, so it is run by the SYNCHRONOUS start
//! instead — whose output declares `billingDetails`
//! (`smithy_query(query="operation",operation="DescribeExecution,StartSyncExecution")`:
//! `billingDetails` is a member of `StartSyncExecutionOutput` and of no report of an
//! execution) — and that member is no part of the report either way.
//!
//! The rows differ along what the rule generalises over: the WORKFLOW TYPE of the child,
//! which decides which call runs it, and the REVISION of the pattern, which decides
//! whether the documents the child carries are reported parsed. A STANDARD child is
//! redrivable on its own and an EXPRESS one is not ("this API action is not supported by
//! EXPRESS state machines"), so the redrive projection a report carries is part of each
//! row's expectation rather than of the rule's exception.
//!
//! The harness (`Emulator`, `create_machine`, `settled_execution`) is the one
//! `state_machine_lifecycle` builds; `tests/all/main.rs` picks this file up.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::EVENT_TASK_SUCCEEDED;

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, string, Emulator, ROLE_ARN,
};

/// A child whose single `Pass` state succeeds with a result of its own, so the child's
/// report carries both documents a succeeding execution reports.
const CHILD_SUCCEEDS: &str =
    r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","Result":{"ok":true},"End":true}}}"#;

/// The members every report of a succeeding child carries, whichever workflow type it ran
/// as: the execution's identity, the data it ran over and the instants it ran between.
///
/// From `smithy_query(query="operation",operation="DescribeExecution")`: `executionArn`,
/// `stateMachineArn`, `name`, `status`, `input`, `inputDetails`, `output`,
/// `outputDetails`, `startDate` and `stopDate` — the members a succeeding execution of
/// either type has a value for. `mapRunArn`, `error` and `cause` have none for such a run,
/// and `stateMachineVersionArn`/`stateMachineAliasArn` none for a start made with an
/// unqualified ARN, so no report carries them.
const REPORT_OF_EVERY_CHILD: &[&str] = &[
    "ExecutionArn",
    "Input",
    "InputDetails",
    "Name",
    "Output",
    "OutputDetails",
    "StartDate",
    "StateMachineArn",
    "Status",
    "StopDate",
];

/// The members only a STANDARD child's report adds: the redrive projection, which exists
/// for the workflow type `RedriveExecution` serves. A SUCCEEDED run is not redrivable
/// ("Execution is SUCCEEDED and cannot be redriven"), so the reason that projection
/// carries is part of the report too.
const REDRIVE_PROJECTION: &[&str] = &["RedriveCount", "RedriveStatus", "RedriveStatusReason"];

/// The member that belongs to the SYNCHRONOUS start alone, which no report of an execution
/// declares.
const SYNCHRONOUS_START_ONLY: &str = "BillingDetails";

/// One row: a child of one workflow type, run through one revision of the pattern.
struct Row {
    case: &'static str,
    /// The child's workflow type, which decides which call this emulator runs it with.
    workflow: &'static str,
    /// The `Resource` the parent's one `Task` state names.
    resource: &'static str,
}

/// Every workflow type a child can be, over both revisions of the pattern.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a STANDARD child, first revision",
            workflow: "STANDARD",
            resource: "arn:aws:states:::states:startExecution.sync",
        },
        Row {
            case: "a STANDARD child, second revision",
            workflow: "STANDARD",
            resource: "arn:aws:states:::states:startExecution.sync:2",
        },
        Row {
            case: "an EXPRESS child, first revision",
            workflow: "EXPRESS",
            resource: "arn:aws:states:::states:startExecution.sync",
        },
        Row {
            case: "an EXPRESS child, second revision",
            workflow: "EXPRESS",
            resource: "arn:aws:states:::states:startExecution.sync:2",
        },
    ]
}

/// The members the report of a child of `workflow` carries, sorted.
fn expected_members(workflow: &str) -> Vec<String> {
    let mut expected: Vec<String> = REPORT_OF_EVERY_CHILD
        .iter()
        .map(|member| (*member).to_string())
        .collect();
    if workflow == "STANDARD" {
        expected.extend(REDRIVE_PROJECTION.iter().map(|member| (*member).to_string()));
    }
    expected.sort();
    expected
}

/// A parent whose one `Task` state runs the child at `child_arn` through `resource`.
fn parent_definition(resource: &str, child_arn: &str) -> String {
    json!({
        "StartAt": "RunChild",
        "States": {
            "RunChild": {
                "Type": "Task",
                "Resource": resource,
                "Parameters": { "StateMachineArn": child_arn, "Input": { "mode": "ok" } },
                "End": true,
            }
        }
    })
    .to_string()
}

/// The report a `.sync` task of `execution_arn` put out: the output of the one
/// `TaskSucceeded` event its history carries, as the document it holds.
async fn reported_by_the_task(emulator: &Emulator, case: &str, execution_arn: &str) -> Value {
    let history = emulator
        .ok(
            "GetExecutionHistory",
            &json!({ "executionArn": execution_arn, "maxResults": 1000 }),
        )
        .await;
    let events = history
        .get("events")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an events list in {history}"))
        .clone();
    let succeeded = events
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some(EVENT_TASK_SUCCEEDED))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a {EVENT_TASK_SUCCEEDED} event in {events:?}")
        });
    let output = succeeded
        .get("taskSucceededEventDetails")
        .and_then(|details| details.get("output"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected the task's own output in {succeeded}"));
    serde_json::from_str(output)
        .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON document, got {output:?}"))
}

/// The report a nested-execution `.sync` task puts out carries exactly the members the
/// child's own report answers — and never the member the synchronous start alone declares.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_nested_sync_task_reports_the_describe_shaped_report_of_its_child() {
    let emulator = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let created = emulator
            .ok(
                "CreateStateMachine",
                &json!({
                    "name": format!("sync-members-child-{index}"),
                    "definition": CHILD_SUCCEEDS,
                    "roleArn": ROLE_ARN,
                    "type": row.workflow,
                }),
            )
            .await;
        let child = string(&created, "stateMachineArn");
        let parent = create_machine(
            &emulator,
            &format!("sync-members-parent-{index}"),
            &parent_definition(row.resource, &child),
        )
        .await;
        let started = emulator
            .ok(
                "StartExecution",
                &json!({
                    "stateMachineArn": parent,
                    "name": format!("sync-members-{index}"),
                }),
            )
            .await;
        let execution = string(&started, "executionArn");

        let described = settled_execution(&emulator, row.case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {:?}: expected the parent to succeed with its child, got {described}",
            row.case
        );

        let reported = reported_by_the_task(&emulator, row.case, &execution).await;
        let mut members: Vec<String> = reported
            .as_object()
            .unwrap_or_else(|| panic!("case {:?}: expected a report object, got {reported}", row.case))
            .keys()
            .cloned()
            .collect();
        members.sort();
        let expected = expected_members(row.workflow);
        assert_eq!(
            members, expected,
            "case {:?}: expected the report members {expected:?}, got {members:?}",
            row.case
        );
        assert!(
            reported.get(SYNCHRONOUS_START_ONLY).is_none(),
            "case {:?}: the report of a child must not carry {SYNCHRONOUS_START_ONLY}, got \
             {reported}",
            row.case
        );
        assert_eq!(
            reported.get("Status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {:?}: expected the child's own status in the report, got {reported}",
            row.case
        );
    }
}
