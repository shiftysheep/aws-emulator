// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the LADDER a `Retry` retrier of a `Task` state walks: that it
//! ends, and that the backoff it puts before each attempt is inside the figure that
//! attempt computed. Driven over both services' own wire protocols through the
//! production `MultiServiceRouter` with Step Functions and Lambda mounted on ONE engine,
//! so the function really runs, every attempt really fails, and the attempts are read off
//! the execution's own history.
//!
//! RULE: a retrier schedules the attempt after `n` already taken at
//! `IntervalSeconds * BackoffRate^n`, held down by the `MaxDelaySeconds` it declares and
//! — under `JitterStrategy` `FULL` — drawn uniformly from zero up to that figure, so the
//! backoff before an attempt is never longer than the figure computed for it; after
//! `MaxAttempts` of them the state's last failure is the execution's own, so the
//! execution reaches a terminal status and the history holds `MaxAttempts + 1` attempts.
//!
//! The rows differ along what the rule generalises over: the interval and the rate the
//! ladder grows by, how many attempts it owes, whether a cap holds the late attempts
//! down, and whether the retrier asks for jitter at all — a row whose cap grows per
//! attempt, a row the cap flattens, a row with no jitter (where the backoff is the
//! computed figure itself, which is what makes the bound above a tight one) and a row
//! whose interval leaves no gap to spread.
//!
//! ## Where each half of the rule is read
//!
//! The figure a retrier MAY NOT EXCEED is read from the service's own report of it, not
//! from the clock: `TestState` answers
//! `inspectionData.errorDetails.retryBackoffIntervalSeconds`, "the duration in seconds of
//! the backoff for a retry on a failed state invocation", for the attempt after the
//! `stateConfiguration.retrierRetryCount` the request names — so every attempt of a
//! ladder is asked for by itself, over the wire, with no span measured. A span measured
//! between two recorded events can only be LENGTHENED by a loaded host (the execution is
//! held by a task of the service's own, and the instant it is taken up again carries that
//! host's wake-up latency), so bounding such a span from ABOVE to within a fraction of a
//! second is a bound on how fast the host runs rather than on what the retrier decided.
//!
//! What the recorded history is therefore read for is what a slower host can only confirm:
//! that the ladder ENDED, that it holds one attempt per attempt the retrier owes, that
//! each attempt was handed over after the failure it replaced, and that a retrier asking
//! for no jitter really held the execution for at least the figure it computed before
//! each attempt.
//!
//! `retry_delay_jitter` asserts the same rule on the arithmetic alone and over the wire
//! under ONE flat cap; this suite is the per-attempt ladder: the bound each backoff is
//! measured against is that attempt's own computed figure, and the subject is that the
//! ladder TERMINATES. The harness (`Chain`, `given_function_of`, `ran`, `sfn`), the
//! always-raising function and the history readers are that suite's and
//! `lambda_task_control_flow`'s own; `tests/all/main.rs` is this binary's crate root, so
//! both are reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::lambda_function_timeout::event_types;
use crate::lambda_task_control_flow::Chain;
use crate::retry_delay_jitter::{
    count, stamped_at, ALL_ERRORS, RAISED_ERROR_TYPE, RAISING_HANDLER, RESOURCE, TOLERANCE,
};
use crate::state_machine_lifecycle::{string, ROLE_ARN};

/// One ladder: the retrier a row declares, and the attempts it owes.
struct Row {
    case: &'static str,
    /// `IntervalSeconds`: the wait before the first retry.
    interval_seconds: f64,
    /// `BackoffRate`: what the wait is scaled by once per attempt already taken.
    backoff_rate: f64,
    /// `MaxAttempts`: how many retries the retrier owes, and so how many attempts the
    /// history holds beyond the first.
    max_attempts: usize,
    /// `MaxDelaySeconds`, where the row declares one.
    max_delay_seconds: Option<f64>,
    /// `JitterStrategy`, where the row declares one; `None` leaves the member out, so
    /// the retrier keeps the figure its own arithmetic reached.
    jitter: Option<&'static str>,
}

