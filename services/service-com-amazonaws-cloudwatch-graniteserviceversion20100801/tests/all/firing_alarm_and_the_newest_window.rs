// SPDX-License-Identifier: CC0-1.0

//! What a FIRING alarm implies about the newest window of the series behind it — the read a
//! latency diagnosis drills down with once an alarm has gone off.
//!
//! ONE rule, asserted over a table: **an alarm's `StateValue` is its own "M out of N" verdict over
//! the closed `Period`-wide windows of its series, each window folded from the observations whose
//! own time stamps fall inside it**. `MetricAlarm$Period` is "the period, in seconds, over which
//! the statistic is applied", `MetricAlarm$EvaluationPeriods` is "the number of periods over which
//! data is compared to the specified threshold", `MetricAlarm$DatapointsToAlarm` is "the number of
//! data points that must be breaching to trigger the alarm" and defaults to `EvaluationPeriods`,
//! and `GetMetricStatistics` "aggregates all data points with time stamps that fall within each
//! one-hour period". Two consequences, and this suite asserts both:
//!
//! * a series whose readings crossed the threshold MORE RECENTLY than the alarm's look-back cannot
//!   put that alarm in `ALARM`, because the older of the periods it grades still folds the
//!   readings published before the crossing;
//! * once such an alarm does read `ALARM`, every period of its look-back breached, so the breach
//!   is older than that look-back — and the newest window of the same series, AT WHICHEVER PERIOD
//!   a diagnosis lays it, therefore holds post-crossing readings ALONE and stands on the breaching
//!   side of the threshold, together with the dependency series in its own namespace that the
//!   reading decomposes into, while the internal component it also decomposes into stays under it.
//!
//! Why it matters: the standard runbook reads a firing alarm and then reads the series behind it at
//! a period of the reader's own choosing to attribute the breach to one component. If the alarm can
//! fire while the newest window of that read still mixes pre-crossing readings into its average,
//! the read contradicts the alarm it is investigating — the alarm says the series is over the
//! threshold and the series says it is not — and the breach can never be pinned on the component
//! that caused it.
//!
//! What this suite adds beside its siblings, so the three are not three copies of one assertion:
//! `percentile_alarm_period_buckets` asserts the predicate itself over the buckets of the ALARM's
//! OWN period, and `threshold_side_of_a_straddling_window` asserts the fold of a window a change of
//! reading arrived in. Here the two readers are held against each other ACROSS a granularity and a
//! namespace boundary: the state of the alarm beside the newest window a diagnosis keeps at a
//! period of its own (the minute above the alarm's cadence, and that cadence itself), over the
//! alarmed series and over the dependency and internal series the frame decomposes into.
//!
//! The rows differ along what the rule generalises over: WHEN the workload's readings crossed the
//! threshold relative to the alarm's look-back (never, inside the newest graded period, inside the
//! look-back but not across the whole of it, before the whole look-back, and before the series
//! itself begins) and therefore which side of the verdict the alarm stands on.
//!
//! Nothing here asserts how long anything took, and nothing sleeps for a state: every expectation
//! is computed from the time stamps the publishes carry, and every wait polls for its CONDITION
//! until a generous deadline passes. A row's state is the FIRST state an evaluation of its series
//! produced ([`evaluated_state`]), not merely the first read that happened to match it.
//!
//! Member and doc sources:
//! `smithy_query(query="shape",shape="MetricAlarm,MetricDatum,Datapoint",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`
//! for the alarm's configuration members, `Timestamp`/`StorageResolution` and
//! `Average`/`SampleCount`, and
//! `smithy_query(query="operation",operation="PutMetricData,GetMetricStatistics,DescribeAlarms")`
//! for the publish, the fold and the read of the state.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, now_secs, ok, LOOK_INTERVAL};

/// The namespace the frame's own components are published in, and the namespace the DEPENDENCY's
/// share of each frame is published in — a dependency's latency being a series of its own.
const NAMESPACE: &str = "Quartz/FiringAlarm";
const DEPENDENCY_NAMESPACE: &str = "Quartz/FiringAlarm/Dependencies";

