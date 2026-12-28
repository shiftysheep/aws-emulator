// SPDX-License-Identifier: CC0-1.0

//! What a METRIC ALARM says it graded, against what the METRIC API reports for the same window of
//! the same series — where the datapoints of that series were extracted by a metric filter from
//! the log events this service ingested, with CloudWatch mounted beside it on the one engine.
//!
//! The RULE under test: **an alarm over a series a Logs metric filter feeds is evaluated from the
//! very datapoints the metric API answers from, so the two reads of that series cannot contradict
//! each other: for the period the alarm's own `StateReasonData` names under
//! `evaluatedDatapoints[].timestamp` — the period the ingested event's OWN timestamp falls in — the
//! `value` and `sampleCount` that record carries are the alarm's `Statistic` and the `SampleCount`
//! `GetMetricStatistics` reports for that same `Namespace`, `MetricName`, `Dimensions` and
//! `Period`, and the record names the `statistic`, `period` and `threshold` the alarm is configured
//! with.** The alarm's `StateValue` follows from that one number: `ALARM` where the comparison its
//! `ComparisonOperator` names holds between it and `Threshold`, `OK` where it does not.
//!
//! The reported case was the other side of that invariant: a stack's alarm over the metric an
//! `AWS::Logs::MetricFilter` publishes stayed in `INSUFFICIENT_DATA` while `GetMetricStatistics`
//! reported `Sum >= 1` for the very same series — the metric reader saw a series the evaluator did
//! not. So what this suite pins is not only that the alarm moves, which
//! `tests/all/metric_filter_alarm_evaluation.rs` covers, but that the datapoint it moved ON is the
//! datapoint the metric read returns: the same window, the same aggregate, the same sample count.
//!
//! The rows differ along what the rule generalises over rather than restating one estate: the form
//! of the `filterPattern` (a JSON pattern over a text member, one over a number, a space-delimited
//! field list), the form of the `metricValue` (a literal count, a JSON selector, a positional
//! field), whether the transformation declares a `unit`, a `defaultValue` or `dimensions` (and so
//! whether the alarm and the metric read name a dimension set at all), the `Statistic` the period is
//! folded by (each of the five basic ones), the direction of the `ComparisonOperator`, and whether
//! the aggregate crosses the `Threshold` — so a row whose datapoints do not cross it settles in `OK`
//! while the rest reach `ALARM`. Every aggregate and every sample count a row expects is computed
//! from that row's own messages.
//!
//! Nothing is waited out: every row's estate is stood up first and each alarm is then looked at
//! again until it reports the state its own series implies. The deadline below is not a span any
//! row measures — it is only the point at which a state that is not coming is a failure rather than
//! a hang. A row's events are stamped into a period that has already closed, and the row publishes
//! its batch again whenever the clock enters a period it has not published into, so the period the
//! alarm grades is always one this row's own messages decide, however long the host takes to get
//! here.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::harness::now_ms;
use crate::subscription_fan_out::Emulator;

/// The `StateValue` values this suite reads, as the model's `StateValue` enum spells them
/// (`smithy_query(query="shape",shape="StateValue")`).
const STATE_ALARM: &str = "ALARM";
const STATE_OK: &str = "OK";

/// The alarm's `Period` in seconds, how many periods one evaluation looks over and how many of them
/// have to breach: one period and one breaching datapoint, so the window a row's events land in is
/// the window its alarm is decided on. 60 is the shortest regular cadence
/// `PutMetricAlarmInput$Period` admits.
const ALARM_PERIOD: i64 = 60;
const EVALUATION_PERIODS: i64 = 1;
const DATAPOINTS_TO_ALARM: i64 = 1;

/// The `TreatMissingData` every row configures: the documented default, under which a period that
/// holds no datapoint is left out of the evaluation altogether
/// (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="TreatMissingData")`), so the state
/// every row observes is one its own extracted datapoints decided.
const TREAT_MISSING_DATA: &str = "missing";

/// The statistic a window's sample count is read under, as the `Datapoint` member carrying "the
/// number of metric values that contributed to the aggregate value of this data point"
/// (`smithy_query(query="shape",shape="Datapoint")`).
const SAMPLE_COUNT: &str = "SampleCount";

