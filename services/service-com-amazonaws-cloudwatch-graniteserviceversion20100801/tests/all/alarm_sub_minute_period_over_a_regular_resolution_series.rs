// SPDX-License-Identifier: CC0-1.0

//! What a metric alarm whose `Period` is SUB-MINUTE grades when the series it watches is stored
//! at REGULAR resolution — the pairing a workload that publishes plain datapoints and a
//! deployment that declares a 10, 20 or 30 second alarm over them produce.
//!
//! ONE rule, asserted over a table: **an alarm's evaluation looks over a RANGE of windows wider
//! than `EvaluationPeriods` and grades the `EvaluationPeriods` most recent datapoints the series
//! REALLY holds in it** — CloudWatch "attempts to retrieve a higher number of data points than
//! the number specified as Evaluation Periods", "all real data points in the evaluation range
//! are included in the evaluation", and the missing-data treatment fills what is still missing
//! "only as few times as possible". A regular-resolution datapoint is stored at one-minute
//! granularity ("Setting this to 60 specifies this metric as a regular-resolution metric, which
//! CloudWatch stores at 1-minute resolution", `MetricDatum$StorageResolution`), so an alarm
//! whose period is finer than a minute has windows the series holds no datapoint in AT ALL
//! between the ones it does — and those holes must not decide the alarm while real datapoints
//! are there to be graded. A client who deploys a 30-second alarm over such a series therefore
//! sees it reach `ALARM` on breaching readings and `OK` on clearing ones, rather than sitting in
//! the state it was created in.
//!
//! The rows differ along what the rule generalises over: the alarm's period (10, 20 and 30
//! seconds — the sub-minute cadences `PutMetricAlarm$Period` publishes — and 60, the regular
//! cadence, as the control), the statistic the window is folded by (an aggregate and an
//! `ExtendedStatistic` percentile), the missing-data treatment of the holes (`notBreaching`,
//! `missing` and `ignore`, the three that substitute no breaching datapoint) and whether the
//! readings published breach. Source for the members and their documented values:
//! `smithy_query(query="operation", operation="PutMetricAlarm")` and
//! `smithy_query(query="doc", shape="MetricDatum", member="StorageResolution")`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, ok, wait_for_period_room, LOOK_INTERVAL};

/// The namespace and metric every row of the table watches.
const NAMESPACE: &str = "Custom/RegularResolutionSubMinuteAlarm";
const METRIC: &str = "Time";

/// The threshold every row's alarm is declared with, and the two readings a row publishes: one
/// over that threshold and one well under it.
const THRESHOLD: f64 = 15_000.0;
const BREACHING_READING: f64 = 19_500.0;
const CLEARING_READING: f64 = 1_200.0;

/// How many readings a row publishes, each in a MINUTE of its own — the granularity a
/// regular-resolution series is stored at, so each one is a datapoint of its own however fine the
/// alarm's period is. More than the alarm's own look-back, so what is asserted is that the
/// evaluation reaches the datapoints the series holds rather than that it reaches exactly as far
/// back as its look-back.
const READINGS: i64 = 6;

/// How many of those datapoints each row's alarm grades.
const EVALUATION_PERIODS: i64 = 3;

/// A minute, in seconds: the granularity every reading below is spaced by.
const MINUTE_SECS: f64 = 60.0;

/// How much of the minute the table anchors in has to be left when it anchors.
///
/// Every reading is stamped relative to the newest minute that had CLOSED when the table was
/// anchored ([`newest_closed_minute`]), while the range an evaluation grades is counted back from
/// the window the clock has carried it to: once the clock crosses into the next minute, every
/// reading is one minute further back than it was placed, and the oldest of the ones a row's alarm
/// has to grade falls out of that range. So the table asks for enough of the minute to publish its
/// series, declare its alarms and read every verdict inside the minute it anchored in — many times
/// what that work takes, rather than a budget the host's speed could exhaust.
const ANCHOR_ROOM_SECS: f64 = 30.0;

