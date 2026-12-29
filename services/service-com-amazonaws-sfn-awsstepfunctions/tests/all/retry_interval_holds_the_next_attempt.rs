// SPDX-License-Identifier: CC0-1.0

//! What a `Retry` interval DOES to the attempt after it, driven over both services' own
//! wire protocols with Step Functions and Lambda mounted on ONE engine, so the function
//! really runs and each attempt's answer is that run's own.
//!
//! RULE: a retrier's interval is a span the execution WAITS — "IntervalSeconds … the number
//! of seconds before the first retry attempt" — so the attempt after it is made at the END
//! of that span and not before, and what that attempt's work observes is the world as the
//! interval left it. A state's `Catch` therefore takes the failure over only once the
//! retrier that answers it has spent its `MaxAttempts`, however long the intervals between
//! those attempts were.
//!
//! Why only this target can ask it: the work that observes the interval is a LAMBDA
//! FUNCTION's run — a handler that reports the state of the world when it ran — so Step
//! Functions has to make the attempts and Lambda has to serve each of them for the question
//! to mean anything. The harness is `all/lambda_task_control_flow.rs`'s, which
//! `tests/all/main.rs` makes reachable through `crate::lambda_task_control_flow`.
//!
//! Every row's handler reports done once the world has moved on — the instant its input
//! names has arrived — and fails until then, so a row that ends on the handler's own answer
//! is a row whose attempts were really spread over the intervals its retrier declared: an
//! attempt made at the start of an interval rather than at its end finds the world
//! unchanged, and every such row would spend its whole budget and be caught instead. No row
//! asserts how long anything took, because that is the host's business.
//!
//! What each row DOES need of the host is room to reach its first attempt before the world
//! moves on, so that room is generous rather than tight: the function is invoked once before
//! the rows, so no row pays the building of its execution environment inside its own window
//! ([`Chain::invoked`]), and every window is several times the span a warm hand-over takes,
//! with the retrier's budget wider still than the window.
//!
//! The rows differ along what the rule generalises over: the interval a retrier declares
//! (one second, two), the `BackoffRate` that scales it (the documented default, a doubling
//! one), how far ahead of the first attempt the world moves (two seconds, three), how many
//! attempts the retrier is given, and whether the world moves inside that budget at all.

use std::time::Duration;

use serde_json::{json, Value};

use crate::lambda_task_control_flow::Chain;

/// How long one invocation is given: generous, because what is under test is WHEN each
/// attempt is made rather than how fast this host gets through one.
const FUNCTION_TIMEOUT: u64 = 120;

/// The exception class the handler raises while the world has not moved on yet, which is the
/// `errorType` of the error document the run produces — and so the name the failed task
/// reports. Written out here rather than read from anything under test.
const NOT_READY: &str = "NotReadyYet";

/// The `Error` the catcher's own `Fail` state carries, for the row whose world never moves
/// inside the budget its retrier was given.
const GAVE_UP_ERROR: &str = "GaveUp";
/// The `Cause` it carries, beside that error.
const GAVE_UP_CAUSE: &str = "the work never reported done inside the attempts it was given";

/// The event a `Task` state whose `Resource` is a function's ARN records for each attempt it
/// hands over (`HistoryEventType`'s `LambdaFunctionScheduled`), which is what counts the
/// attempts a run really made.
const ATTEMPT_EVENT: &str = "LambdaFunctionScheduled";

/// The handler every row invokes: it reports the state of the WORLD when it ran — whether
/// the instant its input names has arrived — and fails until it has.
///
/// Nothing of the handler's own is remembered between invocations: each attempt reads the
/// clock again, so what makes a row end on this answer is that the attempts were really
/// spread over the intervals the retrier declared.
const READY_WHEN_SOURCE: &str = r#"
import json
import time


class NotReadyYet(Exception):
    pass


def handler(event, context):
    ready_at = float(event["ready_at"])
    now = time.time()
    if now < ready_at:
        raise NotReadyYet(json.dumps({"left": ready_at - now}))
    return {"ready": True, "label": event["label"]}
"#;

