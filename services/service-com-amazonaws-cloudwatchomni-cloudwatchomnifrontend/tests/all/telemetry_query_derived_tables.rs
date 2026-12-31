// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for a telemetry query that reads a relation the STATEMENT defines: a
//! sub-query in a `FROM` clause, and the arrays its projection counts out into rows.
//!
//! The rules pinned here, over a SET of statements rather than one recorded query:
//!
//! * an array the query language COUNTS OUT — the whole numbers of a half-open interval,
//!   written with its stop alone, with a start, or with a step — is one array like any other, so
//!   a projection that expands it answers one row per whole number and a fold over those rows
//!   settles `Complete` with the value it computed, however many derived tables the statement
//!   crosses to get there;
//! * a column read out of a relation the statement defines that the relation does not produce
//!   is refused at PLANNING, as a `ValidationException` (400) naming that column and the
//!   columns the relation does produce, and records nothing — while a column it does produce
//!   runs.
//!
//! Every call goes through a real operation handler holding the shared engine, and each
//! assertion names its case and the actual value.

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::state::{DEFAULT_DATASTORE, QUERY_STATUS_COMPLETE, QUERY_STATUS_FAILED};

use super::telemetry_query_execution::{expect_refusal, Omni};

/// The window every statement below bounds its scan with, over the field a telemetry record
/// carries its own instant in, between two instants named as the query language names one.
const WINDOW: &str = "WHERE `@timestamp` BETWEEN to_timestamp('2026-01-01T00:00:00Z') AND \
                      to_timestamp('2026-01-01T01:00:00Z')";

/// The status a `ValidationException` is answered with.
const VALIDATION_STATUS: u16 = 400;

/// ... and the error code of that refusal.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A statement that folds `aggregate` over the rows the derived table `picks` expands `elements`
/// into, where that derived table reads a bounded scan of the account's datastore.
fn folded_over(aggregate: &str, elements: &str) -> String {
    format!(
        "SELECT {aggregate} AS s FROM (SELECT unnest({elements}) AS slot FROM (SELECT count(*) \
         AS k FROM {DEFAULT_DATASTORE} {WINDOW})) picks"
    )
}

/// The value the one row of a fold carries for the column the statement names it under.
fn folded_value(rows: Option<&[std::collections::HashMap<String, String>]>) -> Option<String> {
    rows.and_then(<[_]>::first)
        .and_then(|row| row.get("s").cloned())
}

#[tokio::test]
async fn a_fold_over_a_counted_out_interval_completes_with_the_value_it_computed() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");

    // Rows differ along how the interval is written and what it counts out: its stop alone,
    // a start of its own, a step, a step counting downwards, the one-element and the empty
    // interval, and an interval of a thousand elements. The rule is the fold of the whole
    // numbers it holds, whatever those differ by — and an interval holding none folds to no
    // value, which a row reports by carrying no entry for the column.
    for (case, elements, expected) in [
        ("the first six whole numbers", "range(0, 6)", Some("15")),
        ("an interval of one element", "range(0, 1)", Some("0")),
        ("an interval starting elsewhere", "range(3, 7)", Some("18")),
        ("an interval counted out by a step", "range(0, 10, 3)", Some("18")),
        ("an interval counted downwards", "range(10, 0, -2)", Some("30")),
        ("an interval written with its stop alone", "range(5)", Some("10")),
        ("an interval holding nothing", "range(7, 7)", None),
        (
            "an interval holding a thousand elements",
            "range(0, 1000)",
            Some("499500"),
        ),
    ] {
        let query_string = folded_over("sum(picks.slot)", elements);
        let submitted = omni
            .start_query(&session, &query_string)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query is admitted: {error:?}"));
        let read = omni
            .results_of(&submitted.query_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the results are readable: {error:?}"));
        assert_eq!(
            read.status, QUERY_STATUS_COMPLETE,
            "case {case:?}: expected a completed run, got {read:?}"
        );
        let answered = folded_value(read.rows.as_deref());
        let expected = expected.map(str::to_string);
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            read.rows
        );
    }
}

#[tokio::test]
async fn an_expansion_of_a_counted_out_interval_answers_one_row_per_whole_number() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");

    // The same intervals, read as the ROWS they expand into rather than folded: the count of
    // rows is the count of whole numbers the interval holds, and a count of those rows is the
    // same number read another way.
    for (case, elements, expected) in [
        ("the first six whole numbers", "range(0, 6)", 6),
        ("an interval counted out by a step", "range(0, 10, 3)", 4),
        ("an interval counted downwards", "range(10, 0, -2)", 5),
        ("an interval holding nothing", "range(7, 7)", 0),
    ] {
        let query_string = format!(
            "SELECT picks.slot AS s FROM (SELECT unnest({elements}) AS slot FROM (SELECT \
             count(*) AS k FROM {DEFAULT_DATASTORE} {WINDOW})) picks ORDER BY s"
        );
        let submitted = omni
            .start_query(&session, &query_string)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query is admitted: {error:?}"));
        let read = omni
            .results_of(&submitted.query_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the results are readable: {error:?}"));
        assert_eq!(
            read.status, QUERY_STATUS_COMPLETE,
            "case {case:?}: expected a completed run, got {read:?}"
        );
        let rows = read.rows.clone().unwrap_or_default();
        assert_eq!(
            rows.len(),
            expected,
            "case {case:?}: expected {expected} rows, got {rows:?}"
        );
    }
}

