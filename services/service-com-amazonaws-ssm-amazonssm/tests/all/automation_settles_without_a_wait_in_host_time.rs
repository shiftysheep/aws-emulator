// SPDX-License-Identifier: CC0-1.0

//! Whether a client that starts an Automation runbook which asks for NO wait of its own is told
//! the outcome its steps came to, with nothing having waited for the host's clock in between.
//!
//! RULE under test: **the one span this emulator carries ahead of the host's clock is the pickup
//! it owes a start (`automation::PICKUP_DELAY`), a span this emulator invented for a transition
//! the real service makes without one — so a runbook whose steps have nothing of their own to
//! wait for is walked to its end by the first read: a wait of no span at all is over the moment
//! the step is entered, and a `Duration` that is no span this service can read fails its step
//! and the execution with it. For a rate-controlled start the same read reports the aggregate of
//! what its children came to, one child per resolved target value, the ones past
//! `MaxConcurrency` released as the running ones end.**
//!
//! A span the RUNBOOK declared is NOT one of those: it keeps its value on the host's clock and
//! the execution stands at the step until it has arrived
//! (`crate::automation_declared_wait_holds_the_execution`).
//!
//! Why it matters beyond the statuses: every SDK waiter, every CI gate and every orchestrator
//! that starts a runbook polls for a terminal `AutomationExecutionStatus`. A run that asks for no
//! wait must not be held back by a span this emulator invented, or the caller waits for nothing
//! the content asked for.
//!
//! The rows span what the rule generalises over: whether the step declares a window, whether its
//! `Duration` names a span at all, and — for a rate-controlled start — how many values its
//! targets resolve to, how many may run at once, how its children's outcomes differ and what
//! they add up to.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` and an
//! `awsJson1_1` body — and the statuses are read back through `GetAutomationExecution`,
//! `DescribeAutomationStepExecutions` and `DescribeAutomationExecutions`, which must agree.
//! Nothing here sleeps, polls, asserts on elapsed time or moves a stored instant: every case
//! reads ONCE, straight after the start.

use serde_json::{json, Value};

use crate::automation_step_actions::{
    listed_executions, read, runbook, started, step, step_report, text,
};
use crate::parameter_store::router;

/// The one step every runbook below declares.
const STEP: &str = "hold";

/// A runbook of one `aws:sleep` step that waits out the span the execution's `Pause` parameter
/// carries, under the window the row declares.
///
/// The parameter carries no default, so the span is the one the start supplied — its own
/// `Parameters`, or the target parameter of a rate-controlled start.
fn waiting_runbook(window: Option<i64>) -> Value {
    let mut sleep = json!({
        "name": STEP,
        "action": "aws:sleep",
        "inputs": {"Duration": "{{ Pause }}"},
    });
    if let Some(window) = window {
        sleep["timeoutSeconds"] = json!(window);
    }
    json!({
        "schemaVersion": "0.3",
        "description": "one supplied wait, held to the window its own step declares",
        "parameters": {"Pause": {"type": "String"}},
        "mainSteps": [sleep],
    })
}

/// A document `Name` admits `[a-zA-Z0-9_\-.]{3,128}` only
/// (`smithy_query(query="operation",operation="CreateDocument")`), so a case names its runbook
/// through that set.
fn runbook_name(prefix: &str, case: &str) -> String {
    format!(
        "{prefix}-{}",
        case.chars()
            .map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' })
            .collect::<String>()
    )
}