/// The definition one row runs: one `Task` state invoking the function, the retrier the row
/// declares, and a `Catch` onto a `Fail` state of its own — so a row that spends its budget
/// is told apart from one that never retried at all.
fn retried(function_arn: &str, interval_seconds: u64, backoff_rate: f64, max_attempts: u64) -> Value {
    json!({
        "StartAt": "Poll",
        "States": {
            "Poll": {
                "Type": "Task",
                "Resource": function_arn,
                "Retry": [{
                    "ErrorEquals": ["States.ALL"],
                    "IntervalSeconds": interval_seconds,
                    "BackoffRate": backoff_rate,
                    "MaxAttempts": max_attempts,
                }],
                "Catch": [{ "ErrorEquals": ["States.ALL"], "Next": "GaveUp" }],
                "End": true,
            },
            "GaveUp": { "Type": "Fail", "Error": GAVE_UP_ERROR, "Cause": GAVE_UP_CAUSE },
        },
    })
}

/// One row: the retrier it declares, how far ahead of its first attempt the world moves, and
/// what the execution must come to.
struct Row {
    case: &'static str,
    label: &'static str,
    interval_seconds: u64,
    backoff_rate: f64,
    max_attempts: u64,
    /// How many seconds after the execution starts the handler begins reporting done.
    moves_on_after: u64,
    /// Whether the world moves on inside the attempts the retrier was given.
    inside_the_budget: bool,
}

/// The rows. The spans are seconds rather than minutes because what each one needs is an
/// interval the attempts are really spread over; the budgets around them are generous.
///
/// `moves_on_after` is the room the host has to reach a row's FIRST attempt while the world
/// is still unmoved, so it is several seconds rather than the fraction of one a warm
/// hand-over takes, and every retrier's `MaxAttempts` spans more than the window that
/// follows it.
const ROWS: &[Row] = &[
    Row {
        case: "an interval of one second, with the world moving on four seconds in",
        label: "one-second-interval",
        interval_seconds: 1,
        backoff_rate: 1.0,
        max_attempts: 10,
        moves_on_after: 4,
        inside_the_budget: true,
    },
    Row {
        case: "an interval of two seconds, with the world moving on five seconds in",
        label: "two-second-interval",
        interval_seconds: 2,
        backoff_rate: 1.0,
        max_attempts: 10,
        moves_on_after: 5,
        inside_the_budget: true,
    },
    Row {
        case: "a doubling interval, with the world moving on five seconds in",
        label: "doubling-interval",
        interval_seconds: 1,
        backoff_rate: 2.0,
        max_attempts: 10,
        moves_on_after: 5,
        inside_the_budget: true,
    },
    Row {
        case: "a world that never moves on inside the two attempts the retrier is given",
        label: "never-ready",
        interval_seconds: 1,
        backoff_rate: 1.0,
        max_attempts: 2,
        // Far beyond anything this suite waits for: the budget runs out first, whatever
        // this host's pace.
        moves_on_after: 3_600,
        inside_the_budget: false,
    },
];

/// The instant, as the epoch seconds the handler compares the clock against, at which the
/// world this row waits on moves on.
fn ready_at(moves_on_after: u64) -> f64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    now + Duration::from_secs(moves_on_after).as_secs_f64()
}

/// How many attempts the history of `execution_arn` records, as the events the state wrote
/// for the work it handed over.
async fn attempts_recorded(chain: &Chain, case: &str, execution_arn: &str) -> usize {
    let history = chain
        .sfn(
            case,
            "GetExecutionHistory",
            &json!({ "executionArn": execution_arn, "maxResults": 1000 }),
        )
        .await;
    history
        .get("events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter(|event| event.get("type").and_then(Value::as_str) == Some(ATTEMPT_EVENT))
                .count()
        })
        .unwrap_or_default()
}

