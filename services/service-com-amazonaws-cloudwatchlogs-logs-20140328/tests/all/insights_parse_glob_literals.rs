// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the LITERAL TEXT a Logs Insights `parse` glob pattern writes, read off
//! the rows `GetQueryResults` reports.
//!
//! The rule under test: in glob mode every literal the pattern writes has to be present in the
//! text — the one standing after the pattern's LAST `*` included, whether it is a word or a
//! single space — and a `*` such a literal follows stands in for the shortest run of characters
//! that still lets the rest of the pattern match, so its capture ends where that literal begins.
//! Only a `*` the pattern writes nothing after stands in for the rest of the line. A record whose
//! text does not carry one of those literals matches nothing and keeps none of the fields the
//! command extracts.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a value a
//! handler does not actually compute cannot pass.
//!
//! The table spans what the rule generalises over rather than one pattern: what the literal after
//! the final `*` is (one space, a word, punctuation, nothing at all), how many wildcards the
//! pattern holds, whether the value a wildcard covers carries white space, whether the text
//! carries the trailing literal at all, and what a LATER stage — a second `parse` reading the
//! field the first one extracted, a `filter` comparing it — then makes of the value.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// The field a row of log records carries beyond the pipeline's own columns: "Only the fields
/// requested in the query are returned, along with a @ptr field, which is the identifier for the
/// log record" (`GetQueryResults`).
const POINTER: &str = "@ptr";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Stand up `group` with `stream` holding `messages`, one event a second apart, and answer the
/// window a query of it is started with, in the epoch SECONDS `StartQuery` documents for its
/// range.
async fn seeded(logs: &Logs, group: &str, stream: &str, messages: &[String]) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": stream}),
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
            "logStreamName": stream,
            "logEvents": batch(&stamped),
        }),
    )
    .await;
    (base / 1_000 - 60, now_ms() / 1_000 + 60)
}

/// Start the query `request` names, poll it to `Complete` and answer the results it reports.
async fn completed(logs: &Logs, case: &str, request: &Value) -> Value {
    let answer = logs.ok(START, request).await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" {
            return results;
        }
        assert!(
            std::time::Instant::now() < deadline && status != "Failed" && status != "Cancelled",
            "case {case:?}: the query must complete, got status {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The rows of a `GetQueryResults` answer, each as the field/value pairs it carries beside the
/// pointer every row of log records identifies its record with.
fn rows(case: &str, answer: &Value) -> Vec<BTreeMap<String, String>> {
    answer["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {answer}"))
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {row}"))
                .iter()
                .filter_map(|field| {
                    // Both members of a ResultField are text, so a value of any other JSON shape
                    // is a defect of the response rather than a value to compare.
                    let read = |member: &str| {
                        field[member]
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {case:?}: a result field's {member} is a string, got \
                                     {field}"
                                )
                            })
                            .to_string()
                    };
                    let name = read("field");
                    (name != POINTER).then(|| (name, read("value")))
                })
                .collect()
        })
        .collect()
}

/// What one case expects of the whole result: the columns each row carries beside its pointer,
/// with the values the pipeline computed for them — a row the pattern matched nothing on being
/// written as an empty list.
type ExpectedRows<'a> = Vec<Vec<(&'a str, &'a str)>>;

