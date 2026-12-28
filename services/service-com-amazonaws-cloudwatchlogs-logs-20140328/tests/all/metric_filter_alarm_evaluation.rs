// SPDX-License-Identifier: CC0-1.0

//! A METRIC ALARM over the series a metric filter feeds, driven by what `PutLogEvents` ingests,
//! with CloudWatch mounted beside this service on the same engine.
//!
//! The RULE under test: **a datapoint a metric filter extracts from an ingested log event is a
//! datapoint of the series its `metricTransformations` entry names like any other, so a metric
//! alarm over that series is evaluated against it — the alarm's `Statistic` over its `Period`,
//! compared with its `Threshold` in the direction its `ComparisonOperator` names, decided by its
//! `DatapointsToAlarm`-out-of-`EvaluationPeriods` predicate — and the evaluation that moves the
//! alarm out of the state a create left it in records that move as a `StateUpdate` history item
//! whose `HistoryData` names the state it left under `oldState.stateValue` and the state it
//! reached under `newState.stateValue`.** CloudWatch draws no distinction between a datapoint a
//! client published and one a metric filter produced: both are read from the same store the
//! alarm evaluator grades and `GetMetricStatistics` answers from, so the two views of a series
//! can never contradict each other.
//!
//! The reported case deployed a log group, a metric filter counting a structured line and an
//! alarm over the metric that filter publishes, saw `GetMetricStatistics` report `Sum >= 1` for
//! the series and then found `DescribeAlarms` still reporting `INSUFFICIENT_DATA` with no
//! `StateUpdate` item for the alarm — a series the metric reader saw and the evaluator did not.
//! That is one row of the table below.
//!
//! The rows differ along what the rule generalises over rather than restating that one estate:
//! the FORM of the `filterPattern` (a JSON pattern over a text member, an unstructured term, a
//! JSON pattern plus a selector, a space-delimited field list), the FORM of the `metricValue`
//! (a literal, a JSON selector, a positional field), whether the transformation declares a
//! `unit`, a `defaultValue` or `dimensions` (and so whether the alarm names a dimension set at
//! all), the `Statistic` the alarm folds its period with, the direction of its
//! `ComparisonOperator`, the `Threshold` spelled as an integer and as a fraction, how many of
//! the ingested events the pattern selects — and the state the row's own values put the alarm
//! in, so a row whose datapoints do NOT cross the threshold settles in `OK` rather than in the
//! `ALARM` every other row reaches. Every expected aggregate is computed from the row's own
//! messages.
//!
//! Nothing is waited out: every row's estate is stood up first, and each alarm is then polled
//! for the state its series implies until a generous deadline passes. The deadline is not a
//! limit any row tests — it is only the point at which a transition that is not coming becomes
//! a failure rather than a hang. A row's events are stamped into a period that has already
//! closed, and the row publishes its batch again whenever the clock enters a period it has not
//! published into, so the state it waits for is one the evaluator can reach whenever it looks —
//! never one that depends on the poll arriving inside a particular minute.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::harness::now_ms;
use crate::subscription_fan_out::Emulator;

/// The `StateValue` values this suite reads, as the model's `StateValue` enum spells them
/// (`smithy_query(query="shape",shape="StateValue")`): the state a create leaves a metric alarm
/// in ("the alarm state is immediately set to INSUFFICIENT_DATA", `PutMetricAlarm`), and the two
/// an evaluation over real datapoints can reach.
const STATE_INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";
const STATE_ALARM: &str = "ALARM";
const STATE_OK: &str = "OK";

/// The `HistoryItemType` a state change is recorded under
/// (`smithy_query(query="shape",shape="HistoryItemType")`).
const STATE_UPDATE: &str = "StateUpdate";

/// The alarm's period in seconds, how many of those periods one evaluation grades, and how many
/// of them have to breach: one period and one breaching datapoint, so the window a row's own
/// events land in is the window its alarm is decided on. 60 is the shortest regular cadence
/// `PutMetricAlarmInput$Period` admits ("Valid values are 10, 20, 30, and any multiple of 60").
const ALARM_PERIOD: i64 = 60;
const EVALUATION_PERIODS: i64 = 1;
const DATAPOINTS_TO_ALARM: i64 = 1;