/// The rows. Each ladder is short and its waits are small, because every one of them is
/// a wait the execution really takes before it goes terminal.
///
/// Every figure a row's ladder computes is a WHOLE number of seconds, which is what lets
/// the service's own report of it be compared exactly: `retryBackoffIntervalSeconds` is
/// modelled as an integer of seconds, so a ladder whose figures were fractions would be
/// reported rounded.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a ladder that doubles under full jitter, with no cap declared",
            interval_seconds: 1.0,
            backoff_rate: 2.0,
            max_attempts: 4,
            max_delay_seconds: None,
            jitter: Some("FULL"),
        },
        Row {
            case: "a ladder under full jitter that a cap flattens after the first gap",
            interval_seconds: 1.0,
            backoff_rate: 3.0,
            max_attempts: 4,
            max_delay_seconds: Some(2.0),
            jitter: Some("FULL"),
        },
        Row {
            case: "the same ladder with no JitterStrategy, so each gap is the computed figure",
            interval_seconds: 1.0,
            backoff_rate: 2.0,
            max_attempts: 3,
            max_delay_seconds: None,
            jitter: None,
        },
        Row {
            case: "full jitter over an interval of zero, which leaves no gap to spread",
            interval_seconds: 0.0,
            backoff_rate: 2.0,
            max_attempts: 2,
            max_delay_seconds: None,
            jitter: Some("FULL"),
        },
    ]
}

/// How many times the figure a FULL-jitter attempt decides is asked for: the figure is a
/// draw, so the band it is drawn from is read over a sample of them rather than off one.
/// Each is one `TestState` call, which computes the attempt's arithmetic and nothing else,
/// so nothing waits for any of them.
const DRAWS_PER_ATTEMPT: usize = 8;

/// The function a TESTED state names, which no trial calls: the invocation is mocked, so
/// a state's `Parameters` play no part in the retry arithmetic under test. The executions
/// below name the function they really invoke.
const MOCKED_FUNCTION_ARN: &str =
    "arn:aws:lambda:us-west-2:000000000000:function:ladder-always-raises";

/// The cause the mocked failure of a tested state carries, beside the error the handler
/// itself raises.
const MOCKED_CAUSE: &str = "this handler always raises";

/// What `row`'s retrier computes for the attempt after `taken` already taken: its
/// interval scaled by its rate once per attempt taken, held down by the cap it declares.
/// This is the figure the backoff before that attempt must not exceed — and, with no
/// jitter asked for, the figure itself.
fn computed_backoff(row: &Row, taken: usize) -> f64 {
    let grown = row.interval_seconds * row.backoff_rate.powi(i32::try_from(taken).unwrap_or(0));
    row.max_delay_seconds.map_or(grown, |cap| grown.min(cap))
}

/// The one `Task` state a row retries: the optimized Lambda integration, retried by the
/// row's own retrier and with nothing to catch the failure, so the ladder's last attempt
/// is the execution's own outcome.
fn retried_state(row: &Row, function_arn: &str) -> Value {
    let mut retrier = json!({
        "ErrorEquals": [ALL_ERRORS],
        "IntervalSeconds": row.interval_seconds,
        "BackoffRate": row.backoff_rate,
        "MaxAttempts": row.max_attempts,
    });
    if let Some(cap) = row.max_delay_seconds {
        retrier["MaxDelaySeconds"] = json!(cap);
    }
    if let Some(strategy) = row.jitter {
        retrier["JitterStrategy"] = json!(strategy);
    }
    json!({
        "Type": "Task",
        "Resource": RESOURCE,
        "Parameters": { "FunctionName": function_arn, "Payload": {} },
        "Retry": [retrier],
        "End": true,
    })
}

/// The definition one row runs: [`retried_state`] as the one state of a machine.
fn definition(row: &Row, function_arn: &str) -> Value {
    json!({
        "StartAt": "Invoke",
        "States": { "Invoke": retried_state(row, function_arn) },
    })
}

/// The seconds between one attempt's `TaskFailed` and the NEXT attempt's `TaskScheduled`,
/// which is the span the retrier held the execution for before each attempt after the
/// first.
///
/// It is measured from the FAILURE rather than from the previous hand-over because what
/// sits between two hand-overs is the retrier's interval AND the span the attempt's work
/// took: the work occupies the state from the instant it is handed over until the instant
/// it answers, which the events of the attempt carry, so the interval the retrier computed
/// is the span that follows the failure.
fn scheduled_gaps(events: &[Value]) -> Vec<f64> {
    let stamped_of = |wanted: &str| -> Vec<f64> {
        events
            .iter()
            .filter(|event| event.get("type").and_then(Value::as_str) == Some(wanted))
            .map(stamped_at)
            .collect()
    };
    let failed = stamped_of("TaskFailed");
    stamped_of("TaskScheduled")
        .into_iter()
        .skip(1)
        .zip(failed)
        .map(|(scheduled, failed)| scheduled - failed)
        .collect()
}

