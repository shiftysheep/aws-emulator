// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for STOPPING a telemetry query: the terminal status a stopped run settles
//! in, and what its results are from then on.
//!
//! The rules pinned here, over a SET of runs rather than one recorded query:
//!
//! * a submitted query is asynchronous — "use GetTelemetryQueryResults to poll for results and
//!   check query status" — so the record is `Running` while its run is in flight and the run
//!   writes its own terminal status afterwards;
//! * `StopTelemetryQuery` ends a run that is still in flight: the record reaches `Cancelled`,
//!   the terminal status of a query its caller stopped — never the failure of the run the stop
//!   cut short — and holds no result set at all, which every later read answers;
//! * a stop that meets a run already over changes nothing about what that run produced: a
//!   completed one keeps its rows, a failed one keeps its failure;
//! * the operation is `@idempotent`, so a repeated stop answers the same success and leaves the
//!   record exactly as the first one left it;
//! * a query belongs to the caller that submitted it, so another caller's stop is a
//!   `ResourceNotFoundException` (404) that ends nothing;
//! * ending one query ends nothing else: a query submitted in the same session afterwards still
//!   settles with the value it computed.
//!
//! Every call goes through a real operation handler holding the shared engine, every wait is on
//! the CONDITION the record reports rather than on the clock, and each assertion names its case
//! and the actual value.

use std::collections::HashMap;

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::types::GetTelemetryQueryResultsInput;
use omni::state::{
    DEFAULT_DATASTORE, QUERY_STATUS_CANCELLED, QUERY_STATUS_COMPLETE, QUERY_STATUS_FAILED,
    QUERY_STATUS_RUNNING, TELEMETRY_QUERY_NOT_FOUND_MESSAGE,
};

use super::telemetry_query_execution::{expect_refusal, Omni};

/// The window every statement below bounds its scan with, over the field a telemetry record
/// carries its own instant in.
const WINDOW: &str = "WHERE `@timestamp` BETWEEN to_timestamp('2026-01-01T00:00:00Z') AND \
                      to_timestamp('2026-01-01T01:00:00Z')";

/// A statement whose run is still in flight long after any stop a test sends after it: a fold
/// over the PAIRS of two counted-out intervals crossed with each other, so the work the engine is
/// asked for is the product of the two sides while what it holds is only their sum.
///
/// Both sides read a bounded scan of the account's datastore, which is what a submitted query has
/// to name ([`omni::state::QUERY_MUST_NAME_A_DATASTORE`]).
fn a_crossed_grid(left: u32, right: u32, fold: &str) -> String {
    format!(
        "SELECT sum({fold}) AS total FROM (SELECT unnest(range(0, {left})) AS a FROM (SELECT \
         count(*) AS k FROM {DEFAULT_DATASTORE} {WINDOW})) left_side CROSS JOIN (SELECT \
         unnest(range(0, {right})) AS b FROM (SELECT count(*) AS k FROM {DEFAULT_DATASTORE} \
         {WINDOW})) right_side"
    )
}

/// A statement whose run settles on its own, folding the records the window matched.
fn a_short_run(fold: &str) -> String {
    format!("SELECT {fold} AS total FROM {DEFAULT_DATASTORE} {WINDOW}")
}

/// A row as a read carries one: a map of column to value.
fn row(columns: &[(&str, &str)]) -> HashMap<String, String> {
    columns
        .iter()
        .map(|(column, value)| ((*column).to_string(), (*value).to_string()))
        .collect()
}

/// One whole page of `query_id`'s results as the record holds them RIGHT NOW, without waiting
/// for the run behind it to settle.
async fn read_now(
    omni: &Omni,
    case: &str,
    query_id: &str,
) -> omni::ops::types::GetTelemetryQueryResultsOutput {
    omni.results(GetTelemetryQueryResultsInput {
        query_id: query_id.to_string(),
        next_token: None,
        max_results: None,
    })
    .await
    .unwrap_or_else(|error| panic!("case {case:?}: the caller's own query is readable: {error:?}"))
}

/// What share of a run a read reports as done.
fn percent_complete(read: &omni::ops::types::GetTelemetryQueryResultsOutput) -> Option<i32> {
    read.statistics
        .as_ref()
        .and_then(|statistics| statistics.percent_complete)
}

