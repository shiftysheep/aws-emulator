// SPDX-License-Identifier: CC0-1.0

//! WHICH retention tier a metric read is answered out of, at the EDGE of a tier.
//!
//! The rule under test: **the tier a range is read at is decided on the whole MINUTE its start
//! falls in**, so a range reaching back exactly as far as a tier holds is read at that tier's
//! granularity, and one reaching a minute further back is not. A series is stored and aged by the
//! minute ("Setting this to 60 specifies this metric as a regular-resolution metric, which
//! CloudWatch stores at 1-minute resolution",
//! `smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`), so the edge of a
//! tier is a minute of the clock — and a caller that asks for a range reaching exactly as far back
//! as a tier holds is answered at that granularity rather than losing the whole series to the
//! fraction of a minute its request took to arrive.
//!
//! The bands themselves are the published ones: "Data points with a period of less than 60 seconds
//! are available for 3 hours. […] Data points with a period of 60 seconds (1-minute) are available
//! for 15 days. Data points with a period of 300 seconds (5-minute) are available for 63 days."
//! (`smithy_query(query="doc",shape="GetMetricStatisticsInput",member="Period")`), read from the
//! request's side as "Start time between 3 hours and 15 days ago - Use a multiple of 60 seconds (1
//! minute). Start time between 15 and 63 days ago - Use a multiple of 300 seconds (5 minutes)."
//!
//! The rows differ along what the rule generalises over: WHICH published boundary the range starts
//! at, the granularity it is read at, and whether the start sits at that boundary or a minute
//! further back — each boundary covered from both sides. Both readers of the data plane answer
//! every row, so the one rule holds for the aggregating read and the retrieving one alike.

use serde_json::{json, Value};

use crate::harness::{build_router, now_secs, ok};

/// The namespace every series of this suite is published under.
const NAMESPACE: &str = "Custom/TierEdge";

/// One hour, in the epoch seconds the windows below are measured in.
const HOUR: f64 = 3_600.0;

/// One day.
const DAY: f64 = 24.0 * HOUR;

/// How many datapoints one `GetMetricStatistics` call may answer with: "The maximum number of data
/// points returned from a single call is 1,440."
/// (`smithy_query(query="doc",shape="GetMetricStatistics")`) — a row whose window and granularity
/// ask for more than that is read through the retrieving reader alone, which paginates instead.
const MAX_STATISTICS_DATAPOINTS: f64 = 1_440.0;

/// Publish one high-resolution datum of `metric` at `at`.
async fn publish(router: &smithy_server_runtime::MultiServiceRouter, metric: &str, at: f64) {
    ok(
        router,
        "PutMetricData",
        &json!({
            "Namespace": NAMESPACE,
            "MetricData": [{
                "MetricName": metric,
                "Value": 7.0,
                "Unit": "Count",
                "StorageResolution": 1,
                "Timestamp": at,
            }],
        }),
    )
    .await;
}

/// The values the aggregating read answers with over `[start, end)` at `period`.
async fn aggregated(
    router: &smithy_server_runtime::MultiServiceRouter,
    metric: &str,
    start: f64,
    end: f64,
    period: i64,
) -> Vec<f64> {
    let answered = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "StartTime": start,
            "EndTime": end,
            "Period": period,
            "Statistics": ["Sum"],
        }),
    )
    .await;
    answered
        .get("Datapoints")
        .and_then(Value::as_array)
        .map(|points| {
            points
                .iter()
                .filter_map(|point| point.get("Sum").and_then(Value::as_f64))
                .collect()
        })
        .unwrap_or_default()
}

/// The values the retrieving read answers with over the same range and granularity.
async fn retrieved(
    router: &smithy_server_runtime::MultiServiceRouter,
    metric: &str,
    start: f64,
    end: f64,
    period: i64,
) -> Vec<f64> {
    let answered = ok(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": [{
                "Id": "m1",
                "MetricStat": {
                    "Metric": {"Namespace": NAMESPACE, "MetricName": metric},
                    "Period": period,
                    "Stat": "Sum",
                },
            }],
            "StartTime": start,
            "EndTime": end,
        }),
    )
    .await;
    answered
        .get("MetricDataResults")
        .and_then(Value::as_array)
        .and_then(|results| results.first())
        .and_then(|result| result.get("Values"))
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// RULE: a range whose start sits AT a tier's published edge is read at that tier's granularity,
/// and one whose start sits a minute past it is not.
#[tokio::test]
async fn a_range_starting_at_a_tiers_edge_is_read_at_that_tiers_granularity() {
    let router = build_router();
    let now = now_secs().floor();
    // The datapoint every row reads is two minutes old, so it is inside every window below and
    // held by every tier ("Data points with a period of less than 60 seconds are available for 3
    // hours"): what each row varies is the START of the range and the granularity, which is what
    // decides the tier the read is answered out of.
    let published = now - 120.0;

    // (case, how far back the window starts, the period, whether the datapoint shows). Each
    // period is one a tier admits and the NEXT tier does not — below a minute for the three-hour
    // tier, a multiple of 60 that is no multiple of 300 for the fifteen-day one, a multiple of
    // 300 that is no multiple of 3,600 for the sixty-three-day one — so the row turns on the
    // boundary alone, and each boundary is covered from both sides.
    let rows: [(&str, f64, i64, bool); 6] = [
        ("the three-hour tier's own edge", 3.0 * HOUR, 30, true),
        (
            "a minute past the three-hour tier",
            3.0 * HOUR + 120.0,
            30,
            false,
        ),
        ("the fifteen-day tier's own edge", 15.0 * DAY, 960, true),
        (
            "a minute past the fifteen-day tier",
            15.0 * DAY + 120.0,
            960,
            false,
        ),
        (
            "the sixty-three-day tier's own edge",
            63.0 * DAY,
            3_900,
            true,
        ),
        (
            "a minute past the sixty-three-day tier",
            63.0 * DAY + 120.0,
            3_900,
            false,
        ),
    ];

    for (index, (case, window, period, visible)) in rows.into_iter().enumerate() {
        let metric = format!("TierEdge{index}");
        publish(&router, &metric, published).await;
        let start = now - window;
        #[allow(clippy::cast_precision_loss)]
        let end = now + period as f64;
        let expected: Vec<f64> = if visible { vec![7.0] } else { Vec::new() };

        let answered = retrieved(&router, &metric, start, end, period).await;
        assert_eq!(
            answered, expected,
            "case {case:?}: expected GetMetricData to answer {expected:?}, got {answered:?}"
        );

        // The aggregating read answers the same rows, except where the window and the granularity
        // together ask for more datapoints than one of its calls returns.
        #[allow(clippy::cast_precision_loss)]
        let asked = (end - start) / period as f64;
        if asked <= MAX_STATISTICS_DATAPOINTS {
            let aggregated = aggregated(&router, &metric, start, end, period).await;
            assert_eq!(
                aggregated, expected,
                "case {case:?}: expected GetMetricStatistics to answer {expected:?}, got \
                 {aggregated:?}"
            );
        }
    }
}
