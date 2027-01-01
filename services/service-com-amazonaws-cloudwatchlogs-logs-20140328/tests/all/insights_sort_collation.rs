// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for the ORDER a CloudWatch Logs Insights `sort` places its records in.
//!
//! The rule under test: a sort reads each key as alternating chunks of digits and of everything
//! else — two chunks of digits ordered by the NUMBER each writes, every other pair of chunks by
//! their own characters read without case — and places a key that is a number outright after
//! every key that is not, ordered as numbers. A descending sort is that same order reversed.
//!
//! The keys span what the rule generalises over: symbols, chunks opening with digits of
//! different lengths, a sigil, letters in both cases, and bare numbers.

use serde_json::json;

use crate::harness::{batch, completed_rows, group_with_stream, now_ms, Logs};

/// The log group and stream the cases query.
const GROUP: &str = "/insights/sort-collation";
const STREAM: &str = "stream";

/// The keys the records carry, in the ASCENDING order a sort must place them in.
///
/// Source: the collation the CloudWatch Logs Insights `sort` command documents — the symbols
/// first, then the chunks opening with digits ordered by the number each opens with, then the
/// remaining symbols and the letters read without case, then the keys that are numbers outright.
const ASCENDING: [&str; 16] = [
    "!:",
    "#",
    "*%04",
    "0#",
    "5A",
    "111A",
    "2345_",
    "@",
    "@_",
    "A",
    "A9876fghj",
    "a12345hfh",
    "0",
    "1",
    "2",
    "3",
];

/// The log group holding one event per key, ingested in an order that is NOT the order under
/// test, and the query window in the epoch SECONDS `StartQuery`'s range is specified in.
async fn group_with_events(logs: &Logs) -> (i64, i64) {
    group_with_stream(logs, GROUP, STREAM, None).await;
    let base = now_ms() / 1_000 * 1_000 - 60 * 1_000;
    let messages: Vec<String> = ASCENDING
        .iter()
        .rev()
        .map(|key| json!({"key": key}).to_string())
        .collect();
    let events: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (base + index as i64 * 1_000, message.as_str()))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&events),
        }),
    )
    .await;
    let now_secs = now_ms() / 1_000;
    (now_secs - 3_600, now_secs + 60)
}

/// RULE: an ascending sort answers the documented collation, and a descending one its reverse.
#[tokio::test]
async fn a_sort_places_its_keys_in_the_documented_collation() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;

    // (case, the ordering the query asks for, the keys it must answer in order)
    let ascending: Vec<String> = ASCENDING.iter().map(ToString::to_string).collect();
    let descending: Vec<String> = ascending.iter().rev().cloned().collect();
    let cases: [(&str, &str, &Vec<String>); 2] = [
        ("ascending", "asc", &ascending),
        ("descending, which is that order reversed", "desc", &descending),
    ];

    for (case, direction, wanted) in cases {
        let query_string = format!("fields key | sort key {direction}");
        let produced = completed_rows(
            &logs,
            case,
            &json!({
                "logGroupName": GROUP,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
        let reported: Vec<String> = produced
            .iter()
            .map(|row| row.get("key").cloned().unwrap_or_default())
            .collect();
        assert_eq!(
            &reported, wanted,
            "case {case:?}: expected {wanted:?}, got {reported:?}"
        );
    }
}

/// RULE: the same order drives a selection BY sort order, so the value a group sorts first under
/// is the first of that order and the one it sorts last under the last of it.
#[tokio::test]
async fn the_same_order_drives_a_selection_by_sort_order() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;

    let produced = completed_rows(
        &logs,
        "the ends of the order",
        &json!({
            "logGroupName": GROUP,
            "startTime": window.0,
            "endTime": window.1,
            "queryString": "stats sortsFirst(key) as first, sortsLast(key) as last",
        }),
    )
    .await;
    let row = produced
        .first()
        .unwrap_or_else(|| panic!("case \"the ends of the order\": expected one row, got {produced:?}"));
    // The selection reads the group's values WITHOUT case, which places the two letter keys
    // differently from the sort above but leaves both ends of the order where they are.
    assert_eq!(
        row.get("first").map(String::as_str),
        Some(ASCENDING[0]),
        "case \"the first of the order\": got {row:?}"
    );
    assert_eq!(
        row.get("last").map(String::as_str),
        Some(ASCENDING[ASCENDING.len() - 1]),
        "case \"the last of the order\": got {row:?}"
    );
}
