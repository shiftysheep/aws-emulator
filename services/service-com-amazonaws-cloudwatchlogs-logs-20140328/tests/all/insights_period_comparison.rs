// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `diff` command: comparing the queried window with the window before
//! it.
//!
//! RULE: `diff` "compares the log events in the time range with the events in the previous time
//! range of the same length" — so a pipeline that clustered its events with `pattern` reports,
//! for every shape EITHER period holds, the clustering each of the two periods holds for it
//! (`@timelinePattern` for the queried window, `@baselinePattern` for the window of the same
//! length immediately before it, each carrying that shape's abstracted text and that period's
//! count of it, and EMPTY where the period holds the shape not at all), which of the two hold
//! it (`@findingType`: NEW, MISSING or CHANGE_IN_COUNT) and the change in its count
//! (`@diffCount`). Every row of a comparison carries every one of those fields. A pipeline whose
//! stages produced no such clusters has nothing for the
//! comparison to compare, so the comparison does not compile and `StartQuery` refuses the query.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response a
//! handler does not compute from the shared store cannot pass.
//!
//! The rows span what the rule generalises over rather than one query string: whether a cluster
//! grew, shrank, is new in the queried window or is gone from it, whether the preceding window
//! holds any events at all, and whether the pipeline clustered its events before comparing them.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};
use crate::harness::{batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// The columns a compared clustering reports: the shape, how many events of the queried window
/// carry it, and — per period — the clustering that period holds for the shape, which of the two
/// periods hold it, and the change in its count.
const PATTERN: &str = "@pattern";
const SAMPLE_COUNT: &str = "@sampleCount";
const TIMELINE_PATTERN: &str = "@timelinePattern";
const BASELINE_PATTERN: &str = "@baselinePattern";
const FINDING_TYPE: &str = "@findingType";
const DIFF_COUNT: &str = "@diffCount";

/// The members one period's clustering object carries.
const CLUSTERING_PATTERN: &str = "pattern";
const CLUSTERING_SAMPLE_COUNT: &str = "sampleCount";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How many whole seconds the queried window covers, which is the length of the window `diff`
/// compares it with as well.
const WINDOW_SECONDS: i64 = 120;

/// The messages the two windows hold. A message carrying no digit clusters under its own text,
/// so each of these is one shape.
const GROWN: &str = "GET orders ok";
const NEW_IN_WINDOW: &str = "PUT carts ok";
const GONE_FROM_WINDOW: &str = "DELETE items ok";

/// Stand up `group` with the events of the queried window and of the window before it, and
/// answer the queried window, in the epoch SECONDS `StartQuery` documents for its range.
///
/// `current` and `previous` are the messages of the two windows; the events of each are stamped
/// a second apart inside the window they belong to. The queried window CLOSES after the instant
/// the group was created — a query of a window that ends before its log groups existed is
/// refused — and the window before it is the [`WINDOW_SECONDS`] of the clock before that.
async fn seeded(
    logs: &Logs,
    group: &str,
    current: &[&str],
    previous: &[&str],
) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": "events"}),
    )
    .await;
    // Whole seconds, because a query's window is stated in whole SECONDS.
    let now_secs = now_ms() / 1_000;
    let opens_secs = now_secs - WINDOW_SECONDS / 2 + 1;
    let mut stamped: Vec<(i64, &str)> = Vec::new();
    for (index, message) in previous.iter().enumerate() {
        // Inside the window before the queried one, which closes the second before it opens.
        stamped.push((
            (opens_secs - WINDOW_SECONDS + 10 + index as i64) * 1_000,
            message,
        ));
    }
    for (index, message) in current.iter().enumerate() {
        stamped.push(((opens_secs + 10 + index as i64) * 1_000, message));
    }
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": "events",
            "logEvents": batch(&stamped),
        }),
    )
    .await;
    (opens_secs, opens_secs + WINDOW_SECONDS - 1)
}

