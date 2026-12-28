// SPDX-License-Identifier: CC0-1.0

//! WHEN the whole chain a client watches completes — the publish into a metric period, the verdict
//! over it and the notification the transition delivers — end to end over the wire, from
//! `PutMetricData` through `DescribeAlarms` to the queue subscribed to the alarm's topic.
//!
//! ONE rule, asserted over a table: **a metric alarm grades only periods that have CLOSED, so the
//! chain from a datapoint published into the period the clock is IN to the state it decides and the
//! actions that state invokes cannot complete inside that period — whatever granularity the series
//! is stored at, and whatever cadence the alarm is evaluated on.** A period is one bucket of
//! observations — "CloudWatch aggregates all data points with time stamps that fall within each
//! one-hour period" (`smithy_query(query="doc",shape="GetMetricStatistics")`) — and it is still
//! being published into while the clock is inside it, so nothing of it is aggregated, graded or
//! announced before its boundary passes.
//!
//! What the client sees is therefore ordered: the reading is READABLE at once, because
//! `GetMetricStatistics` "aggregates data points based on the length of the period that you
//! specify" over whatever the store holds; the alarm still reports the verdict over its closed
//! periods, which hold nothing and are its `TreatMissingData` arm's to say ("Valid Values:
//! breaching | notBreaching | ignore | missing",
//! `smithy_query(query="doc",shape="PutMetricAlarmInput",member="TreatMissingData")`); and only
//! once the period closes does the alarm move to `ALARM` and execute "the actions to execute when
//! this alarm transitions to the ALARM state from any other state"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmActions")`) — an SNS topic
//! here, whose subscribed queue is where a client sees the delivery.
//!
//! The rows differ along what the rule generalises over: the granularity the series is stored at
//! (regular, which is what another AWS service's series carries, and high resolution), the alarm's
//! `Period` against it (the minute and a sub-minute cadence), the statistic the window is graded by
//! and the comparison it is graded with, and how many observations the burst leaves in the period.
//!
//! Nothing here is asserted about how long a step took: each wait polls for its CONDITION with a
//! generous deadline, and what the ordering is measured against is the metric grid — the instant
//! the period the burst landed in closed — read back off the alarm's own documents.

use serde_json::{json, Value};

use crate::harness::{
    alarm_stamp, emulator, given_topic_with_subscriber, notifications, now_secs, rpc, until_notified,
    until_state, wait_for_evaluation, wait_for_period_room, Emulator, TARGET_PREFIX,
};

/// The signing name every CloudWatch call below is routed by.
const MONITORING: &str = "monitoring";

/// The customer namespace every row publishes into (`PutMetricData` refuses an `AWS/` namespace),
/// the metric inside it, and the dimension that gives each row a series of its own.
const NAMESPACE: &str = "Custom/OpenPeriodChain";
const METRIC: &str = "Rejections";
const DIMENSION: &str = "Case";

/// The granularity a datapoint may be published at, as `MetricDatum$StorageResolution` takes it:
/// "Setting this to 1 specifies this metric as a high-resolution metric […] Setting this to 60
/// specifies this metric as regular resolution, which CloudWatch stores at 1-minute resolution."
const REGULAR_RESOLUTION: i64 = 60;
const HIGH_RESOLUTION: i64 = 1;

/// The states a row reads, of the modelled catalog (`StateValue`: `OK | ALARM |
/// INSUFFICIENT_DATA`).
const OK: &str = "OK";
const ALARM: &str = "ALARM";

/// How much of the minute must still be ahead when a row's burst is published: enough for the
/// burst, the read-back of the series and the read of the state the first evaluation reached to
/// land while the period that burst fell in is STILL open. A row whose period closed in between
/// skips the open-period half and is held only to the other one, which is the next thing it waits
/// for anyway — so this is room, not a deadline.
const BURST_ROOM_SECS: f64 = 15.0;

/// One row: the series' resolution, the alarm's cadence and how the burst is graded.
struct Row {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The `StorageResolution` the burst is published at.
    storage_resolution: i64,
    /// `MetricAlarm$Period`, in seconds.
    period: i64,
    /// `MetricAlarm$Statistic` and the `ComparisonOperator` the window is graded with.
    statistic: &'static str,
    comparison: &'static str,
    /// `MetricAlarm$Threshold`, and how many observations the burst publishes into the period.
    threshold: f64,
    observations: usize,
}

