// SPDX-License-Identifier: CC0-1.0

//! WHICH side of a threshold a window of a latency series stands on, and WHAT decides it.
//!
//! ONE rule, asserted over a table: **a window reports the fold of the observations stamped
//! INSIDE it and of no others**, because `GetMetricStatistics` "aggregates all data points with
//! time stamps that fall within each one-hour period" and `MetricDatum$Timestamp` is "the time
//! the metric data was received", so
//!
//! * the window a workload's reading CHANGES in keeps both the readings published before the
//!   change and the ones published after it — its `Average` is the mean of all of them and its
//!   `Sum`, `SampleCount` and `Maximum` are their total, their count and the largest of them —
//!   and therefore stands on the side of a threshold that mixture puts it on, however the readings
//!   after the change stand on their own;
//! * the NEXT window to open holds the readings published after the change alone, so it reports
//!   those readings and the side of the threshold they stand on.
//!
//! What this suite reads is the series itself — `PutMetricData` and `GetMetricStatistics`, no
//! alarm — so the side of the threshold a row names is asserted as a CONSEQUENCE of the fold the
//! read answers with, beside that fold's own `SampleCount`, `Sum`, `Average` and `Maximum`.
//!
//! Why it matters: a latency diagnosis reads the newest window of the alarmed series to see
//! whether the workload is breaching, having just changed the setting the workload's readings
//! follow. What that read answers is decided by the stamps the observations carry and by the
//! period the read lays its windows at — not by when the setting was written and not by the
//! reading the workload is publishing now. A read that folded observations from outside the
//! window it reports, or that left the ones published before the change out of it, would answer a
//! breach the series does not hold (or hide one it does) for as long as a window is open.
//!
//! The rows differ along what the rule generalises over: the `Period` the read lays its windows
//! at (a sub-minute division, the alarm's own cadence and the minute), the `StorageResolution`
//! the series is stored at (high resolution, regular resolution and the member omitted — "if you
//! omit this, the default of 60 is used"), and the MIXTURE the straddling window holds (no
//! breaching reading at all, a minority of them, a majority, and nothing but them) — so both
//! sides of the threshold are reached by a window the mixture decides.
//!
//! Nothing here waits on the clock: every instant asserted is computed from the time stamps the
//! publishes carry, so no row's expectation moves on a slow or a fast host.
//!
//! Member and doc source: `smithy_query(query="operation",
//! operation="GetMetricStatistics,PutMetricData")` for the read and the publish, and
//! `smithy_query(query="shape", shape="MetricDatum")` for `Timestamp` and `StorageResolution`.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, now_secs, ok};

/// The namespace and metric every series below is published under, and the dimension that tells
/// one row's component series from another's.
const NAMESPACE: &str = "Quartz/StraddlingWindow";
const METRIC: &str = "Time";
const COMPONENT_DIMENSION: &str = "Operation";

/// The unit every reading of a latency series carries.
const UNIT: &str = "Milliseconds";

/// The threshold the readings below are judged against, in that unit, and the two readings a
/// workload publishes on either side of it.
const THRESHOLD: f64 = 15_000.0;
const HEALTHY: f64 = 4_500.0;
const DEGRADED: f64 = 19_500.0;

/// The reading the window that opens AFTER the change carries: over the threshold like
/// [`DEGRADED`] and a different number from it, so a read that folded the two windows together
/// would be caught by the fold each of them reports and not only by their count.
const DEGRADED_AFTER: f64 = 21_000.0;

/// How far back the windows below sit, in seconds: well behind the period a read lays, so every
/// window asserted is one nothing is still being published into.
const WINDOW_AGE_SECS: f64 = 600.0;

/// The span every row's base instant is aligned to, which every row's period divides — so one
/// base serves a read at any of them.
const ALIGNMENT_SECS: f64 = 60.0;

/// How far two readings of one window may differ and still be the same number: the readings are
/// whole milliseconds, so this is the float comparison's own slack.
const SLACK: f64 = 1e-6;