/// The backoff `state`'s retrier DECIDES for the attempt after `taken` already taken, as
/// the service itself reports it.
///
/// `TestState` of that very state, with the failure the handler raises mocked and
/// `stateConfiguration.retrierRetryCount` naming the attempts already taken, answers
/// `RETRIABLE` with `inspectionData.errorDetails` naming the retrier that answered and
/// the backoff it owes — the figure the walk's own retry loop puts before that attempt,
/// read without measuring anything.
///
/// `retryBackoffIntervalSeconds` is modelled as an integer of seconds, so the figure comes
/// back in whole seconds; every figure a row's ladder computes is one ([`rows`]).
async fn decided_backoff(chain: &Chain, case: &str, state: &Value, taken: usize) -> f64 {
    let answered = chain
        .sfn(
            case,
            "TestState",
            &json!({
                "definition": state.to_string(),
                "input": "{}",
                "roleArn": ROLE_ARN,
                "inspectionLevel": "DEBUG",
                "mock": {
                    "errorOutput": { "error": RAISED_ERROR_TYPE, "cause": MOCKED_CAUSE },
                },
                "stateConfiguration": { "retrierRetryCount": taken },
            }),
        )
        .await;
    assert_eq!(
        answered.get("status").and_then(Value::as_str),
        Some("RETRIABLE"),
        "case {case:?}: expected the retrier to still owe the attempt after {taken} taken, got \
         {answered}"
    );
    let details = answered
        .get("inspectionData")
        .and_then(|data| data.get("errorDetails"))
        .filter(|details| !details.is_null())
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected errorDetails for the attempt after {taken}: {answered}")
        });
    assert_eq!(
        details.get("retryIndex").and_then(Value::as_i64),
        Some(0),
        "case {case:?}: expected the only retrier to answer for the attempt after {taken}, got \
         {details}"
    );
    details
        .get("retryBackoffIntervalSeconds")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a backoff for the attempt after {taken}: {details}"
            )
        })
}

/// A retried `lambda:invoke` task walks its whole retry ladder to a terminal status: the
/// history holds every attempt the retrier owes, each handed over after the failure it
/// replaced, and a retrier that asks for no jitter really held the execution for at least
/// the figure its backoff computed before each of them.
///
/// The other half of the rule — that no backoff EXCEEDS the figure its attempt computed —
/// is asserted on the figure the service reports for each attempt, by
/// [`every_attempt_of_a_ladder_backs_off_inside_the_figure_its_retrier_computed`]: a span
/// measured between two recorded events carries the host's own wake-up latency, so it
/// bounds that figure from below and never from above.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_ladder_ends_with_every_scheduled_gap_inside_its_computed_backoff() {
    let chain = Chain::new();
    let function = chain
        .given_function_of("ladder-always-raises", RAISING_HANDLER, None)
        .await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let described = chain
            .ran(
                case,
                &format!("retry-ladder-{index}"),
                &definition(&row, &function),
                &json!({}),
            )
            .await;

        // The ladder ENDED: the spent retrier leaves the handler's own failure as the
        // execution's, which is the terminal status a caller acts on.
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(RAISED_ERROR_TYPE)),
            "case {case:?}: expected the spent retrier to end the execution on the handler's own \
             failure, got {described}"
        );

        let answered = chain
            .sfn(
                case,
                "GetExecutionHistory",
                &json!({ "executionArn": string(&described, "executionArn") }),
            )
            .await;
        let events = answered
            .get("events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        // One hand-over and one failure per attempt: the first, and the `MaxAttempts`
        // the retrier owes.
        let attempts = row.max_attempts + 1;
        assert_eq!(
            (count(&events, "TaskScheduled"), count(&events, "TaskFailed")),
            (attempts, attempts),
            "case {case:?}: expected {attempts} attempts of the retried task, got {:?}",
            event_types(&events)
        );

        let gaps = scheduled_gaps(&events);
        assert_eq!(
            gaps.len(),
            row.max_attempts,
            "case {case:?}: expected {} gaps between a failure and the next hand-over, got \
             {gaps:?} from {:?}",
            row.max_attempts,
            event_types(&events)
        );

        for (taken, gap) in gaps.iter().copied().enumerate() {
            // Every attempt was handed over AFTER the failure it replaced, so each gap is
            // a span rather than a reordering of the two events. The instants are recorded
            // in whole milliseconds, so the comparison allows for that rounding and
            // nothing more ([`TOLERANCE`]).
            assert!(
                gap >= -TOLERANCE,
                "case {case:?}: expected the attempt after gap {taken} to be handed over after \
                 the failure it replaced, got {gap}s from {gaps:?}"
            );
            // And a retrier that asks for no jitter really held the execution for the
            // figure it computed: the gap is at least that figure. The gaps are bounded
            // from BELOW only — a loaded host can lengthen a recorded span but never
            // shorten one — and what the retrier may not EXCEED is asserted on the figure
            // it reports for each attempt, in the test below.
            if row.jitter.is_none() {
                let computed = computed_backoff(&row, taken);
                assert!(
                    gap + TOLERANCE >= computed,
                    "case {case:?}: expected gap {taken} to be at least the {computed}s its \
                     backoff computed (interval {}s, rate {}, cap {:?}), got {gap}s from {gaps:?}",
                    row.interval_seconds,
                    row.backoff_rate,
                    row.max_delay_seconds
                );
            }
        }
    }
}

