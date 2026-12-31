// SPDX-License-Identifier: CC0-1.0

//! What a metric alarm reports while the series it grades is PUBLISHED INTO without a gap.
//!
//! # The rule under test
//!
//! > Under the default missing-data treatment — "If this parameter is omitted, the default
//! > behavior of `missing` is used" (`MetricAlarm$TreatMissingData`) — an alarm's state is
//! > decided from the REAL datapoints its evaluation range holds: a period inside that range
//! > the series has no value for does not by itself decide anything, so `INSUFFICIENT_DATA` is
//! > reserved for a range in which every period is unmeasured. An alarm over a series that is
//! > being published into therefore never returns to `INSUFFICIENT_DATA`, and the breach that
//! > follows is recorded as a transition out of the state the measured datapoints had put it
//! > in.
//!
//! Both halves matter to a client. The state is what deployment gates, action routing and the
//! rules of composite alarms read, and the alarm's own history is the record a scaling decision
//! is reconciled against: an alarm that flaps into `INSUFFICIENT_DATA` under a live publisher
//! invokes the actions of a state AWS never reaches, and records the breach as leaving a state
//! the series never justified. The shorter the period the more often a single window of it
//! looks empty, so a high-resolution alarm — "If the alarm is based on a high-resolution
//! metric, you can specify 10, 20 or 30" (`PutMetricAlarmInput$Period`) — is where the
//! difference shows first.
//!
//! # How it is exercised
//!
//! Each row drives ONE alarm over a store of its own on a SIMULATED clock: the instants are
//! computed, nothing is slept on and nothing depends on how fast the host runs. A row publishes
//! into its series at its own cadence and steps the clock by the span an evaluation is re-armed
//! for ([`super::EVALUATION_DELAY_SECS`]), so every evaluation the clock owes is materialised,
//! through three phases — a value its comparison does not breach, then one that breaches it,
//! then the first value again. The transitions the alarm's own history recorded are then read
//! back the way `DescribeAlarmHistory` reports them, and must be exactly the three the feed
//! justifies, with no return to `INSUFFICIENT_DATA` among them.
//!
//! The rows differ along what the rule generalises over: the alarm's `Period` (10, 20, 30 and
//! 60 seconds), the publishing cadence relative to that period (finer than it, equal to it and
//! COARSER than it, which leaves most windows of the range with no value at all), the
//! granularity the series is stored at (high and regular resolution), the statistic the windows
//! are folded by, the direction of the comparison, the "M out of N" counts, and whether the
//! default treatment is left omitted or spelled out.

use ::serde_json::Value;

use super::{State, ALARM_STATE_ALARM, ALARM_STATE_INSUFFICIENT_DATA, ALARM_STATE_OK};
use crate::ops::types::MetricAlarm;
use crate::state::{MetricKey, StoredAlarm, StoredDatum};

/// The namespace every row publishes into.
const NAMESPACE: &str = "Custom/LiveFeed";

/// The metric every row watches inside it; each row has a series of its own.
const METRIC: &str = "ScaleSignal";

/// The threshold every row's alarm carries.
const THRESHOLD: f64 = 50.0;

/// The name every row's alarm is held under.
const ALARM_NAME: &str = "live-feed";

/// The instant every row's simulated clock starts at: a multiple of every period below, so no
/// row's placement depends on the phase of a window the simulation happens to open in.
const START_SECS: f64 = 1_700_000_100.0;

/// How far the simulated clock advances between two looks: the span an evaluated alarm is
/// re-armed for, so every evaluation the clock owes inside a phase really runs.
const STEP_SECS: f64 = super::EVALUATION_DELAY_SECS;

/// How long the row publishes a value its comparison does NOT breach, in simulated seconds.
///
/// Long enough for the widest row to fill the direction `OK` is decided in — a row graded on a
/// regular-resolution series holds one datapoint per minute however often it is published into
/// ("Setting this to 60 specifies this metric as regular resolution, which CloudWatch stores at
/// 1-minute resolution", `MetricDatum$StorageResolution`), so several minutes of feed are what
/// its `EvaluationPeriods - DatapointsToAlarm + 1` non-breaching datapoints take.
const SETTLE_SECS: f64 = 540.0;

/// How long the row then publishes a value its comparison DOES breach, in simulated seconds —
/// long enough for the widest row to fill its `DatapointsToAlarm`.
const BREACH_SECS: f64 = 360.0;

