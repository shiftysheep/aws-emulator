// SPDX-License-Identifier: CC0-1.0

//! WHEN the datapoints a client has just published decide the metric alarm that watches them, end
//! to end over the wire.
//!
//! ONE rule, asserted over a table: **a rolling (sliding) evaluation grades the period the clock is
//! IN once that period can hold no value the alarm has not already read, and waits for it to close
//! otherwise.** A period is one datapoint out of every observation stamped inside it — "CloudWatch
//! aggregates all data points with time stamps that fall within each one-hour period"
//! (`smithy_query(query="doc",shape="GetMetricStatistics")`) — so what an evaluation cannot
//! conclude of the period the clock is in is that it held NOTHING. How many values the series can
//! have inside it is the granularity that series is STORED at: "Setting this to 1 specifies this
//! metric as a high-resolution metric, so that CloudWatch stores the metric with sub-minute
//! resolution down to one second. Setting this to 60 specifies this metric as regular resolution,
//! which CloudWatch stores at 1-minute resolution."
//! (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`), so a series stored
//! at a granularity at least as wide as the alarm's period has exactly one value instant in each
//! period and no room for another — the value such a period already holds is the whole of what the
//! alarm can read there, and withholding the verdict over it would withhold a verdict over data the
//! alarm HAS.
//!
//! Which range of the series an evaluation covers at all is what the alarm's evaluation window
//! selects: "Set exactly one of its members, `SlidingWindow` or `WallClockWindow`. If you don't set
//! `EvaluationWindow`, the alarm uses a `SlidingWindow` by default."
//! (`smithy_query(query="shape",shape="EvaluationWindow")`), a sliding window being the one that
//! "advances each time the alarm is evaluated, forming a rolling time window". Every row here takes
//! that default, the window a client writing an alarm gets without asking.
//!
//! The rows differ along what the rule generalises over: the alarm's `Period` (each sub-minute
//! cadence `PutMetricAlarm` admits, the minute and two multiples of it), the granularity the
//! datapoint is stored at (regular, named and unnamed, and high resolution), and which side of the
//! rule the pair of the two puts the row on. Either way the SAME datapoint decides the row's alarm
//! in the end, which the second half of the test asserts.
//!
//! The second test is the other face of the same rule, on the one state a caller writes directly: a
//! state `SetAlarmState` forced is taken back by the alarm's own next evaluation, and a client that
//! publishes into the series has asked for that evaluation — while an alarm nothing publishes for
//! keeps the forced state for its own cadence.
//!
//! `PutMetricData` stamps a datapoint at the instant of the call when the client names no time
//! stamp — "If you do not specify a time stamp, the time stamp of the data point is the time that
//! `PutMetricData` was called"
//! (`smithy_query(query="doc",shape="MetricDatum",member="Timestamp")`) — which is how every row
//! publishes: the period the clock is in is where a client's own publish lands.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, described_alarm, ok, wait_for_evaluation, wait_for_period_room, AlarmKind,
    LOOK_INTERVAL, WORK_WAIT,
};

/// The customer namespace every row publishes into, so the datapoint goes over the wire the way a
/// client's does (`PutMetricData` refuses an `AWS/` namespace).
const NAMESPACE: &str = "Custom/JustPublishedPeriods";

/// The metric every row watches inside it, and the dimension that gives each row a series of its
/// own.
const METRIC: &str = "Load";
const DIMENSION: &str = "Case";

/// The threshold every row is graded against and the value it publishes, which breaches it.
const THRESHOLD: f64 = 10.0;
const BREACHING_VALUE: f64 = 99.0;

/// A value on the other side of that threshold, for the alarm whose forced state is taken back by
/// the verdict over its series.
const CLEAR_VALUE: f64 = THRESHOLD - 1.0;

/// The granularity a REGULAR-resolution series has values at, in seconds, which is the phase the
/// first test's rows are placed against.
const MINUTE_SECS: f64 = 60.0;

/// How much of the minute must still be ahead when the rows publish: enough for every row's
/// publish, its alarm write and the read after the evaluation delay to land while the minute they
/// fell in is STILL open, so the half of the rule about a period that may hold more is exercised on
/// a period that really can. Nothing is asserted about the span — a crossed boundary only closes
/// that minute, which the second half waits for anyway.
const MINUTE_ROOM_SECS: f64 = 20.0;

/// The states a row may read, of the modelled catalog (`StateValue`: `OK | ALARM |
/// INSUFFICIENT_DATA`).
const ALARM: &str = "ALARM";
const OK: &str = "OK";
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// One row: the alarm's cadence, the resolution its datapoint is stored at, and whether the period
/// that datapoint lands in can hold no further value — the pair of the two deciding whether the
/// verdict is reached at the first evaluation or only once that period has closed.
struct Row {
    case: &'static str,
    /// `MetricAlarm$Period`, in seconds: one of "10, 20, 30, and any multiple of 60"
    /// (`PutMetricAlarmInput$Period`).
    period: i64,
    /// The `StorageResolution` the datapoint is published with, or `None` for a publish that names
    /// none — "This field is optional, if you do not specify it the default of 60 is used"
    /// (`MetricDatum$StorageResolution`), which is the regular resolution.
    storage_resolution: Option<i64>,
    /// Whether the first evaluation already grades the period the datapoint landed in.
    graded_at_once: bool,
}