/// The metric the frame's components share, and the dependency's own metric.
const METRIC: &str = "Time";
const DEPENDENCY_METRIC: &str = "APILatency";

/// The dimensions a reading carries: the camera the frame came from and the component it was
/// measured on, and — on the dependency's series — the call that was waited on.
const CAMERA_DIMENSION: &str = "Camera_name";
const CAMERA_ALL: &str = "ALL";
const OPERATION_DIMENSION: &str = "Operation";
const SERVICE_DIMENSION: &str = "Service";
const DEPENDENCY_SERVICE: &str = "Quartz";

/// The components one frame is published under: the end-to-end lag the alarm grades and the
/// internal pipeline the workload itself is answerable for.
const END_TO_END: &str = "FrameQuartzLag";
const INTERNAL: &str = "InternalPipelineTime";

/// The call the dependency's share of a frame was spent waiting on.
const DEPENDENCY_OPERATION: &str = "ReportPerson";

/// The unit every reading carries, and the one the alarm selects its observations by.
const UNIT: &str = "Milliseconds";

/// The alarm's own configuration: a percentile over sub-minute windows of a high-resolution
/// series, graded against a threshold a breaching reading stands above.
const PERCENTILE: &str = "p90";
const ALARM_PERIOD_SECS: i32 = 30;
const EVALUATION_PERIODS: i32 = 3;
const THRESHOLD: f64 = 15_000.0;
const COMPARISON: &str = "GreaterThanThreshold";
const TREAT_MISSING: &str = "notBreaching";

/// `MetricDatum$StorageResolution` the workload publishes at: "setting this to 1 specifies this
/// metric as a high-resolution metric".
const STORAGE_RESOLUTION: i32 = 1;

/// The two states the rows below are decided into, and the state `PutMetricAlarm` leaves a new
/// alarm in until an evaluation of its series has run: "sets the state of the new alarm to
/// `INSUFFICIENT_DATA`".
const ALARM: &str = "ALARM";
const OK: &str = "OK";
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// How long a span of frames each row publishes, in seconds, and how far apart two frames sit —
/// the cadence of a workload that publishes one frame a second.
const FRAME_SPAN_SECS: f64 = 180.0;
const FRAME_INTERVAL_SECS: f64 = 1.0;

/// The periods a diagnosis drills down at, in seconds: the minute above the alarm's own cadence,
/// and that cadence itself — a reader lays its windows at a period of its own choosing, and the
/// newest window of either grid holds the readings stamped in it alone.
const READ_PERIODS_SECS: [i32; 2] = [60, ALARM_PERIOD_SECS];

/// How far back a read asks, in seconds — wide enough to hold every frame a row published.
const READ_SPAN_SECS: f64 = 1_200.0;

/// How many metric data items one publish carries at most: "the array can include no more than
/// 1000 metrics per call" (`PutMetricDataInput$MetricData`), kept well under it so no row's
/// publish depends on the cap.
const PUBLISH_CHUNK: usize = 150;

/// How long a row keeps looking for the state an evaluation owes before calling it undelivered.
///
/// Generous on purpose: an alarm's first evaluation is owed a span after the write that
/// configured it, and nothing here asserts how fast the host runs — only a state that never
/// arrives at all fails a row.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The dependency wait one frame carries while the workload's readings stand UNDER the threshold,
/// and while they stand OVER it, in milliseconds: two bands, each wholly on its own side of
/// [`THRESHOLD`], so no single reading of either is ambiguous.
const HEALTHY_FLOOR_MS: f64 = 2_000.0;
const HEALTHY_STEP_MS: f64 = 500.0;
const DEGRADED_FLOOR_MS: f64 = 18_000.0;
const DEGRADED_STEP_MS: f64 = 400.0;

/// How many distinct readings each band is drawn from, so a window holds a DISTRIBUTION rather
/// than one repeated number and a percentile over it means something.
const BAND_STEPS: usize = 5;

/// The internal pipeline's own share of a frame, in milliseconds: a band that stays far under the
/// threshold in either mode — the workload itself is never the breach.
const INTERNAL_FLOOR_MS: f64 = 1_400.0;
const INTERNAL_STEP_MS: f64 = 100.0;
const INTERNAL_STEPS: usize = 7;

