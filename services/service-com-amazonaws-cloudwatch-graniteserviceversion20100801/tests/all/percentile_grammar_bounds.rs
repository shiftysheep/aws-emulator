// SPDX-License-Identifier: CC0-1.0

//! Where the PERCENTILE form of an extended statistic ends.
//!
//! The rule asserted here: **a percentile names a percentage whose WHOLE-NUMBER part is at most
//! 100** — "The percentile statistics. Specify values between p0.0 and p100."
//! (`smithy_query(query="doc",shape="GetMetricStatisticsInput",member="ExtendedStatistics")`) —
//! so the form runs to that whole number and every fraction after it (`p100.01`, `p100.99` are
//! places in the same last percent of the same distribution), while the next whole percent
//! (`p101`) is past the distribution and names no statistic at all.
//!
//! One grammar answers every member a percentile arrives on, so the rows below drive the two
//! kinds of request that take one: an alarm's `ExtendedStatistic`, which a refusal answers as a
//! parameter VALUE it cannot serve, and a metric read's `ExtendedStatistics` list. The rows
//! differ along where the percentage sits relative to the top whole number — below it, on it,
//! a fraction above it (at either end of that fraction), a whole percent above it, far above it
//! — and along how many decimals it carries, not along a name.
//!
//! An accepted alarm is read back through `DescribeAlarms`, which reports the statistic exactly
//! as the request spelled it and reports no basic `Statistic` beside it.

use serde_json::{json, Value};

use crate::harness::{
    build_router, call, described_alarm, error_code, error_message, merged, metric_alarm_request,
    now_secs, AlarmKind,
};

/// The error class a value this service cannot serve on the member it arrived on carries.
const PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// How this service states such a value.
fn value_not_supported(value: &str, parameter: &str) -> String {
    format!("The value {value} for parameter {parameter} is not supported.")
}

/// The percentages the form admits, spanning the top whole number and the fractions after it.
const ADMITTED: [&str; 8] = [
    "p0",      // the bottom of the range
    "p0.0",    // the bottom, spelled with a fraction
    "p50",     // the middle
    "p99.9",   // a fraction below the top whole number
    "p100",    // the top whole number itself
    "p100.01", // the smallest fraction past it the recorded form carries
    "p100.5",  // half a percent past it
    "p100.99", // the largest two-decimal fraction before the next whole percent
];

/// The percentages it does not: a whole percent past the top, and beyond.
const REFUSED: [&str; 4] = ["p101", "p101.5", "p1000", "p1000.5"];

#[tokio::test]
async fn an_alarm_takes_every_percentile_up_to_the_whole_number_past_the_top() {
    let router = build_router();

    for statistic in ADMITTED {
        let name = format!("percentile-ok-{statistic}");
        let request = merged(
            metric_alarm_request(&name),
            &json!({"Statistic": Value::Null, "ExtendedStatistic": statistic}),
        );
        let (status, body) = call(&router, "PutMetricAlarm", &request).await;
        assert_eq!(
            status, 200,
            "case {statistic:?}: expected the alarm to be created, got {status} with {body}"
        );
        let stored = described_alarm(&router, AlarmKind::Metric, &name)
            .await
            .unwrap_or_default();
        assert_eq!(
            stored.get("ExtendedStatistic").and_then(Value::as_str),
            Some(statistic),
            "case {statistic:?}: the alarm reports the statistic as sent, got {stored}"
        );
        assert!(
            stored.get("Statistic").is_none(),
            "case {statistic:?}: a percentile alarm reports no basic Statistic, got {stored}"
        );
    }

    for statistic in REFUSED {
        let name = format!("percentile-refused-{statistic}");
        let request = merged(
            metric_alarm_request(&name),
            &json!({"Statistic": Value::Null, "ExtendedStatistic": statistic}),
        );
        let (status, body) = call(&router, "PutMetricAlarm", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, PARAMETER_VALUE),
            "case {statistic:?}: expected HTTP 400 {PARAMETER_VALUE}, got {status} with {body}"
        );
        let message = error_message(&body);
        let expected = value_not_supported(statistic, "ExtendedStatistic");
        assert_eq!(
            message, expected,
            "case {statistic:?}: expected {expected:?}, got {message:?}"
        );
        let stored = described_alarm(&router, AlarmKind::Metric, &name).await;
        assert_eq!(
            stored, None,
            "case {statistic:?}: a refused statistic must store no alarm, got {stored:?}"
        );
    }
}

#[tokio::test]
async fn a_metric_read_is_judged_by_the_same_percentile_bound() {
    let router = build_router();
    let at = now_secs() - 120.0;

    for statistic in ADMITTED {
        let (status, body) = call(
            &router,
            "GetMetricStatistics",
            &read(at, json!({"ExtendedStatistics": [statistic]})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {statistic:?}: expected the read to be served, got {status} with {body}"
        );
    }

    for statistic in REFUSED {
        let (status, body) = call(
            &router,
            "GetMetricStatistics",
            &read(at, json!({"ExtendedStatistics": [statistic]})),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, PARAMETER_VALUE),
            "case {statistic:?}: expected HTTP 400 {PARAMETER_VALUE}, got {status} with {body}"
        );
    }
}

/// A `GetMetricStatistics` request over a ten-minute window ending now, with `patch` merged in.
fn read(at: f64, patch: Value) -> Value {
    merged(
        json!({
            "Namespace": "Custom/Percentiles",
            "MetricName": "Latency",
            "StartTime": at - 600.0,
            "EndTime": at + 600.0,
            "Period": 60,
        }),
        &patch,
    )
}