/// The table: one row per shape the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        // The shape a client that publishes its own gauge and watches it on the regular cadence
        // writes: the period and the granularity the series has values at are the same span.
        case: "a one-minute alarm over a regular-resolution series",
        period: 60,
        storage_resolution: None,
        graded_at_once: true,
    },
    Row {
        case: "a one-minute alarm over a series published at the stated regular resolution",
        period: 60,
        storage_resolution: Some(60),
        graded_at_once: true,
    },
    Row {
        // A period FINER than the granularity: the minute the datapoint is stored in opens at or
        // before the sub-minute period the clock is in, so the value is already in a period the
        // alarm can read.
        case: "the shortest cadence over a regular-resolution series",
        period: 10,
        storage_resolution: None,
        graded_at_once: true,
    },
    Row {
        case: "a twenty-second cadence over a regular-resolution series",
        period: 20,
        storage_resolution: None,
        graded_at_once: true,
    },
    Row {
        case: "a thirty-second cadence over a regular-resolution series",
        period: 30,
        storage_resolution: None,
        graded_at_once: true,
    },
    Row {
        // A period WIDER than that granularity: the period the clock is in has further minutes to
        // come, so the alarm waits for it.
        case: "a two-minute alarm over a regular-resolution series",
        period: 120,
        storage_resolution: None,
        graded_at_once: false,
    },
    Row {
        case: "a five-minute alarm over a regular-resolution series",
        period: 300,
        storage_resolution: None,
        graded_at_once: false,
    },
    Row {
        // A HIGH-resolution series has a value instant in every second, so every period of it has
        // room for more whatever the cadence.
        case: "a one-minute alarm over a high-resolution series",
        period: 60,
        storage_resolution: Some(1),
        graded_at_once: false,
    },
];

/// The dimension set the series at `index` is published and watched under: one per alarm, so no
/// alarm of this suite reads another's series.
fn dimensions(index: usize) -> Value {
    json!([{"Name": DIMENSION, "Value": format!("row-{index}")}])
}

/// Publish one datapoint of the series at `index`, stamped at the instant of the call: the period
/// the clock is in is where it lands.
async fn publish(
    router: &MultiServiceRouter,
    index: usize,
    value: f64,
    storage_resolution: Option<i64>,
) {
    let mut datum = json!({
        "MetricName": METRIC,
        "Dimensions": dimensions(index),
        "Value": value,
    });
    if let Some(resolution) = storage_resolution {
        datum["StorageResolution"] = json!(resolution);
    }
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": [datum]}),
    )
    .await;
}

/// Configure the alarm `name` over the series at `index`, evaluated on `period` seconds.
///
/// `ignore` is the missing-data arm every alarm here carries: "the current alarm state is
/// maintained" (`PutMetricAlarmInput$TreatMissingData`), so nothing but a GRADED datapoint can move
/// the alarm off the state it stands in — the state each half of the rule reads is one only the
/// verdict over a published datapoint produces.
async fn given_alarm(router: &MultiServiceRouter, name: &str, index: usize, period: i64) {
    ok(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": dimensions(index),
            "Statistic": "Maximum",
            "Period": period,
            "EvaluationPeriods": 1,
            "DatapointsToAlarm": 1,
            "Threshold": THRESHOLD,
            "ComparisonOperator": "GreaterThanOrEqualToThreshold",
            "TreatMissingData": "ignore",
            "ActionsEnabled": false,
        }),
    )
    .await;
}

