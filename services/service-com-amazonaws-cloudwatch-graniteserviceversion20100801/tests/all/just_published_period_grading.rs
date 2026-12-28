// SPDX-License-Identifier: CC0-1.0

//! WHEN the datapoints a client has just published decide the metric alarm that watches them, end
//! to end over the wire.
//!
//! ONE rule, asserted over a table: **an evaluation grades only the periods that have CLOSED, so a
//! datapoint published into the period the clock is IN decides the alarm no earlier than the
//! instant that period ends — the publish, the grading and the transition it produces cannot all
//! happen inside the period being graded.** A period is one datapoint out of every observation
//! stamped inside it — "CloudWatch aggregates all data points with time stamps that fall within
//! each one-hour period" (`smithy_query(query="doc",shape="GetMetricStatistics")`) — and that
//! aggregation is not in while the period is still being published into, so an evaluation running
//! inside it can conclude nothing of it: neither that it held nothing, nor that what it holds now
//! is all it will hold.
//!
//! Which period a datapoint falls in is decided by the instant it is stored at, and that is what
//! its publisher declared: "Setting this to 1 specifies this metric as a high-resolution metric, so
//! that CloudWatch stores the metric with sub-minute resolution down to one second. Setting this to
//! 60 specifies this metric as regular resolution, which CloudWatch stores at 1-minute resolution."
//! (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`) — a
//! regular-resolution datapoint is stored in the minute it was published in, a high-resolution one
//! in the second. Which range of the series an evaluation covers at all is what the alarm's
//! evaluation window selects: "Set exactly one of its members, `SlidingWindow` or
//! `WallClockWindow`. If you don't set `EvaluationWindow`, the alarm uses a `SlidingWindow` by
//! default." (`smithy_query(query="shape",shape="EvaluationWindow")`), a sliding window being the
//! one that "advances each time the alarm is evaluated, forming a rolling time window". Every row
//! here takes that default, the window a client writing an alarm gets without asking, whose
//! boundaries are counted back from the granule its series is read at — the minute, or the alarm's
//! own period where that is finer.
//!
//! The rows differ along what the rule generalises over: the alarm's `Period` (a sub-minute
//! cadence, the minute and two multiples of it), the granularity the datapoint is stored at
//! (regular, named and unnamed, and high resolution), and so how wide the period that has to close
//! is. Every row asserts the same two things: no verdict over the datapoint while its period is
//! open, and the verdict over exactly that datapoint once the period has closed, written no earlier
//! than the close.
//!
//! The second test is the other face of the same rule, on the one state a caller writes directly: a
//! state `SetAlarmState` forced is taken back by the alarm's own next evaluation once that
//! evaluation has a closed period to grade, and a client that publishes into the series has asked
//! for it — while an alarm nothing publishes for keeps the forced state for its own cadence.
//!
//! `PutMetricData` stamps a datapoint at the instant of the call when the client names no time
//! stamp — "If you do not specify a time stamp, the time stamp of the data point is the time that
//! `PutMetricData` was called"
//! (`smithy_query(query="doc",shape="MetricDatum",member="Timestamp")`) — which is the instant
//! every row publishes at, named explicitly so the row can say which period that datapoint fell in.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    alarm_stamp, build_router, described_alarm, now_secs, ok, wait_for_evaluation,
    wait_for_period_room, AlarmKind, LOOK_INTERVAL, WORK_WAIT,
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

/// The granularity a REGULAR-resolution series has values at, in seconds, which is also the widest
/// granule any row's rolling range is read at.
const MINUTE_SECS: f64 = 60.0;

/// The `StorageResolution` a high-resolution datapoint is published with, as
/// `MetricDatum$StorageResolution` takes it.
const HIGH_RESOLUTION: i64 = 1;

/// How much of the minute must still be ahead when the rows publish: enough for every row's
/// publish, its alarm write and the read after the evaluation delay to land while the period that
/// datapoint fell in is STILL open. Nothing is asserted about how long that takes — a row whose
/// period closed in between skips the open-period half and is only held to the other one, which is
/// the next thing the test waits for anyway.
const MINUTE_ROOM_SECS: f64 = 20.0;

