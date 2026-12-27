// SPDX-License-Identifier: CC0-1.0

//! What the cause the SERVICE generates for a failed nested-execution child carries, and
//! what a log group that excludes execution data is delivered of it, driven over each
//! service's own wire protocol through the production `MultiServiceRouter` with Step
//! Functions and CloudWatch Logs mounted on ONE engine — so the cause asserted here is the
//! one a reader of the delivered log stream parses.
//!
//! The rule under test: a `Task` state whose `Resource` asks for the nested-execution
//! run-a-job pattern fails with the child's own execution report as its `cause`, and that
//! report is ONE document whichever way the child ended. A state machine's
//! `loggingConfiguration` decides which of a DELIVERED record's members carry the
//! execution data — "determines whether execution data is included in your log. When set
//! to false, data is excluded" — and the data a generated cause carries is the report's own
//! `Input`/`InputDetails` (and symmetrically `Output`/`OutputDetails`), so a delivery that
//! excludes the data carries that cause without them while everything the child ENDED as —
//! its `Status`, its `Error` and its `Cause` — and everything that identifies it survive.
//! The HISTORY the service answers is not a log, so the cause it reports is the whole
//! report either way.
//!
//! The rows differ along what the rule generalises over: `includeExecutionData` true and
//! false, and the REVISION of the pattern the `Resource` asks for (`.sync` and `.sync:2`)
//! — the report is the pattern's, and the redaction is the configuration's, so a revision
//! decides neither. Each row grades BOTH records the delivery carries the cause in: the
//! task's own failure and the execution failure it caused.
//!
//! The harness (`Observed`, `create`, `logging`) is the one `execution_observability`
//! builds for the same two services, and the delivered events are read through
//! `vended_log_event_members`' own reader; `tests/all/main.rs` is this binary's crate
//! root, so both are reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::observability;

use crate::execution_observability::{create, logging, Observed};
use crate::state_machine_lifecycle::string;
use crate::vended_log_event_members::delivered;

/// A child definition that FAILS, so the parent's task fails with the child's report.
const CHILD_FAILS: &str = r#"{"StartAt":"Nope","States":{
    "Nope":{"Type":"Fail","Error":"ChildBoom","Cause":"the child fails on purpose"}}}"#;

/// The event a parent whose nested child failed records for the task.
const TASK_FAILED: &str = "TaskFailed";

/// The event the parent's own failure is recorded as, which carries the same generated
/// cause.
const EXECUTION_FAILED: &str = "ExecutionFailed";

/// The records the generated cause is delivered in.
const CAUSE_BEARING_EVENTS: &[&str] = &[TASK_FAILED, EXECUTION_FAILED];

/// The members of the report that carry the child's own DATA, which a delivery that
/// excludes execution data drops.
const REPORTED_DATA_MEMBERS: &[&str] = &["Input", "InputDetails", "Output", "OutputDetails"];

/// The members of the report that say what the child IS and what it ENDED as, which every
/// delivery carries.
const REPORTED_OUTCOME_MEMBERS: &[&str] = &[
    "ExecutionArn",
    "StateMachineArn",
    "Name",
    "Status",
    "StartDate",
    "StopDate",
    "Error",
    "Cause",
];

/// How long a poll below waits for an outcome the clock owes: generous beside the spans
/// this service settles an execution and a delivery in, because what each poll waits for
/// is the CONDITION and not an elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between two looks.
const INTERVAL: Duration = Duration::from_millis(250);

/// A parent whose single `Task` state runs `child` through `resource`, handing it
/// `input`.
fn parent_definition(resource: &str, child: &str, input: &Value) -> String {
    json!({
        "StartAt": "CallChild",
        "States": {
            "CallChild": {
                "Type": "Task",
                "Resource": resource,
                "Parameters": { "StateMachineArn": child, "Input": input },
                "End": true,
            },
        },
    })
    .to_string()
}

