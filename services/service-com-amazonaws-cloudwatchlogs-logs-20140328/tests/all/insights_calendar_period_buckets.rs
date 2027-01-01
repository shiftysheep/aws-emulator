// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for bucketing a CloudWatch Logs Insights query's instants by a CALENDAR
//! period.
//!
//! The rule under test: a period written in a calendar unit — a week, a month, a quarter, a year
//! — buckets an instant by the calendar period it falls IN, so the bucket a row reports is that
//! period's own START (a week's Sunday, a month's first day, a quarter's first month, the first
//! of January, all in UTC), while a period written in a fixed unit stays a whole multiple of that
//! span. One reading serves every bucketing, so the `bin` a `stats` groups by and the
//! `datefloor` / `dateceil` a projection computes place an instant alike.
//!
//! The table spans what the rule generalises over rather than one query: each calendar unit and
//! a fixed one beside them, the grouping that buckets by a period and the truncations that
//! compute one per record, and a rounding in each direction.
//!
//! What each case expects is computed from the events' own instants with the calendar — the
//! Sunday of the week an instant falls in, the first of its month, of its quarter and of its
//! year — so the assertion states the rule rather than a day the test happens to run on. The
//! events are spread over the fortnight a log event may be ingested in ("events older than 14
//! days … are rejected"), each in a batch of its own, a batch's own span being bounded to a day.

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde_json::{json, Value};

use crate::harness::{completed_rows, group_with_stream, now_ms, Logs};

/// The log group and stream every case queries.
const GROUP: &str = "/insights/calendar-bins";
const STREAM: &str = "stream";

/// How many whole days before now each event stands, and the label it carries: four instants
/// spread over the fortnight, so they fall in two or three different weeks whichever day the
/// suite runs on.
const EVENTS: [(i64, &str); 4] = [(13, "a"), (9, "b"), (6, "c"), (2, "d")];

/// The milliseconds one day holds.
const MILLIS_PER_DAY: i64 = 86_400_000;

/// The log group holding the events, their instants in epoch milliseconds (ascending, as the
/// labels order them), and the query window in the epoch SECONDS `StartQuery`'s range is
/// specified in.
async fn group_with_events(logs: &Logs) -> (Vec<i64>, (i64, i64)) {
    group_with_stream(logs, GROUP, STREAM, None).await;
    let now = now_ms();
    let mut instants: Vec<i64> = Vec::new();
    for (days, label) in EVENTS {
        // Each event goes in a batch of its own: "the time span in a single batch cannot exceed
        // 24 hours", and these stand days apart.
        let at = now - days * MILLIS_PER_DAY;
        instants.push(at);
        logs.ok(
            "PutLogEvents",
            &json!({
                "logGroupName": GROUP,
                "logStreamName": STREAM,
                "logEvents": [{"timestamp": at, "message": format!("{{\"label\":\"{label}\"}}")}],
            }),
        )
        .await;
    }
    let now_secs = now / 1_000;
    (instants, (now_secs - 15 * 86_400, now_secs + 60))
}

/// The request one case starts.
fn request(window: (i64, i64), query_string: &str) -> Value {
    json!({
        "logGroupName": GROUP,
        "startTime": window.0,
        "endTime": window.1,
        "queryString": query_string,
    })
}

/// The instant `millis` stands at, as a date in UTC.
fn date_of(millis: i64) -> NaiveDate {
    DateTime::<Utc>::from_timestamp_millis(millis)
        .unwrap_or_else(|| panic!("{millis} is an instant"))
        .date_naive()
}

/// A date at midnight UTC, rendered the way a query result renders every timestamp.
fn rendered(date: NaiveDate) -> String {
    date.and_hms_opt(0, 0, 0)
        .unwrap_or_else(|| panic!("{date} has a midnight"))
        .format("%Y-%m-%d %H:%M:%S%.3f")
        .to_string()
}

/// A date's day, month, quarter and year START, each as a result renders it: the Sunday that
/// opened the week the date falls in, the first day of its month, the first day of its quarter's
/// first month and the first of January of its year.
fn period_starts(millis: i64) -> [String; 5] {
    let date = date_of(millis);
    let sunday = date - chrono::Duration::days(i64::from(date.weekday().num_days_from_sunday()));
    let month = NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
        .unwrap_or_else(|| panic!("{date} has a first of the month"));
    let quarter = NaiveDate::from_ymd_opt(date.year(), (date.month() - 1) / 3 * 3 + 1, 1)
        .unwrap_or_else(|| panic!("{date} has a first of the quarter"));
    let year = NaiveDate::from_ymd_opt(date.year(), 1, 1)
        .unwrap_or_else(|| panic!("{date} has a first of January"));
    [
        rendered(date),
        rendered(sunday),
        rendered(month),
        rendered(quarter),
        rendered(year),
    ]
}

