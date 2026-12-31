// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a constraint-violation clause, end to end over the service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: SimpleWorkflowService.<Op>`) through
//! the same `MultiServiceRouter` the emulator mounts in production. The harness is the one
//! `workflow_execution_lifecycle` builds; this suite is a child of [`super`] because it
//! asserts the same kind of rule — the exact text of a refusal message — about one more
//! refusal class.
//!
//! The rule every case here asserts: a value outside a member's modelled `@length` is
//! refused with HTTP 400 `ValidationException` whose whole message is
//! `1 validation error detected: Value '<the submitted value>' at '<member path>' failed to
//! satisfy constraint: Member must have length less than or equal to <the member's @length
//! maximum>` — the value quoted byte for byte as the request sent it, however long it was,
//! with no prefix, no ellipsis and no byte-count marker — EXCEPT at a member carrying the
//! caller's own opaque execution payload (the `Data`, `LimitedData`, `FunctionInput`,
//! `FailureReason` and `TerminateReason` shapes: `reason`, `details`, `input`, `result`,
//! `control`, `executionContext`), where the clause states the member and the requirement
//! alone, `Value at '<member path>' failed to satisfy constraint: …`, with nothing between
//! `Value` and `at`.
//!
//! Rows vary what the rule generalises over: which operation carries the member, which
//! member it is and at what depth (top level, inside a nested structure, inside a list
//! element, inside a decision's attributes), the member's declared maximum (64, 256, 1,024,
//! 2,048 and 32,768 — so the limit the clause names is the member's own and not a
//! constant), whether that maximum is above or below the framework's own 256-byte echo
//! ceiling, and the shape of the submitted value (one character past the bound, far past
//! it, non-ASCII so bytes and characters differ, and text carrying the quote characters the
//! clause wraps the value in). A control row sends a value exactly AT each bound, which
//! breaks no constraint and so earns no clause at all.

use serde_json::{json, Value};

use crate::workflow_execution_lifecycle::Emulator;

/// A task token no poll of this service ever issued: every row below is refused at the
/// request boundary, before any handler resolves a token, so the token only has to satisfy
/// its own modelled `@length` (1..1024).
const UNISSUED_TASK_TOKEN: &str = "not-a-token";

/// A domain no `RegisterDomain` created, so the control rows — whose values break no
/// constraint — are answered by the handler at once instead of entering a decision poll's
/// documented 60-second hold.
const UNREGISTERED_DOMAIN: &str = "no-such-domain";

/// Where one row puts the offending value, and what the clause about it must say.
struct Row {
    /// What the row is, for the assertion messages.
    case: &'static str,
    /// The operation whose input carries the member.
    operation: &'static str,
    /// The dotted member path the clause is stated at, spelled the way the boundary walk
    /// spells one: a list element names its 1-based position and then `member`.
    path: &'static str,
    /// The member's modelled `@length` maximum, from
    /// `smithy_query(query="operation", operation="<the row's operation>")`.
    limit: usize,
    /// Whether the clause QUOTES the submitted value: false for a member carrying the
    /// caller's own execution payload.
    quoted: bool,
    /// The request body carrying `value` at [`Row::path`].
    body: fn(&str) -> Value,
}