/// One row: the series it publishes, the period the read lays its windows at, the storage
/// resolution the series is stored at, and the mixture the straddling window holds.
struct Row {
    case: &'static str,
    /// The `Operation` dimension this row's readings carry, so no row reads another's series.
    component: &'static str,
    /// The `Period` the read lays its windows at, in seconds.
    period: i64,
    /// `MetricDatum$StorageResolution`, or `None` for the member left out.
    storage_resolution: Option<i64>,
    /// How many readings UNDER the threshold the straddling window holds, published first.
    healthy_readings: usize,
    /// How many readings OVER it the straddling window holds, published after them.
    degraded_readings: usize,
    /// Whether the fold of that mixture stands over the threshold.
    straddling_breaches: bool,
}

/// The rows the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "a sub-minute window a minority of breaching readings arrived in",
        component: "FrameQuartzLagTenSecond",
        period: 10,
        storage_resolution: Some(1),
        healthy_readings: 7,
        degraded_readings: 2,
        straddling_breaches: false,
    },
    Row {
        case: "a sub-minute window of nothing but breaching readings",
        component: "FrameQuartzLagTenSecondAllBreaching",
        period: 10,
        storage_resolution: Some(1),
        healthy_readings: 0,
        degraded_readings: 9,
        straddling_breaches: true,
    },
    Row {
        case: "the alarm's own cadence, with the breaching readings still a minority",
        component: "FrameQuartzLagThirtySecond",
        period: 30,
        storage_resolution: Some(1),
        healthy_readings: 10,
        degraded_readings: 2,
        straddling_breaches: false,
    },
    Row {
        case: "the alarm's own cadence, with the breaching readings a majority",
        component: "FrameQuartzLagThirtySecondMajority",
        period: 30,
        storage_resolution: Some(1),
        healthy_readings: 2,
        degraded_readings: 10,
        straddling_breaches: true,
    },
    Row {
        case: "the minute, with a run of healthy readings already in it",
        component: "FrameQuartzLagMinute",
        period: 60,
        storage_resolution: Some(1),
        healthy_readings: 20,
        degraded_readings: 4,
        straddling_breaches: false,
    },
    Row {
        case: "the minute of a regular-resolution series the breach took over",
        component: "FrameQuartzLagMinuteRegular",
        period: 60,
        storage_resolution: Some(60),
        healthy_readings: 3,
        degraded_readings: 9,
        straddling_breaches: true,
    },
    Row {
        case: "the minute of a series published with no storage resolution at all, still healthy",
        component: "FrameQuartzLagMinuteDefaulted",
        period: 60,
        storage_resolution: None,
        healthy_readings: 12,
        degraded_readings: 0,
        straddling_breaches: false,
    },
];

/// The dimensions one row's readings carry.
fn dimensions(component: &str) -> serde_json::Value {
    json!([{ "Name": COMPONENT_DIMENSION, "Value": component }])
}

/// Publish `readings` into `component`'s series, the first stamped at `base` and the rest one
/// second apart, at the row's storage resolution.
async fn publish(router: &MultiServiceRouter, row: &Row, base: f64, readings: &[f64]) {
    let data: Vec<serde_json::Value> = readings
        .iter()
        .enumerate()
        .map(|(offset, value)| {
            let mut datum = json!({
                "MetricName": METRIC,
                "Dimensions": dimensions(row.component),
                "Timestamp": base + offset as f64,
                "Value": value,
                "Unit": UNIT,
            });
            if let Some(resolution) = row.storage_resolution {
                datum["StorageResolution"] = json!(resolution);
            }
            datum
        })
        .collect();
    ok(
        router,
        "PutMetricData",
        &json!({ "Namespace": NAMESPACE, "MetricData": data }),
    )
    .await;
}

/// One window of a row's series as the read answers it: its stamp and the folds asserted.
#[derive(Debug, Clone, Copy)]
struct Window {
    at: f64,
    average: f64,
    sum: f64,
    sample_count: f64,
    maximum: f64,
}