/// How long the row publishes the first value again, in simulated seconds — long enough for the
/// widest row to clear the breach out of the periods `OK` is decided over.
const RECOVER_SECS: f64 = 360.0;

/// One row: the alarm's configuration, the cadence its series is published at, and the two
/// values the phases publish.
struct Row {
    /// What this row varies, named by every assertion below.
    case: &'static str,
    /// "The length, in seconds, used each time the metric specified in `MetricName` is
    /// evaluated" (`MetricAlarm$Period`).
    period: i32,
    /// "The number of periods over which data is compared to the specified threshold"
    /// (`MetricAlarm$EvaluationPeriods`) — the N.
    evaluation_periods: i32,
    /// "The number of data points that must be breaching to trigger the alarm"
    /// (`MetricAlarm$DatapointsToAlarm`) — the M, and `None` for an alarm naming none, which
    /// breaches when every one of its N datapoints does.
    datapoints_to_alarm: Option<i32>,
    /// The `StorageResolution` every datapoint of this row is published with.
    storage_resolution: i32,
    /// "The statistic for the metric associated with the alarm" (`MetricAlarm$Statistic`).
    statistic: &'static str,
    /// "The arithmetic operation to use when comparing the specified statistic and threshold"
    /// (`MetricAlarm$ComparisonOperator`).
    comparison_operator: &'static str,
    /// "Sets how this alarm is to handle missing data points" (`MetricAlarm$TreatMissingData`),
    /// and `None` for an alarm that states none — which is the default this rule is about.
    treat_missing_data: Option<&'static str>,
    /// How many seconds apart this row's datapoints are published.
    cadence_secs: f64,
    /// The value the first and last phases publish, which the row's comparison does not breach.
    settle: f64,
    /// The value the middle phase publishes, which it does breach.
    breach: f64,
}

/// The rows. Every one of them is graded under the DEFAULT missing-data treatment, which is
/// what the rule is about; what they vary is everything else the rule is indifferent to.
const ROWS: &[Row] = &[
    Row {
        // The alarm Auto Scaling creates for a target-tracking policy over a high-resolution
        // custom metric: ten-second periods, three of them, all of them having to breach, and a
        // publisher running at twice the alarm's cadence. The settled value sits exactly ON the
        // threshold, which `GreaterThanThreshold` does not breach.
        case: "a three-of-three ten-second alarm fed twice per period",
        period: 10,
        evaluation_periods: 3,
        datapoints_to_alarm: None,
        storage_resolution: 1,
        statistic: "Average",
        comparison_operator: "GreaterThanThreshold",
        treat_missing_data: None,
        cadence_secs: 5.0,
        settle: THRESHOLD,
        breach: 150.0,
    },
    Row {
        // A publisher SLOWER than the alarm's period: most windows of the evaluation range hold
        // no value at all, and the state is still the one the datapoints the range does hold
        // decide. The treatment is spelled out here, so the default and the stated value are
        // both covered.
        case: "a ten-second alarm published into slower than its period",
        period: 10,
        evaluation_periods: 3,
        datapoints_to_alarm: None,
        storage_resolution: 1,
        statistic: "Maximum",
        comparison_operator: "GreaterThanThreshold",
        treat_missing_data: Some(super::MISSING_MISSING),
        cadence_secs: 25.0,
        settle: 10.0,
        breach: 90.0,
    },
    Row {
        // A cadence equal to the period, one of two periods, and the comparison that breaches AT
        // the threshold.
        case: "a one-of-two twenty-second alarm fed once per period",
        period: 20,
        evaluation_periods: 2,
        datapoints_to_alarm: Some(1),
        storage_resolution: 1,
        statistic: "Average",
        comparison_operator: "GreaterThanOrEqualToThreshold",
        treat_missing_data: None,
        cadence_secs: 20.0,
        settle: 10.0,
        breach: 90.0,
    },
    Row {
        // The scale-IN direction over a REGULAR-resolution series: the series holds one
        // datapoint per minute however often it is published into, so the alarm's thirty-second
        // windows are empty every other period by construction.
        case: "a two-of-five thirty-second alarm over a regular-resolution series, breaching below",
        period: 30,
        evaluation_periods: 5,
        datapoints_to_alarm: Some(2),
        storage_resolution: 60,
        statistic: "Minimum",
        comparison_operator: "LessThanThreshold",
        treat_missing_data: None,
        cadence_secs: 5.0,
        settle: 100.0,
        breach: 5.0,
    },
    Row {
        // The regular cadence, three of three, over a regular-resolution series.
        case: "a three-of-three one-minute alarm over a regular-resolution series",
        period: 60,
        evaluation_periods: 3,
        datapoints_to_alarm: None,
        storage_resolution: 60,
        statistic: "Maximum",
        comparison_operator: "GreaterThanThreshold",
        treat_missing_data: None,
        cadence_secs: 5.0,
        settle: 10.0,
        breach: 90.0,
    },
];