/// The `TreatMissingData` every row configures: the documented default, under which a window
/// that holds no datapoint is left out of the evaluation altogether
/// (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="TreatMissingData")`). So an
/// alarm whose series is still empty stays in the state its create left it in, and the FIRST
/// state change every row observes is the one its own extracted datapoints drove.
const TREAT_MISSING_DATA: &str = "missing";

/// How long a row keeps looking for the state its series implies, and how often it looks again.
///
/// Generous on purpose and never measured: what a row asserts is WHICH state the alarm reached,
/// never how long it took. The first evaluation of a written alarm is owed a span after the
/// write, so this deadline only bounds a transition that is not coming.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How far either side of the ingested events a row reads the series over, in seconds, and the
/// width of the one window it reads it in: wide enough that every datapoint the row published
/// falls in one window whichever minute the host's clock was in.
const READ_MARGIN_SECS: f64 = 3_600.0;
const READ_PERIOD_SECS: i64 = 7_200;

/// How close two aggregates have to be to count as the same number: the values are small decimal
/// sums folded through JSON, so they are compared with a tolerance rather than bit for bit.
const TOLERANCE: f64 = 1e-9;

/// One row: the metric filter to store, the events to ingest, the alarm to put over the series
/// that filter feeds, and what the two must then agree on.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The filter's `filterPattern`.
    pattern: &'static str,
    /// The transformation's `metricValue`.
    metric_value: &'static str,
    /// The transformation's `unit`, where the row declares one.
    unit: Option<&'static str>,
    /// The transformation's `defaultValue`, where the row declares one.
    default_value: Option<f64>,
    /// The transformation's `dimensions`, as `(name, selector)` pairs.
    dimensions: &'static [(&'static str, &'static str)],
    /// The dimension set the alarm watches and the metric read asks over, as `(name, value)`
    /// pairs — one series of the ones the transformation publishes.
    watched: &'static [(&'static str, &'static str)],
    /// The messages ingested, in one batch.
    messages: &'static [&'static str],
    /// The alarm's `Statistic`.
    statistic: &'static str,
    /// The alarm's `ComparisonOperator`.
    comparison: &'static str,
    /// The alarm's `Threshold`, spelled as the row states it.
    threshold: Value,
    /// The `Sum` of the datapoints the ingest publishes into the watched series, computed from
    /// this row's own messages.
    expected_sum: f64,
    /// The state the row's own values put the alarm in.
    expected_state: &'static str,
}

/// The `metricTransformations` entry one row declares.
fn transformation(row: &Row, namespace: &str, metric: &str) -> Value {
    let mut entry = json!({
        "metricName": metric,
        "metricNamespace": namespace,
        "metricValue": row.metric_value,
    });
    if !row.dimensions.is_empty() {
        let mut declared = Map::new();
        for (name, selector) in row.dimensions {
            declared.insert((*name).to_string(), json!(selector));
        }
        entry["dimensions"] = Value::Object(declared);
    }
    if let Some(unit) = row.unit {
        entry["unit"] = json!(unit);
    }
    if let Some(default_value) = row.default_value {
        entry["defaultValue"] = json!(default_value);
    }
    entry
}

/// A dimension set as CloudWatch's own `Dimension` members spell one.
fn dimensions_of(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(name, value)| json!({"Name": name, "Value": value}))
            .collect(),
    )
}

/// The `Sum` of every datapoint CloudWatch reports for one series over a window holding all of a
/// row's ingest, or `None` when the series holds nothing at all.
///
/// Read with no `Unit`, so every unit the series carries is counted: "If you omit Unit, all data
/// that was collected with any unit is returned"
/// (`smithy_query(query="doc",shape="GetMetricStatisticsInput",member="Unit")`).
async fn published_sum(
    emulator: &Emulator,
    case: &str,
    namespace: &str,
    metric: &str,
    watched: &[(&str, &str)],
    at_ms: i64,
) -> Option<f64> {
    let at_secs = at_ms as f64 / 1_000.0;
    let mut request = Map::new();
    request.insert("Namespace".to_string(), json!(namespace));
    request.insert("MetricName".to_string(), json!(metric));
    if !watched.is_empty() {
        request.insert("Dimensions".to_string(), dimensions_of(watched));
    }
    request.insert("StartTime".to_string(), json!(at_secs - READ_MARGIN_SECS));
    request.insert("EndTime".to_string(), json!(at_secs + READ_MARGIN_SECS));
    request.insert("Period".to_string(), json!(READ_PERIOD_SECS));
    request.insert("Statistics".to_string(), json!(["Sum"]));
    let reported = emulator
        .cloudwatch(case, "GetMetricStatistics", &Value::Object(request))
        .await;
    let datapoints = reported["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if datapoints.is_empty() {
        return None;
    }
    let mut total = 0.0;
    for datapoint in &datapoints {
        total += datapoint["Sum"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: every datapoint carries a numeric Sum, got {datapoint}")
        });
    }
    Some(total)
}