/// The same figure as one of this service's own JSON documents spells it, beside the `value` the
/// period was folded to.
const RECORD_SAMPLE_COUNT: &str = "sampleCount";

/// How long a row keeps looking for the state its series implies, and how often it looks again.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How close two aggregates have to be to count as the same number: the values travel as JSON
/// doubles, so they are compared with a tolerance rather than bit for bit.
const TOLERANCE: f64 = 1e-9;

/// The pattern every instant inside one of this service's JSON documents is written with — a
/// three-digit millisecond field and a numeric UTC offset, as `StateReasonData`'s own instants carry
/// — read here the way a consumer of the document reads it.
const DOCUMENT_INSTANT: &str = "%Y-%m-%dT%H:%M:%S%.3f%z";

/// One row: the filter to store, the events to ingest, the alarm to put over the series that filter
/// feeds, and what both reads of that series must then report.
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
    /// The dimension set the alarm watches and the metric read asks over, as `(name, value)` pairs.
    watched: &'static [(&'static str, &'static str)],
    /// The messages ingested, in one batch, all stamped into one period.
    messages: &'static [&'static str],
    /// The alarm's `Statistic`, the fold both reads of the window must agree on.
    statistic: &'static str,
    /// The alarm's `ComparisonOperator`.
    comparison: &'static str,
    /// The alarm's `Threshold`.
    threshold: f64,
    /// What `statistic` is over the window, computed from this row's own messages.
    expected_value: f64,
    /// How many values the window holds, computed from this row's own messages.
    expected_sample_count: f64,
    /// The state the row's own aggregate and threshold put the alarm in.
    expected_state: &'static str,
}