/// Every row's attempts are made at the END of the intervals its retrier declared, so the
/// one that finds the world moved on reports the handler's own answer — and the row whose
/// world never moves on is caught, after exactly the attempts its retrier was given.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_retry_interval_holds_the_next_attempt_until_it_has_run_out() {
    let chain = Chain::new();
    let function_arn = chain
        .given_function_of("ready-when", READY_WHEN_SOURCE, Some(FUNCTION_TIMEOUT))
        .await;
    // One invocation BEFORE the rows, so the execution environment the attempts below run in
    // is already standing: an invocation that finds none pays for one to be built — the
    // package expanded, the interpreter started, the handler's module imported — and a row
    // that paid that inside its own window would be a row decided by how loaded the host is
    // ([`Chain::invoked`]). The world this warm-up names has already moved on, so it reports
    // done and leaves nothing behind for the rows.
    chain
        .invoked(
            "the warm-up before the rows",
            "ready-when",
            &json!({ "ready_at": 0, "label": "warm-up" }),
        )
        .await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let described = chain
            .ran(
                case,
                &format!("retry-interval-{index}"),
                &retried(
                    &function_arn,
                    row.interval_seconds,
                    row.backoff_rate,
                    row.max_attempts,
                ),
                &json!({ "ready_at": ready_at(row.moves_on_after), "label": row.label }),
            )
            .await;
        let status = described.get("status").and_then(Value::as_str);
        let execution_arn = described
            .get("executionArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the description names its execution, got {described}"))
            .to_string();
        let attempts = attempts_recorded(&chain, case, &execution_arn).await;

        if row.inside_the_budget {
            // 1. The run ends on the handler's OWN answer: an attempt made before its
            // interval had run out would have found the world unchanged, so a row that gets
            // here at all is a row whose attempts were spread over those intervals.
            assert_eq!(
                status,
                Some("SUCCEEDED"),
                "case {case:?}: expected the run to end on the handler's answer, got {described}"
            );
            let output: Value = described
                .get("output")
                .and_then(Value::as_str)
                .map(|text| serde_json::from_str(text).expect("the output is JSON"))
                .unwrap_or_else(|| panic!("case {case:?}: expected an output in {described}"));
            assert_eq!(
                (
                    output.get("ready").and_then(Value::as_bool),
                    output.get("label").and_then(Value::as_str),
                ),
                (Some(true), Some(row.label)),
                "case {case:?}: expected the answer of the attempt that found the world moved \
                 on, got {output}"
            );
            // 2. And it took more than one attempt to get there: the first attempt ran
            // before the world moved on, so the state really retried.
            assert!(
                (2..=row.max_attempts as usize + 1).contains(&attempts),
                "case {case:?}: expected between two attempts and the {} the retrier allows, \
                 got {attempts}",
                row.max_attempts + 1
            );
        } else {
            // 3. A world that never moves on spends the retrier's whole budget and the
            // state's `Catch` then takes the failure over — carrying the catcher's own
            // `Fail` state, not the handler's error.
            assert_eq!(
                (status, described.get("error").and_then(Value::as_str)),
                (Some("FAILED"), Some(GAVE_UP_ERROR)),
                "case {case:?}: expected the catcher's own Fail state, got {described}"
            );
            assert_eq!(
                described.get("cause").and_then(Value::as_str),
                Some(GAVE_UP_CAUSE),
                "case {case:?}: expected the catcher's own cause, got {described}"
            );
            // 4. Exactly the attempts the retrier was given: the first, and one per
            // `MaxAttempts`.
            assert_eq!(
                attempts,
                row.max_attempts as usize + 1,
                "case {case:?}: expected the first attempt and the {} the retrier allows, got \
                 {attempts}",
                row.max_attempts
            );
        }
    }
}

/// The error the handler raised is what the failed ATTEMPTS report, whatever the state's own
/// error handling then does with them: a client reading the history sees the function's own
/// error document rather than a sentence this emulator wrote.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_failed_attempt_reports_the_handlers_own_error() {
    let case = "the attempts of a world that never moves on";
    let chain = Chain::new();
    let function_arn = chain
        .given_function_of("ready-when-never", READY_WHEN_SOURCE, Some(FUNCTION_TIMEOUT))
        .await;
    let described = chain
        .ran(
            case,
            "retry-interval-errors",
            &retried(&function_arn, 1, 1.0, 1),
            &json!({ "ready_at": ready_at(3_600), "label": "never-ready" }),
        )
        .await;
    let execution_arn = described
        .get("executionArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the description names its execution, got {described}"))
        .to_string();
    let history = chain
        .sfn(
            case,
            "GetExecutionHistory",
            &json!({ "executionArn": execution_arn, "maxResults": 1000 }),
        )
        .await;
    let failures: Vec<&Value> = history
        .get("events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter(|event| {
                    event.get("type").and_then(Value::as_str) == Some("LambdaFunctionFailed")
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        failures.len(),
        2,
        "case {case:?}: expected the first attempt and the one the retrier allows to have \
         failed, got {history}"
    );
    for failed in failures {
        let error = failed
            .get("lambdaFunctionFailedEventDetails")
            .and_then(|details| details.get("error"))
            .and_then(Value::as_str);
        assert_eq!(
            error,
            Some(NOT_READY),
            "case {case:?}: expected the class the handler raised, got {failed}"
        );
    }
}