/// Poll `DescribeExecution` until `execution` leaves `RUNNING`, answering that record.
async fn settled(observed: &Observed, case: &str, execution: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = observed
            .ok("DescribeExecution", &json!({ "executionArn": execution }))
            .await;
        if string(&described, "status") != "RUNNING" {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the parent to reach a terminal status, got {described:?}"
        );
        std::thread::sleep(INTERVAL);
    }
}

/// Poll the log group until it holds an event of each type in `kinds`, answering every
/// event the group holds.
///
/// Each pass reads the execution first: a delivery is handed over by whichever call
/// materialises what the execution owes, so the poll drives that hand-over rather than
/// waiting for another caller to make it.
async fn delivered_events(
    observed: &Observed,
    case: &str,
    execution: &str,
    group: &str,
    kinds: &[&str],
) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        observed
            .ok("DescribeExecution", &json!({ "executionArn": execution }))
            .await;
        let events = delivered(observed, case, group).await;
        let holds_each = kinds.iter().all(|kind| {
            events
                .iter()
                .any(|event| event.get("type").and_then(Value::as_str) == Some(*kind))
        });
        if holds_each {
            return events;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a delivered event of each of {kinds:?}, got {events:?}"
        );
        std::thread::sleep(INTERVAL);
    }
}

/// The `cause` of the delivered event of type `kind`, parsed as the JSON document the
/// service generated.
fn delivered_cause(events: &[Value], case: &str, kind: &str) -> Value {
    let event = events
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some(kind))
        .unwrap_or_else(|| panic!("case {case:?}: expected a delivered {kind}, got {events:?}"));
    parsed_cause(
        event
            .get("details")
            .and_then(|details| details.get("cause"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the event's cause, got {event:?}")
            }),
        case,
    )
}

/// `cause`, the text the record carries, as the document it holds.
fn parsed_cause(cause: &str, case: &str) -> Value {
    serde_json::from_str(cause).unwrap_or_else(|error| {
        panic!("case {case:?}: the generated cause is a JSON document, got {error} for {cause:?}")
    })
}