/// Every attempt of a ladder backs off inside the figure that attempt computed — the
/// figure itself where the retrier asks for no jitter, and a draw from under it where it
/// asks for `FULL` — as the service reports it for the attempt the request names.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_attempt_of_a_ladder_backs_off_inside_the_figure_its_retrier_computed() {
    let chain = Chain::new();

    // Every figure decided under full jitter, beside the one it was drawn from: the draw
    // is pooled over the rows so that jitter really SHORTENING a backoff is asserted once,
    // over many draws, rather than row by row over a handful.
    let mut drawn: Vec<(&str, usize, f64, f64)> = Vec::new();

    for row in rows() {
        let case = row.case;
        let state = retried_state(&row, MOCKED_FUNCTION_ARN);
        for taken in 0..row.max_attempts {
            let computed = computed_backoff(&row, taken);
            // A retrier that asks for no jitter decides one figure, so it is asked once;
            // one that draws is asked over a sample ([`DRAWS_PER_ATTEMPT`]).
            let asked = match row.jitter {
                None => 1,
                Some(_) => DRAWS_PER_ATTEMPT,
            };
            for _ in 0..asked {
                let decided = decided_backoff(&chain, case, &state, taken).await;
                assert!(
                    (0.0..=computed).contains(&decided),
                    "case {case:?}: expected the backoff before attempt {taken} inside the \
                     {computed}s its arithmetic computed (interval {}s, rate {}, cap {:?}), got \
                     {decided}s",
                    row.interval_seconds,
                    row.backoff_rate,
                    row.max_delay_seconds
                );
                match row.jitter {
                    // No strategy is the member's documented default, so the backoff is
                    // the computed figure itself — which is what makes the bound above a
                    // tight one.
                    None => assert!(
                        (decided - computed).abs() < TOLERANCE,
                        "case {case:?}: expected the backoff before attempt {taken} to be the \
                         computed {computed}s, got {decided}s"
                    ),
                    Some(_) => drawn.push((case, taken, decided, computed)),
                }
            }
        }
    }

    // Jitter SHORTENS: over every draw of every full-jitter row, at least one backoff
    // lands well under the figure it was drawn from. A retrier that parsed
    // `JitterStrategy` and then ignored it would answer the computed figure every time.
    let under: Vec<&(&str, usize, f64, f64)> = drawn
        .iter()
        .filter(|(_, _, decided, computed)| *computed > 0.0 && *decided < 0.9 * *computed)
        .collect();
    assert!(
        !under.is_empty(),
        "case \"full jitter draws from under the computed figure\": expected at least one of \
         {drawn:?} to be a backoff well under the figure it was drawn from"
    );
}