/// The buckets `instants` fall in under the period at `index` of [`period_starts`], each with how
/// many of them it holds, in the ascending order a sorted result reports them.
fn expected_buckets(instants: &[i64], index: usize) -> Vec<(String, String)> {
    let mut counted: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for instant in instants {
        *counted
            .entry(period_starts(*instant)[index].clone())
            .or_default() += 1;
    }
    counted
        .into_iter()
        .map(|(bucket, count)| (bucket, count.to_string()))
        .collect()
}

/// RULE: a `bin` written in a calendar unit groups the records by the START of the calendar
/// period each falls in, and one written in a fixed unit by a whole multiple of its span.
#[tokio::test]
async fn a_calendar_bin_groups_by_the_period_each_instant_falls_in() {
    let logs = Logs::new();
    let (instants, window) = group_with_events(&logs).await;

    // (case, the query string, which of the period starts the buckets must be)
    let cases: [(&str, &str, usize); 5] = [
        ("a fixed unit, which stays a multiple of its span", "bin(1d)", 0),
        ("weeks, which open on a Sunday", "bin(1w)", 1),
        ("months, which open on their first day", "bin(1mo)", 2),
        (
            "quarters, which open on the first day of their first month",
            "bin(1q)",
            3,
        ),
        ("years, which open on the first of January", "bin(1y)", 4),
    ];

    for (case, bin, index) in cases {
        let query_string =
            format!("stats count(*) as n by {bin} as period | sort period asc");
        let produced = completed_rows(&logs, case, &request(window, &query_string)).await;
        let reported: Vec<(String, String)> = produced
            .iter()
            .map(|row| {
                (
                    row.get("period").cloned().unwrap_or_default(),
                    row.get("n").cloned().unwrap_or_default(),
                )
            })
            .collect();
        let wanted = expected_buckets(&instants, index);
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the period starts {wanted:?}, got {reported:?}"
        );
    }
}

/// RULE: the truncations compute the same bucket per record — `datefloor` the start of the period
/// an instant falls in, `dateceil` the start of the period after it.
#[tokio::test]
async fn a_calendar_truncation_computes_the_same_period_start() {
    let logs = Logs::new();
    let (instants, window) = group_with_events(&logs).await;

    // (case, the period, which of the period starts each record's value must be)
    let cases: [(&str, &str, usize); 3] = [
        ("a week floor, which answers that week's Sunday", "1w", 1),
        ("a month floor", "1mo", 2),
        ("a year floor", "1y", 4),
    ];

    for (case, period, index) in cases {
        let query_string = format!(
            "fields label, datefloor(@timestamp, {period}) as at | sort label asc"
        );
        let produced = completed_rows(&logs, case, &request(window, &query_string)).await;
        let reported: Vec<String> = produced
            .iter()
            .map(|row| row.get("at").cloned().unwrap_or_default())
            .collect();
        let wanted: Vec<String> = instants
            .iter()
            .map(|instant| period_starts(*instant)[index].clone())
            .collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected {wanted:?}, got {reported:?}"
        );
    }

    // A rounding UP answers the start of the period AFTER the one the instant falls in, so a
    // month ceiling stands a month past the month floor of the same instant.
    let produced = completed_rows(
        &logs,
        "a month ceiling",
        &request(
            window,
            "fields label, datefloor(@timestamp, 1mo) as floored, \
             dateceil(@timestamp, 1mo) as ceiled | sort label asc",
        ),
    )
    .await;
    for row in &produced {
        let floored = row.get("floored").cloned().unwrap_or_default();
        let ceiled = row.get("ceiled").cloned().unwrap_or_default();
        let next = NaiveDate::parse_from_str(&floored, "%Y-%m-%d %H:%M:%S%.3f")
            .map(|date| {
                let month = date.month() % 12 + 1;
                let year = date.year() + i32::from(date.month() == 12);
                rendered(
                    NaiveDate::from_ymd_opt(year, month, 1)
                        .unwrap_or_else(|| panic!("{date} has a next month")),
                )
            })
            .unwrap_or_default();
        assert_eq!(
            ceiled, next,
            "case \"a month ceiling\": expected the month after {floored:?}, got {ceiled:?}"
        );
    }
}