/// RULE: the read a client takes after the start already reports what a step with nothing of its
/// own to wait for came to — and the step report and the listing say the same.
#[tokio::test]
async fn a_read_reports_the_outcome_a_step_with_no_wait_of_its_own_reached() {
    let router = router();

    // (case, the window the step declares, the wait the start supplies, the execution's status,
    //  the step's status)
    let rows: Vec<(&str, Option<i64>, &str, &str, &str)> = vec![
        (
            "a wait of no span at all, inside a window",
            Some(10),
            "PT0S",
            "Success",
            "Success",
        ),
        (
            "a wait of no span at all, with no window to outlive",
            None,
            "PT0S",
            "Success",
            "Success",
        ),
        (
            // Nothing is waited out for a guess: a span this service cannot read fails the step.
            "a span that is no ISO 8601 duration",
            Some(10),
            "30 seconds",
            "Failed",
            "Failed",
        ),
        (
            "a span that is no ISO 8601 duration, with no window",
            None,
            "a minute",
            "Failed",
            "Failed",
        ),
    ];

    for (case, window, pause, expected, expected_step) in rows {
        let name = runbook_name("NoWait", case);
        runbook(&router, &name, &waiting_runbook(window)).await;
        let id = started(
            &router,
            case,
            &json!({"DocumentName": name, "Parameters": {"Pause": [pause]}}),
        )
        .await;

        // The ONE read, with nothing having waited and nothing having moved a stored instant.
        let execution = read(&router, case, &id).await;
        let held = step(&execution, STEP);
        assert_eq!(
            (
                text(&execution, "AutomationExecutionStatus"),
                text(&held, "StepStatus"),
            ),
            (expected.to_string(), expected_step.to_string()),
            "case {case:?}: expected the read to report {expected}/{expected_step}, got \
             {execution}"
        );
        // The step report is its own read of that same step, so it says the same thing.
        assert_eq!(
            step_report(&router, case, &id).await,
            vec![(STEP.to_string(), expected_step.to_string())],
            "case {case:?}: expected the step report to say the step is {expected_step}, got \
             {execution}"
        );
        // And so does the listing a client finds the execution through.
        let listed = listed_executions(&router, case, "ExecutionId", &id).await;
        assert_eq!(
            text(&listed.first().cloned().unwrap_or(Value::Null), "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the listing to report {expected} too, got {listed:?}"
        );
        // A step that is over reports the instants it ran between, and the execution ends no
        // earlier than its step did.
        let started_at = held["ExecutionStartTime"].as_f64();
        let ended_at = held["ExecutionEndTime"].as_f64();
        let span = ended_at.zip(started_at).map(|(end, start)| end - start);
        assert!(
            span.is_some_and(|span| span >= 0.0),
            "case {case:?}: expected the step to report the instants it ran between, got \
             {execution}"
        );
        assert!(
            execution["ExecutionEndTime"].as_f64() >= ended_at,
            "case {case:?}: expected the execution to end no earlier than its step, got \
             {execution}"
        );
    }
}

/// One rate-control row: the case, the values the targets name, `MaxConcurrency`, `MaxErrors`,
/// the parent's status and each child's status in the order of the values.
type RateControlRow = (
    &'static str,
    Vec<&'static str>,
    &'static str,
    &'static str,
    &'static str,
    Vec<&'static str>,
);

/// RULE, for a rate-controlled start: each child walks the runbook on the same clock, so the read
/// of the parent reports the aggregate of what its children came to — `Failed` once a child did
/// not succeed within `MaxErrors`, `Success` when every child did — with `ResolvedTargets` naming
/// the values that were run for and one child listed per value.
#[tokio::test]
async fn a_rate_controlled_start_reports_what_its_children_came_to() {
    let router = router();

    let rows: Vec<RateControlRow> = vec![
        (
            // One value whose span is over at once beside one whose span cannot be read at all.
            "one value with no span to wait out and one with no span this service can read",
            vec!["PT0S", "30 seconds"],
            "2",
            "1",
            "Failed",
            vec!["Success", "Failed"],
        ),
        (
            "one value, with no span to wait out",
            vec!["PT0S"],
            "1",
            "0",
            "Success",
            vec!["Success"],
        ),
        (
            // More values than `MaxConcurrency` admits at once: the queued ones are released as
            // the running ones end, and every one of them is over the moment it is entered.
            "three values with no span to wait out, one at a time",
            vec!["PT0S", "PT0H", "PT0M"],
            "1",
            "0",
            "Success",
            vec!["Success", "Success", "Success"],
        ),
        (
            "every value's span unreadable",
            vec!["30 seconds", "a minute"],
            "2",
            "2",
            "Failed",
            vec!["Failed", "Failed"],
        ),
    ];

    for (case, values, concurrency, errors, expected, children) in rows {
        let name = runbook_name("NoWaitRate", case);
        runbook(&router, &name, &waiting_runbook(Some(10))).await;
        let parent_id = started(
            &router,
            case,
            &json!({
                "DocumentName": name,
                "TargetParameterName": "Pause",
                "Targets": [{"Key": "ParameterValues", "Values": values}],
                "MaxConcurrency": concurrency,
                "MaxErrors": errors,
            }),
        )
        .await;

        // The ONE read of the parent.
        let parent = read(&router, case, &parent_id).await;
        assert_eq!(
            text(&parent, "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the parent to report {expected}, got {parent}"
        );
        // "A list of parameter values sent to targets that resolved during the Automation
        // execution": the values the start's targets resolved to, in the order they were named.
        assert_eq!(
            parent["ResolvedTargets"]["ParameterValues"],
            json!(values),
            "case {case:?}: expected the resolved target values on the parent, got {parent}"
        );
        assert_eq!(
            text(&listed_executions(&router, case, "ExecutionId", &parent_id)
                .await
                .first()
                .cloned()
                .unwrap_or(Value::Null), "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the listing of the parent to agree with the read"
        );

        // One child per resolved value, found by the parent's own id, each at the status its own
        // value led to and each naming the parent it belongs to.
        let listed = listed_executions(&router, case, "ParentExecutionId", &parent_id).await;
        let mut found: Vec<(String, String)> = listed
            .iter()
            .map(|row| {
                assert_eq!(
                    text(row, "ParentAutomationExecutionId"),
                    parent_id,
                    "case {case:?}: expected every child to name the parent, got {row}"
                );
                (
                    row["Target"].as_str().unwrap_or_default().to_string(),
                    text(row, "AutomationExecutionStatus"),
                )
            })
            .collect();
        found.sort();
        let mut expected_children: Vec<(String, String)> = values
            .iter()
            .zip(children.iter())
            .map(|(value, status)| ((*value).to_string(), (*status).to_string()))
            .collect();
        expected_children.sort();
        assert_eq!(
            found, expected_children,
            "case {case:?}: expected one child per resolved value at the status its own value \
             led to, got {listed:?}"
        );
    }
}