/// One row: when the workload's readings crossed the threshold, the state the alarm's predicate
/// puts it in over the windows that leaves, and where the newest window of the series stands.
struct Row {
    case: &'static str,
    /// How long before the row's base instant the readings crossed the threshold, in seconds, or
    /// `None` for a workload whose readings never did.
    ///
    /// A value at or above [`FRAME_SPAN_SECS`] is a series that has been breaching throughout.
    breaching_since_secs: Option<f64>,
    /// The `StateValue` the alarm's "M out of N" predicate puts it in over the periods those
    /// stamps leave.
    state: &'static str,
    /// Which side of the threshold the newest window of the series stands on, or `None` where that
    /// window is the one the crossing itself arrived in — a window whose fold is the mixture it
    /// holds, which is asserted on its own in `threshold_side_of_a_straddling_window`.
    newest_window_breaches: Option<bool>,
}

/// The rows the rule is asserted over.
///
/// The three that expect `OK` are a series that never crossed the threshold and two that crossed it
/// well inside the look-back the alarm grades: the older periods of that look-back still hold
/// pre-crossing readings, so the predicate cannot have the breaching datapoints it needs however
/// breaching the newest period is. The two that expect `ALARM` place the crossing before the whole
/// look-back — one inside the published series and one before it begins — so every period of that
/// look-back breached.
const ROWS: &[Row] = &[
    Row {
        case: "a workload whose readings never crossed the threshold",
        breaching_since_secs: None,
        state: OK,
        newest_window_breaches: Some(false),
    },
    Row {
        case: "a crossing that arrived moments ago, inside the newest graded period alone",
        breaching_since_secs: Some(5.0),
        state: OK,
        newest_window_breaches: None,
    },
    Row {
        case: "a crossing inside the look-back but not across the whole of it",
        breaching_since_secs: Some(25.0),
        state: OK,
        newest_window_breaches: None,
    },
    Row {
        case: "a crossing older than the whole look-back the alarm grades",
        breaching_since_secs: Some(120.0),
        state: ALARM,
        newest_window_breaches: Some(true),
    },
    Row {
        case: "a workload that has been breaching from before its series begins",
        breaching_since_secs: Some(FRAME_SPAN_SECS),
        state: ALARM,
        newest_window_breaches: Some(true),
    },
];

/// The dimensions a frame component of `series` carries.
fn frame_dimensions(series: &str, component: &str) -> Value {
    json!([
        { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
        { "Name": OPERATION_DIMENSION, "Value": format!("{component}-{series}") },
    ])
}

/// The dimensions the dependency's own series of `series` carries.
fn dependency_dimensions(series: &str) -> Value {
    json!([
        { "Name": SERVICE_DIMENSION, "Value": DEPENDENCY_SERVICE },
        { "Name": OPERATION_DIMENSION, "Value": format!("{DEPENDENCY_OPERATION}-{series}") },
    ])
}

/// The dependency wait the `index`th frame carries, drawn from the band the workload's mode
/// implies.
fn dependency_ms(index: usize, breaching: bool) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let step = (index % BAND_STEPS) as f64;
    if breaching {
        DEGRADED_FLOOR_MS + step * DEGRADED_STEP_MS
    } else {
        HEALTHY_FLOOR_MS + step * HEALTHY_STEP_MS
    }
}

/// The internal pipeline's share of the `index`th frame.
fn internal_ms(index: usize) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let step = (index % INTERNAL_STEPS) as f64;
    INTERNAL_FLOOR_MS + step * INTERNAL_STEP_MS
}

/// One published observation, stamped at `at`.
fn datum(metric: &str, dimensions: Value, at: f64, value: f64) -> Value {
    json!({
        "MetricName": metric,
        "Dimensions": dimensions,
        "Timestamp": at,
        "Value": value,
        "Unit": UNIT,
        "StorageResolution": STORAGE_RESOLUTION,
    })
}

