// SPDX-License-Identifier: CC0-1.0

//! What the NEWEST window of a latency read reports while it is still being published into, and
//! what that decides about the two ends of its distribution.
//!
//! ONE rule, asserted over a table: **the window a read answers is folded over the observations
//! stamped inside it and reaching no further than the read's own end** — `StartTime` is "the time
//! stamp that determines the first data point to return" and `EndTime` "the time stamp that
//! determines the last data point to return", `MetricDatum$Timestamp` is "the time the metric data
//! was received", and `Datapoint$Minimum`/`$Maximum` are "the minimum/maximum metric value for the
//! data point". Three consequences, each a row's assertion:
//!
//! * a read whose end falls INSIDE a window is answered with that window all the same, folded over
//!   the observations stamped before that end and over no later ones — so the newest window a read
//!   answers is the one the read's end falls in, open or closed;
//! * the window a workload's reading CHANGES in therefore holds both sides of the change: its
//!   `Maximum` is already the largest of the new readings while its `Minimum` is still the smallest
//!   of the ones published before them, so such a window cannot report a `Minimum` on the new side
//!   of a threshold however every reading published since the change stands;
//! * the window that opens NEXT holds the readings published after the change alone, so there both
//!   ends of the distribution — `Minimum` and `Maximum` — stand on the new side.
//!
//! Why it matters: a latency diagnosis flips the setting a deployed workload's readings follow and
//! then watches the newest minute of the alarmed series for its whole distribution to move, which
//! is what `Minimum` over that window answers. What that read reports is decided by the stamps the
//! observations carry and by where the read's end falls — never by what the workload is publishing
//! at the instant of the read — so a window a change arrived part-way into keeps its old floor
//! until the next window opens. A read that folded observations stamped after its own end into
//! that window, or that dropped the ones published before the change, would report a floor the
//! series does not hold.
//!
//! The rows differ along what the rule generalises over: the `Period` the read lays its windows at
//! (three of the sub-minute divisions a high-resolution series may be read at, and the minute above
//! them) and WHERE in the window the change arrives (at its very start, part-way in, and at its
//! last second) — so the straddling window is read with one reading before the change and with
//! almost a window of them.
//!
//! Nothing here waits on the clock: every instant asserted is computed from the time stamps the
//! publishes carry and from the read's own ends, so no row's expectation moves on a slow or a fast
//! host.
//!
//! Member and doc source: `smithy_query(query="operation",
//! operation="GetMetricStatistics,PutMetricData")` for the read's ends and the publish, and
//! `smithy_query(query="shape", shape="Datapoint")` for the statistics a window reports.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, now_secs, ok};

/// The namespace and metric every series below is published under, and the dimension that tells
/// one row's component series from another's.
const NAMESPACE: &str = "Quartz/ClippedWindow";
const METRIC: &str = "Time";
const COMPONENT_DIMENSION: &str = "Operation";

/// The unit every reading of a latency series carries.
const UNIT: &str = "Milliseconds";

/// The threshold the readings are judged against, in that unit, and the readings a workload
/// publishes on either side of it: the healthy one well under it and the breaching one over it.
const THRESHOLD: f64 = 15_000.0;
const HEALTHY: f64 = 4_500.0;
const DEGRADED: f64 = 19_500.0;

/// The reading the window that opens AFTER the change carries: over the threshold like
/// [`DEGRADED`] and a different number from it, so a read that folded the two windows together is
/// caught by the fold each of them reports.
const DEGRADED_AFTER: f64 = 21_000.0;

/// `MetricDatum$StorageResolution` for a high-resolution series: "setting this to 1 specifies this
/// metric as a high-resolution metric, so that CloudWatch stores the metric with sub-minute
/// resolution down to one second" — the resolution a series read at a sub-minute period is stored
/// at, so one publish is one observation at its own second.
const HIGH_RESOLUTION: i64 = 1;

/// How far back the windows below sit, in seconds: inside the span a high-resolution series is
/// still read at a sub-minute period, and far enough back that no row's windows move while the
/// row is asserted.
const WINDOW_AGE_SECS: f64 = 600.0;