/// The table: one row per shape the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        // The shape another AWS service's error series has: regular resolution, graded on the
        // finest cadence such a series can be alarmed at, with the count of the burst summed.
        case: "a regular-resolution error count summed on the minute",
        storage_resolution: REGULAR_RESOLUTION,
        period: 60,
        statistic: "Sum",
        comparison: "GreaterThanOrEqualToThreshold",
        threshold: 3.0,
        observations: 4,
    },
    Row {
        // A series stored down to the second, graded on a sub-minute cadence by the highest
        // observation in the window.
        case: "a high-resolution series graded at a sub-minute cadence",
        storage_resolution: HIGH_RESOLUTION,
        period: 30,
        statistic: "Maximum",
        comparison: "GreaterThanThreshold",
        threshold: 0.5,
        observations: 2,
    },
];

/// The dimension set the row at `index` publishes and watches under.
fn dimensions(index: usize) -> Value {
    json!([{"Name": DIMENSION, "Value": format!("row-{index}")}])
}

/// The instant a datapoint stamped at `at` and stored at `storage_resolution` is AGGREGATED at, and
/// so the start of the storage granule it falls in: the minute it was published in at regular
/// resolution, its own time stamp at high resolution
/// (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`).
#[allow(clippy::cast_precision_loss)]
fn aggregated_instant(at: f64, storage_resolution: i64) -> f64 {
    let granularity = (storage_resolution as f64).max(1.0);
    if granularity <= 1.0 {
        return at;
    }
    (at / granularity).floor() * granularity
}

/// The instant the period a row's burst fell in CLOSES at.
///
/// A sliding window — the one an alarm that names no `EvaluationWindow` uses, "an evaluation window
/// that advances each time the alarm is evaluated"
/// (`smithy_query(query="shape",shape="EvaluationWindow")`) — lays its boundaries on the granule its
/// series is read at: the minute, or the alarm's own period where that is finer. The period holding
/// an instant therefore closes at the next boundary of that grid past it.
#[allow(clippy::cast_precision_loss)]
fn closes_at(row: &Row, instant: f64) -> f64 {
    let granule = (row.period as f64).clamp(1.0, 60.0);
    (instant / granule).floor() * granule + granule
}

/// Publish `row`'s burst into the period the clock is in, one observation per call, and answer the
/// instant the period it fell in closes at.
async fn publish_burst(emulator: &Emulator, row: &Row, index: usize) -> f64 {
    let at = now_secs();
    for _ in 0..row.observations {
        rpc(
            emulator,
            MONITORING,
            TARGET_PREFIX,
            "PutMetricData",
            &json!({
                "Namespace": NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC,
                    "Dimensions": dimensions(index),
                    "Value": 1.0,
                    "Unit": "Count",
                    "Timestamp": at,
                    "StorageResolution": row.storage_resolution,
                }],
            }),
        )
        .await;
    }
    closes_at(row, aggregated_instant(at, row.storage_resolution))
}

/// Declare `row`'s alarm over its own series, with `topic` as the one action its crossing executes.
///
/// `notBreaching` is the missing-data arm: a period holding no datapoint is "treated as being
/// within the threshold" (`PutMetricAlarmInput$TreatMissingData`), so the alarm settles in `OK`
/// before the burst and anything it reports afterwards was decided by a datapoint the burst left.
async fn declare_alarm(emulator: &Emulator, row: &Row, index: usize, name: &str, topic: &str) {
    rpc(
        emulator,
        MONITORING,
        TARGET_PREFIX,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": dimensions(index),
            "Statistic": row.statistic,
            "Period": row.period,
            "EvaluationPeriods": 1,
            "Threshold": row.threshold,
            "ComparisonOperator": row.comparison,
            "TreatMissingData": "notBreaching",
            "AlarmActions": [topic],
        }),
    )
    .await;
}

/// The alarm `name` as `DescribeAlarms` reports it.
async fn described(emulator: &Emulator, case: &str, name: &str) -> Value {
    let body = rpc(
        emulator,
        MONITORING,
        TARGET_PREFIX,
        "DescribeAlarms",
        &json!({"AlarmNames": [name], "AlarmTypes": ["MetricAlarm"]}),
    )
    .await;
    body["MetricAlarms"]
        .as_array()
        .and_then(|alarms| alarms.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: DescribeAlarms reports no alarm {name}: {body}"))
}

/// What the series of the row at `index` holds over the span around `closes`, read at the alarm's
/// own period: the `Sum` and the `SampleCount` of every window of it.
async fn read_series(emulator: &Emulator, row: &Row, index: usize, closes: f64) -> Vec<(f64, f64)> {
    #[allow(clippy::cast_precision_loss)]
    let period = row.period as f64;
    let body = rpc(
        emulator,
        MONITORING,
        TARGET_PREFIX,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": dimensions(index),
            "StartTime": closes - 4.0 * period,
            "EndTime": closes + period,
            "Period": row.period,
            "Statistics": ["Sum", "SampleCount"],
        }),
    )
    .await;
    body["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|point| Some((point["Sum"].as_f64()?, point["SampleCount"].as_f64()?)))
        .collect()
}

