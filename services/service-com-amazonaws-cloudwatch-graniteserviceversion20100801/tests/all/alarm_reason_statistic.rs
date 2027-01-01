// SPDX-License-Identifier: CC0-1.0

//! The STATISTIC an evaluated metric alarm's `StateReasonData` names, end to end over the wire.
//!
//! ONE rule, asserted over a table: the machine-readable explanation of a state an evaluation
//! computed ("An explanation for the alarm state, in JSON format.",
//! `smithy_query(query="shape",shape="StateReasonData")`) names the statistic the evaluation
//! folded each window by under the member the model declares that KIND of statistic on — one of
//! the five `MetricAlarm$Statistic` names under `statistic`, a percentile
//! (`MetricAlarm$ExtendedStatistic`) under `extendedStatistic` — spelled as the alarm spelled
//! it. "you must specify either Statistic or ExtendedStatistic but not both"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="Statistic")`), so at most one
//! statistic ever folded the series and exactly one of the two members is ever stated. So a
//! client that reconstructs an alarm's decision reads which statistic drove it, and of which
//! kind, off that member, and an alarm whose statistic nothing folds names neither.
//!
//! The rows differ along what the rule generalises over: which member carried the statistic,
//! which statistic it names, the value that statistic folds the same window to, and the
//! direction the verdict went. Beside the statistic, each row also pins the rest of the
//! document the evaluation rests on — the window of values it had (`recentDatapoints`) and the
//! datapoints the verdict rests on, each with the instant of its window and how many
//! observations that window held.
//!
//! The same keying is then asserted on every read path that serves the document — the
//! name-scoped read, the metric-scoped read, and the state-transition history item that embeds
//! it — because the record is composed once, by the evaluation that computed it, and only
//! projected by each read.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alarm_evaluation::{datum, patched, publish};
use crate::harness::{
    build_router, document_instant_secs, now_secs, ok, other_reason_statistic_member,
    reason_statistic_member, wait_for_evaluation, LOOK_INTERVAL, WORK_WAIT,
};

/// The values every row publishes into its own series, inside ONE window: a distribution whose
/// basic statistics and percentiles are all distinct, so a row's expected value identifies the
/// statistic that produced it.
const PUBLISHED: [f64; 3] = [2.0, 4.0, 12.0];

/// How many observations each row's window therefore holds, which is what the document reports
/// beside the value folded over them.
const OBSERVATIONS: f64 = 3.0;

/// [`OBSERVATIONS`] is one per published value.
const _: () = assert!(PUBLISHED.len() == 3);

/// The threshold every row compares its folded value against, chosen so that the rows span both
/// directions of the verdict: the statistics that fold above it report `ALARM` and the ones that
/// fold below it `OK`.
const THRESHOLD: f64 = 5.0;

/// The `Period` every row evaluates, in seconds: the base alarm's own, which is also the
/// cadence a regular-resolution series is stored at.
const PERIOD_SECS: f64 = 60.0;

/// How many periods back an evaluation of one evaluation period searches for real datapoints in
/// this emulator (`crate::state::alarm_evaluation::EVALUATION_RANGE_FACTOR`), which bounds how
/// old the window a graded datapoint came from can be.
const EVALUATION_RANGE_PERIODS: f64 = 3.0;

/// One row of the table: how the alarm names its statistic, and what that statistic folds
/// [`PUBLISHED`] to.
struct Row {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The request member this row's statistic arrives on.
    configured_on: &'static str,
    /// The statistic members this row sets on the base alarm.
    patch: Value,
    /// The name the document must report in the one slot it keeps for the statistic.
    statistic: &'static str,
    /// The value the statistic takes over [`PUBLISHED`].
    value: f64,
}

/// One row of the table, for a statistic the `Statistic` enum declares.
fn basic(case: &'static str, statistic: &'static str, value: f64) -> Row {
    Row {
        case,
        configured_on: "Statistic",
        patch: json!({"Statistic": statistic, "Threshold": THRESHOLD}),
        statistic,
        value,
    }
}

