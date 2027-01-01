// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a `parse` and a `pattern` stage put on the rows of a CloudWatch
//! Logs Insights result.
//!
//! Two rules, both about a stage's own output:
//!
//! * `parse <field> csv as <names>` reads the field's text as ONE row of comma-separated values
//!   and assigns its columns to the names in order — a quoted column carrying the separator, an
//!   empty column being the empty text it is, a column the command names nothing for going
//!   unreported, and a row of one value filling the first name;
//! * `pattern <field>` clusters the records by the SHAPE of that field's text and reports the
//!   TOKENS that shape is made up of: the pieces every record of the cluster shares and the
//!   pieces that VARY, each of those carrying its place among them and the values found for it —
//!   taken from the clustered field alone, so text the record carries outside it is no part of
//!   the clustering.
//!
//! Each table spans what its rule generalises over rather than one query: for the csv reading,
//! the shape of the row (full, short, long, quoted, empty columns, a standalone value); for the
//! clustering, a field a `parse` extracted and the whole message beside it.

use serde_json::{json, Value};

use crate::harness::{batch, completed_rows, group_with_stream, now_ms, Logs};

/// The log group and stream the csv cases query.
const CSV_GROUP: &str = "/insights/parse-csv";

/// The log group and stream the clustering cases query.
const PATTERN_GROUP: &str = "/insights/pattern-tokens";

/// The stream every case ingests into.
const STREAM: &str = "stream";

/// The names the csv cases read their columns into.
const COLUMNS: [&str; 5] = ["yr", "page", "verb", "status", "ms"];

/// The csv rows under test, each with the columns it holds under [`COLUMNS`].
const ROWS: [(&str, &[(&str, &str)]); 6] = [
    (
        "2026,checkout,POST,201,38",
        &[
            ("yr", "2026"),
            ("page", "checkout"),
            ("verb", "POST"),
            ("status", "201"),
            ("ms", "38"),
        ],
    ),
    (
        // A quoted column carries the separator, and the quotes are no part of the value.
        "2026,\"home,landing\",GET,304,3",
        &[
            ("yr", "2026"),
            ("page", "home,landing"),
            ("verb", "GET"),
            ("status", "304"),
            ("ms", "3"),
        ],
    ),
    (
        // An empty column is the empty text it is, which is a value the record carries.
        "2026,cart,,404,7",
        &[
            ("yr", "2026"),
            ("page", "cart"),
            ("verb", ""),
            ("status", "404"),
            ("ms", "7"),
        ],
    ),
    (
        // A column the command names nothing for is not reported.
        "2026,admin,PUT,500,90,trailing",
        &[
            ("yr", "2026"),
            ("page", "admin"),
            ("verb", "PUT"),
            ("status", "500"),
            ("ms", "90"),
        ],
    ),
    (
        // A row holding fewer columns than the command names leaves the rest unset.
        "2026,search",
        &[("yr", "2026"), ("page", "search")],
    ),
    (
        // A standalone value is one column, so it fills the first name.
        "standalone",
        &[("yr", "standalone")],
    ),
];

/// The log group holding `messages`, and the query window in the epoch SECONDS `StartQuery`'s
/// range is specified in.
async fn group_with_events(logs: &Logs, group: &str, messages: &[&str]) -> (i64, i64) {
    group_with_stream(logs, group, STREAM, None).await;
    let base = now_ms() / 1_000 * 1_000 - 60 * 1_000;
    let events: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (base + index as i64 * 1_000, *message))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": STREAM,
            "logEvents": batch(&events),
        }),
    )
    .await;
    let now_secs = now_ms() / 1_000;
    (now_secs - 3_600, now_secs + 60)
}

/// The request one case starts.
fn request(group: &str, window: (i64, i64), query_string: &str) -> Value {
    json!({
        "logGroupName": group,
        "startTime": window.0,
        "endTime": window.1,
        "queryString": query_string,
    })
}