/// Publish `data` into `namespace`, in calls no larger than [`PUBLISH_CHUNK`].
async fn publish(router: &MultiServiceRouter, namespace: &str, data: &[Value]) {
    for chunk in data.chunks(PUBLISH_CHUNK) {
        ok(
            router,
            "PutMetricData",
            &json!({ "Namespace": namespace, "MetricData": chunk }),
        )
        .await;
    }
}

/// Publish the frames of one row: one frame every [`FRAME_INTERVAL_SECS`] over the newest
/// [`FRAME_SPAN_SECS`] before `base`, each carrying the end-to-end lag, the internal pipeline it
/// decomposes into and the dependency's share of it, all three under the frame's OWN stamp.
///
/// A frame stamped at or after the instant the readings crossed the threshold carries the
/// breaching band, which is what makes the stamps — and not the clock the read runs on — decide
/// which windows breach.
async fn publish_frames(router: &MultiServiceRouter, series: &str, row: &Row, base: f64) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let frames = (FRAME_SPAN_SECS / FRAME_INTERVAL_SECS) as usize;
    let crossed_at = row.breaching_since_secs.map(|since| base - since);
    let mut frame_data: Vec<Value> = Vec::with_capacity(frames * 2);
    let mut dependency_data: Vec<Value> = Vec::with_capacity(frames);
    for index in 0..frames {
        #[allow(clippy::cast_precision_loss)]
        let at = base - FRAME_SPAN_SECS + (index as f64) * FRAME_INTERVAL_SECS;
        let breaching = crossed_at.is_some_and(|crossed| at >= crossed);
        let dependency = dependency_ms(index, breaching);
        let internal = internal_ms(index);
        frame_data.push(datum(
            METRIC,
            frame_dimensions(series, END_TO_END),
            at,
            internal + dependency,
        ));
        frame_data.push(datum(
            METRIC,
            frame_dimensions(series, INTERNAL),
            at,
            internal,
        ));
        dependency_data.push(datum(
            DEPENDENCY_METRIC,
            dependency_dimensions(series),
            at,
            dependency,
        ));
    }
    publish(router, NAMESPACE, &frame_data).await;
    publish(router, DEPENDENCY_NAMESPACE, &dependency_data).await;
}

/// The alarm one row declares over its own end-to-end series — the shape a deployed latency alarm
/// is declared in, naming no `DatapointsToAlarm`, so "an alarm that names no M breaches when every
/// one of its N datapoints does".
fn alarm_of(series: &str, name: &str) -> Value {
    json!({
        "AlarmName": name,
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": frame_dimensions(series, END_TO_END),
        "ExtendedStatistic": PERCENTILE,
        "Period": ALARM_PERIOD_SECS,
        "EvaluationPeriods": EVALUATION_PERIODS,
        "Threshold": THRESHOLD,
        "ComparisonOperator": COMPARISON,
        "TreatMissingData": TREAT_MISSING,
        "Unit": UNIT,
        "ActionsEnabled": false,
    })
}

/// The `StateValue` one read of `name` reports.
async fn state_of(router: &MultiServiceRouter, name: &str) -> String {
    let described = ok(router, "DescribeAlarms", &json!({ "AlarmNames": [name] })).await;
    described["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `StateValue` the FIRST evaluation of `name`'s series produced — looked for again until an
/// evaluation has really run, or until the deadline passes.
///
/// `PutMetricAlarm` "sets the state of the new alarm to `INSUFFICIENT_DATA`", and the evaluated
/// state is owed a span after that write, so the state a client reads in between is the write's and
/// not a verdict over the series. Waiting for the first state that is NOT that one is what makes a
/// row's expectation an assertion about the predicate: a row expecting `OK` fails if the evaluation
/// that graded its periods answered `ALARM`, rather than being satisfied by a read taken before any
/// evaluation ran.
async fn evaluated_state(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let state = state_of(router, name).await;
        if state != INSUFFICIENT_DATA {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected an evaluation of the series to produce a state, still reading \
             {state:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The NEWEST window one series holds, read at `period`, as `(stamp, Average, SampleCount)` — the
/// datapoint a diagnosis keeps.
async fn newest_window(
    router: &MultiServiceRouter,
    case: &str,
    period: i32,
    namespace: &str,
    metric: &str,
    dimensions: Value,
) -> (f64, f64, f64) {
    let at = now_secs();
    let read = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": namespace,
            "MetricName": metric,
            "Dimensions": dimensions,
            "StartTime": at - READ_SPAN_SECS,
            "EndTime": at,
            "Period": period,
            "Statistics": ["Average", "SampleCount"],
        }),
    )
    .await;
    let datapoints = read["Datapoints"].as_array().cloned().unwrap_or_default();
    datapoints
        .iter()
        .filter_map(|point| {
            Some((
                point["Timestamp"].as_f64()?,
                point["Average"].as_f64()?,
                point["SampleCount"].as_f64()?,
            ))
        })
        .max_by(|left, right| left.0.total_cmp(&right.0))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected {metric} to hold a window at a period of {period} s, got \
                 {datapoints:?}"
            )
        })
}

