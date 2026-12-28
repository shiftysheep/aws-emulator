// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for two rules a CloudWatch Logs Insights run reads its operands by, judged
//! through `StartQuery` and the rows `GetQueryResults` reports.
//!
//! The rules under test:
//!
//! * a datetime CONVERSION reads only a value of the type it is defined over — `fromMillis`
//!   converts an epoch-millisecond NUMBER — so a member the event's document wrote as a STRING
//!   carries text whatever digits it spells, the conversion yields no value for that record, and
//!   every function composed over the absent timestamp yields none either: the row comes back
//!   carrying the fields that were computed and no column for the ones that were not;
//! * a `*` of a `parse` glob that the pattern writes literal text after stands in for ONE RUN of
//!   the subject's text, while a `*` the pattern writes NOTHING after stands in for the REST OF
//!   THE LINE, white space and all — and a line the pattern does not match carries none of the
//!   fields the pattern extracts.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` — so a value a handler does not compute from the
//! shared store cannot pass.
//!
//! The tables span what the rules generalise over rather than one query each: which TYPE a
//! document wrote a member with (a whole number, a negative one, a fraction, the same digits in
//! quotes, text that is no number at all, a truth value), and where a `*` stands in a glob
//! pattern (at its start, between literal parts, and at its end, over lines the pattern matches
//! and lines it does not).

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far outside the events it holds a seeded window reaches, in the epoch SECONDS a query's
/// range is stated in.
const WINDOW_SLACK_SECONDS: i64 = 60;

/// Stand up `group` with one stream holding `messages`, one event per message a second apart, and
/// answer the window a query of it is started with, in the epoch SECONDS `StartQuery` documents
/// for its range.
async fn seeded(logs: &Logs, group: &str, messages: &[String]) -> (i64, i64) {
    const STREAM: &str = "events";
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": STREAM}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    let stamped: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (base + 1_000 * (index as i64 + 1), message.as_str()))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": STREAM,
            "logEvents": batch(&stamped),
        }),
    )
    .await;
    (
        base / 1_000 - WINDOW_SLACK_SECONDS,
        now_ms() / 1_000 + WINDOW_SLACK_SECONDS,
    )
}