/// RULE: `parse <field> csv as <names>` assigns the row's columns to the names in order.
#[tokio::test]
async fn a_csv_parse_assigns_the_row_s_columns_to_its_names_in_order() {
    let logs = Logs::new();
    let messages: Vec<&str> = ROWS.iter().map(|(message, _)| *message).collect();
    let window = group_with_events(&logs, CSV_GROUP, &messages).await;

    let projection = COLUMNS.join(", ");
    let query_string =
        format!("parse @message csv as {projection} | display @message, {projection}");
    let produced = completed_rows(&logs, "the csv reading", &request(CSV_GROUP, window, &query_string)).await;

    for (message, columns) in ROWS {
        let row = produced
            .iter()
            .find(|row| row.get("@message").map(String::as_str) == Some(message))
            .unwrap_or_else(|| {
                panic!("case {message:?}: the result carries a row for it, got {produced:?}")
            });
        let mut wanted: std::collections::BTreeMap<String, String> = columns
            .iter()
            .map(|(field, value)| ((*field).to_string(), (*value).to_string()))
            .collect();
        wanted.insert("@message".to_string(), message.to_string());
        // Every row of log records carries the pointer that addresses it, whatever the
        // projection names; what this case is about is the columns the parse read.
        let mut carried = row.clone();
        carried.remove("@ptr");
        assert_eq!(
            carried, wanted,
            "case {message:?}: expected exactly {wanted:?}, got {carried:?}"
        );
    }
}

/// The messages the clustering cases cluster: one shape, whose first varying piece repeats and
/// whose second is different in every record.
const CLUSTERED: [&str; 3] = [
    "REQ 42 OK tail-901",
    "REQ 43 OK tail-902",
    "REQ 42 OK tail-903",
];

/// One row of the clustering table: what the case is, the query string, the shape of the one
/// cluster it must answer, and the values each varying token of that shape holds with how many
/// records held it.
type Case = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static [(&'static str, u64)]],
);

/// RULE: `pattern` reports the tokens of the shape it clustered, the varying ones carrying the
/// values found for them — from the clustered field alone.
#[tokio::test]
async fn a_pattern_reports_the_tokens_of_the_shape_it_clustered() {
    let logs = Logs::new();
    let window = group_with_events(&logs, PATTERN_GROUP, &CLUSTERED).await;

    // (case, the query string, the shape of the one cluster, the values each varying token holds)
    let cases: [Case; 2] = [
        (
            // The clustering reads the PARSED field, so the tail the message carries outside it
            // is no part of the shape and no value of its tokens.
            "a field a parse extracted",
            "parse @message \"REQ * OK *\" as code, tail | pattern code",
            "<*>",
            &[&[("42", 2), ("43", 1)]],
        ),
        (
            "the whole message, whose two varying pieces are both tokens",
            "pattern @message",
            "REQ <*> OK <*>",
            &[
                &[("42", 2), ("43", 1)],
                &[("tail-901", 1), ("tail-902", 1), ("tail-903", 1)],
            ],
        ),
    ];

    for (case, query_string, shape, varying) in cases {
        let produced =
            completed_rows(&logs, case, &request(PATTERN_GROUP, window, query_string)).await;
        assert_eq!(
            produced.len(),
            1,
            "case {case:?}: expected one cluster, got {produced:?}"
        );
        let row = &produced[0];
        assert_eq!(
            row.get("@pattern").map(String::as_str),
            Some(shape),
            "case {case:?}: expected the shape {shape:?}, got {row:?}"
        );
        assert_eq!(
            row.get("@sampleCount").map(String::as_str),
            Some("3"),
            "case {case:?}: expected the cluster to hold every record, got {row:?}"
        );
        let tokens: Vec<Value> = row
            .get("@tokens")
            .map(|tokens| {
                serde_json::from_str(tokens)
                    .unwrap_or_else(|_| panic!("case {case:?}: @tokens is a JSON list, got {tokens}"))
            })
            .unwrap_or_else(|| panic!("case {case:?}: the row carries @tokens, got {row:?}"));
        // Writing the tokens' text out in order reproduces the shape.
        let written: String = tokens
            .iter()
            .map(|token| token["tokenString"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            written, shape,
            "case {case:?}: the tokens must write out the shape, got {written:?}"
        );
        let dynamic: Vec<&Value> = tokens
            .iter()
            .filter(|token| token["isDynamic"] == Value::Bool(true))
            .collect();
        assert_eq!(
            dynamic.len(),
            varying.len(),
            "case {case:?}: expected {} varying tokens, got {tokens:?}",
            varying.len()
        );
        for (index, found) in varying.iter().enumerate() {
            let token = dynamic[index];
            assert_eq!(
                token["dynamicTokenPosition"].as_u64(),
                Some(index as u64 + 1),
                "case {case:?}: the varying tokens are numbered from one, got {token}"
            );
            let wanted: Value = found
                .iter()
                .map(|(value, seen)| ((*value).to_string(), Value::from(*seen)))
                .collect::<serde_json::Map<String, Value>>()
                .into();
            assert_eq!(
                token["enumerations"], wanted,
                "case {case:?}: token {index} must report {wanted}, got {token}"
            );
        }
    }
}
