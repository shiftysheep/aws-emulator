// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CloudWatch Logs Insights `stats` items that answer a COLLECTION of
//! values rather than one figure computed over a group.
//!
//! Two rules, one per item:
//!
//! * `values(<field>)` collects the DISTINCT values of that field and the command reports all of
//!   them under the item's own column, written out one after another — so a repeated value is
//!   reported once and a group holding none of the field reports no cell for the column;
//! * `topk(<k>, <field>)` RANKS the values the records carry under that field: it groups the
//!   records by the field, reports how many carry each value under the item's column, and keeps
//!   the `k` values the most records carry. A ranking written BESIDE a `by` clause asks for one
//!   grouping and another, which does not compile.
//!
//! The tables span what the rules generalise over rather than one query: how many groups the
//! command folds, a group holding one value and several, repeated values, a field only some
//! records carry and one no record of a group carries, a `k` smaller and larger than the values
//! there are, either order of a ranking's arguments, and a collection standing beside the
//! aggregates that compute a figure.

use serde_json::{json, Value};

use crate::harness::{batch, completed_rows, group_with_stream, now_ms, Logs};

/// The log group and stream every case queries.
const GROUP: &str = "/insights/collected-values";
const STREAM: &str = "stream";

/// The events every case aggregates: three groups of JSON documents whose `page` member repeats
/// inside a group, the records of the third group carrying no `page` at all.
const MESSAGES: [&str; 9] = [
    r#"{"grp":"a","page":"home"}"#,
    r#"{"grp":"a","page":"cart"}"#,
    r#"{"grp":"a","page":"home"}"#,
    r#"{"grp":"a","page":"checkout"}"#,
    r#"{"grp":"b","page":"home"}"#,
    r#"{"grp":"b","page":"home"}"#,
    r#"{"grp":"b","page":"cart"}"#,
    r#"{"grp":"c"}"#,
    r#"{"grp":"c"}"#,
];

/// The log group holding [`MESSAGES`], and the query window in the epoch SECONDS
/// `StartQuery`'s range is specified in.
async fn group_with_events(logs: &Logs) -> (i64, i64) {
    group_with_stream(logs, GROUP, STREAM, None).await;
    let base = now_ms() / 1_000 * 1_000 - 60 * 1_000;
    let events: Vec<(i64, &str)> = MESSAGES
        .iter()
        .enumerate()
        .map(|(index, message)| (base + index as i64 * 1_000, *message))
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

/// The request one case starts.
fn request(window: (i64, i64), query_string: &str) -> Value {
    json!({
        "logGroupName": GROUP,
        "startTime": window.0,
        "endTime": window.1,
        "queryString": query_string,
    })
}

/// The rows `query_string` answers, each as the `(field, value)` pairs it carries.
async fn answered(
    logs: &Logs,
    case: &str,
    window: (i64, i64),
    query_string: &str,
) -> Vec<std::collections::BTreeMap<String, String>> {
    completed_rows(logs, case, &request(window, query_string)).await
}

/// Compare the rows a case answered with the ones it must, pair by pair.
fn assert_rows(
    case: &str,
    produced: &[std::collections::BTreeMap<String, String>],
    expected: &[&[(&str, &str)]],
) {
    assert_eq!(
        produced.len(),
        expected.len(),
        "case {case:?}: expected {} rows, got {produced:?}",
        expected.len()
    );
    for (index, wanted) in expected.iter().enumerate() {
        let carried: std::collections::BTreeMap<String, String> = wanted
            .iter()
            .map(|(field, value)| ((*field).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            produced[index], carried,
            "case {case:?}: row {index} must carry exactly {carried:?}, got {:?}",
            produced[index]
        );
    }
}

/// One row of a table: what the case is, the query string, and the rows it must answer, in
/// order, each as every `(field, value)` pair it carries.
type Case = (&'static str, &'static str, &'static [&'static [(&'static str, &'static str)]]);

/// RULE: `values` collects the distinct values of its field and the command reports all of them
/// under the item's column.
#[tokio::test]
async fn a_collection_of_values_reports_every_distinct_value() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;

    // (case, the query string, the rows it must answer, in order, as `(field, value)` pairs)
    let cases: [Case; 3] = [
        (
            "the distinct values of each group, repeats reported once",
            "stats values(page) as vals by grp | sort grp asc",
            &[
                &[("grp", "a"), ("vals", "cart, checkout, home")],
                &[("grp", "b"), ("vals", "cart, home")],
                // The third group's records carry no value for the field at all, so its row
                // reports no cell for the column.
                &[("grp", "c")],
            ],
        ),
        (
            "the distinct values of every record folded into one group",
            "stats values(page) as vals",
            &[&[("vals", "cart, checkout, home")]],
        ),
        (
            "a collection beside the aggregates that compute a figure",
            "stats count(*) as n, count_distinct(page) as pages, values(page) as vals by grp \
             | sort grp asc",
            &[
                &[
                    ("grp", "a"),
                    ("n", "4"),
                    ("pages", "3"),
                    ("vals", "cart, checkout, home"),
                ],
                &[("grp", "b"), ("n", "3"), ("pages", "2"), ("vals", "cart, home")],
                // Neither the collection nor the count over the field reports a cell for the
                // group that carries none of it.
                &[("grp", "c"), ("n", "2")],
            ],
        ),
    ];

    for (case, query_string, expected) in cases {
        let produced = answered(&logs, case, window, query_string).await;
        assert_rows(case, &produced, expected);
    }
}