/// The rows this suite spans the rule with.
const ROWS: &[Row] = &[
    Row {
        case: "a counted JSON match folded by Sum over a zero threshold",
        pattern: r#"{ $.event = "document.indexed" }"#,
        metric_value: "1",
        unit: None,
        default_value: None,
        dimensions: &[],
        watched: &[],
        messages: &[
            r#"{"event":"document.indexed","key":"a"}"#,
            r#"{"event":"document.indexed","key":"b"}"#,
            r#"{"event":"document.rejected","key":"c"}"#,
        ],
        statistic: "Sum",
        comparison: "GreaterThanThreshold",
        threshold: 0.0,
        // Each of the two matching lines publishes its `metricValue`; the third matches nothing and
        // the transformation declares no `defaultValue`, so it publishes nothing at all.
        expected_value: 2.0,
        expected_sample_count: 2.0,
        expected_state: STATE_ALARM,
    },
    Row {
        case: "a JSON selector folded by Maximum, with a unit declared",
        pattern: "{ $.latency > 0 }",
        metric_value: "$.latency",
        unit: Some("Milliseconds"),
        default_value: None,
        dimensions: &[],
        watched: &[],
        messages: &[
            r#"{"latency":120.5}"#,
            r#"{"latency":300}"#,
            r#"{"latency":0}"#,
        ],
        statistic: "Maximum",
        comparison: "GreaterThanOrEqualToThreshold",
        threshold: 300.0,
        expected_value: 300.0,
        expected_sample_count: 2.0,
        expected_state: STATE_ALARM,
    },
    Row {
        case: "a space-delimited field folded by Minimum under its threshold",
        pattern: "[ip, status, size]",
        metric_value: "$size",
        unit: Some("Bytes"),
        default_value: None,
        dimensions: &[],
        watched: &[],
        messages: &["10.0.0.1 500 2048", "10.0.0.2 200 512", "10.0.0.3 404"],
        statistic: "Minimum",
        comparison: "LessThanThreshold",
        threshold: 1_000.0,
        expected_value: 512.0,
        expected_sample_count: 2.0,
        expected_state: STATE_ALARM,
    },
    Row {
        case: "the same extraction folded by Average under a threshold it does not cross",
        pattern: "[ip, status, size]",
        metric_value: "$size",
        unit: None,
        default_value: None,
        dimensions: &[],
        watched: &[],
        messages: &["10.0.0.1 200 2", "10.0.0.2 200 4"],
        statistic: "Average",
        comparison: "GreaterThanThreshold",
        threshold: 10.0,
        expected_value: 3.0,
        expected_sample_count: 2.0,
        expected_state: STATE_OK,
    },
    Row {
        case: "a dimensioned transformation counted by SampleCount, the alarm on one of its series",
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
        statistic: SAMPLE_COUNT,
        comparison: "GreaterThanOrEqualToThreshold",
        threshold: 2.0,
        // Only the two matching checkout lines land in the watched series.
        expected_value: 2.0,
        expected_sample_count: 2.0,
        expected_state: STATE_ALARM,
    },
    Row {
        case: "a defaultValue published for the lines the pattern misses, folded by Sum",
        pattern: r#"{ $.status = "fail" }"#,
        metric_value: "1",
        unit: Some("Count"),
        default_value: Some(5.0),
        dimensions: &[],
        watched: &[],
        messages: &[r#"{"status":"ok"}"#, r#"{"status":"fail"}"#],
        statistic: "Sum",
        comparison: "GreaterThanThreshold",
        threshold: 5.0,
        // The missed line publishes the default value and the matching one its metric value.
        expected_value: 6.0,
        expected_sample_count: 2.0,
        expected_state: STATE_ALARM,
    },
];

/// The metric every row's transformation publishes into, under its own namespace.
const METRIC: &str = "Extracted";

/// The log group row `index` ingests into.
fn group_name(index: usize) -> String {
    format!("/metric-filter-graded-window/{index}")
}

/// The namespace row `index` publishes into, so one row's series is that row's alone.
fn namespace(index: usize) -> String {
    format!("MetricFilterGradedWindow{index}")
}

/// The alarm row `index` puts over its series.
fn alarm_name(index: usize) -> String {
    format!("metric-filter-graded-window-{index}")
}

/// The `metricTransformations` entry one row declares.
fn transformation(row: &Row, namespace: &str) -> Value {
    let mut entry = json!({
        "metricName": METRIC,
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

/// Stand up one row: the group and stream, the filter whose matches publish the series, the alarm
/// over that series, and the row's lines ingested as one batch stamped at `at_ms`.
async fn stand_up(emulator: &Emulator, index: usize, row: &Row, at_ms: i64) {
    let case = row.case;
    let group = group_name(index);
    let namespace = namespace(index);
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
                "metricTransformations": [transformation(row, &namespace)],
            }),
        )
        .await;

    let mut alarm = json!({
        "AlarmName": alarm_name(index),
        "Namespace": &namespace,
        "MetricName": METRIC,
        "Statistic": row.statistic,
        "Period": ALARM_PERIOD,
        "EvaluationPeriods": EVALUATION_PERIODS,
        "DatapointsToAlarm": DATAPOINTS_TO_ALARM,
        "Threshold": row.threshold,
        "ComparisonOperator": row.comparison,
        "TreatMissingData": TREAT_MISSING_DATA,
        "ActionsEnabled": false,
    });
    if !row.watched.is_empty() {
        alarm["Dimensions"] = dimensions_of(row.watched);
    }
    emulator.cloudwatch(case, "PutMetricAlarm", &alarm).await;

    ingest(emulator, index, row, at_ms).await;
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

/// The instant the period `period_index` begins at, in epoch seconds: the time stamp the
/// datapoint aggregated out of that period carries, in both reads of the series.
fn window_start_of(period_index: i64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let period = ALARM_PERIOD as f64;
    #[allow(clippy::cast_precision_loss)]
    let start = period_index as f64;
    start * period
}

/// Ingest one row's lines as a single batch stamped at `at_ms`: the one publish this suite makes
/// into the period that stamp falls in, so that period holds exactly this row's own datapoints.
async fn ingest(emulator: &Emulator, index: usize, row: &Row, at_ms: i64) {
    let case = row.case;
    let events: Vec<Value> = row
        .messages
        .iter()
        .map(|message| json!({"timestamp": at_ms, "message": message}))
        .collect();
    let accepted = emulator
        .logs(
            case,
            "PutLogEvents",
            &json!({
                "logGroupName": group_name(index),
                "logStreamName": "events",
                "logEvents": events,
            }),
        )
        .await;
    assert!(
        accepted.get("rejectedLogEventsInfo").is_none(),
        "case {case:?}: the batch must be accepted whole, got {accepted}"
    );
}

/// Look at `DescribeAlarms` until the alarm reports `wanted`, returning the entry that does.
///
/// A graded period is a period of the CLOCK, so the period a row published into stops being one
/// an evaluation grades as soon as the clock has moved past it: a row keeps its series published
/// while it waits, ingesting its own batch again whenever the clock has entered a period it has
/// not published into yet, and every period it published into is one the row's own messages
/// decide. One batch per period, so the window the alarm grades holds exactly the datapoints
/// this row implies whichever of them it is — which keeps the wait independent of how long the
/// host takes to reach it.
async fn settled_alarm(
    emulator: &Emulator,
    index: usize,
    row: &Row,
    wanted: &str,
    published: &mut Vec<i64>,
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
        if !published.contains(&period_of(stamp)) {
            ingest(emulator, index, row, stamp).await;
            published.push(period_of(stamp));
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The one datapoint `GetMetricStatistics` reports for the window `[start_secs, start_secs +
/// ALARM_PERIOD)` of one row's series, read with the row's own statistic and the sample count
/// beside it.
async fn reported_datapoint(
    emulator: &Emulator,
    row: &Row,
    namespace: &str,
    start_secs: f64,
) -> Value {
    let case = row.case;
    #[allow(clippy::cast_precision_loss)]
    let period = ALARM_PERIOD as f64;
    let mut statistics = vec![row.statistic];
    if row.statistic != SAMPLE_COUNT {
        statistics.push(SAMPLE_COUNT);
    }
    let mut request = Map::new();
    request.insert("Namespace".to_string(), json!(namespace));
    request.insert("MetricName".to_string(), json!(METRIC));
    if !row.watched.is_empty() {
        request.insert("Dimensions".to_string(), dimensions_of(row.watched));
    }
    request.insert("StartTime".to_string(), json!(start_secs));
    request.insert("EndTime".to_string(), json!(start_secs + period));
    request.insert("Period".to_string(), json!(ALARM_PERIOD));
    request.insert("Statistics".to_string(), json!(statistics));
    let answered = emulator
        .cloudwatch(case, "GetMetricStatistics", &Value::Object(request))
        .await;
    let datapoints = answered["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        datapoints.len(),
        1,
        "case {case:?}: the window the alarm graded holds exactly one datapoint of the series, \
         got {answered}"
    );
    datapoints[0].clone()
}

/// The epoch second `instant` names, read as the document form every instant inside one of this
/// service's JSON documents is written with.
fn document_second(case: &str, instant: &str) -> f64 {
    let parsed = chrono::DateTime::parse_from_str(instant, DOCUMENT_INSTANT).unwrap_or_else(
        |error| {
            panic!(
                "case {case:?}: a record's instant is written as {DOCUMENT_INSTANT:?}, got \
                 {instant:?}: {error}"
            )
        },
    );
    #[allow(clippy::cast_precision_loss)]
    let seconds = parsed.timestamp() as f64;
    seconds
}

/// A numeric member of a document under test, named in the failure when it is not one.
fn number(case: &str, document: &Value, member: &str) -> f64 {
    document[member].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be a number, got {document}")
    })
}

/// The period an alarm graded is the period the ingested events' own timestamp falls in, and the
/// aggregate and sample count its record carries for that period are the ones the metric API
/// reports for the very same window of the very same series.
#[tokio::test]
async fn an_alarms_graded_window_is_the_window_the_metric_read_reports() {
    let emulator = Emulator::new();
    // One instant for every row, a period behind the clock, so the period those events fall in is
    // one that has already closed: the period a datapoint belongs to is decided by the event's
    // own stamp, and a closed period is one the first evaluation already grades.
    let at_ms = graded_stamp_ms();
    #[allow(clippy::cast_precision_loss)]
    let period = ALARM_PERIOD as f64;
    // The periods each row has published its batch into, newest last: the row republishes into a
    // period it has not published into while it waits, so every one of them holds exactly that
    // row's own datapoints and the alarm's graded period is one of them.
    let mut published: Vec<Vec<i64>> = ROWS.iter().map(|_| vec![period_of(at_ms)]).collect();

    // Every row's estate is stood up first, so the evaluations the clock owes them all run while
    // this loop is still going.
    for (index, row) in ROWS.iter().enumerate() {
        stand_up(&emulator, index, row, at_ms).await;
    }

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let namespace = namespace(index);
        let settled = settled_alarm(
            &emulator,
            index,
            row,
            row.expected_state,
            &mut published[index],
        )
        .await;

        // What the alarm says it graded: the record of its own decision.
        let raw = settled["StateReasonData"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: an evaluated alarm reports a StateReasonData, got {settled}")
        });
        let record: Value = serde_json::from_str(raw).unwrap_or_else(|error| {
            panic!("case {case:?}: StateReasonData is a JSON document, got {raw:?}: {error}")
        });
        assert_eq!(
            record["statistic"].as_str(),
            Some(row.statistic),
            "case {case:?}: the record names the statistic the alarm folds its period by, got \
             {record}"
        );
        assert!(
            (number(case, &record, "period") - period).abs() < TOLERANCE,
            "case {case:?}: the record names the alarm's own Period {ALARM_PERIOD}, got {record}"
        );
        assert!(
            (number(case, &record, "threshold") - row.threshold).abs() < TOLERANCE,
            "case {case:?}: the record names the alarm's own Threshold {}, got {record}",
            row.threshold
        );
        let recent = record["recentDatapoints"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            recent.len(),
            1,
            "case {case:?}: one evaluated period holds one value, got {record}"
        );

        let evaluated = record["evaluatedDatapoints"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            evaluated.len(),
            1,
            "case {case:?}: the verdict rests on the one period the row published into, got \
             {record}"
        );
        let graded = &evaluated[0];
        let graded_at = document_second(
            case,
            graded["timestamp"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a graded period names its own start, got {graded}")
            }),
        );
        let expected_windows: Vec<f64> = published[index]
            .iter()
            .map(|period_index| window_start_of(*period_index))
            .collect();
        assert!(
            expected_windows
                .iter()
                .any(|start| (graded_at - start).abs() < TOLERANCE),
            "case {case:?}: the graded period is one the events' own timestamps fall in \
             ({expected_windows:?}), got {graded_at}"
        );
        let graded_value = number(case, graded, "value");
        let graded_samples = number(case, graded, RECORD_SAMPLE_COUNT);
        assert!(
            (graded_value - row.expected_value).abs() < TOLERANCE,
            "case {case:?}: expected the alarm to grade {} {}, got {graded_value}",
            row.statistic,
            row.expected_value
        );
        assert!(
            (graded_samples - row.expected_sample_count).abs() < TOLERANCE,
            "case {case:?}: expected the graded period to hold {} values, got {graded_samples}",
            row.expected_sample_count
        );

        // And what the metric API reports for that same window of that same series: the same
        // number, folded the same way, over the same count of values.
        let datapoint = reported_datapoint(&emulator, row, &namespace, graded_at).await;
        let reported_value = number(case, &datapoint, row.statistic);
        let reported_samples = number(case, &datapoint, SAMPLE_COUNT);
        assert!(
            (reported_value - graded_value).abs() < TOLERANCE,
            "case {case:?}: the alarm graded {} {graded_value} over the window starting \
             {graded_at}, so GetMetricStatistics must report the same, got {datapoint}",
            row.statistic
        );
        assert!(
            (reported_samples - graded_samples).abs() < TOLERANCE,
            "case {case:?}: the alarm graded {graded_samples} values over the window starting \
             {graded_at}, so GetMetricStatistics must report the same SampleCount, got {datapoint}"
        );
        assert!(
            (number(case, &datapoint, "Timestamp") - graded_at).abs() < TOLERANCE,
            "case {case:?}: the reported datapoint stands for the window the alarm graded \
             ({graded_at}), got {datapoint}"
        );
    }
}