/// The span every row's base instant is aligned to, which every row's period divides — so one base
/// serves a read at any of them, and a read's start rounds onto it rather than behind it.
const ALIGNMENT_SECS: f64 = 60.0;

/// How far two readings of one window may differ and still be the same number: the readings are
/// whole milliseconds, so this is the float comparison's own slack.
const SLACK: f64 = 1e-6;

/// One row: the series it publishes, the period the read lays its windows at, and where in the
/// straddling window the workload's change of reading arrives.
struct Row {
    case: &'static str,
    /// The `Operation` dimension this row's readings carry, so no row reads another's series.
    component: &'static str,
    /// The `Period` the read lays its windows at, in seconds.
    period: i64,
    /// How many readings UNDER the threshold the straddling window holds, published first, one per
    /// second from the window's own start — so the change arrives this many seconds in.
    healthy_readings: usize,
    /// How many readings OVER it the straddling window holds, published after them.
    degraded_readings: usize,
}

/// The rows the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "a five-second window the change arrived one reading in",
        component: "FrameQuartzLagFiveSecond",
        period: 5,
        healthy_readings: 1,
        degraded_readings: 4,
    },
    Row {
        case: "a ten-second window the change arrived part-way into",
        component: "FrameQuartzLagTenSecond",
        period: 10,
        healthy_readings: 4,
        degraded_readings: 6,
    },
    Row {
        case: "the alarm's own cadence, the change arriving at its last second",
        component: "FrameQuartzLagThirtySecond",
        period: 30,
        healthy_readings: 29,
        degraded_readings: 1,
    },
    Row {
        case: "the minute the diagnosis reads, the change arriving part-way in",
        component: "FrameQuartzLagMinute",
        period: 60,
        healthy_readings: 20,
        degraded_readings: 40,
    },
];

/// The dimensions one row's readings carry.
fn dimensions(component: &str) -> Value {
    json!([{ "Name": COMPONENT_DIMENSION, "Value": component }])
}

/// Publish `readings` into `component`'s series, the first stamped at `base` and the rest one
/// second apart, as a high-resolution series.
async fn publish(router: &MultiServiceRouter, row: &Row, base: f64, readings: &[f64]) {
    let data: Vec<Value> = readings
        .iter()
        .enumerate()
        .map(|(offset, value)| {
            json!({
                "MetricName": METRIC,
                "Dimensions": dimensions(row.component),
                "Timestamp": base + offset as f64,
                "Value": value,
                "Unit": UNIT,
                "StorageResolution": HIGH_RESOLUTION,
            })
        })
        .collect();
    ok(
        router,
        "PutMetricData",
        &json!({ "Namespace": NAMESPACE, "MetricData": data }),
    )
    .await;
}

/// One window of a row's series as the read answers it: its stamp and the three folds asserted.
#[derive(Debug, Clone, Copy)]
struct Window {
    at: f64,
    sample_count: f64,
    minimum: f64,
    maximum: f64,
}

/// The windows of `row`'s series the read `[base, end)` answers with, oldest first.
async fn windows(router: &MultiServiceRouter, row: &Row, base: f64, end: f64) -> Vec<Window> {
    let body = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": dimensions(row.component),
            "StartTime": base,
            "EndTime": end,
            "Period": row.period,
            "Statistics": ["SampleCount", "Minimum", "Maximum"],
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
            sample_count: point["SampleCount"].as_f64().unwrap_or_default(),
            minimum: point["Minimum"].as_f64().unwrap_or_default(),
            maximum: point["Maximum"].as_f64().unwrap_or_default(),
        })
        .collect();
    held.sort_by(|left, right| left.at.total_cmp(&right.at));
    held
}

