// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a Logs Insights function written over a field in BRACKETS.
//!
//! RULE: the functions the query language writes over a FIELD (`isPresent(fieldName)`,
//! `unmask(fieldName)`) answer a property of the field itself, so their operand is a reference
//! to a field rather than a value computed per record — and brackets wrapping a field reference
//! GROUP it rather than computing anything, so `(a)` is the same reference as `a`. Such a query
//! therefore compiles (`StartQuery` answers a `queryId`) and runs exactly like the same query
//! written without the brackets. What stays refused is the operand that really computes a value:
//! a NESTED CALL (a name the brackets of its arguments open right after) or an arithmetic or
//! comparison expression, bracketed or not.
//!
//! The rows span what the rule generalises over: which of the two field-operand functions is
//! called, how many brackets wrap the reference and whether blanks stand inside them, and —
//! for the refused half — whether the computed value is a call or an expression, and whether it
//! is bracketed.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a result a
//! handler does not compute cannot pass.

use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, error_code, now_ms, Logs};

/// The log group every case queries, and the stream its events are ingested into.
const GROUP: &str = "/insights/bracketed-operands";
const STREAM: &str = "events";

/// The status a query reports once it has finished. Source: `GetQueryResults$status`.
const QUERY_COMPLETE: &str = "Complete";

/// How long a case waits for a started query to finish, and how often it looks again. The
/// deadline is generous: it is not a limit any case tests, only room for a loaded host.
const QUERY_DEADLINE: Duration = Duration::from_secs(30);
/// See [`QUERY_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The error code a query string that does not compile is refused under. Source:
/// `StartQuery`'s `MalformedQueryException`, httpError 400.
const MALFORMED: &str = "MalformedQueryException";

/// The one event carrying the field the queries test for, and the one that carries none: the
/// rule is about which records a presence test selects, so the table needs both.
const CARRIES_THE_FIELD: &str = r#"{"k":"carries","a":3,"msg":"first"}"#;
/// See [`CARRIES_THE_FIELD`].
const LACKS_THE_FIELD: &str = r#"{"k":"lacks","b":1,"msg":"second"}"#;

/// A log group with one stream holding the two events, and the window (in the epoch SECONDS
/// `StartQuery` takes) a query of them is started with.
async fn group_with_events(logs: &Logs) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole seconds.
    let at_ms = base_ms() / 1_000 * 1_000;
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&[(at_ms, CARRIES_THE_FIELD), (at_ms, LACKS_THE_FIELD)]),
        }),
    )
    .await;
    (at_ms / 1_000 - 60, now_ms() / 1_000 + 60)
}

/// Start `query_string`, answering the status and the body.
async fn start(logs: &Logs, window: (i64, i64), query_string: &str) -> (u16, Value) {
    logs.call(
        "StartQuery",
        &json!({
            "logGroupName": GROUP,
            "startTime": window.0,
            "endTime": window.1,
            "queryString": query_string,
        }),
    )
    .await
}

/// The rows a finished query reported.
///
/// The CONDITION is what is waited for rather than a span of the clock: this looks again until
/// the query reports it has finished or [`QUERY_DEADLINE`] has passed.
async fn completed_rows(logs: &Logs, case: &str, query_id: &str) -> Vec<Value> {
    let deadline = std::time::Instant::now() + QUERY_DEADLINE;
    loop {
        let answered = logs
            .ok("GetQueryResults", &json!({"queryId": query_id}))
            .await;
        let status = answered["status"].as_str().unwrap_or_default().to_string();
        if status == QUERY_COMPLETE {
            return answered["results"].as_array().cloned().unwrap_or_default();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the query to reach {QUERY_COMPLETE}, it reports {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The values one result row carries for `field`.
fn field_of(row: &Value, field: &str) -> Option<String> {
    row.as_array()?.iter().find_map(|column| {
        (column["field"].as_str() == Some(field))
            .then(|| column["value"].as_str().unwrap_or_default().to_string())
    })
}

/// RULE: a field-operand function written over a field in brackets compiles and selects the same
/// records as the same call written over the bare field.
#[tokio::test]
async fn a_bracketed_field_operand_compiles_and_runs_like_the_bare_field() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;

    // (case, the query string, the values of `k` the query must report, in order)
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "the bare field, the control the brackets are judged against",
            "filter ispresent(a) | fields k",
            &["carries"],
        ),
        (
            "the field in redundant brackets",
            "filter ispresent((a)) | fields k",
            &["carries"],
        ),
        (
            "the field in brackets with blanks inside them",
            "filter ispresent( ( a ) ) | fields k",
            &["carries"],
        ),
        (
            "the field in two levels of brackets",
            "filter ispresent(((a))) | fields k",
            &["carries"],
        ),
        (
            "the negation of a bracketed presence test",
            "filter not ispresent((a)) | fields k",
            &["lacks"],
        ),
        (
            "the other field-operand function over a bracketed field",
            "filter ispresent((a)) | fields k, unmask((msg)) as raw",
            &["carries"],
        ),
    ];

    for (case, query_string, expected) in rows {
        let (status, body) = start(&logs, window, query_string).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {query_string:?} to compile, got {status} with {body}"
        );
        let query_id = body["queryId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: StartQuery answers a queryId, got {body}"))
            .to_string();
        let reported = completed_rows(&logs, case, &query_id).await;
        let selected: Vec<String> = reported
            .iter()
            .filter_map(|row| field_of(row, "k"))
            .collect();
        assert_eq!(
            selected,
            expected.iter().map(|value| (*value).to_string()).collect::<Vec<_>>(),
            "case {case:?}: expected the records carrying the field, got {reported:?}"
        );
    }
}

/// RULE: what the operand rule still refuses — a value the query COMPUTES per record where a
/// field is required, whether the brackets of the computation are there or not.
#[tokio::test]
async fn a_computed_operand_is_still_refused_where_a_field_is_required() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;

    // (case, the query string)
    let refused: &[(&str, &str)] = &[
        ("an arithmetic expression", "filter ispresent(a * 2)"),
        (
            "the same expression in brackets",
            "filter ispresent((a * 2))",
        ),
        ("a comparison", "filter ispresent(a > 2)"),
        ("a call to another function", "filter ispresent(abs(a))"),
        (
            "a call to another function in brackets",
            "filter ispresent((abs(a)))",
        ),
        (
            "a call written with a blank before its brackets",
            "filter ispresent(abs (a))",
        ),
        (
            "a computed value under the other field-operand function",
            "fields @message | fields unmask(concat(k, k)) as raw",
        ),
    ];

    for (case, query_string) in refused {
        let (status, body) = start(&logs, window, query_string).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {query_string:?} to be refused, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, MALFORMED,
            "case {case:?}: expected {MALFORMED}, got {code} with {body}"
        );
        assert!(
            body.get("queryId").is_none(),
            "case {case:?}: a refused query mints no queryId, got {body}"
        );
    }
}
