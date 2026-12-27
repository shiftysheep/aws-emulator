// SPDX-License-Identifier: CC0-1.0

//! The DATETIME PATTERN readings of Athena's own SQL library, over the real wire.
//!
//! THE RULE UNDER TEST: Athena's SQL library renders an instant by, and reads a text under, a
//! pattern written in the DATETIME PATTERN notation of the JVM's datetime formatter —
//! `format_datetime(timestamp, format)` and `parse_datetime(string, format)`, where a run of
//! one letter names one field of the datetime, the run's length says how wide that field is
//! written and text between single quotes is literal. That notation is a different one from
//! the per-cent directives `date_format`/`date_parse` take, so a statement that writes either
//! call is planned and run rather than refused as naming a function that does not exist, and
//! `format_datetime` leaves a column of character data while `parse_datetime` leaves one of
//! the zoned instant's type.
//!
//! The rows differ along what the rule generalises over: the FIELD each letter names (the
//! year, month, day, day of the year, hour on both clocks, minute, second and the fraction of
//! one), the LENGTH of its run (a two-digit year, the number, the short name and the full name
//! of a month), the literal text a pattern quotes, and a pattern the notation gives no field
//! for at all — which is refused rather than read as some other field.
//!
//! Nothing here waits on the wall clock: each statement is polled for the terminal state its
//! execution reaches.

use serde_json::json;
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, router, settled, start};

/// Where the statements below write their results.
const OUTPUT_LOCATION: &str = "s3://athena-results/joda-datetime-patterns/";

/// The instant every rendering row renders, as a typed `timestamp` literal: a day in each
/// field's low digits, a time of day in the morning, and a fraction of a second.
const MORNING: &str = "timestamp '2024-01-02 03:04:05.123'";

/// A second instant, in the afternoon and at the end of a year, so the clock letters and the
/// day of the year are asserted on more than one value.
const EVENING: &str = "timestamp '2024-12-31 18:07:08.000'";

