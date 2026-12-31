// SPDX-License-Identifier: CC0-1.0

//! WHICH period a reading of a metric series lands in, and whether the period the clock is in is
//! graded.
//!
//! ONE rule, asserted over a table: **the granularity a reading is STORED at decides which period
//! of an alarm's grid it falls in — "Setting this to 1 specifies this metric as a high-resolution
//! metric, so that CloudWatch stores the metric with sub-minute resolution down to one second.
//! Setting this to 60 specifies this metric as regular resolution, which CloudWatch stores at
//! 1-minute resolution."
//! (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`) — and it decides
//! nothing about WHEN that period is graded: the period the clock is in is still being published
//! into, so no evaluation grades it whatever resolution the series is stored at, and the alarm
//! reports the verdict over the newest period that has CLOSED.**
//!
//! A period is one bucket of observations — "CloudWatch aggregates all data points with time
//! stamps that fall within each one-hour period"
//! (`smithy_query(query="doc",shape="GetMetricStatistics")`) — so a regular-resolution reading
//! stands for the whole minute it was published in while a high-resolution one stands for its own
//! second, and the two land in different windows of a sub-minute grid. Neither of them is graded
//! until the window it landed in has closed.
//!
//! What each row asserts, therefore, is both halves: the window `GetMetricStatistics` reports the
//! breaching reading in ("aggregates data points based on the length of the period that you
//! specify"), which is the resolution's doing, and the state the alarm reports while that window is
//! still the open one, which is not — the verdict over the newest closed window, which that reading
//! is no part of.
//!
//! The rows differ along what the rule generalises over: the resolutions the series holds (regular
//! only, high only, and both at once), how wide the alarm's period is against them (a sub-minute
//! period, the minute and a multiple of it), and which statistic the window is graded by (a
//! `Statistic` aggregate and an `ExtendedStatistic` percentile).
//!
//! Member and doc source: `smithy_query(query="operation",operation="PutMetricAlarm")` for
//! `Period`, `EvaluationPeriods`, `Threshold`, `ComparisonOperator`, `TreatMissingData`,
//! `Statistic` and `ExtendedStatistic`, `"DescribeAlarms"` for the `StateValue` an alarm reports,
//! and `"PutMetricData"` / `"GetMetricStatistics"` for the publish and the read.

use serde_json::{json, Value};

use crate::harness::{build_router, now_secs, ok, wait_for_evaluation, wait_for_period_room};

/// The customer namespace every row publishes into and watches.
const NAMESPACE: &str = "Custom/OpenPeriodResolution";

/// The metric every row watches, and the dimension telling one row's series from another's.
const METRIC: &str = "Latency";
const COMPONENT_DIMENSION: &str = "Operation";

/// The readings a row publishes, in milliseconds: the history it leaves in the periods that have
/// closed, and the one it publishes into the period the clock is in.
const HEALTHY_READING: f64 = 1_200.0;
const BREACHING_READING: f64 = 19_500.0;

/// The threshold every row's alarm is declared with: between the two readings, so the reading in
/// the open period is the only breaching one in the series.
const THRESHOLD: f64 = 15_000.0;

/// The granularity a REGULAR-resolution datapoint is stored at, and the one a HIGH-resolution
/// datapoint is stored at, as `MetricDatum$StorageResolution` takes them.
const REGULAR_RESOLUTION: i32 = 60;
const HIGH_RESOLUTION: i32 = 1;

/// How many of the periods BEFORE the open one a row leaves a reading in: enough that the windows
/// behind the open one hold a real datapoint of their own, so a verdict reached over them would be
/// one decided over data rather than over a missing-data arm — which is what tells the window the
/// alarm graded apart from the ones before it.
const CLOSED_PERIODS_PUBLISHED: i64 = 3;

/// How much of the period the clock is in a row needs ahead of it, in seconds: enough for its
/// publishes, the span the first evaluation of a written alarm is owed
/// (`crate::state::alarm_evaluation::WRITE_EVALUATION_DELAY_SECS`) and the read that follows them
/// to happen inside the SAME period on a loaded host. Nothing is asserted about how long any of
/// that took, so this is room, not a deadline.
const PERIOD_ROOM_SECS: f64 = 10.0;

/// How far a reported instant may sit from the one a row computed, in seconds: a document carries
/// whole seconds.
const INSTANT_TOLERANCE_SECS: f64 = 1.0;