/// Assert that `query_string` over `group` in `window` answers exactly `expected`.
async fn assert_rows(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
    expected: &ExpectedRows<'_>,
) {
    let request = json!({
        "logGroupName": group,
        "startTime": window.0,
        "endTime": window.1,
        "queryString": query_string,
    });
    let answer = completed(logs, case, &request).await;
    let produced = rows(case, &answer);
    assert_eq!(
        produced.len(),
        expected.len(),
        "case {case:?}: expected {} rows, got {produced:?}",
        expected.len()
    );
    for (index, wanted) in expected.iter().enumerate() {
        let named: BTreeMap<String, String> = wanted
            .iter()
            .map(|(field, value)| ((*field).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            produced[index], named,
            "case {case:?}: row {index} carries exactly {named:?}, got {:?}",
            produced[index]
        );
    }
}

/// RULE: the literal a glob pattern writes after its final `*` ends that wildcard's capture, and
/// a field so extracted carries the value alone — which is what makes a later stage reading it,
/// a chained `parse` or a comparison, see the value the pattern named.
#[tokio::test]
async fn the_literal_after_the_final_wildcard_ends_the_last_capture() {
    let logs = Logs::new();
    const GROUP: &str = "/insights/parse-glob/trailing-literal";
    const STREAM: &str = "edge";

    // Lines of one shape, whose tail (` served`) stands after the text the pattern below names.
    let paths = [
        "/api/v1/users/ana",
        "/static/logo.png",
        "/api/v2/users/bo",
        "/api/v2/orders/77",
        "/api/v3/users/cy",
    ];
    let messages: Vec<String> = paths
        .iter()
        .enumerate()
        .map(|(index, path)| format!("GET seq={} path={path} served", index + 1))
        .collect();
    let window = seeded(&logs, GROUP, STREAM, &messages).await;

    // The rest-of-the-line capture every case below is contrasted with: what the last wildcard
    // takes when the pattern writes NOTHING after it.
    let tails: Vec<String> = paths.iter().map(|path| format!("{path} served")).collect();

    let cases: Vec<(&str, String, ExpectedRows<'_>)> = vec![
        (
            "a trailing literal of one space, with a second parse over the field it extracted",
            "parse @message 'seq=* path=* ' as seq, path \
             | parse path '/api/*/users/*' as version, user \
             | sort @timestamp asc | display seq, path, version, user"
                .to_string(),
            vec![
                vec![
                    ("seq", "1"),
                    ("path", paths[0]),
                    ("version", "v1"),
                    ("user", "ana"),
                ],
                // The path the second pattern does not match keeps the first parse's fields and
                // none of the second's.
                vec![("seq", "2"), ("path", paths[1])],
                vec![
                    ("seq", "3"),
                    ("path", paths[2]),
                    ("version", "v2"),
                    ("user", "bo"),
                ],
                vec![("seq", "4"), ("path", paths[3])],
                vec![
                    ("seq", "5"),
                    ("path", paths[4]),
                    ("version", "v3"),
                    ("user", "cy"),
                ],
            ],
        ),
        (
            "a trailing literal that is a word",
            "parse @message 'seq=* path=* served' as seq, path \
             | sort @timestamp asc | display seq, path"
                .to_string(),
            paths
                .iter()
                .enumerate()
                .map(|(index, path)| {
                    vec![
                        ("seq", ["1", "2", "3", "4", "5"][index]),
                        ("path", *path),
                    ]
                })
                .collect(),
        ),
        (
            "nothing written after the last star, which takes the rest of the line",
            "parse @message 'seq=* path=*' as seq, path | sort @timestamp asc \
             | display seq, path"
                .to_string(),
            tails
                .iter()
                .enumerate()
                .map(|(index, tail)| {
                    vec![
                        ("seq", ["1", "2", "3", "4", "5"][index]),
                        ("path", tail.as_str()),
                    ]
                })
                .collect(),
        ),
        (
            "a trailing literal no line carries, which the pattern matches nowhere",
            "parse @message 'seq=* path=* done' as seq, path | sort @timestamp asc \
             | display seq, path"
                .to_string(),
            vec![vec![], vec![], vec![], vec![], vec![]],
        ),
        (
            "a later filter comparing the extracted field against the value the pattern named",
            "parse @message 'seq=* path=* ' as seq, path \
             | filter path = '/api/v2/users/bo' | sort @timestamp asc | display seq, path"
                .to_string(),
            vec![vec![("seq", "3"), ("path", paths[2])]],
        ),
    ];

    for (case, query_string, expected) in cases {
        assert_rows(&logs, case, GROUP, window, &query_string, &expected).await;
    }
}

/// RULE, the part a one-word value cannot show: a wildcard the pattern bounds stands in for the
/// SHORTEST run of characters that lets the rest of the pattern match, so it covers a value
/// carrying white space just as readily — the literal after it, and not the first blank, is what
/// ends it.
#[tokio::test]
async fn a_bounded_wildcard_covers_a_value_carrying_white_space() {
    let logs = Logs::new();
    const GROUP: &str = "/insights/parse-glob/spanning-values";
    const STREAM: &str = "app";

    let messages: Vec<String> = vec![
        "[ERROR] A fatal error occurred: disk full".to_string(),
        "[WARN] retrying: timeout".to_string(),
        // A line of the same shape whose detail itself carries blanks, which the pattern's last
        // wildcard takes whole because nothing is written after it.
        "[INFO] request served: in 12 ms".to_string(),
        // A line carrying none of the pattern's literals.
        "HEARTBEAT".to_string(),
    ];
    let window = seeded(&logs, GROUP, STREAM, &messages).await;

    let cases: Vec<(&str, String, ExpectedRows<'_>)> = vec![
        (
            "a bracketed level, a summary of several words and the rest of the line",
            "parse @message '[*] *: *' as level, summary, detail | sort @timestamp asc \
             | display level, summary, detail"
                .to_string(),
            vec![
                vec![
                    ("level", "ERROR"),
                    ("summary", "A fatal error occurred"),
                    ("detail", "disk full"),
                ],
                vec![
                    ("level", "WARN"),
                    ("summary", "retrying"),
                    ("detail", "timeout"),
                ],
                vec![
                    ("level", "INFO"),
                    ("summary", "request served"),
                    ("detail", "in 12 ms"),
                ],
                vec![],
            ],
        ),
        (
            "the same shape with a literal written after the final star",
            "parse @message '[*] *: * ' as level, summary, detail | sort @timestamp asc \
             | display level, summary, detail"
                .to_string(),
            vec![
                // The trailing space is written after the final star, so the last capture stops
                // at the blank inside `disk full` instead of taking the rest of the line.
                vec![
                    ("level", "ERROR"),
                    ("summary", "A fatal error occurred"),
                    ("detail", "disk"),
                ],
                // `timeout` carries no blank after it, so the space the pattern demands is
                // absent and the line matches nothing at all.
                vec![],
                vec![
                    ("level", "INFO"),
                    ("summary", "request served"),
                    ("detail", "in"),
                ],
                vec![],
            ],
        ),
    ];

    for (case, query_string, expected) in cases {
        assert_rows(&logs, case, GROUP, window, &query_string, &expected).await;
    }
}