/// Start `query_string` over `group` in `window`, poll it to `Complete` and answer its rows, each
/// as the field/value pairs it carries.
async fn queried(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> Vec<BTreeMap<String, String>> {
    let answer = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let reported: Value = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = reported["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" {
            return rows_of(case, &reported);
        }
        assert!(
            status == "Running" || status == "Scheduled",
            "case {case:?}: a query must complete, got the status {status:?} in {reported}"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the query stayed {status:?} past the deadline, last seen {reported}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The rows one `GetQueryResults` answer carries, each as its field/value pairs.
fn rows_of(case: &str, reported: &Value) -> Vec<BTreeMap<String, String>> {
    reported["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a complete query answers results, got {reported}"))
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of cells, got {row}"))
                .iter()
                .filter_map(|cell| {
                    Some((
                        cell["field"].as_str()?.to_string(),
                        cell["value"].as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .collect()
}

/// The whole number a row's column carries, for the assertions below.
fn whole(case: &str, row: &BTreeMap<String, String>, column: &str) -> i64 {
    let value = row
        .get(column)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {column} column, got {row:?}"));
    value
        .parse::<i64>()
        .unwrap_or_else(|_| panic!("case {case:?}: {column} carries a whole number, got {value:?}"))
}

/// One millisecond period, as a `datefloor` of a day and a `dateceil` of an hour read it.
const DAY_MS: i64 = 86_400_000;

/// One hour in milliseconds.
const HOUR_MS: i64 = 3_600_000;

/// RULE: a datetime conversion reads only a value of the TYPE it is defined over — `fromMillis`
/// converts an epoch-millisecond number — so a member a document wrote as a string carries text
/// whatever it spells, and the conversion, with every function composed over it, yields no value
/// for that record.
///
/// The rows span the types a document writes a member with where a number is read: a whole
/// number, a negative one, one carrying a fraction of a millisecond, the same digits written in
/// quotes, a negative and a fractional number in quotes, text that is no number at all, and a
/// truth value.
#[tokio::test]
async fn a_number_conversion_reads_no_member_a_document_wrote_as_a_string() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-operand-types/from-millis";

    // (the key sorting the row, what the document writes under `t`, the number it names — `None`
    // for a value that is no number of the language's own type)
    let cases: [(&str, Value, Option<f64>); 11] = [
        ("t01-zero", json!(0), Some(0.0)),
        ("t02-one-millisecond-before-the-epoch", json!(-1), Some(-1.0)),
        ("t03-a-day-and-a-millisecond-before-it", json!(-86_400_001i64), Some(-86_400_001.0)),
        ("t04-a-whole-epoch", json!(1_699_999_999_999i64), Some(1_699_999_999_999.0)),
        (
            "t05-a-fraction-past-the-millisecond",
            json!(1_700_000_000_123.7),
            Some(1_700_000_000_123.7),
        ),
        ("t06-the-same-digits-in-quotes", json!("1699999999999"), None),
        ("t07-negative-digits-in-quotes", json!("-86400001"), None),
        ("t08-a-fraction-in-quotes", json!("1.5"), None),
        ("t09-a-zero-in-quotes", json!("0"), None),
        ("t10-text-that-is-no-number", json!("soon"), None),
        ("t11-a-truth-value", json!(true), None),
    ];
    let messages: Vec<String> = cases
        .iter()
        .map(|(key, written, _)| json!({ "k": key, "t": written }).to_string())
        .collect();
    let window = seeded(&logs, GROUP, &messages).await;

    let case = "a conversion read off a member of every type";
    let reported = queried(
        &logs,
        case,
        GROUP,
        window,
        "fields k, fromMillis(t) as ts, toMillis(fromMillis(t)) as back, \
         toMillis(datefloor(fromMillis(t), 1d)) as day_floor, \
         toMillis(dateceil(fromMillis(t), 1h)) as hour_ceil | sort k asc",
    )
    .await;
    assert_eq!(
        reported.len(),
        cases.len(),
        "case {case:?}: expected one row per event, got {reported:?}"
    );

    // The columns the conversion and the functions composed over it define.
    const CONVERTED: [&str; 4] = ["ts", "back", "day_floor", "hour_ceil"];
    for (row, (key, written, number)) in reported.iter().zip(cases.iter()) {
        assert_eq!(
            row.get("k").map(String::as_str),
            Some(*key),
            "case {case:?}: the rows follow the keys, got {row:?}"
        );
        let Some(number) = number else {
            // A member of the wrong type converts to nothing, so the row carries the key alone:
            // no column for the conversion and none for anything computed over it.
            for column in CONVERTED {
                assert!(
                    !row.contains_key(column),
                    "case {key:?}: {written} is no number, so the row must carry no {column}, \
                     got {row:?}"
                );
            }
            continue;
        };
        // A number names the instant its whole part counts milliseconds to.
        let instant = number.trunc() as i64;
        assert!(
            row.get("ts").is_some_and(|rendered| !rendered.is_empty()),
            "case {key:?}: {written} converts to a timestamp, got {row:?}"
        );
        assert_eq!(
            whole(key, row, "back"),
            instant,
            "case {key:?}: {written} converts back to {instant}, got {row:?}"
        );
        assert_eq!(
            whole(key, row, "day_floor"),
            instant.div_euclid(DAY_MS) * DAY_MS,
            "case {key:?}: the day of {instant} starts at {}, got {row:?}",
            instant.div_euclid(DAY_MS) * DAY_MS
        );
        assert_eq!(
            whole(key, row, "hour_ceil"),
            instant.div_euclid(HOUR_MS) * HOUR_MS + HOUR_MS,
            "case {key:?}: the hour after {instant} starts at {}, got {row:?}",
            instant.div_euclid(HOUR_MS) * HOUR_MS + HOUR_MS
        );
    }
}

/// One glob case: the case, the pattern, the fields its `as` clause names, and what each of those
/// fields carries on each line — `None` for a field the pattern extracted nothing for.
type GlobCase = (
    &'static str,
    &'static str,
    &'static [&'static str],
    [&'static [Option<&'static str>]; 4],
);

/// RULE: a `*` of a `parse` glob that the pattern writes literal text after stands in for ONE RUN
/// of the subject's text, which that literal ends, while a `*` the pattern writes NOTHING after
/// stands in for the REST OF THE LINE, white space and all; a line the pattern does not match
/// carries none of the fields the pattern extracts.
///
/// The cases span where a `*` stands in the pattern — at its start, between literal parts, and at
/// its end — how many the pattern holds, and whether the text after the last one is a single token
/// or several words, over lines the pattern matches and lines it does not.
#[tokio::test]
async fn a_glob_wildcard_with_nothing_after_it_binds_the_rest_of_the_line() {
    let logs = Logs::new();
    const GROUP: &str = "/insights-operand-types/globs";

    // The lines the group holds, in the order they are written: two the request patterns read,
    // one they do not, and one that is no request at all.
    let lines: [&str; 4] = [
        "GET /carts/9 code=200 user=dana elapsed=35ms",
        "POST /carts code=201 user=eli elapsed=120ms",
        "GET /health code=500 user=fran elapsed=7ms",
        "heartbeat ok",
    ];
    let messages: Vec<String> = lines.iter().map(ToString::to_string).collect();
    let window = seeded(&logs, GROUP, &messages).await;

    let cases: [GlobCase; 5] = [
        (
            "a bounded wildcard and a trailing one",
            "GET * code=*",
            &["path", "rest"],
            [
                &[Some("/carts/9"), Some("200 user=dana elapsed=35ms")],
                &[None, None],
                &[Some("/health"), Some("500 user=fran elapsed=7ms")],
                &[None, None],
            ],
        ),
        (
            "a pattern that is one trailing wildcard",
            "user=*",
            &["who"],
            [
                &[Some("dana elapsed=35ms")],
                &[Some("eli elapsed=120ms")],
                &[Some("fran elapsed=7ms")],
                &[None],
            ],
        ),
        (
            "the same wildcard with a literal written after it",
            "user=* elapsed",
            &["who"],
            [
                &[Some("dana")],
                &[Some("eli")],
                &[Some("fran")],
                &[None],
            ],
        ),
        (
            "a wildcard per value, the last of them reaching the end of the line",
            "GET * code=* user=* elapsed=*",
            &["path", "code", "who", "took"],
            [
                &[
                    Some("/carts/9"),
                    Some("200"),
                    Some("dana"),
                    Some("35ms"),
                ],
                &[None, None, None, None],
                &[Some("/health"), Some("500"), Some("fran"), Some("7ms")],
                &[None, None, None, None],
            ],
        ),
        (
            "a wildcard at the START of the pattern, bounded by the literal after it",
            "* ok",
            &["word"],
            [&[None], &[None], &[None], &[Some("heartbeat")]],
        ),
    ];

    for (case, pattern, names, expected) in cases {
        let named = names.join(", ");
        let query = format!(
            "parse @message '{pattern}' as {named} | sort @timestamp asc \
             | display @message, {named}"
        );
        let reported = queried(&logs, case, GROUP, window, &query).await;
        assert_eq!(
            reported.len(),
            lines.len(),
            "case {case:?}: every line is kept, matched or not, got {reported:?}"
        );
        for ((row, line), wanted) in reported.iter().zip(lines.iter()).zip(expected.iter()) {
            assert_eq!(
                row.get("@message").map(String::as_str),
                Some(*line),
                "case {case:?}: the rows follow the lines, got {row:?}"
            );
            for (name, want) in names.iter().zip(wanted.iter()) {
                assert_eq!(
                    row.get(*name).map(String::as_str),
                    *want,
                    "case {case:?}: {line:?} binds {name}={want:?}, got {row:?}"
                );
            }
        }
    }
}