/// The series one row publishes into: its own, so the rows cannot read each other's data.
fn series_key() -> MetricKey {
    MetricKey {
        namespace: NAMESPACE.to_string(),
        metric_name: METRIC.to_string(),
        dimensions: crate::state::DimensionSet::new(),
    }
}

/// The alarm one row is graded as, in the state every alarm is created in: "the alarm state is
/// immediately set to INSUFFICIENT_DATA" (`PutMetricAlarm`).
fn alarm_of(row: &Row) -> MetricAlarm {
    let key = series_key();
    MetricAlarm {
        alarm_name: Some(ALARM_NAME.to_string()),
        namespace: Some(key.namespace),
        metric_name: Some(key.metric_name),
        statistic: Some(row.statistic.to_string()),
        period: Some(row.period),
        evaluation_periods: Some(row.evaluation_periods),
        datapoints_to_alarm: row.datapoints_to_alarm,
        threshold: Some(THRESHOLD),
        comparison_operator: Some(row.comparison_operator.to_string()),
        treat_missing_data: row.treat_missing_data.map(str::to_string),
        state_value: Some(ALARM_STATE_INSUFFICIENT_DATA.to_string()),
        ..MetricAlarm::default()
    }
}

/// The value `row` publishes `elapsed` seconds into the simulation, and `None` once the last
/// phase is over.
fn phase_value(row: &Row, elapsed: f64) -> Option<f64> {
    if elapsed < SETTLE_SECS {
        return Some(row.settle);
    }
    if elapsed < SETTLE_SECS + BREACH_SECS {
        return Some(row.breach);
    }
    if elapsed < SETTLE_SECS + BREACH_SECS + RECOVER_SECS {
        return Some(row.settle);
    }
    None
}

/// Store one observation of `value` stamped at `at`, exactly as `PutMetricData` stores a datum
/// carrying one `Value`.
fn publish(store: &mut State, row: &Row, value: f64, at: f64) {
    store
        .append_datapoints(
            series_key(),
            vec![StoredDatum {
                timestamp_secs: at,
                sample_count: 1.0,
                sum: value,
                minimum: value,
                maximum: value,
                unit: None,
                storage_resolution: row.storage_resolution,
            }],
        )
        .expect("the store holds one series");
}