/// The `StateValue` `DescribeAlarms` reports for the metric alarm `name`.
async fn reported_state(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let alarm = described_alarm(router, AlarmKind::Metric, name)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: DescribeAlarms reports no alarm {name}"));
    alarm
        .get("StateValue")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Look at `name` until it reports `wanted`, and answer what it last reported — a wait on the
/// CONDITION with a generous deadline, so a case that never reaches the verdict fails on what it
/// last read instead of hanging, and nothing is asserted about how long it took.
async fn until_state(router: &MultiServiceRouter, case: &str, name: &str, wanted: &str) -> String {
    let deadline = Instant::now() + WORK_WAIT;
    loop {
        let reported = reported_state(router, case, name).await;
        if reported == wanted || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE: the period the clock is in is graded once it can hold no value the alarm has not read, and
/// waited out otherwise — either way the datapoint the client published is what decides the alarm.
#[tokio::test]
async fn a_just_published_datapoint_decides_the_alarm_once_its_period_can_hold_no_more() {
    // Every row watches its own series, so all of them are driven on ONE emulator and the phase of
    // the minute is waited for once rather than per row.
    let router = build_router();
    wait_for_period_room(MINUTE_SECS, MINUTE_ROOM_SECS).await;

    let names: Vec<String> = (0..ROWS.len())
        .map(|index| format!("just-published-period-{index}"))
        .collect();
    for ((index, row), name) in ROWS.iter().enumerate().zip(&names) {
        publish(&router, index, BREACHING_VALUE, row.storage_resolution).await;
        given_alarm(&router, name, index, row.period).await;
    }

    // The evaluation the write owes has run, and the period each row published into is still the
    // one the clock is in: a row whose series can hold no further value there has its verdict,
    // and a row whose series can is still reporting the state its write left behind.
    wait_for_evaluation();
    for (row, name) in ROWS.iter().zip(&names) {
        let case = row.case;
        let expected = if row.graded_at_once {
            ALARM
        } else {
            INSUFFICIENT_DATA
        };
        let reported = reported_state(&router, case, name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected} while the period the datapoint was published into \
             is the one the clock is in, got {reported:?}"
        );
    }

    // And once that period has closed, the rows that waited are decided by the same datapoint:
    // what the rule holds back is the instant of the verdict, never the verdict itself.
    for (row, name) in ROWS.iter().zip(&names) {
        let case = row.case;
        let reported = until_state(&router, case, name, ALARM).await;
        assert_eq!(
            reported, ALARM,
            "case {case:?}: expected the published datapoint to decide the alarm, got \
             {reported:?}"
        );
    }
}

/// The cadences the second test drives, both of them periods a regular-resolution series can hold
/// no further value inside, so each row's verdict is reached over the datapoint it publishes rather
/// than a minute later.
const FORCED_PERIODS: &[i64] = &[60, 30];

/// RULE: a state `SetAlarmState` forces stands until the alarm's next evaluation, and a datapoint of
/// the series the alarm grades brings that evaluation forward — while an alarm nothing publishes for
/// keeps the force for its own cadence.
///
/// "Temporarily sets the state of an alarm for testing purposes. […] Metric alarms returns to their
/// actual state quickly, often within seconds."
/// (`smithy_query(query="operation",operation="SetAlarmState")`) says what takes a forced state
/// back: the alarm's own next evaluation. An alarm is evaluated FROM the datapoints of the metric it
/// watches — "The length, in seconds, used each time the metric specified in `MetricName` is
/// evaluated" (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="Period")`) — so a
/// client that forces a state and then publishes into that series has asked for the verdict over it,
/// and the two alarms of each row differ in exactly that one thing.
#[tokio::test]
async fn a_forced_state_is_taken_back_once_the_series_the_alarm_grades_is_published_into() {
    let router = build_router();
    // (case, the alarm published for, the alarm nothing publishes for, the series index of each)
    let mut rows: Vec<(String, String, String, usize)> = Vec::with_capacity(FORCED_PERIODS.len());
    for (index, period) in FORCED_PERIODS.iter().enumerate() {
        let case = format!("a {period}-second cadence");
        let published = format!("forced-published-{index}");
        let quiet = format!("forced-quiet-{index}");
        // Two series, one per alarm, kept clear of the first test's rows.
        let published_series = 1_000 + index;
        given_alarm(&router, &published, published_series, *period).await;
        given_alarm(&router, &quiet, 2_000 + index, *period).await;
        for name in [&published, &quiet] {
            ok(
                &router,
                "SetAlarmState",
                &json!({
                    "AlarmName": name,
                    "StateValue": ALARM,
                    "StateReason": "driven by this suite",
                }),
            )
            .await;
            let straight_after = reported_state(&router, &case, name).await;
            assert_eq!(
                straight_after, ALARM,
                "case {case:?}: the caller reading straight after the force must see the state it \
                 forced, got {straight_after:?}"
            );
        }
        rows.push((case, published, quiet, published_series));
    }

    // The series of each row's FIRST alarm is published into, with a datapoint on the other side of
    // the threshold: the state its evaluation computes is one the force never put there, so the
    // reclaim is visible as a state rather than only as an explanation.
    for (_, _, _, published_series) in &rows {
        publish(&router, *published_series, CLEAR_VALUE, None).await;
    }

    for (case, published, quiet, _) in &rows {
        let reclaimed = until_state(&router, case, published, OK).await;
        assert_eq!(
            reclaimed, OK,
            "case {case:?}: expected the evaluation over the published series to take the forced \
             state back to the state that series decides, got {reclaimed:?}"
        );
        // And the row's other alarm, over a series nothing published into, is still reporting the
        // state the client forced: nothing asked its evaluation for anything.
        let still_forced = reported_state(&router, case, quiet).await;
        assert_eq!(
            still_forced, ALARM,
            "case {case:?}: expected an alarm nothing publishes for to keep the forced state, got \
             {still_forced:?}"
        );
    }
}
