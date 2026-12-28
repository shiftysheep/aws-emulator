// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the status the FIRST `GetQueryResults` poll of a started CloudWatch
//! Logs Insights query reports.
//!
//! The rule under test: a query this service ACCEPTS is answered by the operation a client
//! polls for its outcome in a terminal `QueryStatus` — the run the start armed is what
//! `GetQueryResults` reports ("Returns the results from the specified query"), so the first
//! poll of an accepted query carries that run's status and its rows, never one of the two
//! transient statuses the client would have to poll again for. `QueryStatus` enumerates
//! `Cancelled | Complete | Failed | Running | Scheduled | Timeout | Unknown`
//! (`smithy_query(query="shape",shape="QueryStatus")`), of which `Scheduled` and `Running` are
//! the transient pair.
//!
//! The table spans what the rule generalises over rather than one query: which columns the
//! query projects (an explicit field list naming the generated `@ptr`, one naming only the
//! message, none at all), whether it filters, how many of the ingested events it matches (all,
//! one, none), and whether its rows are log records or an aggregation — because the rule is
//! about every accepted query, not about the one whose field list names a generated field.
//!
//! The second test pins the other half: the transient statuses are still the QUERY's own, so a
//! query that was never polled is reported in one of them by `DescribeQueries` and can be
//! stopped by `StopQuery` — and the stop's own outcome and the first poll of the stopped query
//! agree.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a status a
//! handler does not actually compute cannot pass.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, error_code, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";
const DESCRIBE: &str = "DescribeQueries";
const STOP: &str = "StopQuery";

/// The two TRANSIENT values of `QueryStatus`: the statuses a client is told to retry after.
const TRANSIENT: [&str; 2] = ["Scheduled", "Running"];

/// The values of `QueryStatus` a query has ENDED in that these cases reach.
const COMPLETE: &str = "Complete";
const CANCELLED: &str = "Cancelled";

/// The modelled error code a stop of a query that has already ended is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The log group every case queries, and the stream its events were ingested into.
const GROUP: &str = "/insights/first-poll";
const STREAM: &str = "events";