/// The `cause` the history reports for the event of type `kind` of `execution`.
async fn history_cause(observed: &Observed, case: &str, execution: &str, kind: &str) -> Value {
    let history = observed
        .ok(
            "GetExecutionHistory",
            &json!({ "executionArn": execution, "includeExecutionData": true }),
        )
        .await;
    let recorded = history
        .get("events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some(kind))
        .and_then(|event| {
            event
                .as_object()
                .and_then(|members| {
                    members
                        .iter()
                        .find(|(member, value)| member.ends_with("EventDetails") && value.is_object())
                })
                .and_then(|(_, details)| details.get("cause"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected a {kind} in the history"));
    parsed_cause(&recorded, case)
}

/// The generated cause carries the child's own execution report; the delivery of it
/// carries the report's data members only where the configuration asks for the execution
/// data, and what the child ended as either way.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_childs_delivered_cause_carries_its_data_only_where_it_is_included() {
    let observed = Observed::new();
    let child = create(&observed, "data-in-cause-child", CHILD_FAILS, "STANDARD", None).await;

    // The rows differ along the configuration's `includeExecutionData` and along the
    // revision of the pattern the parent's `Resource` asks for.
    let rows: [(&str, &str, bool); 4] = [
        (
            "the second revision with the data included",
            "arn:aws:states:::states:startExecution.sync:2",
            true,
        ),
        (
            "the second revision with the data excluded",
            "arn:aws:states:::states:startExecution.sync:2",
            false,
        ),
        (
            "the first revision with the data included",
            "arn:aws:states:::states:startExecution.sync",
            true,
        ),
        (
            "the first revision with the data excluded",
            "arn:aws:states:::states:startExecution.sync",
            false,
        ),
    ];

    for (index, (case, resource, include)) in rows.into_iter().enumerate() {
        // The child's input carries a marker, so what the delivery reports about the data
        // is the document the child was really handed.
        let marker = format!("marker-{index}");
        let handed = json!({ "marker": marker.clone(), "mode": "fail" });
        let group = format!("/aws/vendedlogs/states/data-in-cause-{index}");
        let parent = create(
            &observed,
            &format!("data-in-cause-parent-{index}"),
            &parent_definition(resource, &child, &handed),
            "STANDARD",
            Some(logging(observability::LOG_LEVEL_ALL, &group, include)),
        )
        .await;
        let started = observed
            .ok(
                "StartExecution",
                &json!({ "stateMachineArn": parent, "name": "run", "input": "{}" }),
            )
            .await;
        let execution = string(&started, "executionArn");
        let described = settled(&observed, case, &execution).await;
        assert_eq!(
            string(&described, "status"),
            "FAILED",
            "case {case:?}: expected the parent to fail with its child, got {described:?}"
        );

        let events =
            delivered_events(&observed, case, &execution, &group, CAUSE_BEARING_EVENTS).await;

        // Both records the cause is delivered in are graded: the task's own failure and
        // the execution failure it caused report one document.
        for kind in CAUSE_BEARING_EVENTS {
            let row = format!("{case} ({kind})");
            let cause = delivered_cause(&events, &row, kind);

            // What the child IS and what it ENDED as is carried either way: that is the
            // half of the report the data rule says nothing about.
            assert_eq!(
                cause.get("Status").and_then(Value::as_str),
                Some("FAILED"),
                "case {row:?}: expected the child's own status in the cause, got {cause}"
            );
            for member in REPORTED_OUTCOME_MEMBERS {
                assert!(
                    cause.get(*member).is_some(),
                    "case {row:?}: expected the cause to carry {member:?}, got {cause}"
                );
            }

            if include {
                // The child's own input, as the JSON string the service answered it with,
                // beside the detail that says the data was included —
                // `CloudWatchEventsExecutionDataDetails` has exactly one member
                // (`smithy_query(query="shape",
                // shape="CloudWatchEventsExecutionDataDetails")`), so that one member in
                // the integration's convention is the whole structure.
                let reported = cause.get("Input").and_then(Value::as_str).unwrap_or_else(|| {
                    panic!("case {row:?}: expected the child's Input, got {cause}")
                });
                let parsed: Value = serde_json::from_str(reported).unwrap_or_else(|error| {
                    panic!(
                        "case {row:?}: Input is the child's own document, got {error} for \
                         {reported:?}"
                    )
                });
                assert_eq!(
                    parsed, handed,
                    "case {row:?}: expected the document the child was handed, got {parsed}"
                );
                assert_eq!(
                    cause.get("InputDetails"),
                    Some(&json!({ "Included": true })),
                    "case {row:?}: expected InputDetails to report the data as included, got \
                     {cause}"
                );
            } else {
                for member in REPORTED_DATA_MEMBERS {
                    assert!(
                        cause.get(*member).is_none(),
                        "case {row:?}: a configuration that excludes the execution data \
                         delivers no {member:?}, got {cause}"
                    );
                }
            }
        }

        // The group a configuration excluded the data from holds the caller's payload
        // NOWHERE, not in the generated cause and not in any other record of the run.
        let carries_data = events
            .iter()
            .any(|event| event.to_string().contains(marker.as_str()));
        assert_eq!(
            carries_data, include,
            "case {case:?}: expected the child's input to reach the group={include}, got \
             {events:?}"
        );

        // The HISTORY is not a log: it reports the whole report whichever way the
        // configuration is set, and the delivered cause is that document with the data
        // members taken out where they were excluded.
        for kind in CAUSE_BEARING_EVENTS {
            let row = format!("{case} ({kind})");
            let recorded = history_cause(&observed, &row, &execution, kind).await;
            assert!(
                recorded.get("Input").is_some(),
                "case {row:?}: expected the history's own cause to carry the child's Input, got \
                 {recorded}"
            );
            let mut expected = recorded.as_object().cloned().unwrap_or_default();
            if !include {
                for member in REPORTED_DATA_MEMBERS {
                    expected.remove(*member);
                }
            }
            assert_eq!(
                delivered_cause(&events, &row, kind),
                Value::Object(expected.clone()),
                "case {row:?}: expected the delivered cause to be the reported one with the \
                 data members {}, got {recorded}",
                match include {
                    true => "kept",
                    false => "taken out",
                }
            );
        }
    }
}