/// `text` as a SQL string literal: a single quote inside one is written twice, which is how
/// a pattern that quotes literal text reaches the statement.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Start `sql` and answer the `QueryExecutionId` it minted.
async fn submit(router: &MultiServiceRouter, sql: &str) -> String {
    start(
        router,
        &json!({
            "QueryString": sql,
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await
}

/// The first value of the one data row the statement `id` answered.
async fn one_value(router: &MultiServiceRouter, case: &str, id: &str) -> Option<String> {
    let (status, body) = call(router, "GetQueryResults", &json!({ "QueryExecutionId": id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueryResults must answer 200, got {status} with {body:?}"
    );
    body["ResultSet"]["Rows"]
        .as_array()
        .and_then(|rows| rows.get(1))
        .and_then(|row| row["Data"].as_array()?.first().cloned())
        .and_then(|datum| datum["VarCharValue"].as_str().map(str::to_string))
}

/// The type the one column of the statement `id` reports.
async fn one_column_type(router: &MultiServiceRouter, case: &str, id: &str) -> Option<String> {
    let (status, body) = call(router, "GetQueryResults", &json!({ "QueryExecutionId": id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueryResults must answer 200, got {status} with {body:?}"
    );
    body["ResultSet"]["ResultSetMetadata"]["ColumnInfo"]
        .as_array()
        .and_then(|columns| columns.first().cloned())
        .and_then(|column| column["Type"].as_str().map(str::to_string))
}

/// RULE: `format_datetime` renders the field each letter of its pattern names, to the width
/// that letter's run asks for, and writes quoted text literally.
#[tokio::test]
async fn format_datetime_renders_the_field_each_pattern_letter_names() {
    let router = router();

    // (case, the instant, the pattern, the text it renders). The patterns span the letters
    // the notation gives a field to and the lengths of their runs.
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "the pattern the whole family is written in",
            MORNING,
            "yyyy-MM-dd HH:mm:ss.SSS",
            "2024-01-02 03:04:05.123",
        ),
        ("the calendar day alone", MORNING, "yyyy-MM-dd", "2024-01-02"),
        ("a two-digit year", MORNING, "yy", "24"),
        ("the month as its short name", MORNING, "MMM", "Jan"),
        ("the month as its full name", MORNING, "MMMM", "January"),
        ("the day of the year", MORNING, "DDD", "002"),
        (
            "the time of day on the 24-hour clock",
            MORNING,
            "HH:mm:ss",
            "03:04:05",
        ),
        (
            "the time of day on the 12-hour clock",
            MORNING,
            "hh:mm a",
            "03:04 AM",
        ),
        (
            "quoted text between the fields",
            MORNING,
            "yyyy-MM-dd'T'HH:mm:ss",
            "2024-01-02T03:04:05",
        ),
        (
            "the fraction of a second to the microsecond",
            MORNING,
            "SSSSSS",
            "123000",
        ),
        (
            "an instant in the afternoon, on the 12-hour clock",
            EVENING,
            "hh:mm a",
            "06:07 PM",
        ),
        (
            "the last day of a leap year, by its day of the year",
            EVENING,
            "DDD",
            "366",
        ),
        (
            "the weekday name of that day",
            EVENING,
            "EEEE",
            "Tuesday",
        ),
    ];

    // Every statement is started first, so no case waits on another's completion.
    let mut started = Vec::with_capacity(rows.len());
    for (case, instant, pattern, expected) in &rows {
        let sql = format!(
            "SELECT format_datetime({instant}, {}) AS rendered",
            quoted(pattern)
        );
        started.push((case, pattern, expected, submit(&router, &sql).await));
    }

    for (case, pattern, expected, id) in started {
        let execution = settled(&router, &id).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {case:?}: the pattern {pattern:?} must be rendered, got {execution}"
        );
        let answered = one_value(&router, case, &id).await;
        assert_eq!(
            answered.as_deref(),
            Some(*expected),
            "case {case:?}: expected {expected:?} from {pattern:?}, got {answered:?}"
        );
        let reported = one_column_type(&router, case, &id).await;
        assert_eq!(
            reported.as_deref(),
            Some("varchar"),
            "case {case:?}: a rendered instant is character data, got {reported:?}"
        );
    }
}

/// RULE: `parse_datetime` reads a text under the same notation, so a text `format_datetime`
/// wrote under a pattern is read back by it — and the column it leaves is the zoned instant's.
#[tokio::test]
async fn parse_datetime_reads_a_text_under_the_pattern_it_was_written_in() {
    let router = router();

    // (case, the text, the pattern, the instant it names)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "the pattern the whole family is written in",
            "2024-01-02 03:04:05.123",
            "yyyy-MM-dd HH:mm:ss.SSS",
            "2024-01-02 03:04:05.123",
        ),
        (
            "a date alone, which names the start of its day",
            "2024-01-02",
            "yyyy-MM-dd",
            "2024-01-02 00:00:00.000",
        ),
        (
            "a month written as its short name",
            "02 Jan 2024",
            "dd MMM yyyy",
            "2024-01-02 00:00:00.000",
        ),
        (
            "a time of day on the 12-hour clock",
            "2024-01-02 06:07 PM",
            "yyyy-MM-dd hh:mm a",
            "2024-01-02 18:07:00.000",
        ),
        (
            "quoted text between the fields",
            "2024-01-02T03:04:05",
            "yyyy-MM-dd'T'HH:mm:ss",
            "2024-01-02 03:04:05.000",
        ),
    ];

    let mut started = Vec::with_capacity(rows.len());
    for (case, text, pattern, expected) in &rows {
        let sql = format!(
            "SELECT parse_datetime({}, {}) AS read_back",
            quoted(text),
            quoted(pattern)
        );
        started.push((case, pattern, expected, submit(&router, &sql).await));
    }

    for (case, pattern, expected, id) in started {
        let execution = settled(&router, &id).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {case:?}: the pattern {pattern:?} must be read, got {execution}"
        );
        let answered = one_value(&router, case, &id).await;
        assert_eq!(
            answered.as_deref(),
            Some(*expected),
            "case {case:?}: expected {expected:?} under {pattern:?}, got {answered:?}"
        );
        let reported = one_column_type(&router, case, &id).await;
        assert_eq!(
            reported.as_deref(),
            Some("timestamp with time zone"),
            "case {case:?}: the instant a pattern reads is a zoned timestamp, got {reported:?}"
        );
    }
}

/// RULE: a pattern this notation gives no field for, and a text that does not read as its
/// pattern, are refused rather than answered as some other datetime.
#[tokio::test]
async fn a_pattern_or_a_text_the_notation_does_not_read_is_refused() {
    let router = router();

    // (case, the statement). The rows span a letter the notation names no field for, an
    // empty pattern, and a text whose fields the pattern does not account for.
    let rows: Vec<(&str, String)> = vec![
        (
            "an era, which the notation gives no field",
            format!("SELECT format_datetime({MORNING}, 'G yyyy') AS rendered"),
        ),
        (
            "a week of the year, likewise",
            format!("SELECT format_datetime({MORNING}, 'yyyy-ww') AS rendered"),
        ),
        (
            "a pattern with nothing in it at all",
            format!("SELECT format_datetime({MORNING}, '') AS rendered"),
        ),
        (
            "a text that does not read as its pattern",
            "SELECT parse_datetime('not a date', 'yyyy-MM-dd') AS read_back".to_string(),
        ),
        (
            "a day on no calendar",
            "SELECT parse_datetime('2023-02-29', 'yyyy-MM-dd') AS read_back".to_string(),
        ),
    ];

    let mut started = Vec::with_capacity(rows.len());
    for (case, sql) in &rows {
        started.push((case, submit(&router, sql).await));
    }

    for (case, id) in started {
        let execution = settled(&router, &id).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {case:?}: the statement must fail, got {execution}"
        );
    }
}