/// One row of the table, for a percentile the `ExtendedStatistic` member carries — which
/// replaces `Statistic` rather than joining it.
fn percentile(case: &'static str, statistic: &'static str, value: f64) -> Row {
    Row {
        case,
        configured_on: "ExtendedStatistic",
        patch: json!({
            "Statistic": Value::Null,
            "ExtendedStatistic": statistic,
            "Threshold": THRESHOLD,
        }),
        statistic,
        value,
    }
}

/// The state a row's folded value puts the alarm in: the base alarm compares it against
/// `THRESHOLD` with `GreaterThanThreshold` over one evaluation period.
fn expected_state(value: f64) -> &'static str {
    if value > THRESHOLD {
        "ALARM"
    } else {
        "OK"
    }
}

/// The `StateReasonData` of a described alarm, parsed.
fn reason_data(case: &str, alarm: &Value) -> Value {
    let text = alarm
        .get("StateReasonData")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a StateReasonData member, got {alarm}"));
    serde_json::from_str(text)
        .unwrap_or_else(|_| panic!("case {case:?}: StateReasonData must be JSON, got {text:?}"))
}

#[tokio::test]
async fn an_evaluated_reason_document_names_the_statistic_it_folded_the_window_by() {
    // The five names the `Statistic` enum declares
    // (`smithy_query(query="shape",shape="Statistic")`), each folding the same three published
    // values to a value of its own, and the percentile form of the other member across the
    // published range "between p0.0 and p100"
    // (`smithy_query(query="doc",shape="MetricAlarm",member="ExtendedStatistic")`) — both
    // bounds, the middle, and a fractional name near the upper bound. The percentiles are taken
    // by nearest rank over the three published values.
    let rows: Vec<Row> = vec![
        basic("the sample count of the window", "SampleCount", 3.0),
        basic("the average of the window", "Average", 6.0),
        basic("the sum of the window", "Sum", 18.0),
        basic("the smallest value in the window", "Minimum", 2.0),
        basic("the largest value in the window", "Maximum", 12.0),
        percentile("the lower bound of the percentile range", "p0.0", 2.0),
        percentile("the median of the window", "p50", 4.0),
        percentile("a percentile the issue cited", "p90", 12.0),
        percentile("a fractional percentile near the upper bound", "p99.9", 12.0),
        percentile("the upper bound of the percentile range", "p100", 12.0),
    ];

    // Every row's alarm watches its own series (its `DomainName` dimension is its own name), so
    // all of them are configured on ONE emulator and the evaluation delay is waited out once.
    let router = build_router();
    let published: Vec<_> = PUBLISHED.iter().map(|value| datum(*value, 0.0)).collect();
    let mut names: Vec<String> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let name = format!("folded-{index}");
        ok(&router, "PutMetricAlarm", &patched(&name, &row.patch)).await;
        publish(&router, &name, &published).await;
        names.push(name);
    }
    let evaluated_after = now_secs();
    wait_for_evaluation();

    for (row, name) in rows.iter().zip(&names) {
        let case = row.case;
        let described = ok(&router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
        let reported = &described["MetricAlarms"][0];
        let state = expected_state(row.value);
        assert_eq!(
            reported.get("StateValue").and_then(Value::as_str),
            Some(state),
            "case {case:?}: {} folds the window to {}, so the alarm must report {state}, got \
             {reported}",
            row.statistic,
            row.value
        );

        let document = reason_data(case, reported);
        // The statistic is carried by the member the alarm is DEFINED on, and by that member
        // alone: a percentile is not a value the basic-statistic member can hold.
        assert_keyed(case, row.configured_on, row.statistic, &document);
        assert_eq!(
            document.get("period").and_then(Value::as_f64),
            Some(PERIOD_SECS),
            "case {case:?}: expected the document to name the graded period, got {document}"
        );
        assert_eq!(
            document.get("threshold").and_then(Value::as_f64),
            Some(THRESHOLD),
            "case {case:?}: expected the document to name the threshold, got {document}"
        );

        // The window the state was decided over: the one value this statistic folded it to.
        let recent: Vec<f64> = document
            .get("recentDatapoints")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected recentDatapoints, got {document}")
            })
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        assert_eq!(
            recent,
            vec![row.value],
            "case {case:?}: expected the window the evaluation had to be {}, got {document}",
            row.value
        );

        // The datapoints the verdict rests on, each with the instant of its window and how many
        // observations that window held.
        let evaluated = document
            .get("evaluatedDatapoints")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            evaluated.len(),
            1,
            "case {case:?}: one evaluation period decides on one datapoint, got {document}"
        );
        let entry = &evaluated[0];
        assert_eq!(
            entry.get("value").and_then(Value::as_f64),
            Some(row.value),
            "case {case:?}: expected the verdict to rest on {}, got {document}",
            row.value
        );
        assert_eq!(
            entry.get("sampleCount").and_then(Value::as_f64),
            Some(OBSERVATIONS),
            "case {case:?}: expected the observations the window held, got {document}"
        );
        let instant = entry
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(document_instant_secs)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a document instant on the datapoint, got {document}")
            });
        assert!(
            instant.rem_euclid(PERIOD_SECS).abs() <= f64::EPSILON,
            "case {case:?}: a graded datapoint is stamped at the start of its {PERIOD_SECS}-second \
             window, got {instant}"
        );
        let oldest = evaluated_after - EVALUATION_RANGE_PERIODS * PERIOD_SECS;
        assert!(
            (oldest..=evaluated_after + PERIOD_SECS).contains(&instant),
            "case {case:?}: a graded datapoint comes from a window the evaluation searched \
             ({oldest}..={evaluated_after}), got {instant}"
        );
    }
}