/// Start `query_string` over `group` and `window` and answer what `GetQueryResults` reports once
/// the query has reached a terminal status.
async fn finished(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> Value {
    let answer = logs
        .ok(
            START,
            &json!({
                "queryLanguage": "CWLI",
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
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" || status == "Failed" || status == "Cancelled" {
            return results;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the query to finish, it reports {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What one period's clustering object states: the shape's abstracted text and that period's
/// count of it, or `None` for a period the row states no clustering of — a period that holds the
/// shape not at all, which the row carries as an EMPTY value under that period's own field.
///
/// The field itself is on every row of a comparison, whether or not the period holds the shape,
/// so a row missing one fails here.
fn clustering(
    case: &str,
    row: &BTreeMap<String, String>,
    column: &str,
) -> Option<(String, String)> {
    let raw = row.get(column).unwrap_or_else(|| {
        panic!("case {case:?}: every row of a comparison carries {column}, got {row:?}")
    });
    if raw.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(raw).unwrap_or_else(|failure| {
        panic!("case {case:?}: {column} carries a JSON object, got {raw:?} ({failure})")
    });
    let pattern = parsed[CLUSTERING_PATTERN]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {column} carries the shape's text, got {parsed}")
        })
        .to_string();
    let sample_count = parsed[CLUSTERING_SAMPLE_COUNT]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {column} carries that period's sampleCount, got {parsed}")
        })
        .to_string();
    Some((pattern, sample_count))
}

/// What a compared clustering reports per shape: which of the two periods hold it, the change in
/// its count, and each period's own count of it — `None` where the period holds none.
type Comparison = (String, String, Option<String>, Option<String>);

/// The comparison each row states, keyed by the shape the row carries.
fn compared(case: &str, answer: &Value) -> BTreeMap<String, Comparison> {
    answer["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {answer}"))
        .iter()
        .map(|row| {
            let fields: BTreeMap<String, String> = row
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {row}"))
                .iter()
                .map(|field| {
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
                    (read("field"), read("value"))
                })
                .collect();
            let read = |column: &str| fields.get(column).cloned().unwrap_or_default();
            let timeline = clustering(case, &fields, TIMELINE_PATTERN);
            let baseline = clustering(case, &fields, BASELINE_PATTERN);
            let shape = read(PATTERN);
            // Whichever period holds the shape names it, under the very text the row's
            // `@pattern` column carries, and the queried period's clustering states the count
            // that period's own column carries.
            for (column, stated) in [(TIMELINE_PATTERN, &timeline), (BASELINE_PATTERN, &baseline)] {
                if let Some((named, _)) = stated {
                    assert_eq!(
                        named, &shape,
                        "case {case:?}: {column} names the row's own shape, got {named:?}"
                    );
                }
            }
            if let Some((_, count)) = &timeline {
                assert_eq!(
                    &read(SAMPLE_COUNT),
                    count,
                    "case {case:?}: {TIMELINE_PATTERN} states the queried period's own count, \
                     got {count}"
                );
            }
            (
                shape,
                (
                    read(FINDING_TYPE),
                    read(DIFF_COUNT),
                    timeline.map(|(_, count)| count),
                    baseline.map(|(_, count)| count),
                ),
            )
        })
        .collect()
}

/// RULE: `pattern … | diff` reports every cluster of the queried window beside the count the
/// window before it gave the same cluster, and the change between them.
#[tokio::test]
async fn a_compared_clustering_states_both_periods_and_the_change() {
    let logs = Logs::new();
    let group = "/insights/diff/compared";
    // The queried window: three events of one shape and one of a shape new to it. The window
    // before it: one event of the first shape and two of a shape this one does not hold.
    let window = seeded(
        &logs,
        group,
        &[GROWN, GROWN, GROWN, NEW_IN_WINDOW],
        &[GROWN, GONE_FROM_WINDOW, GONE_FROM_WINDOW],
    )
    .await;
    let case = "a shape that grew, one new to the window and one gone from it";
    let answered = finished(
        &logs,
        case,
        group,
        window,
        "pattern @message | diff | sort @pattern asc",
    )
    .await;
    assert_eq!(
        answered["status"].as_str(),
        Some("Complete"),
        "case {case:?}: the comparison completes, got {answered}"
    );
    let reported = compared(case, &answered);
    let wanted: BTreeMap<String, Comparison> = [
        // (the shape, (which periods hold it, the change, this window's count, the previous
        // window's))
        (GROWN, ("CHANGE_IN_COUNT", "2", Some("3"), Some("1"))),
        (NEW_IN_WINDOW, ("NEW", "1", Some("1"), None)),
        (GONE_FROM_WINDOW, ("MISSING", "-2", None, Some("2"))),
    ]
    .into_iter()
    .map(|(pattern, (finding, change, timeline, baseline))| {
        (
            pattern.to_string(),
            (
                finding.to_string(),
                change.to_string(),
                timeline.map(str::to_string),
                baseline.map(str::to_string),
            ),
        )
    })
    .collect();
    assert_eq!(
        reported, wanted,
        "case {case:?}: expected the compared counts {wanted:?}, got {reported:?}"
    );
}

/// RULE: the comparison is against the window IMMEDIATELY BEFORE the queried one — so a
/// preceding window holding no events leaves every cluster with no earlier count, and the change
/// is the whole of this window's count.
#[tokio::test]
async fn a_preceding_window_with_no_events_compares_against_nothing() {
    let logs = Logs::new();
    let group = "/insights/diff/empty-before";
    let window = seeded(&logs, group, &[GROWN, GROWN], &[]).await;
    let case = "a preceding window holding no events";
    let answered = finished(
        &logs,
        case,
        group,
        window,
        "pattern @message | diff | sort @pattern asc",
    )
    .await;
    assert_eq!(
        answered["status"].as_str(),
        Some("Complete"),
        "case {case:?}: the comparison completes, got {answered}"
    );
    let reported = compared(case, &answered);
    let wanted: BTreeMap<String, Comparison> = [(
        GROWN.to_string(),
        (
            "NEW".to_string(),
            "2".to_string(),
            Some("2".to_string()),
            None,
        ),
    )]
    .into_iter()
    .collect();
    assert_eq!(
        reported, wanted,
        "case {case:?}: expected the compared counts {wanted:?}, got {reported:?}"
    );
}

/// RULE: a query whose stages produced no clusters has nothing for a comparison to compare, so
/// the comparison does not compile at all — `StartQuery` refuses it rather than running a query
/// that answers nothing ([`crate::insights_query_validation_rules`] pins the refusal).
#[tokio::test]
async fn a_diff_with_no_clustering_before_it_is_refused() {
    let logs = Logs::new();
    let group = "/insights/diff/unclustered";
    let window = seeded(&logs, group, &[GROWN], &[GROWN]).await;
    let case = "a diff the stages before it produced no clusters for";
    let (status, body) = logs
        .call(
            START,
            &json!({
                "logGroupName": group,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": "fields @message | diff",
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the query to be refused, got {status} with {body}"
    );
    assert!(
        body.get("queryId").is_none(),
        "case {case:?}: a refused query mints no queryId, got {body}"
    );
}

/// RULE: a pattern a cluster of the queried window does not share is still part of the
/// comparison: a shape only the preceding window held is reported with the count it had then
/// and the change that losing it is.
#[tokio::test]
async fn a_shape_only_the_preceding_window_held_is_reported_with_its_loss() {
    let logs = Logs::new();
    let group = "/insights/diff/lost-shape";
    let window = seeded(&logs, group, &[NEW_IN_WINDOW], &[GONE_FROM_WINDOW]).await;
    let case = "a shape the queried window does not hold at all";
    let answered = finished(
        &logs,
        case,
        group,
        window,
        "pattern @message | diff | sort @pattern asc",
    )
    .await;
    assert_eq!(
        answered["status"].as_str(),
        Some("Complete"),
        "case {case:?}: the comparison completes, got {answered}"
    );
    let reported = compared(case, &answered);
    let wanted: BTreeMap<String, Comparison> = [
        (NEW_IN_WINDOW, ("NEW", "1", Some("1"), None)),
        (GONE_FROM_WINDOW, ("MISSING", "-1", None, Some("1"))),
    ]
    .into_iter()
    .map(|(pattern, (finding, change, timeline, baseline))| {
        (
            pattern.to_string(),
            (
                finding.to_string(),
                change.to_string(),
                timeline.map(str::to_string),
                baseline.map(str::to_string),
            ),
        )
    })
    .collect();
    assert_eq!(
        reported, wanted,
        "case {case:?}: expected the compared counts {wanted:?}, got {reported:?}"
    );
}