/// Every row this suite drives, one per (operation, member) pair the rule covers.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "PollForDecisionTask identity",
            operation: "PollForDecisionTask",
            path: "identity",
            limit: 256,
            quoted: true,
            body: |value| {
                json!({
                    "domain": UNREGISTERED_DOMAIN,
                    "taskList": { "name": "deciders" },
                    "identity": value,
                })
            },
        },
        Row {
            case: "PollForDecisionTask nextPageToken",
            operation: "PollForDecisionTask",
            path: "nextPageToken",
            limit: 2048,
            quoted: true,
            body: |value| {
                json!({
                    "domain": UNREGISTERED_DOMAIN,
                    "taskList": { "name": "deciders" },
                    "nextPageToken": value,
                })
            },
        },
        Row {
            case: "PollForActivityTask taskList.name",
            operation: "PollForActivityTask",
            path: "taskList.name",
            limit: 256,
            quoted: true,
            body: |value| {
                json!({
                    "domain": UNREGISTERED_DOMAIN,
                    "taskList": { "name": value },
                })
            },
        },
        Row {
            case: "RespondActivityTaskFailed taskToken",
            operation: "RespondActivityTaskFailed",
            path: "taskToken",
            limit: 1024,
            quoted: true,
            body: |value| json!({ "taskToken": value }),
        },
        Row {
            case: "RespondActivityTaskFailed reason",
            operation: "RespondActivityTaskFailed",
            path: "reason",
            limit: 256,
            quoted: false,
            body: |value| json!({ "taskToken": UNISSUED_TASK_TOKEN, "reason": value }),
        },
        Row {
            case: "RespondActivityTaskFailed details",
            operation: "RespondActivityTaskFailed",
            path: "details",
            limit: 32768,
            quoted: false,
            body: |value| json!({ "taskToken": UNISSUED_TASK_TOKEN, "details": value }),
        },
        Row {
            case: "RespondActivityTaskCompleted result",
            operation: "RespondActivityTaskCompleted",
            path: "result",
            limit: 32768,
            quoted: false,
            body: |value| json!({ "taskToken": UNISSUED_TASK_TOKEN, "result": value }),
        },
        Row {
            case: "RecordActivityTaskHeartbeat details",
            operation: "RecordActivityTaskHeartbeat",
            path: "details",
            limit: 2048,
            quoted: false,
            body: |value| json!({ "taskToken": UNISSUED_TASK_TOKEN, "details": value }),
        },
        Row {
            case: "RespondDecisionTaskCompleted executionContext",
            operation: "RespondDecisionTaskCompleted",
            path: "executionContext",
            limit: 32768,
            quoted: false,
            body: |value| {
                json!({ "taskToken": UNISSUED_TASK_TOKEN, "executionContext": value })
            },
        },
        Row {
            case: "RespondDecisionTaskCompleted a failing decision's reason",
            operation: "RespondDecisionTaskCompleted",
            path: "decisions.1.member.failWorkflowExecutionDecisionAttributes.reason",
            limit: 256,
            quoted: false,
            body: |value| {
                json!({
                    "taskToken": UNISSUED_TASK_TOKEN,
                    "decisions": [{
                        "decisionType": "FailWorkflowExecution",
                        "failWorkflowExecutionDecisionAttributes": { "reason": value },
                    }],
                })
            },
        },
        Row {
            case: "RespondDecisionTaskCompleted a timer decision's timerId",
            operation: "RespondDecisionTaskCompleted",
            path: "decisions.1.member.startTimerDecisionAttributes.timerId",
            limit: 256,
            quoted: true,
            body: |value| {
                json!({
                    "taskToken": UNISSUED_TASK_TOKEN,
                    "decisions": [{
                        "decisionType": "StartTimer",
                        "startTimerDecisionAttributes": {
                            "timerId": value,
                            "startToFireTimeout": "60",
                        },
                    }],
                })
            },
        },
        Row {
            case: "SignalWorkflowExecution input",
            operation: "SignalWorkflowExecution",
            path: "input",
            limit: 32768,
            quoted: false,
            body: |value| {
                json!({
                    "domain": UNREGISTERED_DOMAIN,
                    "workflowId": "wf",
                    "signalName": "go",
                    "input": value,
                })
            },
        },
        Row {
            case: "SignalWorkflowExecution signalName",
            operation: "SignalWorkflowExecution",
            path: "signalName",
            limit: 256,
            quoted: true,
            body: |value| {
                json!({
                    "domain": UNREGISTERED_DOMAIN,
                    "workflowId": "wf",
                    "signalName": value,
                })
            },
        },
        Row {
            case: "TerminateWorkflowExecution reason",
            operation: "TerminateWorkflowExecution",
            path: "reason",
            limit: 256,
            quoted: false,
            body: |value| {
                json!({
                    "domain": UNREGISTERED_DOMAIN,
                    "workflowId": "wf",
                    "reason": value,
                })
            },
        },
        Row {
            case: "StartWorkflowExecution workflowType.version",
            operation: "StartWorkflowExecution",
            path: "workflowType.version",
            limit: 64,
            quoted: true,
            body: |value| {
                json!({
                    "domain": UNREGISTERED_DOMAIN,
                    "workflowId": "wf",
                    "workflowType": { "name": "order", "version": value },
                })
            },
        },
        Row {
            case: "StartWorkflowExecution a tagList element",
            operation: "StartWorkflowExecution",
            path: "tagList.1.member",
            limit: 256,
            quoted: true,
            body: |value| {
                json!({
                    "domain": UNREGISTERED_DOMAIN,
                    "workflowId": "wf",
                    "workflowType": { "name": "order", "version": "1.0" },
                    "tagList": [value],
                })
            },
        },
        Row {
            case: "DescribeActivityType domain",
            operation: "DescribeActivityType",
            path: "domain",
            limit: 256,
            quoted: true,
            body: |value| {
                json!({
                    "domain": value,
                    "activityType": { "name": "ship", "version": "1.0" },
                })
            },
        },
    ]
}