#[tokio::test]
async fn a_stop_settles_a_run_in_flight_cancelled_and_leaves_a_run_that_is_over_alone() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");

    // Rows differ along WHAT the stop meets — a run still in flight, in two sizes and two folds,
    // a run that settled with the value it computed, and a run that produced no result at all —
    // because that is what decides the terminal status the record ends up in. The grid sizes are
    // only what keeps a run in flight; the rule is about the status and the result set, so each
    // row asserts those.
    for (case, query_string, stop_while_running, expected_status, expected_rows) in [
        (
            "a run still in flight over a crossed grid",
            a_crossed_grid(60_000, 60_000, "(a * 7 + b) % 13"),
            true,
            QUERY_STATUS_CANCELLED,
            vec![],
        ),
        (
            "a run still in flight over a wider grid and another fold",
            a_crossed_grid(90_000, 70_000, "(a + b * 3) % 101"),
            true,
            QUERY_STATUS_CANCELLED,
            vec![],
        ),
        (
            "a run that settled with the value it computed",
            a_short_run("count(*) + 5"),
            false,
            QUERY_STATUS_COMPLETE,
            vec![row(&[("total", "5")])],
        ),
        (
            "a run that produced no result at all",
            a_short_run("7 / count(*)"),
            false,
            QUERY_STATUS_FAILED,
            vec![],
        ),
    ] {
        let submitted = omni
            .start_query(&session, &query_string)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query is admitted: {error:?}"));

        if stop_while_running {
            // The run is out of band of the submission, so the record the submission left
            // reports the run in flight and holds nothing yet.
            let in_flight = read_now(&omni, case, &submitted.query_id).await;
            assert_eq!(
                (in_flight.status.as_str(), in_flight.rows.as_deref()),
                (QUERY_STATUS_RUNNING, Some([].as_slice())),
                "case {case:?}: expected the run in flight and no rows, got {in_flight:?}"
            );
        } else {
            // Nothing is stopped until this run has settled on its own.
            let settled = omni.settled(&submitted.query_id).await;
            assert_eq!(
                settled, expected_status,
                "case {case:?}: expected the run to settle {expected_status:?}, got {settled:?}"
            );
        }

        omni.stop_query(&submitted.query_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query is the caller's: {error:?}"));

        let stopped = omni
            .results_of(&submitted.query_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: still readable: {error:?}"));
        assert_eq!(
            (stopped.status.as_str(), stopped.rows.as_deref()),
            (expected_status, Some(expected_rows.as_slice())),
            "case {case:?}: expected {expected_status:?} with {expected_rows:?}, got {stopped:?}"
        );
        // All of the work for a run that finished it, and none of it for one that did not.
        let expected_percent = if expected_status == QUERY_STATUS_COMPLETE {
            100
        } else {
            0
        };
        assert_eq!(
            percent_complete(&stopped),
            Some(expected_percent),
            "case {case:?}: expected {expected_percent}% of the run done, got {stopped:?}"
        );

        // `@idempotent`: a repeated stop answers the same success, and the reads between them
        // answer the same record every time.
        for round in 1..=3 {
            omni.stop_query(&submitted.query_id).await.unwrap_or_else(|error| {
                panic!("case {case:?}: stop {round} is the same success: {error:?}")
            });
            let again = read_now(&omni, case, &submitted.query_id).await;
            assert_eq!(
                (again.status.as_str(), again.rows.as_deref()),
                (expected_status, Some(expected_rows.as_slice())),
                "case {case:?}: after stop {round} expected {expected_status:?} with \
                 {expected_rows:?}, got {again:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_stop_ends_only_the_query_it_names_and_only_for_the_caller_that_submitted_it() {
    let mine = Omni::new();
    let theirs = mine.as_caller("AKIDANOTHERSTOP");
    let session = mine.start_session().await.expect("a session");

    let running = mine
        .start_query(&session, &a_crossed_grid(80_000, 80_000, "(a * 3 + b) % 17"))
        .await
        .expect("a query whose run is still in flight is admitted");

    // A query belongs to the caller that submitted it, so another caller's stop resolves to
    // nothing — and ends nothing: the run is still in flight afterwards.
    expect_refusal(
        "another caller's stop",
        theirs.stop_query(&running.query_id).await,
        404,
        "ResourceNotFoundException",
        TELEMETRY_QUERY_NOT_FOUND_MESSAGE,
    );
    let after_their_stop = read_now(&mine, "another caller's stop", &running.query_id).await;
    assert_eq!(
        after_their_stop.status, QUERY_STATUS_RUNNING,
        "a stop the service refused ends nothing, got {after_their_stop:?}"
    );

    // An id the caller submitted nothing under is the same answer, and ends nothing either.
    expect_refusal(
        "an id nobody holds",
        mine.stop_query("00000000-0000-4000-8000-000000000000").await,
        404,
        "ResourceNotFoundException",
        TELEMETRY_QUERY_NOT_FOUND_MESSAGE,
    );

    // The caller's own stop is what ends it.
    mine.stop_query(&running.query_id)
        .await
        .expect("the query is the caller's to stop");
    let cancelled = mine
        .results_of(&running.query_id)
        .await
        .expect("the stopped query is still readable");
    assert_eq!(
        (cancelled.status.as_str(), cancelled.rows.as_deref()),
        (QUERY_STATUS_CANCELLED, Some([].as_slice())),
        "expected the terminal status of a query its caller stopped, got {cancelled:?}"
    );

    // ... and the session the cancelled query ran in is still a session queries run in: one
    // submitted after the cancellation settles with the value it computed.
    let afterwards = mine
        .start_query(&session, &a_short_run("count(*) + 11"))
        .await
        .expect("a query is submitted in the session the cancelled one ran in");
    let settled = mine
        .results_of(&afterwards.query_id)
        .await
        .expect("the neighbour's results");
    assert_eq!(
        (settled.status.as_str(), settled.rows.as_deref()),
        (
            QUERY_STATUS_COMPLETE,
            Some([row(&[("total", "11")])].as_slice())
        ),
        "a cancellation leaves its neighbours alone, got {settled:?}"
    );
    // The cancelled query is unchanged by any of it.
    let still = read_now(&mine, "after a neighbour ran", &running.query_id).await;
    assert_eq!(
        (still.status.as_str(), still.rows.as_deref()),
        (QUERY_STATUS_CANCELLED, Some([].as_slice())),
        "the stopped query reads back the same thing, got {still:?}"
    );
}
