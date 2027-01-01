// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the failure a reference path the service CANNOT APPLY raises,
//! driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **a reference path that cannot be applied to the
//! document it names a place in ends the execution `FAILED` with error
//! `States.ReferencePathConflict` and no `output`, and no `Retry` and no `Catch` answers
//! for it — not one naming that error, not one naming `States.ResultPathMatchFailure`, and
//! not one naming `States.ALL` — so the state that raised it runs exactly once and no
//! catcher's target state is ever entered** (RECORDED behaviour: the interpreter could not
//! carry the state's data on, exactly as for the other failures it raises of itself).
//!
//! The rows differ along what the rule generalises over: WHERE the conflict is raised (the
//! `Map` state's own result-side data flow, a `Parallel` branch's state, an inline `Map`
//! iteration over a non-object item), which document the path was applied to (the state's
//! own input, the document an iteration was handed), which segment conflicted (a member, an
//! index), and which errors the retrier and the catchers around it name.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// The error the language reports a reference path it could not apply under.
const CONFLICT: &str = "States.ReferencePathConflict";

/// The state every row's error handling would take the execution on at, which must never
/// be entered.
const RECOVERED: &str = "Recovered";

/// One row: the definition to run, the input to run it on, what the conflict names, and
/// the state that raises it.
struct Case {
    case: &'static str,
    definition: Value,
    input: &'static str,
    /// The step the cause names, and the WHOLE document the path was applied to, which is
    /// what the cause names however deep in the path the failing step sits.
    step: &'static str,
    applied_to: &'static str,
    /// The state the conflict is raised in, which runs exactly once.
    raiser: &'static str,
}

/// The error handling every row declares around the state that raises the conflict: a
/// retrier and three catchers, each naming a name the conflict might have answered to.
fn error_handling() -> Value {
    json!({
        "Retry": [{
            "ErrorEquals": ["States.ALL"],
            "IntervalSeconds": 1,
            "MaxAttempts": 2,
            "BackoffRate": 1.0,
        }],
        "Catch": [
            { "ErrorEquals": [CONFLICT], "Next": RECOVERED },
            { "ErrorEquals": ["States.ResultPathMatchFailure"], "Next": RECOVERED },
            { "ErrorEquals": ["States.ALL"], "Next": RECOVERED },
        ],
    })
}

/// `state` with the error handling above merged into it.
fn guarded(mut state: Value) -> Value {
    if let (Some(members), Value::Object(handling)) = (state.as_object_mut(), error_handling()) {
        for (member, value) in handling {
            members.insert(member, value);
        }
    }
    state
}