/// The log group row `index` ingests into.
fn group_name(index: usize) -> String {
    format!("/metric-filter-alarm/{index}")
}

/// The timestamp a row's batch is stamped with: one alarm period behind the clock, so the period
/// those events fall in has ALREADY CLOSED by the time the alarm is evaluated.
///
/// An evaluation grades the newest period that has closed — the period the clock is in is still
/// being published into — so a batch stamped at the current instant is graded by an evaluation
/// running in the NEXT period and by none after that, one graded period being all this alarm
/// asks for. Stamping a period back puts the batch in a period that is already closed, so the
/// first evaluation the write owes grades it: no row waits for a clock boundary, and none of
/// them has to reach its poll inside one.
fn graded_stamp_ms() -> i64 {
    now_ms() - ALARM_PERIOD * 1_000
}

/// Which period of the alarm's grid `at_ms` falls in, as a count of whole periods — what tells a
/// batch about to be published from one already published into that same period.
fn period_of(at_ms: i64) -> i64 {
    at_ms.div_euclid(ALARM_PERIOD * 1_000)
}

/// Ingest one row's lines as a single batch stamped at `at_ms`: the one publish this suite makes
/// into the period that stamp falls in.
async fn ingest(emulator: &Emulator, index: usize, row: &Row, at_ms: i64) {
    let events: Vec<Value> = row
        .messages
        .iter()
        .map(|message| json!({"timestamp": at_ms, "message": message}))
        .collect();
    emulator
        .logs(
            row.case,
            "PutLogEvents",
            &json!({
                "logGroupName": group_name(index),
                "logStreamName": "events",
                "logEvents": events,
            }),
        )
        .await;
}