/// The statistic a row grades its windows by.
#[derive(Debug, Clone, Copy)]
enum Statistic {
    /// `MetricAlarm$Statistic`: one of the aggregates that member enumerates.
    Aggregate(&'static str),
    /// `MetricAlarm$ExtendedStatistic`: "Specify a value between p0.0 and p100."
    Percentile(&'static str),
}

/// One row of the table.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The dimension value this row's series is published under.
    component: &'static str,
    /// The alarm's `Period`, in seconds.
    period: i32,
    /// The statistic its windows are graded by.
    statistic: Statistic,
    /// The `StorageResolution` the readings in the CLOSED periods are published at.
    history_resolution: i32,
    /// The `StorageResolution` the reading in the OPEN period is published at.
    open_period_resolution: i32,
}

/// The table: one row per shape the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "a regular-resolution series read at the minute, which holds one value per period",
        component: "RegularAtTheMinute",
        period: 60,
        statistic: Statistic::Aggregate("Average"),
        history_resolution: REGULAR_RESOLUTION,
        open_period_resolution: REGULAR_RESOLUTION,
    },
    Row {
        case: "a regular-resolution series read at a multiple of the minute, whose period still \
               has minutes to come",
        component: "RegularAtFiveMinutes",
        period: 300,
        statistic: Statistic::Percentile("p90"),
        history_resolution: REGULAR_RESOLUTION,
        open_period_resolution: REGULAR_RESOLUTION,
    },
    Row {
        case: "a high-resolution series read at a sub-minute period",
        component: "HighResolutionSubMinute",
        period: 30,
        statistic: Statistic::Percentile("p90"),
        history_resolution: HIGH_RESOLUTION,
        open_period_resolution: HIGH_RESOLUTION,
    },
    Row {
        case: "a series backfilled at regular resolution and published live at high resolution, \
               read at a sub-minute period",
        component: "BackfilledThenHighResolution",
        period: 30,
        statistic: Statistic::Percentile("p90"),
        history_resolution: REGULAR_RESOLUTION,
        open_period_resolution: HIGH_RESOLUTION,
    },
    Row {
        case: "the same backfilled-then-live series read at the minute",
        component: "BackfilledThenHighResolutionAtTheMinute",
        period: 60,
        statistic: Statistic::Aggregate("Average"),
        history_resolution: REGULAR_RESOLUTION,
        open_period_resolution: HIGH_RESOLUTION,
    },
];

/// The granularity a datapoint published at `resolution` is stored at, in seconds.
fn stored_granularity(resolution: i32) -> f64 {
    f64::from(resolution).max(1.0)
}

/// The instant a reading stamped at `at` and stored at `resolution` is AGGREGATED at: the start of
/// the minute it was published in for a regular-resolution reading, its own time stamp for a
/// high-resolution one.
fn aggregated_instant(at: f64, resolution: i32) -> f64 {
    let granularity = stored_granularity(resolution);
    if granularity <= 1.0 {
        return at;
    }
    (at / granularity).floor() * granularity
}

/// The instant a read starting at `from` reports the `period`-second window holding `instant`
/// under.
///
/// "The windows a metric read answers run in `Period`-long steps from the start time CloudWatch
/// rounded the request's to" — "Start time less than 15 days ago - Round down to the nearest whole
/// minute" (`GetMetricStatisticsInput$StartTime`) — "and the time stamp used for the data point"
/// (`Datapoint$Timestamp`) is that window's start.
fn reported_window(from: f64, instant: f64, period: f64) -> f64 {
    let grid_start = (from / 60.0).floor() * 60.0;
    grid_start + ((instant - grid_start) / period).floor() * period
}

/// The dimension set one row's series is published and read under.
fn dimensions(row: &Row) -> Value {
    json!([{ "Name": COMPONENT_DIMENSION, "Value": row.component }])
}

/// Publish one reading of `row`'s series, stamped at `at` and stored at `resolution`.
async fn publish(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
    at: f64,
    value: f64,
    resolution: i32,
) {
    ok(
        router,
        "PutMetricData",
        &json!({
            "Namespace": NAMESPACE,
            "MetricData": [{
                "MetricName": METRIC,
                "Dimensions": dimensions(row),
                "Timestamp": at,
                "Value": value,
                "Unit": "Milliseconds",
                "StorageResolution": resolution,
            }],
        }),
    )
    .await;
}