/// RULE: a window is folded over the observations stamped inside it and no further than the read's
/// own end, so a read ending inside a window answers that window over the readings published before
/// that end; the window a change of reading arrives in reports a `Maximum` on the new side of a
/// threshold while its `Minimum` is still on the old one; and only the window that opens next
/// reports both ends on the new side.
#[tokio::test]
async fn a_window_is_folded_over_what_is_stamped_in_it_up_to_the_reads_end() {
    let router = build_router();
    for row in ROWS {
        let case = row.case;
        let period = row.period as f64;
        // A base far enough back that no window asserted moves while the row runs, aligned to a
        // boundary every row's period divides and a read's start rounds onto.
        let base = ((now_secs() - WINDOW_AGE_SECS) / ALIGNMENT_SECS).floor() * ALIGNMENT_SECS;
        let healthy = row.healthy_readings;
        let total = healthy + row.degraded_readings;
        assert!(
            healthy > 0 && total as f64 <= period,
            "case {case:?}: the row's readings must fit the window they straddle and open with a \
             reading before the change, got {healthy} of {total} in {period} s"
        );

        // The window the change arrived in: the healthy readings the workload published before it,
        // one per second from the window's own start, and the breaching ones it published after.
        let mut straddling: Vec<f64> = vec![HEALTHY; healthy];
        straddling.extend(std::iter::repeat_n(DEGRADED, row.degraded_readings));
        publish(&router, row, base, &straddling).await;
        // ...and the next window to open, which holds the readings after the change alone.
        publish(&router, row, base + period, &vec![DEGRADED_AFTER; total]).await;

        // A read ENDING INSIDE that window, at the instant the change arrived: the window is
        // answered, over the readings stamped before that end and over none of the later ones.
        let clipped = windows(&router, row, base, base + healthy as f64).await;
        assert_eq!(
            clipped.len(),
            1,
            "case {case:?}: expected a read ending inside the window to answer that window alone, \
             got {clipped:?}"
        );
        let open = clipped[0];
        assert!(
            (open.at - base).abs() < SLACK
                && (open.sample_count - healthy as f64).abs() < SLACK
                && (open.minimum - HEALTHY).abs() < SLACK
                && (open.maximum - HEALTHY).abs() < SLACK,
            "case {case:?}: expected the window the read ends inside to be stamped at its own \
             start {base} and to fold the {healthy} reading(s) stamped before that end \
             (SampleCount {healthy}, Minimum {HEALTHY}, Maximum {HEALTHY}), got {open:?}"
        );

        // The SAME window once the read reaches its end: both sides of the change are in it, so its
        // Maximum stands over the threshold while its Minimum stands under it.
        let whole = windows(&router, row, base, base + period).await;
        assert_eq!(
            whole.len(),
            1,
            "case {case:?}: expected the read of the straddled window to answer it alone, got \
             {whole:?}"
        );
        let straddled = whole[0];
        assert!(
            (straddled.at - base).abs() < SLACK
                && (straddled.sample_count - total as f64).abs() < SLACK
                && (straddled.minimum - HEALTHY).abs() < SLACK
                && (straddled.maximum - DEGRADED).abs() < SLACK,
            "case {case:?}: expected the window the change arrived in to fold all {total} of its \
             own readings (Minimum {HEALTHY}, Maximum {DEGRADED}), got {straddled:?}"
        );
        assert!(
            straddled.minimum <= THRESHOLD && straddled.maximum > THRESHOLD,
            "case {case:?}: expected the window the change arrived in to report a Maximum over the \
             threshold {THRESHOLD} and a Minimum under it, got {straddled:?}"
        );

        // ...and the window that opens after it, which holds the readings published since the
        // change alone: there both ends of the distribution stand on the new side.
        let both = windows(&router, row, base, base + 2.0 * period).await;
        assert_eq!(
            both.len(),
            2,
            "case {case:?}: expected the read spanning both windows to answer the two the publishes \
             filled, got {both:?}"
        );
        let opened = both[1];
        assert!(
            (opened.at - (base + period)).abs() < SLACK
                && (opened.sample_count - total as f64).abs() < SLACK
                && (opened.minimum - DEGRADED_AFTER).abs() < SLACK
                && (opened.maximum - DEGRADED_AFTER).abs() < SLACK
                && opened.minimum > THRESHOLD,
            "case {case:?}: expected the window that opened after the change to report the \
             readings published into it alone (SampleCount {total}, Minimum and Maximum \
             {DEGRADED_AFTER}) and to stand over the threshold {THRESHOLD} at both ends, got \
             {opened:?}"
        );
        assert!(
            (both[0].minimum - HEALTHY).abs() < SLACK,
            "case {case:?}: expected the straddled window to keep its own floor when the read spans \
             both windows, got {both:?}"
        );
    }
}