/// The one trivial item an iteration of a row that is about the `Map` state's OWN data
/// flow runs, so the conflict is the state's and not an iteration's.
fn passing_processor() -> Value {
    json!({
        "StartAt": "Hold",
        "States": { "Hold": { "Type": "Pass", "End": true } },
    })
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a Map state's own ResultPath, into a number its input carries",
            definition: json!({
                "StartAt": "Fan",
                "States": {
                    "Fan": guarded(json!({
                        "Type": "Map",
                        "ItemsPath": "$.items",
                        "MaxConcurrency": 1,
                        "ItemProcessor": passing_processor(),
                        "ResultPath": "$.n.deeper",
                        "End": true,
                    })),
                    RECOVERED: { "Type": "Pass", "End": true },
                },
            }),
            input: r#"{"n":1,"items":[{"sku":"a"}]}"#,
            step: "deeper",
            applied_to: r#"{"n":1,"items":[{"sku":"a"}]}"#,
            raiser: "Fan",
        },
        Case {
            case: "a ResultPath inside a Parallel branch, into a string",
            definition: json!({
                "StartAt": "Fan",
                "States": {
                    "Fan": guarded(json!({
                        "Type": "Parallel",
                        "Branches": [{
                            "StartAt": "Place",
                            "States": {
                                "Place": {
                                    "Type": "Pass",
                                    "Result": 1,
                                    "ResultPath": "$.text.deeper",
                                    "End": true,
                                },
                            },
                        }],
                        "End": true,
                    })),
                    RECOVERED: { "Type": "Pass", "End": true },
                },
            }),
            input: r#"{"text":"a string"}"#,
            step: "deeper",
            applied_to: r#"{"text":"a string"}"#,
            raiser: "Place",
        },
        Case {
            case: "a ResultPath inside an inline Map iteration over a non-object item",
            definition: json!({
                "StartAt": "Fan",
                "States": {
                    "Fan": guarded(json!({
                        "Type": "Map",
                        "ItemsPath": "$.items",
                        "MaxConcurrency": 1,
                        "ItemProcessor": {
                            "StartAt": "Place",
                            "States": {
                                "Place": {
                                    "Type": "Pass",
                                    "Result": { "grade": "ok" },
                                    "ResultPath": "$.note",
                                    "End": true,
                                },
                            },
                        },
                        "ResultPath": "$.mapped",
                        "End": true,
                    })),
                    RECOVERED: { "Type": "Pass", "End": true },
                },
            }),
            input: r#"{"items":[42]}"#,
            step: "note",
            applied_to: "42",
            raiser: "Place",
        },
        Case {
            case: "an INDEX of the object an inline Map iteration was handed",
            definition: json!({
                "StartAt": "Fan",
                "States": {
                    "Fan": guarded(json!({
                        "Type": "Map",
                        "ItemsPath": "$.items",
                        "MaxConcurrency": 2,
                        "ItemProcessor": {
                            "StartAt": "Place",
                            "States": {
                                "Place": {
                                    "Type": "Pass",
                                    "Result": 7,
                                    "ResultPath": "$[0]",
                                    "End": true,
                                },
                            },
                        },
                        "End": true,
                    })),
                    RECOVERED: { "Type": "Pass", "End": true },
                },
            }),
            input: r#"{"items":[{"sku":"a"}]}"#,
            step: "0",
            applied_to: r#"{"sku":"a"}"#,
            raiser: "Place",
        },
    ]
}

/// How many times the state `name` was ENTERED, over every state type's own entered
/// event.
fn entries(events: &[Value], name: &str) -> usize {
    events
        .iter()
        .filter(|event| {
            event
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|event_type| event_type.ends_with("StateEntered"))
                && event
                    .get("stateEnteredEventDetails")
                    .and_then(|details| details.get("name"))
                    .and_then(Value::as_str)
                    == Some(name)
        })
        .count()
}

/// RULE: a reference path the service cannot apply ends the execution under
/// `States.ReferencePathConflict`, naming the step it could not apply and the whole
/// document that path was applied to, and neither a `Retry` nor a `Catch` takes it over.
#[tokio::test]
async fn a_reference_path_conflict_is_neither_retried_nor_caught() {
    let emulator = Emulator::new();
    let rows = cases();

    // Every row is started first and read afterwards, so the outcomes the clock owed them
    // are waited for once — and what each wait is for is the CONDITION, the execution
    // leaving `RUNNING` ([`settled_execution`]), rather than a span.
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("conflict-{index}"),
            &row.definition.to_string(),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", row.input).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let case = row.case;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
                described.get("output"),
            ),
            (Some("FAILED"), Some(CONFLICT), None),
            "case {case:?}: expected the execution to fail with {CONFLICT} and no output, got \
             {described:?}"
        );
        let expected = format!(
            "Unable to apply step \"{}\" to input {}",
            row.step, row.applied_to
        );
        let cause = string(&described, "cause");
        assert_eq!(
            cause, expected,
            "case {case:?}: expected the cause {expected:?}, got {cause:?}"
        );

        // Neither half of the error handling answered for it: no catcher's target state
        // was entered, and the state that raised it was entered once rather than once per
        // attempt the retrier declares.
        let events = history(&emulator, &execution, json!({})).await;
        assert_eq!(
            entries(&events, RECOVERED),
            0,
            "case {case:?}: expected {RECOVERED} never to be entered, got {events:?}"
        );
        let raised = entries(&events, row.raiser);
        assert_eq!(
            raised, 1,
            "case {case:?}: expected the state {:?} to run exactly once, got {raised} entries of \
             it in {events:?}",
            row.raiser
        );
    }
}