/// RULE: `topk` groups the records by the field it ranks, counts them and keeps the values the
/// most records carry.
#[tokio::test]
async fn a_ranking_answers_the_values_the_most_records_carry() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;

    // `home` is carried by four records, `cart` by two and `checkout` by one.
    // (case, the query string, the rows it must answer, in order)
    let cases: [Case; 4] = [
        (
            "the two values the most records carry",
            "stats topk(2, page) as top",
            &[&[("page", "home"), ("top", "4")], &[("page", "cart"), ("top", "2")]],
        ),
        (
            // The count is a number of the query string and the field is read off the records,
            // so the call reads the same whichever order it writes the two in.
            "the field written before the count",
            "stats topk(page, 2) as top",
            &[&[("page", "home"), ("top", "4")], &[("page", "cart"), ("top", "2")]],
        ),
        (
            "a ranking of more values than the records carry",
            "stats topk(10, page) as top",
            &[
                &[("page", "home"), ("top", "4")],
                &[("page", "cart"), ("top", "2")],
                &[("page", "checkout"), ("top", "1")],
            ],
        ),
        (
            "a ranking of one value",
            "stats topk(1, page) as top",
            &[&[("page", "home"), ("top", "4")]],
        ),
    ];

    for (case, query_string, expected) in cases {
        let produced = answered(&logs, case, window, query_string).await;
        assert_rows(case, &produced, expected);
    }
}

/// RULE: a `stats` command that ranks a field's values and also groups its records does not
/// compile, while the same ranking without a grouping does.
#[tokio::test]
async fn a_ranking_beside_a_grouping_does_not_compile() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;

    // (case, the query string, whether the start is refused)
    let cases: [(&str, &str, bool); 5] = [
        ("a ranking with a by clause", "stats topk(2, page) as top by grp", true),
        (
            "a ranking with the field first and a by clause",
            "stats topk(page, 2) as top by grp",
            true,
        ),
        (
            "a ranking with a by clause beside another aggregate",
            "stats count(*) as n, topk(2, page) as top by grp",
            true,
        ),
        ("a ranking with no by clause", "stats topk(2, page) as top", false),
        (
            "a collection of the distinct values with a by clause, which is no ranking",
            "stats values(page) as vals by grp",
            false,
        ),
    ];

    for (case, query_string, refused) in cases {
        let (status, parsed) = logs.call("StartQuery", &request(window, query_string)).await;
        if refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the start to be refused, got {status} {parsed}"
            );
            assert_eq!(
                crate::harness::error_code(&parsed),
                "MalformedQueryException",
                "case {case:?}: expected a malformed-query refusal, got {parsed}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the start to be accepted, got {status} {parsed}"
            );
        }
    }
}