#[tokio::test]
async fn a_fold_over_two_crossed_derived_tables_completes_with_the_value_it_computed() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");

    // Rows differ along the SIZE of the grid the two derived tables cross into, so the rule is
    // the fold over every pair whatever the sides hold: each expected total is the sum of
    // `(a * 7 + b) % 13` over every pair of the two intervals.
    for (case, side, expected) in [
        ("a grid of four pairs", 2, "16"),
        ("a grid of a hundred pairs", 10, "597"),
        ("a grid of ten thousand pairs", 100, "60000"),
    ] {
        let query_string = format!(
            "SELECT sum((a * 7 + b) % 13) AS s FROM (SELECT unnest(range(0, {side})) AS a FROM \
             (SELECT count(*) AS k FROM {DEFAULT_DATASTORE} {WINDOW})) left_side CROSS JOIN \
             (SELECT unnest(range(0, {side})) AS b FROM (SELECT count(*) AS k FROM \
             {DEFAULT_DATASTORE} {WINDOW})) right_side"
        );
        let submitted = omni
            .start_query(&session, &query_string)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query is admitted: {error:?}"));
        let read = omni
            .results_of(&submitted.query_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the results are readable: {error:?}"));
        assert_eq!(
            read.status, QUERY_STATUS_COMPLETE,
            "case {case:?}: expected a completed run, got {read:?}"
        );
        let answered = folded_value(read.rows.as_deref());
        let expected = Some(expected.to_string());
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            read.rows
        );
    }
}

#[tokio::test]
async fn an_interval_the_run_does_not_materialise_fails_rather_than_being_counted_out_short() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");

    // Rows differ along WHY the interval counts out no array this run can answer over: a step
    // of zero never reaches the stop, and an interval holding more elements than one run
    // materialises is not counted out at all. Each is a run that produced no result, never a
    // run answering a fold of part of the interval.
    for (case, elements) in [
        ("a step of zero", "range(0, 6, 0)"),
        ("more elements than one run materialises", "range(0, 100001)"),
    ] {
        let submitted = omni
            .start_query(&session, &folded_over("sum(picks.slot)", elements))
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query is admitted: {error:?}"));
        let read = omni
            .results_of(&submitted.query_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the results are readable: {error:?}"));
        assert_eq!(
            read.status, QUERY_STATUS_FAILED,
            "case {case:?}: expected a run that produced no result, got {read:?}"
        );
        assert_eq!(
            read.rows.as_deref(),
            Some([].as_slice()),
            "case {case:?}: expected no rows, got {:?}",
            read.rows
        );
    }
}

#[tokio::test]
async fn a_column_a_derived_relation_does_not_produce_is_refused_at_planning() {
    let omni = Omni::new();
    let session = omni.start_session().await.expect("a session");

    // Rows differ along WHERE the relation is defined and how many columns it produces: a
    // sub-query of one column, one of several, and a common table expression. The refusal names
    // the column the query string wrote and the columns that relation does produce, qualified
    // the same way and in the order it projects them.
    for (case, query_string, expected) in [
        (
            "a sub-query producing one column",
            folded_over("sum(picks.lane)", "range(0, 6)"),
            "Schema error: No field named picks.lane. Valid fields are picks.slot.",
        ),
        (
            "a sub-query producing several",
            format!(
                "SELECT counted.absent AS s FROM (SELECT count(*) AS n, min(`@message`) AS first \
                 FROM {DEFAULT_DATASTORE} {WINDOW}) counted"
            ),
            "Schema error: No field named counted.absent. Valid fields are counted.n, \
             counted.first.",
        ),
        (
            "a common table expression",
            format!(
                "WITH counted AS (SELECT count(*) AS n FROM {DEFAULT_DATASTORE} {WINDOW}) SELECT \
                 counted.other AS s FROM counted"
            ),
            "Schema error: No field named counted.other. Valid fields are counted.n.",
        ),
    ] {
        let refused = omni.start_query(&session, &query_string).await;
        expect_refusal(
            case,
            refused,
            VALIDATION_STATUS,
            VALIDATION_EXCEPTION,
            expected,
        );
    }

    // ... and the column each of those relations DOES produce runs, so the refusal is about the
    // reference rather than about the shape of the statement.
    for (case, query_string, expected) in [
        (
            "the column the sub-query produces",
            folded_over("sum(picks.slot)", "range(0, 6)"),
            "15",
        ),
        (
            "the column the common table expression produces",
            format!(
                "WITH counted AS (SELECT count(*) AS n FROM {DEFAULT_DATASTORE} {WINDOW}) SELECT \
                 counted.n AS s FROM counted"
            ),
            "0",
        ),
    ] {
        let submitted = omni
            .start_query(&session, &query_string)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the query is admitted: {error:?}"));
        let read = omni
            .results_of(&submitted.query_id)
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the results are readable: {error:?}"));
        let answered = folded_value(read.rows.as_deref());
        assert_eq!(
            (read.status.as_str(), answered.as_deref()),
            (QUERY_STATUS_COMPLETE, Some(expected)),
            "case {case:?}: expected the run to complete with {expected:?}, got {read:?}"
        );
    }
}