/// The events the queries read, as `(offset from the base instant, message)`.
const EVENTS: [(i64, &str); 3] = [
    (1_000, r#"{"level":"ERROR","user":"amy"}"#),
    (2_000, r#"{"level":"INFO","user":"bob"}"#),
    (3_000, "plain text, no fields at all"),
];

/// The log group holding [`EVENTS`], and the window a query of it is started with, in the epoch
/// SECONDS `StartQuery` documents for its range.
async fn group_with_events(logs: &Logs) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    let events: Vec<(i64, &str)> = EVENTS
        .iter()
        .map(|(offset, message)| (base + offset, *message))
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
    (base / 1_000 - 60, now_ms() / 1_000 + 60)
}

/// Start one query of [`GROUP`] and answer the `queryId` it was accepted under.
async fn start(logs: &Logs, case: &str, window: (i64, i64), query_string: &str) -> String {
    let answer = logs
        .ok(
            START,
            &json!({
                "logGroupName": GROUP,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: StartQuery answers a queryId, got {answer}"))
        .to_string()
}

/// The rows of a `GetQueryResults` answer, each as the field/value pairs it carries.
fn rows(case: &str, answer: &Value) -> Vec<BTreeMap<String, String>> {
    answer["results"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: GetQueryResults answers a results list, got {answer}")
        })
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a result row is a list, got {row}"))
                .iter()
                .map(|field| {
                    (
                        field["field"].as_str().unwrap_or_default().to_string(),
                        field["value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .collect()
}

/// The status a `GetQueryResults` answer reports.
fn status(case: &str, answer: &Value) -> String {
    answer["status"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: GetQueryResults answers a status, got {answer}"))
        .to_string()
}

/// What one row of the table expects the query's run to have produced.
struct Produced {
    /// How many rows the run produced.
    row_count: usize,
    /// Whether those rows are LOG RECORDS, each of which carries the `@ptr` CloudWatch Logs
    /// mints for it — an aggregation's rows are no single log record and carry none.
    pointed: bool,
}

/// The FIRST `GetQueryResults` poll of an accepted query reports the run's terminal status and
/// its rows — it is never answered with one of the transient statuses.
#[tokio::test]
async fn the_first_poll_of_an_accepted_query_reports_a_terminal_status() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;

    // (case, the query string, what its run produced)
    let cases: Vec<(&str, &str, Produced)> = vec![
        (
            "a field list naming the generated pointer",
            "fields @ptr, @message | limit 5",
            Produced {
                row_count: EVENTS.len(),
                pointed: true,
            },
        ),
        (
            "a field list naming only the message",
            "fields @message",
            Produced {
                row_count: EVENTS.len(),
                pointed: true,
            },
        ),
        (
            "a filter over the raw message, projecting no column of its own",
            r"filter @message like /ERROR/",
            Produced {
                row_count: 1,
                pointed: true,
            },
        ),
        (
            "a filter on a field only the JSON events carry, projecting one column",
            r#"filter level = "INFO" | fields user"#,
            Produced {
                row_count: 1,
                pointed: true,
            },
        ),
        (
            "a filter that matches none of the ingested events",
            r"filter @message like /nothing matches this/",
            Produced {
                row_count: 0,
                pointed: true,
            },
        ),
        (
            "an aggregation over every event",
            "stats count(*) as n",
            Produced {
                row_count: 1,
                pointed: false,
            },
        ),
    ];

    for (case, query_string, produced) in cases {
        let query_id = start(&logs, case, window, query_string).await;
        // The FIRST poll, made straight after the start with nothing waited out: it is the one
        // under test, so the case looks exactly once.
        let answer = logs
            .ok(RESULTS, &json!({"queryId": query_id.clone()}))
            .await;
        let reported = status(case, &answer);
        assert!(
            !TRANSIENT.contains(&reported.as_str()),
            "case {case:?}: the first poll of an accepted query reports a terminal status, got \
             {reported:?} in {answer}"
        );
        assert_eq!(
            reported, COMPLETE,
            "case {case:?}: a query this service can run reports {COMPLETE}, got {reported:?} in \
             {answer}"
        );

        let produced_rows = rows(case, &answer);
        assert_eq!(
            produced_rows.len(),
            produced.row_count,
            "case {case:?}: expected {} rows, got {answer}",
            produced.row_count
        );
        for (index, row) in produced_rows.iter().enumerate() {
            let pointer = row.get("@ptr").cloned().unwrap_or_default();
            assert_eq!(
                !pointer.is_empty(),
                produced.pointed,
                "case {case:?} row {index}: expected carrying a @ptr to be {}, got {row:?}",
                produced.pointed
            );
        }
        // The statistics are the run's too, so the rows this answer carries are counted rather
        // than reported as a run that produced nothing.
        assert_eq!(
            answer["statistics"]["resultCount"].as_f64(),
            Some(produced.row_count as f64),
            "case {case:?}: the statistics count the rows the run produced, got {answer}"
        );

        // A second poll of the same query answers the same run: the first poll reported the
        // query's own outcome rather than one computed for that one read.
        let again = logs.ok(RESULTS, &json!({"queryId": query_id})).await;
        assert_eq!(
            status(case, &again),
            reported,
            "case {case:?}: a later poll reports the same status, got {again}"
        );
        assert_eq!(
            rows(case, &again),
            produced_rows,
            "case {case:?}: a later poll reports the same rows, got {again}"
        );
    }
}

/// The transient statuses are still the QUERY's own: a query that was never polled is reported
/// by `DescribeQueries` in whichever status the clock has it in, `StopQuery` stops it while it
/// is in progress, and the first poll of the query agrees with what the stop did.
#[tokio::test]
async fn a_started_query_is_still_in_flight_for_the_surfaces_that_report_it() {
    let logs = Logs::new();
    let window = group_with_events(&logs).await;
    let case = "a query stopped before it was ever polled";
    let query_id = start(&logs, case, window, "fields @message").await;

    // `DescribeQueries` reports "queries that are scheduled, running, or have been run
    // recently", so the query is there whichever status it has reached by now.
    let listed = logs.ok(DESCRIBE, &json!({})).await;
    let reported = listed["queries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeQueries answers a list, got {listed}"))
        .iter()
        .find(|query| query["queryId"].as_str() == Some(query_id.as_str()))
        .unwrap_or_else(|| panic!("case {case:?}: the started query is reported, got {listed}"))
        .clone();
    let listed_status = reported["status"].as_str().unwrap_or_default().to_string();

    // The stop meets the query wherever the clock has got it to: while it is in progress the
    // stop succeeds, and once it has ended the stop is refused as the request for an execution
    // that is no longer there. Either way the FIRST poll of the query agrees with that outcome
    // and is terminal, which is the invariant under test — so the case asserts the pair rather
    // than how fast the host ran.
    let (stop_status, stop_body) = logs.call(STOP, &json!({"queryId": query_id.clone()})).await;
    let expected = if stop_status == 200 {
        assert!(
            TRANSIENT.contains(&listed_status.as_str()),
            "case {case:?}: only a query in progress is stopped, and that query was reported \
             {listed_status:?} in {listed}"
        );
        assert_eq!(
            stop_body["success"].as_bool(),
            Some(true),
            "case {case:?}: the stop that stopped the query reports success, got {stop_body}"
        );
        CANCELLED
    } else {
        let code = error_code(&stop_body);
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: a stop of a query that ended is refused with {INVALID_PARAMETER}, \
             got {code} in {stop_body}"
        );
        COMPLETE
    };

    let answer = logs.ok(RESULTS, &json!({"queryId": query_id})).await;
    assert_eq!(
        status(case, &answer),
        expected,
        "case {case:?}: the first poll reports the outcome the stop left, got {answer}"
    );
}