/// How long a row looks for the verdict its alarm is owed before giving up on it.
///
/// An alarm's first evaluation becomes due a span after the write that configured it
/// (`crate::state::alarm_evaluation::WRITE_EVALUATION_DELAY_SECS`, which
/// `harness::PAST_EVALUATION_DELAY` is measured from), and this deadline is many times that span:
/// a row waits for the STATE rather than for a span to pass, so nothing it asserts depends on how
/// fast the host ran, and a row whose alarm never reaches its verdict fails on the document it last
/// read instead of hanging. It is also well under the room the table anchored with, so a row that
/// does run out of it reports on the minute the table placed its readings in.
const GRADED_WAIT: Duration = Duration::from_secs(15);

/// One row of the table.
struct Row {
    case: &'static str,
    /// The dimension value that makes this row its own time series, and its alarm's name.
    key: &'static str,
    /// The alarm's `Period`, in seconds.
    period: i32,
    /// The alarm's `Statistic`, for a row that grades with one.
    statistic: Option<&'static str>,
    /// The alarm's `ExtendedStatistic`, for a row that grades with a percentile.
    extended_statistic: Option<&'static str>,
    /// The alarm's `TreatMissingData`.
    treat_missing_data: &'static str,
    /// The reading every datapoint of this row carries.
    reading: f64,
    /// The state the evaluation must put the alarm in.
    state: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded cadence: a p90 alarm at Period 30 over breaching readings",
        key: "p90-30-breaching",
        period: 30,
        statistic: None,
        extended_statistic: Some("p90"),
        treat_missing_data: "notBreaching",
        reading: BREACHING_READING,
        state: "ALARM",
    },
    Row {
        case: "the same alarm once the readings clear",
        key: "p90-30-clearing",
        period: 30,
        statistic: None,
        extended_statistic: Some("p90"),
        treat_missing_data: "notBreaching",
        reading: CLEARING_READING,
        state: "OK",
    },
    Row {
        case: "an average alarm at Period 10 over breaching readings",
        key: "avg-10-breaching",
        period: 10,
        statistic: Some("Average"),
        extended_statistic: None,
        treat_missing_data: "notBreaching",
        reading: BREACHING_READING,
        state: "ALARM",
    },
    Row {
        case: "a maximum alarm at Period 20 whose holes are left out of the evaluation",
        key: "max-20-breaching",
        period: 20,
        statistic: Some("Maximum"),
        extended_statistic: None,
        treat_missing_data: "missing",
        reading: BREACHING_READING,
        state: "ALARM",
    },
    Row {
        case: "an alarm at Period 30 whose holes are ignored",
        key: "avg-30-ignored",
        period: 30,
        statistic: Some("Average"),
        extended_statistic: None,
        treat_missing_data: "ignore",
        reading: BREACHING_READING,
        state: "ALARM",
    },
    Row {
        case: "the regular cadence as the control: Period 60 over breaching readings",
        key: "avg-60-breaching",
        period: 60,
        statistic: Some("Average"),
        extended_statistic: None,
        treat_missing_data: "notBreaching",
        reading: BREACHING_READING,
        state: "ALARM",
    },
    Row {
        case: "the regular cadence once the readings clear",
        key: "avg-60-clearing",
        period: 60,
        statistic: Some("Average"),
        extended_statistic: None,
        treat_missing_data: "notBreaching",
        reading: CLEARING_READING,
        state: "OK",
    },
];

/// The instant the newest whole minute that has CLOSED began at.
///
/// Every reading is stamped on a minute boundary at or before this one, so the minute a reading is
/// aggregated into is one no datapoint can still be published into — which is what makes it a
/// minute an alarm's evaluation grades, whatever the alarm's own period is.
fn newest_closed_minute() -> f64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    (now / MINUTE_SECS).floor() * MINUTE_SECS - MINUTE_SECS
}

/// The document `DescribeAlarms` answers for `row`'s alarm, which is that alarm alone.
async fn reported(router: &MultiServiceRouter, row: &Row) -> Value {
    let answered = ok(
        router,
        "DescribeAlarms",
        &json!({ "AlarmNames": [row.key], "AlarmTypes": ["MetricAlarm"] }),
    )
    .await;
    let alarms = answered["MetricAlarms"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        alarms.len(),
        1,
        "case {:?}: expected exactly the alarm {:?}, got {answered}",
        row.case,
        row.key
    );
    alarms.into_iter().next().unwrap_or(Value::Null)
}