#[tokio::test]
async fn a_statistic_no_fold_describes_leaves_the_alarm_unevaluated_and_names_none() {
    // A percentile of a window CloudWatch computes no percentile over: "Percentile statistics
    // are not available for metrics when any of the metric values are negative numbers."
    // (`smithy_query(query="doc",shape="GetMetricStatisticsInput",member="ExtendedStatistics")`)
    // — the statistic is one the alarm may name, so the alarm is created, but nothing folds its
    // window by it, so the alarm keeps the state its creation left it in — "the alarm state is
    // immediately set to INSUFFICIENT_DATA"
    // (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmName")`) — and reports
    // no machine-readable explanation at all rather than one naming a statistic nothing computed.
    let router = build_router();
    let name = "no-percentile-over-this-window";
    ok(
        &router,
        "PutMetricAlarm",
        &patched(
            name,
            &json!({"Statistic": Value::Null, "ExtendedStatistic": "p50"}),
        ),
    )
    .await;
    let published: Vec<_> = [-2.0, 4.0, 12.0]
        .iter()
        .map(|value| datum(*value, 0.0))
        .collect();
    publish(&router, name, &published).await;
    wait_for_evaluation();

    let described = ok(&router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
    let reported = &described["MetricAlarms"][0];
    assert_eq!(
        reported.get("StateValue").and_then(Value::as_str),
        Some("INSUFFICIENT_DATA"),
        "a statistic nothing folds leaves the alarm in the state its creation set, got {reported}"
    );
    assert_eq!(
        reported.get("StateReasonData"),
        None,
        "an unevaluated alarm reports no reason document, got {reported}"
    );
}

/// Look again until the alarm `name` reports `ALARM` with the record that explains it, or until
/// a generous deadline passes — the wait is for the CONDITION, so it does not depend on how fast
/// the host runs.
async fn until_explained(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let deadline = Instant::now() + WORK_WAIT;
    loop {
        let body = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
        let alarm = body.pointer("/MetricAlarms/0").cloned().unwrap_or(Value::Null);
        if alarm.get("StateValue").and_then(Value::as_str) == Some("ALARM") {
            if let Some(record) = alarm.get("StateReasonData").and_then(Value::as_str) {
                return record.to_string();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name:?} to reach ALARM with a reason document, got {alarm}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Assert that `document` names `statistic` under the member the model declares that KIND of
/// statistic on ([`reason_statistic_member`]), and under that member alone — the other statistic
/// member is no part of a record the one kind folded.
fn assert_keyed(case: &str, configured_on: &str, statistic: &str, document: &Value) {
    let member = reason_statistic_member(configured_on);
    assert_eq!(
        document.get(member).and_then(Value::as_str),
        Some(statistic),
        "case {case:?}: an alarm defined on {configured_on} reports its statistic under \
         {member}, got {document}"
    );
    let other = other_reason_statistic_member(configured_on);
    assert!(
        document.get(other).is_none(),
        "case {case:?}: the statistic is reported under one member only, got {document}"
    );
}

#[tokio::test]
async fn every_read_path_keys_the_statistic_in_the_one_slot_a_decision_record_keeps() {
    // The rows differ along the member the statistic arrives on and along the statistic itself,
    // over a look-back the series held NOTHING over — the state is decided by the missing-data
    // treatment, so every row's record reports an empty window and rests on no measurement, and
    // what the record still has to say is WHICH statistic the evaluation folded by.
    let rows = [
        ("a percentile", "ExtendedStatistic", "p90"),
        ("a mid percentile", "ExtendedStatistic", "p50"),
        ("a fractional percentile", "ExtendedStatistic", "p99.9"),
        ("the upper bound of the percentile range", "ExtendedStatistic", "p100"),
        ("a basic statistic", "Statistic", "Maximum"),
        ("the mean", "Statistic", "Average"),
        ("the sample count", "Statistic", "SampleCount"),
    ];

    // Every row watches a series of its own, so the rows share one emulator and each row's
    // evaluation is waited out by polling for its own record.
    let router = build_router();
    let mut configured: Vec<(String, Value)> = Vec::with_capacity(rows.len());
    for (index, (_, configured_on, statistic)) in rows.iter().enumerate() {
        let name = format!("keyed-{index}");
        let mut patch = json!({
            "Statistic": Value::Null,
            "Period": 60,
            "EvaluationPeriods": 3,
            "TreatMissingData": "breaching",
        });
        patch[*configured_on] = json!(statistic);
        let request = patched(&name, &patch);
        ok(&router, "PutMetricAlarm", &request).await;
        configured.push((name, request));
    }

    for ((case, configured_on, statistic), (name, request)) in rows.iter().zip(&configured) {
        let raw = until_explained(&router, case, name).await;
        let document: Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("case {case:?}: the record is not JSON: {error}"));
        assert_keyed(case, configured_on, statistic, &document);

        // The metric-scoped read serves the same document for the same alarm, so it keys the
        // statistic the same way.
        let mut for_metric_request = json!({
            "Namespace": request["Namespace"].clone(),
            "MetricName": request["MetricName"].clone(),
            "Dimensions": request["Dimensions"].clone(),
            "Period": request["Period"].clone(),
        });
        for_metric_request[*configured_on] = json!(statistic);
        let for_metric = ok(&router, "DescribeAlarmsForMetric", &for_metric_request).await;
        let served = for_metric
            .pointer("/MetricAlarms/0/StateReasonData")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected the alarm, got {for_metric}"));
        assert_eq!(
            served, raw,
            "case {case:?}: the metric-scoped read serves the record the evaluation stored, got \
             {for_metric}"
        );

        // …and so does the state-transition history item that embeds it.
        let history = ok(
            &router,
            "DescribeAlarmHistory",
            &json!({"AlarmName": name, "HistoryItemType": "StateUpdate"}),
        )
        .await;
        let item = history
            .pointer("/AlarmHistoryItems/0/HistoryData")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a transition item, got {history}"));
        let recorded: Value = serde_json::from_str(item)
            .unwrap_or_else(|error| panic!("case {case:?}: HistoryData is not JSON: {error}"));
        let embedded = recorded
            .pointer("/newState/stateReasonData")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected the embedded record, got {item}"));
        assert_keyed(case, configured_on, statistic, &embedded);
    }
}