/// RULE: the publish, the verdict over it and the notification the transition delivers cannot all
/// happen inside the period being graded — the reading is readable at once, the verdict and the
/// delivery only after the period closes.
#[tokio::test]
async fn the_publish_grade_notify_chain_cannot_complete_inside_the_period_it_grades() {
    let emulator = emulator();

    // Every row watches its own series on ONE emulator, so each row's alarm settles in the state a
    // series holding nothing implies before any burst is published.
    let mut watched: Vec<(&Row, usize, String, String)> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let (topic, queue_url) =
            given_topic_with_subscriber(&emulator, &format!("open-period-chain-{index}")).await;
        let name = format!("open-period-chain-alarm-{index}");
        declare_alarm(&emulator, row, index, &name, &topic).await;
        watched.push((row, index, name, queue_url));
    }
    for (row, _, name, _) in &watched {
        let settled = until_state(&emulator, name, OK).await;
        assert_eq!(
            settled, OK,
            "case {:?}: an alarm whose missing data is within the threshold settles in {OK} before \
             anything is published, got {settled:?}",
            row.case
        );
    }

    // The burst: every row publishes into the period the clock is in, with room left for the reads
    // that follow it inside that period.
    wait_for_period_room(60.0, BURST_ROOM_SECS).await;
    let mut bursts: Vec<f64> = Vec::with_capacity(watched.len());
    for (row, index, _, _) in &watched {
        bursts.push(publish_burst(&emulator, row, *index).await);
    }
    wait_for_evaluation();

    // What the client can see straight away: the reading itself. The window the burst fell in holds
    // every observation of it, whatever the alarm has made of that window.
    for ((row, index, _, _), closes) in watched.iter().zip(&bursts) {
        let case = row.case;
        #[allow(clippy::cast_precision_loss)]
        let wanted = row.observations as f64;
        let windows = read_series(&emulator, row, *index, *closes).await;
        assert!(
            windows
                .iter()
                .any(|(sum, samples)| (*sum - wanted).abs() < f64::EPSILON
                    && (*samples - wanted).abs() < f64::EPSILON),
            "case {case:?}: the period the burst fell in must hold all {wanted} of its \
             observations as soon as they are published, got {windows:?}"
        );
    }

    // What the client cannot see yet: a verdict over that window, or a delivery announcing one. The
    // period is still being published into, so the alarm is still on the verdict over its closed
    // periods and its topic's subscriber has nothing.
    for ((row, _, name, queue_url), closes) in watched.iter().zip(&bursts) {
        let case = row.case;
        if now_secs() >= *closes {
            continue;
        }
        let reported = described(&emulator, case, name).await;
        assert_eq!(
            reported["StateValue"].as_str(),
            Some(OK),
            "case {case:?}: while the period the burst fell in has not closed (at {closes}), the \
             alarm is still on the verdict over its closed periods, got {reported}"
        );
        let held = notifications(&emulator, queue_url).await;
        assert!(
            held.is_empty(),
            "case {case:?}: no transition has happened while that period is open, so its topic's \
             subscriber holds nothing, got {held:?}"
        );
    }

    // And once the period has closed: the verdict over the burst, the transition written no earlier
    // than the close, and the notification that announces it.
    for ((row, _, name, queue_url), closes) in watched.iter().zip(&bursts) {
        let case = row.case;
        let state = until_state(&emulator, name, ALARM).await;
        assert_eq!(
            state, ALARM,
            "case {case:?}: the burst decides the alarm once the period it fell in has closed, got \
             {state:?}"
        );
        let reported = described(&emulator, case, name).await;
        let updated = alarm_stamp(&reported, "StateUpdatedTimestamp")
            .unwrap_or_else(|| panic!("case {case:?}: no StateUpdatedTimestamp in {reported}"));
        assert!(
            updated >= *closes,
            "case {case:?}: the state was written only after the period closed, so {updated} must \
             be at or after {closes}, got {reported}"
        );
        let delivered = until_notified(&emulator, queue_url).await;
        assert_eq!(
            delivered.len(),
            1,
            "case {case:?}: the transition delivers exactly one notification to the subscribed \
             queue, got {delivered:?}"
        );
        assert_eq!(
            (
                delivered[0]["NewStateValue"].as_str(),
                delivered[0]["Trigger"]["MetricName"].as_str(),
            ),
            (Some(ALARM), Some(METRIC)),
            "case {case:?}: the notification carries the state moved to and the series it fired \
             on, got {:?}",
            delivered[0]
        );
    }
}
