// SPDX-License-Identifier: CC0-1.0

//! WHICH period a metric alarm grades over a series published at MORE THAN ONE storage
//! resolution: the period the clock is in, or only the ones that have closed.
//!
//! ONE rule, asserted over a table: **an evaluation grades the period the clock is IN only where
//! the series can hold no further value inside it — so it is the FINEST granularity any datapoint
//! of that series is stored at that decides, and a series holding a high-resolution datapoint
//! anywhere has its open period withheld however coarsely the rest of it was published.**
//!
//! A period is one bucket of observations — "CloudWatch aggregates all data points with time
//! stamps that fall within each one-hour period"
//! (`smithy_query(query="doc",shape="GetMetricStatistics")`) — and how many instants of a period a
//! series can hold a value at is what its publisher declared: "Setting this to 1 specifies this
//! metric as a high-resolution metric, so that CloudWatch stores the metric with sub-minute
//! resolution down to one second. Setting this to 60 specifies this metric as regular resolution,
//! which CloudWatch stores at 1-minute resolution."
//! (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`). A
//! regular-resolution series therefore holds ONE value per minute however often it is published
//! into, so a period no wider than that minute already holds everything it ever will; a series
//! stored down to the second has an instant for every second of the period still to come, so the
//! verdict over that period waits for it to close. That is one series' property and not one
//! datapoint's: a series BACKFILLED at regular resolution and published live at high resolution is
//! stored down to the second, and its open period keeps filling.
//!
//! What the difference is observable as: a breaching reading published into the period the clock is
//! in moves the alarm only where that period is graded. The reading itself is in the store either
//! way, which every row reads back through `GetMetricStatistics` ("aggregates data points based on
//! the length of the period that you specify") — so what a row asserts is which period the ALARM
//! graded, not whether the publish landed.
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

/// How many of the periods BEFORE the open one a row leaves a reading in: enough that the window
/// the evaluation grades when it withholds the open period holds a real datapoint of its own, so
/// the state it then reports was decided over data rather than over a missing-data arm.
const CLOSED_PERIODS_PUBLISHED: i64 = 3;

/// How much of the period the clock is in a row needs ahead of it, in seconds: enough for its
/// publishes, the span the first evaluation of a written alarm is owed
/// (`crate::state::alarm_evaluation::WRITE_EVALUATION_DELAY_SECS`) and the read that follows them
/// to happen inside the SAME period on a loaded host. Nothing is asserted about how long any of
/// that took — a period that closed in between would only make the row's own publish graded, which
/// is the other side of the rule — so this is room, not a deadline.
const PERIOD_ROOM_SECS: f64 = 10.0;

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
    /// Whether the period the clock is in is one this evaluation grades — so whether the breaching
    /// reading inside it decides the alarm.
    open_period_graded: bool,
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
        open_period_graded: true,
    },
    Row {
        case: "a regular-resolution series read at a multiple of the minute, whose period still \
               has minutes to come",
        component: "RegularAtFiveMinutes",
        period: 300,
        statistic: Statistic::Percentile("p90"),
        history_resolution: REGULAR_RESOLUTION,
        open_period_resolution: REGULAR_RESOLUTION,
        open_period_graded: false,
    },
    Row {
        case: "a high-resolution series read at a sub-minute period",
        component: "HighResolutionSubMinute",
        period: 30,
        statistic: Statistic::Percentile("p90"),
        history_resolution: HIGH_RESOLUTION,
        open_period_resolution: HIGH_RESOLUTION,
        open_period_graded: false,
    },
    Row {
        case: "a series backfilled at regular resolution and published live at high resolution, \
               read at a sub-minute period",
        component: "BackfilledThenHighResolution",
        period: 30,
        statistic: Statistic::Percentile("p90"),
        history_resolution: REGULAR_RESOLUTION,
        open_period_resolution: HIGH_RESOLUTION,
        open_period_graded: false,
    },
    Row {
        case: "the same backfilled-then-live series read at the minute",
        component: "BackfilledThenHighResolutionAtTheMinute",
        period: 60,
        statistic: Statistic::Aggregate("Average"),
        history_resolution: REGULAR_RESOLUTION,
        open_period_resolution: HIGH_RESOLUTION,
        open_period_graded: false,
    },
];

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
/// newest window the evaluation graded and nothing else.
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

/// The highest reading `GetMetricStatistics` reports for `row`'s series over the span around now,
/// read at the alarm's own period — what says the publishes really landed in the store.
async fn highest_reading(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
    from: f64,
    to: f64,
) -> Option<f64> {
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
        .as_array()?
        .iter()
        .filter_map(|point| point["Maximum"].as_f64())
        .fold(None, |highest: Option<f64>, value| {
            Some(highest.map_or(value, |held| held.max(value)))
        })
}

/// RULE: the period the clock is in is graded only where the series can hold no further value
/// inside it, which the FINEST granularity that series is stored at decides.
#[tokio::test]
async fn the_open_period_is_graded_only_for_a_series_that_can_hold_no_more_of_it() {
    for row in ROWS {
        let router = build_router();
        let period = f64::from(row.period);
        // Both publishes and the read of the state they decide happen inside ONE period of this
        // row's alarm, so the reading it put in the open period is still in the open one when the
        // evaluation runs.
        wait_for_period_room(period, PERIOD_ROOM_SECS).await;
        let at = now_secs();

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
        let wanted = if row.open_period_graded {
            "ALARM"
        } else {
            "OK"
        };
        assert_eq!(
            state,
            wanted,
            "case {:?}: with a breaching reading in the period the clock is in and the periods \
             before it inside the threshold, expected the alarm to report {wanted} (the open \
             period {} graded), got {state:?} with {:?}",
            row.case,
            if row.open_period_graded {
                "being"
            } else {
                "not being"
            },
            reported["StateReason"].as_str().unwrap_or_default(),
        );

        // ...and either way the breaching reading IS in the store: what the row asserts is which
        // period the alarm graded, not whether the publish landed.
        let highest = highest_reading(&router, row, at - period * 4.0, at + period).await;
        assert_eq!(
            highest,
            Some(BREACHING_READING),
            "case {:?}: expected the series to hold the breaching reading {BREACHING_READING} \
             whatever the alarm graded, got {highest:?}",
            row.case
        );
    }
}
