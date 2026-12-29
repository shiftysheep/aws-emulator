// SPDX-License-Identifier: CC0-1.0

//! What an automation execution reports on the FIRST read after its start, with NOTHING having
//! touched the service's state in between.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — and reads the execution back
//! through `GetAutomationExecution` and `DescribeAutomationExecutions`.
//!
//! The rule under test: the spans this emulator carries ahead of the host's clock are the ones
//! the execution is waiting for ITSELF — the pickup it owes a start (`automation::PICKUP_DELAY`),
//! the end of the wait an `aws:sleep` asks for and the close of the window a step's own
//! `timeoutSeconds` gives it — as far ahead as that clock reaches
//! (`automation::OWN_CLOCK_HORIZON`), so the first read reports the outcome those instants
//! already decided (`automation::AutomationExecutionRecord::materialize_due`). A wait PAST that
//! horizon is not carried: the execution is left standing at the step, `InProgress`, which is
//! what leaves it there for a caller to stop, signal or read it standing there
//! (`crate::automation_stop`). A step waiting for ANOTHER party keeps the execution `Waiting`
//! however short its instant.
//!
//! The rows span what the rule generalises over: the length of the wait (none at all, seconds,
//! tens of seconds, minutes), whether the step declares a window and whether the wait would
//! outlive it, a runbook of several waits in a row, and a step waiting for a caller's signal.
//!
//! Nothing here sleeps, waits on the wall clock, moves a stored instant or rests on how fast the
//! host runs: every case reads once, right after the start, and asserts what the walk had
//! already decided.

use serde_json::{json, Value};

use crate::automation_step_actions::{listed_executions, read, runbook, started, step, text};
use crate::parameter_store::router_with_engine;