/// The over-length values one row is driven with: each is `limit + 1` CHARACTERS long or
/// more, which is what `@length` counts on a string, and each differs along what the rule
/// generalises over.
fn over_length_values(limit: usize) -> Vec<(String, String)> {
    vec![
        ("one character past the bound".to_string(), "d".repeat(limit + 1)),
        ("far past the bound".to_string(), "x".repeat(limit * 2 + 7)),
        (
            "non-ASCII, so bytes and characters differ".to_string(),
            "é".repeat(limit + 1),
        ),
        (
            "text carrying the quote characters the clause wraps it in".to_string(),
            format!("{}'\"", "p".repeat(limit - 1)),
        ),
    ]
}

/// The message Amazon SWF words the refusal with, for a value at `path` whose member
/// declares `limit` — quoting the value, or stating the member and the requirement alone.
fn expected_message(path: &str, limit: usize, value: &str, quoted: bool) -> String {
    let requirement =
        format!("at '{path}' failed to satisfy constraint: Member must have length less than or equal to {limit}");
    match quoted {
        true => format!("1 validation error detected: Value '{value}' {requirement}"),
        false => format!("1 validation error detected: Value {requirement}"),
    }
}

/// The `__type` and `message` of a refusal body.
fn refusal(body: &Value) -> (String, String) {
    let code = crate::workflow_execution_lifecycle::error_code(body);
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a message in {body:?}"))
        .to_string();
    (code, message)
}

#[tokio::test]
async fn an_over_length_member_is_refused_with_the_value_aws_states() {
    let emulator = Emulator::new();
    for row in rows() {
        for (shape, value) in over_length_values(row.limit) {
            let case = format!("{} / {shape}", row.case);
            let body = (row.body)(&value);
            let (status, answered) = emulator.call(row.operation, &body).await;
            let (code, message) = refusal(&answered);
            assert_eq!(
                (status, code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: a value past the member's maximum is refused as a bad \
                 request, got {status} {code} with {message:?}"
            );
            assert_eq!(
                message,
                expected_message(row.path, row.limit, &value, row.quoted),
                "case {case:?}: expected the clause AWS states, got {message:?}"
            );
            // Stated twice on purpose: the equality above pins the whole sentence, and
            // these name the two renderings this refusal must never carry, so a failure
            // says which one appeared.
            for marker in ["... [", " bytes]"] {
                assert!(
                    !message.contains(marker),
                    "case {case:?}: no AWS clause carries {marker:?}, got {message:?}"
                );
            }
            assert_eq!(
                message.contains(&value),
                row.quoted,
                "case {case:?}: the submitted value must{} appear in the clause, got \
                 {message:?}",
                if row.quoted { "" } else { " not" }
            );
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_value_at_the_bound_breaks_no_constraint() {
    // On a PAUSED clock: a control row whose value breaks nothing reaches the handler, and
    // the two poll operations hold their documented 60 seconds for a task that never
    // arrives, so virtual time carries that wait while nothing sleeps.
    let emulator = Emulator::new();
    for row in rows() {
        let case = format!("{} / exactly at the bound", row.case);
        let value = "b".repeat(row.limit);
        let body = (row.body)(&value);
        let (status, answered) = emulator.call(row.operation, &body).await;
        let message = answered
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            !message.contains("failed to satisfy constraint"),
            "case {case:?}: a value AT the member's maximum satisfies it, so no clause is \
             stated about it, got {status} with {message:?}"
        );
    }
}
