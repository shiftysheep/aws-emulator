// SPDX-License-Identifier: CC0-1.0

//! What an automation execution reports while it is INSIDE a span its own runbook declared.
//!
//! RULE under test: **a span a runbook's own step declares — the wait an `aws:sleep` asks for
//! and the window a step's `timeoutSeconds` gives it — keeps its value on the host's clock: the
//! execution stands at that step, `InProgress`, until the instant has arrived, so the signals
//! only a `Waiting` automation admits are refused there, and only once the clock has passed
//! those instants is the outcome they decide reported.** The one span this emulator carries
//! ahead of the host's clock is the pickup it owes a start, which is a span this emulator
//! invented rather than one the content asked for.
//!
//! Why it matters: `aws:sleep` is how a runbook paces a change — waiting for a reboot, a
//! propagation delay, a drain. A runbook told to hold for fifteen seconds that holds for none
//! races ahead of the thing it is waiting for, and no client can observe or act on the
//! `InProgress` phase at all, including the state-dependent signal refusals the service defines
//! only for it.
//!
//! The rows span what the rule generalises over: the length of the wait (none at all, a second,
//! tens of seconds, minutes, an hour), whether the step declares a window, and where the wait
//! falls against that window (inside it, exactly at its close, past it).
//!
//! Nothing here sleeps or asserts on the wall clock: a case reads once while the execution
//! stands inside the span, then lets the clock RUN ON through the store ([`clock_runs_on`]) and
//! reads what the instants then decided — so no case turns on how fast the host runs.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;

use crate::automation_step_actions::{read, runbook, started, step, step_report, text};
use crate::parameter_store::{call, router_with_engine, REGION};

/// The one step every runbook below declares a wait on.
const STEP: &str = "hold";

/// How far the clock is moved on once a case has read the execution standing inside its wait:
/// past every span the rows declare, so what the second read reports is what those instants
/// decided and not what is still to come.
const CLOCK_RUNS_ON_BY: Duration = Duration::from_secs(2 * 3_600);