/// Declare `row`'s alarm: one period of look-back, so the state it reports is the verdict over the
/// newest window the evaluation graded and nothing else. `notBreaching` is the missing-data arm, so
/// a window holding nothing is "treated as being within the threshold"
/// (`PutMetricAlarmInput$TreatMissingData`) and the state is `OK` whether the newest CLOSED window
/// holds a healthy reading or none at all — either way, not the breach of the open one.
async fn declare(router: &smithy_server_runtime::MultiServiceRouter, row: &Row, name: &str) {
    let mut body = json!({
        "AlarmName": name,
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": dimensions(row),
        "Period": row.period,
        "EvaluationPeriods": 1,
        "Threshold": THRESHOLD,
        "ComparisonOperator": "GreaterThanThreshold",
        "TreatMissingData": "notBreaching",
        "Unit": "Milliseconds",
        "ActionsEnabled": false,
    });
    match row.statistic {
        Statistic::Aggregate(name) => body["Statistic"] = json!(name),
        Statistic::Percentile(name) => body["ExtendedStatistic"] = json!(name),
    }
    ok(router, "PutMetricAlarm", &body).await;
}

/// The windows `GetMetricStatistics` reports for `row`'s series over the span around now, read at
/// the alarm's own period: the instant each window opened and the highest reading in it.
async fn read_windows(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
    from: f64,
    to: f64,
) -> Vec<(f64, f64)> {
    let body = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": dimensions(row),
            "StartTime": from,
            "EndTime": to,
            "Period": row.period,
            "Statistics": ["Maximum"],
        }),
    )
    .await;
    body["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|point| {
            let at = point["Timestamp"].as_f64()?;
            let highest = point["Maximum"].as_f64()?;
            Some((at, highest))
        })
        .collect()
}

/// RULE: the resolution a reading is stored at decides which period it lands in, and the period the
/// clock is in is graded by nothing whatever that resolution is.
#[tokio::test]
async fn the_resolution_places_the_reading_and_the_open_period_is_graded_by_nothing() {
    for row in ROWS {
        let router = build_router();
        let period = f64::from(row.period);
        // Both publishes and the read of the state they decide happen inside ONE storage GRANULE of
        // this row's series — the minute, or the alarm's own period where that is finer — which is
        // the step a rolling range's end moves in, so the window the breaching reading was put in is
        // still the open one when the evaluation runs.
        wait_for_period_room(period.clamp(1.0, 60.0), PERIOD_ROOM_SECS).await;
        let at = now_secs();
        let read_from = at - period * 4.0;

        // The periods that have CLOSED hold a reading inside the threshold...
        for back in 1..=CLOSED_PERIODS_PUBLISHED {
            #[allow(clippy::cast_precision_loss)]
            let stamp = at - period * back as f64;
            publish(&router, row, stamp, HEALTHY_READING, row.history_resolution).await;
        }
        // ...and the period the clock is IN holds a breaching one.
        publish(
            &router,
            row,
            at,
            BREACHING_READING,
            row.open_period_resolution,
        )
        .await;

        let name = format!("open-period-{}", row.component);
        declare(&router, row, &name).await;
        wait_for_evaluation();

        let alarm = ok(
            &router,
            "DescribeAlarms",
            &json!({ "AlarmNames": [name], "AlarmTypes": ["MetricAlarm"] }),
        )
        .await;
        let reported = alarm["MetricAlarms"][0].clone();
        let state = reported["StateValue"].as_str().unwrap_or_default();
        assert_eq!(
            state, "OK",
            "case {:?}: a breaching reading in the period the clock is in is graded by nothing, so \
             the alarm reports the verdict over the newest CLOSED period (OK), got {state:?} with \
             {:?}",
            row.case,
            reported["StateReason"].as_str().unwrap_or_default(),
        );

        // ...and the breaching reading is in the store in the window the resolution it was stored
        // at puts it in: what the state above says is which period the ALARM graded, not whether
        // the publish landed or where.
        let windows = read_windows(&router, row, read_from, at + period).await;
        let wanted = reported_window(
            read_from,
            aggregated_instant(at, row.open_period_resolution),
            period,
        );
        let found = windows
            .iter()
            .find(|(_, highest)| (*highest - BREACHING_READING).abs() < f64::EPSILON)
            .copied();
        let Some((reported_at, _)) = found else {
            panic!(
                "case {:?}: expected the series to hold the breaching reading {BREACHING_READING} \
                 whatever the alarm graded, got {windows:?}",
                row.case
            );
        };
        assert!(
            (reported_at - wanted).abs() < INSTANT_TOLERANCE_SECS,
            "case {:?}: a reading stored at {}-second granularity falls in the {period}-second \
             window opening at {wanted}, got {reported_at} in {windows:?}",
            row.case,
            stored_granularity(row.open_period_resolution),
        );
    }
}