/// One state transition as the alarm's history recorded it: the `stateValue` of the state it
/// moved out of and of the one it moved into, read out of the item's `HistoryData` the way
/// `DescribeAlarmHistory`'s own reader does.
fn recorded_transitions(store: &State) -> Vec<(String, String)> {
    let state_value = |document: &Value, member: &str| {
        document
            .get(member)
            .and_then(|state| state.get("stateValue"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    store
        .alarm_history
        .get(ALARM_NAME)
        .into_iter()
        .flatten()
        .filter(|stored| stored.item.history_item_type.as_deref() == Some("StateUpdate"))
        .filter_map(|stored| {
            let data = stored.item.history_data.as_deref()?;
            let document: Value = ::serde_json::from_str(data).ok()?;
            Some((
                state_value(&document, "oldState"),
                state_value(&document, "newState"),
            ))
        })
        .collect()
}

/// Run one row's feed on a simulated clock and answer the transitions its alarm recorded,
/// oldest first, beside the state it finished in.
fn replayed(row: &Row) -> (Vec<(String, String)>, String) {
    let mut store = State::default();
    store.alarms.insert(
        ALARM_NAME.to_string(),
        StoredAlarm {
            alarm: alarm_of(row),
            // The alarm is graded from the first look: the simulation starts with an empty
            // series, so that first evaluation finds nothing and leaves it where a write left
            // it.
            evaluation_due_secs: START_SECS,
            ..StoredAlarm::default()
        },
    );
    let total = SETTLE_SECS + BREACH_SECS + RECOVER_SECS;
    let mut next_publish = START_SECS;
    let mut elapsed = 0.0_f64;
    while elapsed <= total {
        let now = START_SECS + elapsed;
        if now >= next_publish {
            if let Some(value) = phase_value(row, elapsed) {
                publish(&mut store, row, value, now);
            }
            next_publish = now + row.cadence_secs;
        }
        let mut budget = super::EvaluationBudget::for_one_request();
        store.evaluate_metric_alarms(now, &mut budget);
        elapsed += STEP_SECS;
    }
    let finished = store.alarms[ALARM_NAME]
        .alarm
        .state_value
        .clone()
        .unwrap_or_default();
    (recorded_transitions(&store), finished)
}

/// The transitions a feed that is never interrupted justifies: the first grading of the series,
/// the breach, and the recovery — and nothing between them.
fn expected_transitions() -> Vec<(String, String)> {
    vec![
        (
            ALARM_STATE_INSUFFICIENT_DATA.to_string(),
            ALARM_STATE_OK.to_string(),
        ),
        (ALARM_STATE_OK.to_string(), ALARM_STATE_ALARM.to_string()),
        (ALARM_STATE_ALARM.to_string(), ALARM_STATE_OK.to_string()),
    ]
}

#[test]
fn an_alarm_over_a_series_being_published_into_never_returns_to_insufficient_data() {
    for row in ROWS {
        let (transitions, finished) = replayed(row);
        // The half of the rule a client watching the alarm sees: once the series has been
        // graded, nothing short of a range with no datapoint at all takes the alarm back to
        // INSUFFICIENT_DATA — and the range of a series published into every period always
        // holds one.
        let lapses: Vec<&(String, String)> = transitions
            .iter()
            .filter(|(_, new_state)| new_state == ALARM_STATE_INSUFFICIENT_DATA)
            .collect();
        assert!(
            lapses.is_empty(),
            "case {:?}: expected no transition into {ALARM_STATE_INSUFFICIENT_DATA} while the \
             series was published into without a gap, got {lapses:?} among {transitions:?}",
            row.case
        );
        // And the half an audit of the decision reads: the breach is recorded as leaving the
        // state the measured datapoints had put the alarm in.
        let expected = expected_transitions();
        assert_eq!(
            transitions, expected,
            "case {:?}: expected the history to record {expected:?}, got {transitions:?}",
            row.case
        );
        assert_eq!(
            finished, ALARM_STATE_OK,
            "case {:?}: expected the alarm to finish in {ALARM_STATE_OK}, got {finished:?}",
            row.case
        );
    }
}

/// The OTHER side of the same rule, which is what keeps the one above from being satisfied by an
/// evaluator that never reports insufficient data at all: an evaluation whose range holds no
/// datapoint of the series — because every datapoint there is lies further back than the range
/// reaches — reports `INSUFFICIENT_DATA` under the default treatment, and records the move out
/// of the state the alarm was in.
#[test]
fn an_alarm_whose_range_holds_no_datapoint_reports_insufficient_data() {
    let row = &ROWS[0];
    let mut store = State::default();
    let mut alarm = alarm_of(row);
    // The state a measured datapoint had decided, so the move the evaluation makes is recorded
    // as a transition rather than being the state the alarm was created in.
    alarm.state_value = Some(ALARM_STATE_OK.to_string());
    store.alarms.insert(
        ALARM_NAME.to_string(),
        StoredAlarm {
            alarm,
            evaluation_due_secs: START_SECS,
            ..StoredAlarm::default()
        },
    );
    // One datapoint, stamped further back than any evaluation range reaches
    // ([`super::minimum_evaluation_range_span_secs`]): the series is not empty, but the window
    // this alarm grades holds nothing of it.
    let stale_at = START_SECS - 10.0 * super::MINIMUM_EVALUATION_RANGE_CLOCK_SECS;
    publish(&mut store, row, row.settle, stale_at);
    let mut budget = super::EvaluationBudget::for_one_request();
    store.evaluate_metric_alarms(START_SECS, &mut budget);

    let state = store.alarms[ALARM_NAME]
        .alarm
        .state_value
        .clone()
        .unwrap_or_default();
    assert_eq!(
        state, ALARM_STATE_INSUFFICIENT_DATA,
        "case {:?}: expected a range holding no datapoint to report \
         {ALARM_STATE_INSUFFICIENT_DATA}, got {state:?}",
        row.case
    );
    let transitions = recorded_transitions(&store);
    let expected = vec![(
        ALARM_STATE_OK.to_string(),
        ALARM_STATE_INSUFFICIENT_DATA.to_string(),
    )];
    assert_eq!(
        transitions, expected,
        "case {:?}: expected the history to record {expected:?}, got {transitions:?}",
        row.case
    );
}