/// The states a row may read, of the modelled catalog (`StateValue`: `OK | ALARM |
/// INSUFFICIENT_DATA`).
const ALARM: &str = "ALARM";
const OK: &str = "OK";
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// One row: the alarm's cadence and the resolution its datapoint is stored at — together deciding
/// how wide the period the datapoint lands in is, and so when that period closes.
struct Row {
    case: &'static str,
    /// `MetricAlarm$Period`, in seconds: one of "10, 20, 30, and any multiple of 60"
    /// (`PutMetricAlarmInput$Period`).
    period: i64,
    /// The `StorageResolution` the datapoint is published with, or `None` for a publish that names
    /// none — "This field is optional, if you do not specify it the default of 60 is used"
    /// (`MetricDatum$StorageResolution`), which is the regular resolution.
    storage_resolution: Option<i64>,
}

/// The table: one row per shape the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        // The shape a client that publishes its own gauge and watches it on the regular cadence
        // writes: the period and the granularity the series has values at are the same span.
        case: "a one-minute alarm over a regular-resolution series",
        period: 60,
        storage_resolution: None,
    },
    Row {
        case: "a one-minute alarm over a series published at the stated regular resolution",
        period: 60,
        storage_resolution: Some(60),
    },
    Row {
        // A period WIDER than that granularity: the period the clock is in has further minutes to
        // come, and the rolling range's end advances a minute at a time.
        case: "a two-minute alarm over a regular-resolution series",
        period: 120,
        storage_resolution: None,
    },
    Row {
        case: "a five-minute alarm over a regular-resolution series",
        period: 300,
        storage_resolution: None,
    },
    Row {
        // A HIGH-resolution series is stored in the second it was published in, so the period it
        // lands in is the one the clock is in whatever the cadence.
        case: "a one-minute alarm over a high-resolution series",
        period: 60,
        storage_resolution: Some(HIGH_RESOLUTION),
    },
    Row {
        case: "a thirty-second cadence over a high-resolution series",
        period: 30,
        storage_resolution: Some(HIGH_RESOLUTION),
    },
    Row {
        case: "the shortest cadence over a high-resolution series",
        period: 10,
        storage_resolution: Some(HIGH_RESOLUTION),
    },
];

/// The instant a datapoint stamped at `at` and stored at `storage_resolution` is AGGREGATED at: the
/// start of the minute it was published in for a regular-resolution datapoint, and its own time
/// stamp for a high-resolution one
/// (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`).
fn aggregated_instant(at: f64, storage_resolution: Option<i64>) -> f64 {
    if storage_resolution == Some(HIGH_RESOLUTION) {
        return at;
    }
    (at / MINUTE_SECS).floor() * MINUTE_SECS
}

/// The instant the period a row's datapoint fell in CLOSES at.
///
/// A rolling window's boundaries are counted back from the granule its series is read at — the
/// minute a regular-resolution series has values at, or the alarm's own period where that is finer
/// — so the period holding an instant closes at the next boundary of that grid past it.
#[allow(clippy::cast_precision_loss)]
fn closes_at(row: &Row, instant: f64) -> f64 {
    let granule = (row.period as f64).clamp(1.0, MINUTE_SECS);
    (instant / granule).floor() * granule + granule
}

/// The dimension set the series at `index` is published and watched under: one per alarm, so no
/// alarm of this suite reads another's series.
fn dimensions(index: usize) -> Value {
    json!([{"Name": DIMENSION, "Value": format!("row-{index}")}])
}