/// The windows `[base, base + 2 * period)` of `row`'s series holds, oldest first.
async fn windows(router: &MultiServiceRouter, row: &Row, base: f64) -> Vec<Window> {
    let body = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": dimensions(row.component),
            "StartTime": base,
            "EndTime": base + 2.0 * row.period as f64,
            "Period": row.period,
            "Statistics": ["Average", "Sum", "SampleCount", "Maximum"],
        }),
    )
    .await;
    let mut held: Vec<Window> = body["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|point| Window {
            at: point["Timestamp"].as_f64().unwrap_or_default(),
            average: point["Average"].as_f64().unwrap_or_default(),
            sum: point["Sum"].as_f64().unwrap_or_default(),
            sample_count: point["SampleCount"].as_f64().unwrap_or_default(),
            maximum: point["Maximum"].as_f64().unwrap_or_default(),
        })
        .collect();
    held.sort_by(|left, right| left.at.total_cmp(&right.at));
    held
}

/// RULE: the fold a window reports is the fold of the observations stamped inside it, so the
/// window a change of reading arrives in keeps the readings published before it and the next
/// window to open reports the new readings alone.
#[tokio::test]
async fn a_window_reports_the_readings_stamped_inside_it() {
    let router = build_router();
    for row in ROWS {
        let case = row.case;
        let period = row.period as f64;
        // A base far enough back that every window asserted is closed, aligned to a boundary
        // every row's period divides.
        let base = ((now_secs() - WINDOW_AGE_SECS) / ALIGNMENT_SECS).floor() * ALIGNMENT_SECS;
        let total = row.healthy_readings + row.degraded_readings;
        assert!(
            total > 0 && total as f64 <= period,
            "case {case:?}: the row's readings must fit the window it straddles, got {total} in \
             {period} s"
        );

        // The window the change arrived in: the healthy readings the workload published before it
        // and the breaching ones it published after, under one window's worth of stamps.
        let mut straddling: Vec<f64> = vec![HEALTHY; row.healthy_readings];
        straddling.extend(std::iter::repeat_n(DEGRADED, row.degraded_readings));
        publish(&router, row, base, &straddling).await;
        // ...and the next window to open, which holds the readings after the change alone.
        let following: Vec<f64> = vec![DEGRADED_AFTER; total];
        publish(&router, row, base + period, &following).await;

        let held = windows(&router, row, base).await;
        assert_eq!(
            held.len(),
            2,
            "case {case:?}: expected the read to answer the two windows the publishes filled, got \
             {held:?}"
        );
        assert_eq!(
            (held[0].at, held[1].at),
            (base, base + period),
            "case {case:?}: expected the windows to be stamped at their own starts {base} and {}, \
             got {held:?}",
            base + period
        );

        let wanted_sum =
            HEALTHY * row.healthy_readings as f64 + DEGRADED * row.degraded_readings as f64;
        let wanted_average = wanted_sum / total as f64;
        let wanted_maximum = if row.degraded_readings > 0 {
            DEGRADED
        } else {
            HEALTHY
        };
        let straddled = held[0];
        assert!(
            (straddled.sample_count - total as f64).abs() < SLACK
                && (straddled.sum - wanted_sum).abs() < SLACK
                && (straddled.average - wanted_average).abs() < SLACK
                && (straddled.maximum - wanted_maximum).abs() < SLACK,
            "case {case:?}: expected the window the change arrived in to fold its own \
             {total} readings (SampleCount {total}, Sum {wanted_sum}, Average {wanted_average}, \
             Maximum {wanted_maximum}), got {straddled:?}"
        );
        assert_eq!(
            straddled.average > THRESHOLD,
            row.straddling_breaches,
            "case {case:?}: expected the window the change arrived in to stand {} the threshold \
             {THRESHOLD} on the mixture it holds, got {straddled:?}",
            if row.straddling_breaches {
                "over"
            } else {
                "under"
            }
        );

        let opened = held[1];
        assert!(
            (opened.sample_count - total as f64).abs() < SLACK
                && (opened.average - DEGRADED_AFTER).abs() < SLACK
                && (opened.maximum - DEGRADED_AFTER).abs() < SLACK
                && opened.average > THRESHOLD,
            "case {case:?}: expected the window that opened after the change to report the \
             readings published into it alone (SampleCount {total}, Average {DEGRADED_AFTER}) and \
             to stand over the threshold {THRESHOLD}, got {opened:?}"
        );
    }
}