/// A runbook of one `aws:sleep` step that waits out `wait`, under the window the row declares.
fn waiting_runbook(wait: &str, window: Option<i64>) -> Value {
    let mut sleep = json!({
        "name": STEP,
        "action": "aws:sleep",
        "inputs": {"Duration": wait},
    });
    if let Some(window) = window {
        sleep["timeoutSeconds"] = json!(window);
    }
    json!({
        "schemaVersion": "0.3",
        "description": "one declared wait, held to the window its own step declares",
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

/// Let the clock run on by `span` for every automation execution the store holds, by moving
/// the instants it holds for them back by it.
///
/// Every instant of an execution moves by the SAME span, so the order they fall in — a wait
/// against the window it runs inside, a step against the step after it — is the order the
/// runbook declared, and what the read after it reports is what those instants decided rather
/// than what a wait in host time happened to reach.
fn clock_runs_on(engine: &Arc<engine::InMemoryEngine>, span: Duration) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((_, _), execution) in store.automation_executions.iter_mut() {
        execution.runnable_at = execution.runnable_at.map(|at| at - span);
        execution.started_at -= span;
        for held in &mut execution.steps {
            held.started_at = held.started_at.map(|at| at - span);
            held.due_at = held.due_at.map(|at| at - span);
            held.timeout_at = held.timeout_at.map(|at| at - span);
        }
    }
}

/// RULE: the execution stands at the step for the whole span its runbook asked for, and the
/// outcome its wait and its window decide is reported only once the clock has passed them.
#[tokio::test]
async fn a_declared_wait_holds_the_execution_until_the_clock_has_passed_it() {
    let (router, engine) = router_with_engine();

    // (case, the window the step declares, the wait it declares, what the execution and its step
    //  report while the span is on, and what they report once the clock has passed it)
    let rows: Vec<(&str, Option<i64>, &str, &str, &str)> = vec![
        // No span at all is over the moment the step is entered, so there is nothing to stand
        // inside: the control that the hold is the SPAN's and not the step's.
        ("a wait of no span at all", Some(10), "PT0S", "Success", "Success"),
        ("a wait of a second inside its window", Some(30), "PT1S", "InProgress", "Success"),
        // The wait comes due as the window closes, so the step did not outlive it.
        ("a wait due exactly as its window closes", Some(30), "PT30S", "InProgress", "Success"),
        // The window closes first, so the step outlived the window the runbook gave it.
        ("a wait past its window", Some(10), "PT90S", "InProgress", "TimedOut"),
        ("a wait of tens of seconds with no window", None, "PT45S", "InProgress", "Success"),
        ("a wait of minutes with no window", None, "PT10M", "InProgress", "Success"),
        ("a wait of an hour with no window", None, "PT1H", "InProgress", "Success"),
    ];

    for (case, window, wait, standing, settled) in rows {
        let name = runbook_name("DeclaredWait", case);
        runbook(&router, &name, &waiting_runbook(wait, window)).await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;

        // The read taken while the span is on: nothing has waited and no stored instant has
        // moved, so this is the execution standing inside the span the runbook asked for.
        let inside = read(&router, case, &id).await;
        assert_eq!(
            (
                text(&inside, "AutomationExecutionStatus"),
                text(&step(&inside, STEP), "StepStatus"),
            ),
            (standing.to_string(), standing.to_string()),
            "case {case:?}: expected the execution and its step to report {standing} while the \
             declared span is on, got {inside}"
        );
        // The step report is its own read of that same step, so it says the same thing.
        assert_eq!(
            step_report(&router, case, &id).await,
            vec![(STEP.to_string(), standing.to_string())],
            "case {case:?}: expected the step report to agree that the step is {standing}, got \
             {inside}"
        );
        if standing == "InProgress" {
            assert!(
                step(&inside, STEP)["ExecutionEndTime"].is_null(),
                "case {case:?}: expected no end instant for a step still inside its wait, got \
                 {inside}"
            );
        }

        // Only the clock moves, and it moves past every instant the row declared.
        clock_runs_on(&engine, CLOCK_RUNS_ON_BY);
        let after = read(&router, case, &id).await;
        assert_eq!(
            (
                text(&after, "AutomationExecutionStatus"),
                text(&step(&after, STEP), "StepStatus"),
            ),
            (settled.to_string(), settled.to_string()),
            "case {case:?}: expected the execution and its step to report {settled} once the \
             clock passed the declared span, got {after}"
        );
    }
}

/// RULE, read through the refusals the hold makes possible: a signal only a `Waiting`
/// automation admits is refused while the execution stands inside the span its runbook
/// declared, named with the status it is in — and the refusal leaves that status alone.
///
/// The rows are the signal types an automation admits only while it WAITS for one
/// (`smithy_query(query="shape",shape="SignalType")`), each sent to an execution that is
/// `InProgress` inside the wait its runbook declared.
#[tokio::test]
async fn a_signal_only_a_waiting_automation_admits_is_refused_inside_a_declared_wait() {
    let (router, engine) = router_with_engine();
    let name = "DeclaredWait-Signalled";
    runbook(&router, name, &waiting_runbook("PT1H", None)).await;
    let id = started(&router, "a signalled wait", &json!({"DocumentName": name})).await;
    let inside = read(&router, "a signalled wait", &id).await;
    assert_eq!(
        text(&inside, "AutomationExecutionStatus"),
        "InProgress",
        "the execution must stand inside its declared wait first, got {inside}"
    );

    for signal in ["Resume", "Approve", "Reject"] {
        let (status, refused) = call(
            &router,
            "SendAutomationSignal",
            &json!({
                "AutomationExecutionId": id,
                "SignalType": signal,
                "Payload": {"StepName": [STEP]},
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {signal:?}: expected HTTP 400 for a signal an InProgress automation does not \
             admit, got {status} with {refused}"
        );
        let message = refused["message"]
            .as_str()
            .or_else(|| refused["Message"].as_str())
            .unwrap_or("<no message>")
            .to_string();
        assert_eq!(
            message,
            format!(
                "Failed to process signal {signal}, automation {id} is in InProgress status. \
                 {signal} signal can only be sent to automations in Waiting status."
            ),
            "case {signal:?}: expected the refusal to name the status the automation is in, got \
             {refused}"
        );
        // A refusal changes nothing: the execution is still standing inside its wait.
        assert_eq!(
            text(&read(&router, signal, &id).await, "AutomationExecutionStatus"),
            "InProgress",
            "case {signal:?}: expected the refused signal to leave the status alone"
        );
    }

    // And the wait is still the runbook's own: once the clock has passed it, the step is over.
    clock_runs_on(&engine, CLOCK_RUNS_ON_BY);
    assert_eq!(
        step_report(&router, "a signalled wait", &id).await,
        vec![(STEP.to_string(), "Success".to_string())],
        "expected the step to succeed once the clock passed the wait it declared, in {REGION}"
    );
}