/// Look at `row`'s alarm until it reports the state the row expects, and answer the document it
/// then read.
///
/// A wait on the CONDITION, with the generous deadline above: the first evaluation of an alarm
/// becomes due a moment after the write that configured it ("the alarm state is immediately set to
/// INSUFFICIENT_DATA. The alarm is then evaluated and its state is set appropriately",
/// `PutMetricAlarm`), and a row asks for the state that evaluation owes rather than for the span it
/// is owed in.
async fn until_graded(router: &MultiServiceRouter, row: &Row) -> Value {
    let deadline = Instant::now() + GRADED_WAIT;
    loop {
        let alarm = reported(router, row).await;
        if alarm["StateValue"].as_str() == Some(row.state) || Instant::now() >= deadline {
            return alarm;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_sub_minute_alarm_grades_the_regular_resolution_datapoints_the_series_holds() {
    let router = build_router();
    // The whole table is anchored in ONE minute and read inside it, so the windows every row's
    // readings were placed in are the windows its alarm's evaluation still counts back over.
    wait_for_period_room(MINUTE_SECS, ANCHOR_ROOM_SECS).await;
    let newest = newest_closed_minute();
    for row in ROWS {
        // The series: one reading per minute, published with NO `StorageResolution`, which is
        // "the default of 60" — a regular-resolution series, stored at one-minute granularity.
        let data: Vec<Value> = (0..READINGS)
            .map(|back| {
                #[allow(clippy::cast_precision_loss)]
                let at = newest - (back as f64) * MINUTE_SECS;
                json!({
                    "MetricName": METRIC,
                    "Dimensions": [{ "Name": "Case", "Value": row.key }],
                    "Value": row.reading,
                    "Unit": "Milliseconds",
                    "Timestamp": at,
                })
            })
            .collect();
        ok(
            &router,
            "PutMetricData",
            &json!({ "Namespace": NAMESPACE, "MetricData": data }),
        )
        .await;

        let mut alarm = json!({
            "AlarmName": row.key,
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": [{ "Name": "Case", "Value": row.key }],
            "Period": row.period,
            "EvaluationPeriods": EVALUATION_PERIODS,
            "Threshold": THRESHOLD,
            "ComparisonOperator": "GreaterThanThreshold",
            "TreatMissingData": row.treat_missing_data,
            "ActionsEnabled": false,
        });
        if let Some(statistic) = row.statistic {
            alarm["Statistic"] = json!(statistic);
        }
        if let Some(percentile) = row.extended_statistic {
            alarm["ExtendedStatistic"] = json!(percentile);
        }
        ok(&router, "PutMetricAlarm", &alarm).await;
    }

    for row in ROWS {
        // The series really holds one datapoint per minute — the granularity a regular-resolution
        // series is stored at — which is what the alarm below has to grade.
        let read = ok(
            &router,
            "GetMetricStatistics",
            &json!({
                "Namespace": NAMESPACE,
                "MetricName": METRIC,
                "Dimensions": [{ "Name": "Case", "Value": row.key }],
                "StartTime": newest - 3_600.0,
                "EndTime": newest + 3_600.0,
                "Period": 60,
                "Statistics": ["Average", "SampleCount"],
            }),
        )
        .await;
        let held = read["Datapoints"].as_array().map_or(0, Vec::len);
        assert_eq!(
            i64::try_from(held).unwrap_or_default(),
            READINGS,
            "case {:?}: expected the series to hold {READINGS} regular-resolution datapoint(s), \
             got {read}",
            row.case
        );

        let alarm = until_graded(&router, row).await;
        assert_eq!(
            alarm["StateValue"].as_str(),
            Some(row.state),
            "case {:?}: expected the alarm over {READINGS} regular-resolution reading(s) of {} \
             to be {:?}, got {alarm}",
            row.case,
            row.reading,
            row.state
        );
        // ...and it is the DATAPOINTS it graded that decided it, not a hole a treatment filled:
        // the sentence CloudWatch explains the state with names the readings it compared.
        let reason = alarm["StateReason"].as_str().unwrap_or_default();
        assert!(
            reason.contains(&format!("{}", row.reading)),
            "case {:?}: expected the explanation to name the reading {} it graded, got {reason:?}",
            row.case,
            row.reading
        );
    }
}