/// Publish one datapoint of the series at `index`, stamped at `at`.
async fn publish(
    router: &MultiServiceRouter,
    index: usize,
    value: f64,
    storage_resolution: Option<i64>,
    at: f64,
) {
    let mut datum = json!({
        "MetricName": METRIC,
        "Dimensions": dimensions(index),
        "Value": value,
        "Timestamp": at,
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

/// The alarm `name` as `DescribeAlarms` reports it.
async fn reported(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    described_alarm(router, AlarmKind::Metric, name)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: DescribeAlarms reports no alarm {name}"))
}

/// The `StateValue` `DescribeAlarms` reports for the metric alarm `name`.
async fn reported_state(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    reported(router, case, name)
        .await
        .get("StateValue")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Look at `name` until it reports `wanted`, and answer the document it then read — a wait on the
/// CONDITION with a generous deadline, so a case that never reaches the verdict fails on what it
/// last read instead of hanging, and nothing is asserted about how long it took.
async fn until_state(router: &MultiServiceRouter, case: &str, name: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + WORK_WAIT;
    loop {
        let alarm = reported(router, case, name).await;
        let state = alarm.get("StateValue").and_then(Value::as_str);
        if state == Some(wanted) || Instant::now() >= deadline {
            return alarm;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The values the explanation of a described alarm names as graded, as its `recentDatapoints`.
fn cited_datapoints(case: &str, alarm: &Value) -> Vec<f64> {
    let Some(text) = alarm.get("StateReasonData").and_then(Value::as_str) else {
        return Vec::new();
    };
    let record: Value = serde_json::from_str(text)
        .unwrap_or_else(|_| panic!("case {case:?}: StateReasonData must be JSON, got {text}"));
    record
        .get("recentDatapoints")
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// RULE: a datapoint published into the period the clock is in decides the alarm only once that
/// period has closed — the verdict is held back, never the datapoint.
#[tokio::test]
async fn a_just_published_datapoint_decides_the_alarm_only_once_its_period_has_closed() {
    // Every row watches its own series, so all of them are driven on ONE emulator and the phase of
    // the minute is waited for once rather than per row.
    let router = build_router();
    wait_for_period_room(MINUTE_SECS, MINUTE_ROOM_SECS).await;

    let names: Vec<String> = (0..ROWS.len())
        .map(|index| format!("just-published-period-{index}"))
        .collect();
    let mut closings: Vec<f64> = Vec::with_capacity(ROWS.len());
    for ((index, row), name) in ROWS.iter().enumerate().zip(&names) {
        let at = now_secs();
        publish(&router, index, BREACHING_VALUE, row.storage_resolution, at).await;
        given_alarm(&router, name, index, row.period).await;
        closings.push(closes_at(row, aggregated_instant(at, row.storage_resolution)));
    }

    // The evaluation the write owes has run, and the period each row published into is still the
    // one the clock is in: nothing of it is graded, so every row is still reporting the state its
    // write left behind. A row whose period closed while the batch was running has already shown
    // the other half of the rule below, and is held only to that.
    wait_for_evaluation();
    for ((row, name), closes) in ROWS.iter().zip(&names).zip(&closings) {
        let case = row.case;
        if now_secs() >= *closes {
            continue;
        }
        let reported = reported_state(&router, case, name).await;
        assert_eq!(
            reported, INSUFFICIENT_DATA,
            "case {case:?}: expected {INSUFFICIENT_DATA} while the period the datapoint was \
             published into has not closed (at {closes}), got {reported:?}"
        );
    }

    // And once that period has closed, the same datapoint decides every row — explained by the
    // value it carried, and written no earlier than the close: what the rule holds back is the
    // instant of the verdict, never the verdict itself.
    for ((row, name), closes) in ROWS.iter().zip(&names).zip(&closings) {
        let case = row.case;
        let alarm = until_state(&router, case, name, ALARM).await;
        assert_eq!(
            alarm.get("StateValue").and_then(Value::as_str),
            Some(ALARM),
            "case {case:?}: expected the published datapoint to decide the alarm, got {alarm}"
        );
        assert_eq!(
            cited_datapoints(case, &alarm),
            vec![BREACHING_VALUE],
            "case {case:?}: expected the verdict to be explained by the datapoint published, got \
             {alarm}"
        );
        let updated = alarm_stamp(&alarm, "StateUpdatedTimestamp")
            .unwrap_or_else(|| panic!("case {case:?}: no StateUpdatedTimestamp in {alarm}"));
        assert!(
            updated >= *closes,
            "case {case:?}: the state was written only after the period closed, so {updated} must \
             be at or after {closes}, got {alarm}"
        );
    }
}

/// The cadences the second test drives, and the resolution its datapoints are stored at: a
/// high-resolution datapoint lands in the second it was published in, so the period it falls in is
/// the alarm's own and closes within one of them.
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
        publish(
            &router,
            *published_series,
            CLEAR_VALUE,
            Some(HIGH_RESOLUTION),
            now_secs(),
        )
        .await;
    }

    for (case, published, quiet, _) in &rows {
        let reclaimed = until_state(&router, case, published, OK).await;
        assert_eq!(
            reclaimed.get("StateValue").and_then(Value::as_str),
            Some(OK),
            "case {case:?}: expected the evaluation over the published series to take the forced \
             state back to the state that series decides, got {reclaimed}"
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