/// A runbook of one `aws:sleep` step, with the window the row declares and a step after it, so
/// a case can tell a walk that went on past the wait from one that stopped at it.
fn sleeping_runbook(wait: &str, window: Option<i64>) -> Value {
    let mut sleep = json!({
        "name": "hold",
        "action": "aws:sleep",
        "inputs": {"Duration": wait},
    });
    if let Some(window) = window {
        sleep["timeoutSeconds"] = json!(window);
    }
    json!({
        "schemaVersion": "0.3",
        "mainSteps": [
            sleep,
            {"name": "after", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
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

/// RULE: the first read reports what the service's own clock already owed — the step's wait seen
/// out and the step's own window applied, where the instant that decides the step falls inside
/// the span that clock carries — while a wait past that span leaves the execution `InProgress`
/// standing at the step, and a step waiting for another party leaves it `Waiting`.
///
/// The rows differ along what the step waits for: a wait inside its window, a wait past its
/// window, a wait at the edge of it, a wait of no span at all, a wait with no window to outlive,
/// a runbook of several waits in a row, a wait of minutes past the clock's own span, and a step
/// waiting for a caller's signal.
#[tokio::test]
async fn the_first_read_reports_what_the_services_own_clock_already_owed() {
    let (router, _engine) = router_with_engine();

    // (case, the runbook, the execution's status on the first read, the first step's status)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a wait that finishes inside its window",
            sleeping_runbook("PT1S", Some(10)),
            "Success",
            "Success",
        ),
        (
            // The window closes before the wait is due, so that is the instant the clock is
            // carried to and the step outlived its window there.
            "a wait that outlives its window",
            sleeping_runbook("PT90S", Some(10)),
            "TimedOut",
            "TimedOut",
        ),
        (
            // The wait is due as the window closes, so the step did not outlive it.
            "a wait at the edge of its window",
            sleeping_runbook("PT10S", Some(10)),
            "Success",
            "Success",
        ),
        (
            "a wait of no span at all",
            sleeping_runbook("PT0S", Some(5)),
            "Success",
            "Success",
        ),
        (
            "a wait with no window to outlive",
            sleeping_runbook("PT45S", None),
            "Success",
            "Success",
        ),
        (
            // Carried one step at a time: each wait is the instant the walk stands at next.
            "waits one after another",
            json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {"name": "hold", "action": "aws:sleep", "inputs": {"Duration": "PT5S"}},
                    {"name": "again", "action": "aws:sleep", "inputs": {"Duration": "PT20S"}},
                    {"name": "after", "action": "aws:sleep", "inputs": {"Duration": "PT30S"}},
                ],
            }),
            "Success",
            "Success",
        ),
        (
            "waits of no span one after another",
            json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {"name": "hold", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
                    {"name": "again", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
                    {"name": "after", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
                ],
            }),
            "Success",
            "Success",
        ),
        (
            // Past the span the service's own clock carries, so the execution is left standing
            // at the step with its window still open.
            "a wait of minutes",
            sleeping_runbook("PT10M", Some(1_200)),
            "InProgress",
            "InProgress",
        ),
        (
            "a step waiting for a caller's signal",
            json!({
                "schemaVersion": "0.3",
                "mainSteps": [
                    {"name": "hold", "action": "aws:pause", "inputs": {}},
                    {"name": "after", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
                ],
            }),
            "Waiting",
            "Waiting",
        ),
    ];

    for (case, content, expected, expected_step) in rows {
        let name = runbook_name("OwnClock", case);
        runbook(&router, &name, &content).await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;

        // The ONE read, with nothing having moved a stored instant and nothing having waited.
        let execution = read(&router, case, &id).await;
        let held = step(&execution, "hold");
        assert_eq!(
            (
                text(&execution, "AutomationExecutionStatus"),
                text(&held, "StepStatus"),
            ),
            (expected.to_string(), expected_step.to_string()),
            "case {case:?}: expected the first read to report {expected}/{expected_step}, got \
             {execution}"
        );
        // The listing agrees with the read about the one execution: both report the status the
        // walk left, and a terminal one carries the instant it ended at.
        let listed = listed_executions(&router, case, "ExecutionId", &id).await;
        let row = listed.first().cloned().unwrap_or(Value::Null);
        assert_eq!(
            text(&row, "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the listing to report {expected} too, got {listed:?}"
        );
        let ended = !execution["ExecutionEndTime"].is_null();
        assert_eq!(
            ended,
            ["Success", "TimedOut"].contains(&expected),
            "case {case:?}: an execution reports an end instant when it has ended and none \
             before, got {execution}"
        );
    }
}

/// One rate-control row: the case, the values the targets name, `MaxConcurrency`, `MaxErrors`,
/// the parent's status on the first read, and the children's statuses in the order of the
/// values.
type RateControlRow = (
    &'static str,
    Vec<&'static str>,
    &'static str,
    &'static str,
    &'static str,
    Vec<&'static str>,
);

/// RULE: a rate-controlled start fans the runbook out over the values its targets resolve to —
/// one child execution per value, each carrying the parent's id — and the parent's status is
/// what its children's add up to: `Failed` once a child did not succeed within `MaxErrors`, and
/// `Success` when every child did. Each child is picked up with the parent, so the first read of
/// the parent reports that aggregate over whatever its children have already come to.
///
/// The rows drive the aggregate over outcomes the children reach WITHOUT a wait in host time:
/// the span `PT0S` is due the moment the step is entered, so such a child succeeds straight
/// away, and a `Duration` that is no ISO 8601 span at all fails its step and so its child. They
/// differ along the values the targets resolve to and so along what the children come to: one
/// child failing beside one that succeeds, a single value that succeeds, and every child
/// failing.
#[tokio::test]
async fn a_rate_controlled_parent_reports_what_its_children_came_to() {
    let (router, _engine) = router_with_engine();

    // Each row: the values, the rate members, and what the children and the parent come to.
    let rows: Vec<RateControlRow> = vec![
        (
            "a child whose wait is no span this service can read",
            vec!["PT0S", "30 seconds"],
            "2",
            "1",
            "Failed",
            vec!["Success", "Failed"],
        ),
        (
            "one value that succeeds",
            vec!["PT0S"],
            "1",
            "0",
            "Success",
            vec!["Success"],
        ),
        (
            "every child failing",
            vec!["30 seconds", "a minute"],
            "1",
            "1",
            "Failed",
            vec!["Failed", "Failed"],
        ),
    ];

    for (case, values, concurrency, errors, expected, children) in rows {
        let name = runbook_name("RateOwnClock", case);
        let content = json!({
            "schemaVersion": "0.3",
            "parameters": {"Pause": {"type": "String"}},
            "mainSteps": [{
                "name": "hold",
                "action": "aws:sleep",
                "inputs": {"Duration": "{{ Pause }}"},
                "timeoutSeconds": 10,
            }],
        });
        runbook(&router, &name, &content).await;
        let id = started(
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

        // The ONE read of the parent, with nothing having moved a stored instant.
        let parent = read(&router, case, &id).await;
        assert_eq!(
            text(&parent, "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the parent to report {expected}, got {parent}"
        );
        // "A list of parameter values sent to targets that resolved during the Automation
        // execution": what the start's targets resolved to, in the order they were named.
        assert_eq!(
            parent["ResolvedTargets"]["ParameterValues"],
            json!(values),
            "case {case:?}: expected the resolved target values on the parent, got {parent}"
        );
        // The listing and the read agree about the parent.
        let listed = listed_executions(&router, case, "ExecutionId", &id).await;
        assert_eq!(
            text(&listed.first().cloned().unwrap_or(Value::Null), "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the listing to report {expected} too, got {listed:?}"
        );

        // One child per resolved value, found by the parent's own id, each with the status its
        // own walk came to and the parameter value it was run for.
        let rows = listed_executions(&router, case, "ParentExecutionId", &id).await;
        let mut found: Vec<(String, String)> = rows
            .iter()
            .map(|row| {
                (
                    text(row, "AutomationExecutionStatus"),
                    row["Target"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        found.sort();
        let mut expected_children: Vec<(String, String)> = children
            .iter()
            .zip(values.iter())
            .map(|(status, value)| ((*status).to_string(), (*value).to_string()))
            .collect();
        expected_children.sort();
        assert_eq!(
            found, expected_children,
            "case {case:?}: expected one child per resolved value with its own status, got \
             {rows:?}"
        );
    }
}