/// Look at `DescribeAlarms` until the alarm reports `wanted`, returning the entry that does.
///
/// The alarm is read the way the reported case read it — by name, with no `AlarmTypes` — so a
/// listing that does not hold it is a failure here as it was there.
///
/// A graded period is a period of the CLOCK, so the period a row published into stops being one
/// an evaluation grades as soon as the clock has moved past it: a row keeps its series published
/// while it waits, ingesting its own batch again whenever the clock has entered a period it has
/// not published into yet. One batch per period, so every period the alarm can grade holds
/// exactly the datapoints this row's own messages imply and its verdict stays its own — which is
/// what keeps the wait independent of how long the host takes to reach it.
async fn settled_alarm(
    emulator: &Emulator,
    index: usize,
    row: &Row,
    wanted: &str,
    published_period: &mut i64,
) -> Value {
    let case = row.case;
    let alarm = alarm_name(index);
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .cloudwatch(case, "DescribeAlarms", &json!({"AlarmNames": [&alarm]}))
            .await;
        let reported = described["MetricAlarms"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: DescribeAlarms must report the alarm {alarm:?}, got {described}"
        );
        let state = reported[0]["StateValue"].as_str().unwrap_or_default();
        if state == wanted {
            return reported[0].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the alarm to reach StateValue {wanted:?}, got {state:?} in \
             {described}"
        );
        let stamp = graded_stamp_ms();
        if period_of(stamp) != *published_period {
            ingest(emulator, index, row, stamp).await;
            *published_period = period_of(stamp);
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Every state change `DescribeAlarmHistory` records for one alarm, as the pair of state values
/// its `HistoryData` document names: `(oldState.stateValue, newState.stateValue)`.
async fn state_updates(emulator: &Emulator, case: &str, alarm: &str) -> Vec<(String, String)> {
    let history = emulator
        .cloudwatch(
            case,
            "DescribeAlarmHistory",
            &json!({"AlarmName": alarm, "HistoryItemType": STATE_UPDATE}),
        )
        .await;
    history["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            assert_eq!(
                item["HistoryItemType"].as_str(),
                Some(STATE_UPDATE),
                "case {case:?}: a history read filtered to {STATE_UPDATE} reports only those \
                 items, got {item}"
            );
            let data = item["HistoryData"].as_str().unwrap_or_default();
            let parsed: Value = serde_json::from_str(data).unwrap_or_else(|error| {
                panic!("case {case:?}: HistoryData must be a JSON document, got {data:?}: {error}")
            });
            (
                parsed["oldState"]["stateValue"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                parsed["newState"]["stateValue"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The rows this suite spans the rule with.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a JSON pattern counting a structured line, Sum over an integer threshold",
            pattern: r#"{ $.event = "order.written" }"#,
            metric_value: "1",
            unit: None,
            default_value: None,
            dimensions: &[],
            watched: &[],
            messages: &[
                r#"{"event":"order.written","id":"a"}"#,
                r#"{"event":"order.written","id":"b"}"#,
                r#"{"event":"order.written","id":"c"}"#,
                r#"{"event":"order.rejected","id":"d"}"#,
            ],
            statistic: "Sum",
            comparison: "GreaterThanThreshold",
            threshold: json!(0),
            expected_sum: 3.0,
            expected_state: STATE_ALARM,
        },
        Row {
            case: "an unstructured term, SampleCount at or above its threshold",
            pattern: "ERROR",
            metric_value: "1",
            unit: Some("Count"),
            default_value: None,
            dimensions: &[],
            watched: &[],
            messages: &[
                r#"{"service":"billing","msg":"ERROR boom"}"#,
                r#"{"service":"billing","msg":"ERROR again"}"#,
                r#"{"service":"billing","msg":"INFO fine"}"#,
            ],
            statistic: "SampleCount",
            comparison: "GreaterThanOrEqualToThreshold",
            threshold: json!(2),
            expected_sum: 2.0,
            expected_state: STATE_ALARM,
        },
        Row {
            case: "a JSON selector as the metric value, Maximum over a fractional threshold",
            pattern: r#"{ $.level = "warn" }"#,
            metric_value: "$.latency",
            unit: Some("Milliseconds"),
            default_value: None,
            dimensions: &[],
            watched: &[],
            messages: &[
                r#"{"level":"warn","latency":0.25}"#,
                r#"{"level":"warn","latency":1.75}"#,
                r#"{"level":"info","latency":9000}"#,
            ],
            statistic: "Maximum",
            comparison: "GreaterThanThreshold",
            threshold: json!(1.5),
            expected_sum: 2.0,
            expected_state: STATE_ALARM,
        },
        Row {
            case: "the same extraction under a threshold its values do not cross settles in OK",
            pattern: r#"{ $.level = "warn" }"#,
            metric_value: "$.latency",
            unit: Some("Milliseconds"),
            default_value: None,
            dimensions: &[],
            watched: &[],
            messages: &[r#"{"level":"warn","latency":0.25}"#],
            statistic: "Maximum",
            comparison: "GreaterThanThreshold",
            threshold: json!(10),
            expected_sum: 0.25,
            expected_state: STATE_OK,
        },
        Row {
            case: "a space-delimited field as the metric value, Average below its threshold",
            pattern: "[ip, status, size]",
            metric_value: "$size",
            unit: None,
            default_value: None,
            dimensions: &[],
            watched: &[],
            messages: &["10.0.0.1 200 2", "10.0.0.2 200 4", "10.0.0.3 404"],
            statistic: "Average",
            comparison: "LessThanThreshold",
            threshold: json!(5),
            expected_sum: 6.0,
            expected_state: STATE_ALARM,
        },
        Row {
            case: "a dimensioned transformation, the alarm watching one of its series",
            pattern: r#"{ $.status = "fail" }"#,
            metric_value: "1",
            unit: None,
            default_value: None,
            dimensions: &[("Service", "$.service")],
            watched: &[("Service", "checkout")],
            messages: &[
                r#"{"service":"checkout","status":"fail"}"#,
                r#"{"service":"checkout","status":"fail"}"#,
                r#"{"service":"search","status":"fail"}"#,
                r#"{"service":"checkout","status":"ok"}"#,
            ],
            statistic: "Sum",
            comparison: "GreaterThanThreshold",
            threshold: json!(1),
            expected_sum: 2.0,
            expected_state: STATE_ALARM,
        },
        Row {
            case: "a defaultValue published for events the pattern misses",
            pattern: r#"{ $.status = "fail" }"#,
            metric_value: "1",
            unit: None,
            default_value: Some(5.0),
            dimensions: &[],
            watched: &[],
            messages: &[r#"{"status":"ok"}"#, r#"{"status":"ok"}"#],
            statistic: "Sum",
            comparison: "GreaterThanThreshold",
            threshold: json!(9),
            expected_sum: 10.0,
            expected_state: STATE_ALARM,
        },
    ]
}

/// A metric filter's own datapoints decide the alarm over the series it feeds, and the move is
/// recorded as the state change it is.
#[tokio::test]
async fn an_extracted_datapoint_drives_the_alarm_over_the_series_it_feeds() {
    let emulator = Emulator::new();
    let rows = rows();
    let at = graded_stamp_ms();
    // The period each row has published its batch into, so no second batch lands in a period
    // that already holds one.
    let mut published_period: Vec<i64> = vec![period_of(at); rows.len()];

    // Every row's estate is stood up first — group, stream, filter, alarm, ingest — so the
    // evaluations the clock owes them all run while this loop is still going, and each row is
    // then polled for what its own series implies.
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let group = group_name(index);
        let namespace = format!("MetricFilterAlarm{index}");
        emulator
            .logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;
        emulator
            .logs(
                case,
                "CreateLogStream",
                &json!({"logGroupName": &group, "logStreamName": "events"}),
            )
            .await;
        emulator
            .logs(
                case,
                "PutMetricFilter",
                &json!({
                    "logGroupName": &group,
                    "filterName": "extract",
                    "filterPattern": row.pattern,
                    "metricTransformations": [transformation(row, &namespace, metric_name())],
                }),
            )
            .await;

        let mut alarm = json!({
            "AlarmName": alarm_name(index),
            "Namespace": &namespace,
            "MetricName": metric_name(),
            "Statistic": row.statistic,
            "Period": ALARM_PERIOD,
            "EvaluationPeriods": EVALUATION_PERIODS,
            "DatapointsToAlarm": DATAPOINTS_TO_ALARM,
            "Threshold": row.threshold.clone(),
            "ComparisonOperator": row.comparison,
            "TreatMissingData": TREAT_MISSING_DATA,
            "ActionsEnabled": false,
        });
        if !row.watched.is_empty() {
            alarm["Dimensions"] = dimensions_of(row.watched);
        }
        emulator.cloudwatch(case, "PutMetricAlarm", &alarm).await;

        ingest(&emulator, index, row, at).await;
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let namespace = format!("MetricFilterAlarm{index}");
        let alarm = alarm_name(index);

        // The metric reader's view of the series the filter fed: the datapoints the row's own
        // messages imply, and nothing the row did not publish.
        let reported = published_sum(
            &emulator,
            case,
            &namespace,
            metric_name(),
            row.watched,
            at,
        )
        .await;
        let actual = reported.unwrap_or_else(|| {
            panic!(
                "case {case:?}: the filter must publish into {namespace}/{}, got no datapoint",
                metric_name()
            )
        });
        assert!(
            (actual - row.expected_sum).abs() < TOLERANCE,
            "case {case:?}: expected the series to hold Sum {}, got {actual}",
            row.expected_sum
        );

        // And the evaluator's: the same datapoints, graded into the state the row's own
        // threshold and comparison imply rather than left at the one the create set.
        let settled = settled_alarm(
            &emulator,
            index,
            row,
            row.expected_state,
            &mut published_period[index],
        )
        .await;
        assert_eq!(
            settled["StateValue"].as_str(),
            Some(row.expected_state),
            "case {case:?}: expected StateValue {:?}, got {settled}",
            row.expected_state
        );

        // The move itself, as the history records it: out of the state a create leaves an alarm
        // in and into the one its series put it in.
        let updates = state_updates(&emulator, case, &alarm).await;
        let expected = (
            STATE_INSUFFICIENT_DATA.to_string(),
            row.expected_state.to_string(),
        );
        assert!(
            updates.contains(&expected),
            "case {case:?}: expected a {STATE_UPDATE} item recording {expected:?}, got {updates:?}"
        );
    }
}

/// The metric every row's transformation publishes into, under its own namespace.
fn metric_name() -> &'static str {
    "Extracted"
}

/// The alarm name row `index` puts its alarm under.
fn alarm_name(index: usize) -> String {
    format!("metric-filter-alarm-{index}")
}