/// RULE: an alarm's state is the verdict of its own M-out-of-N predicate over the closed periods
/// of its series, so a crossing younger than the look-back leaves it in `OK`, and an alarm reading
/// `ALARM` has a series whose newest window — at whichever period it is read at — holds
/// post-crossing readings alone: the dependency's share of them above the threshold beside the
/// end-to-end lag, and the internal pipeline under it.
#[tokio::test]
async fn a_firing_alarm_has_a_newest_window_that_breaches_with_it() {
    let router = build_router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let series = format!("row{index}");
        let name = format!("firing-alarm-{index}");
        // The instant the row's frames are stamped relative to: the frames run up to it, exactly
        // as a workload's do up to now.
        let base = now_secs();

        publish_frames(&router, &series, row, base).await;
        ok(&router, "PutMetricAlarm", &alarm_of(&series, &name)).await;
        // The state the first evaluation of the series produced, which is the verdict of the
        // alarm's predicate over the periods the row's stamps leave.
        let state = evaluated_state(&router, case, &name).await;
        assert_eq!(
            state, row.state,
            "case {case:?}: expected the alarm's predicate to answer {:?} over the periods its \
             series holds, got {state:?}",
            row.state
        );

        for period in READ_PERIODS_SECS {
            let (at, end_to_end, samples) = newest_window(
                &router,
                case,
                period,
                NAMESPACE,
                METRIC,
                frame_dimensions(&series, END_TO_END),
            )
            .await;
            let (_, dependency, _) = newest_window(
                &router,
                case,
                period,
                DEPENDENCY_NAMESPACE,
                DEPENDENCY_METRIC,
                dependency_dimensions(&series),
            )
            .await;
            let (_, internal, _) = newest_window(
                &router,
                case,
                period,
                NAMESPACE,
                METRIC,
                frame_dimensions(&series, INTERNAL),
            )
            .await;

            // The frame's own parts never breach, in either mode: the workload is not the breach.
            assert!(
                internal < THRESHOLD,
                "case {case:?}: expected the internal pipeline to stand under the threshold \
                 {THRESHOLD} in the window at {at} read at {period} s, got {internal}"
            );

            // The state and the newest window of the very series that state was decided over
            // cannot contradict each other: an alarm reading ALARM graded every one of its periods
            // as breaching, so the crossing is older than its look-back and the newest window of
            // the series holds post-crossing readings alone.
            if state == ALARM {
                assert!(
                    end_to_end > THRESHOLD && dependency > THRESHOLD,
                    "case {case:?}: an alarm reading {ALARM} must leave the newest window of its \
                     own series breaching: expected the end-to-end lag and the dependency to \
                     stand over the threshold {THRESHOLD} in the window at {at} read at \
                     {period} s, got {end_to_end} and {dependency} over {samples} samples"
                );
            }

            if let Some(breaches) = row.newest_window_breaches {
                assert_eq!(
                    (end_to_end > THRESHOLD, dependency > THRESHOLD),
                    (breaches, breaches),
                    "case {case:?}: expected the newest window read at {period} s to stand {} the \
                     threshold {THRESHOLD} on the readings stamped in it, got the end-to-end lag \
                     {end_to_end} and the dependency {dependency} over {samples} samples in the \
                     window at {at}",
                    if breaches { "over" } else { "under" }
                );
            }
        }
    }
}
