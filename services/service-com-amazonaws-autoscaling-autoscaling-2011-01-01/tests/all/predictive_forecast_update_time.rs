// SPDX-License-Identifier: CC0-1.0

//! WHETHER `GetPredictiveScalingForecast` reports an `UpdateTime` for a policy at all.
//!
//! THE RULE: `UpdateTime` is "the time the forecast was made"
//! (`smithy_query(query="doc",shape="GetPredictiveScalingForecastAnswer",member="UpdateTime")`),
//! and a forecast is made from history: "A minimum of 24 hours of data is required to create
//! the initial forecasts" (`smithy_query(query="operation",
//! operation="GetPredictiveScalingForecast")`). So the member is reported only once a
//! forecast has actually been made for the policy — the account holds at least that minimum
//! of the series the policy's metric specification names — and a policy below it is answered
//! WITHOUT the member, which is how a client tells "no forecast has been produced for this
//! policy yet" from "a forecast exists and was last made at T".
//!
//! The rows span what the rule generalises over: how much history the account holds of the
//! policy's series, taken on each side of the documented minimum (none at all, one hour, one
//! hour short of it, exactly it, and twice it). The last row separates the member's PRESENCE
//! from the forecast's VALUES: a policy that holds well over the minimum, but observed none
//! of the hours of the day the window asks about, has a forecast and reports the time it was
//! made while every hour of that window carries no value.
//!
//! The harness is the sibling suite's (`predictive_forecast_unobserved_hours.rs`, which pins
//! the hours a pattern says nothing about): the emulator, the group, the policy, the
//! publisher and the readers of a reported series are reached as
//! `crate::predictive_forecast_unobserved_hours::<item>` rather than copied.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::predictive_forecast_unobserved_hours::{
    create_group, customized_load_metric, emulator, forecasts, get_forecast, hours_of, publish,
    put_policy, whole_hour, PERIOD,
};
use crate::support::element_or_absent;

/// The fewest hours of data a forecast can be made from: "A minimum of 24 hours of data is
/// required to create the initial forecasts" (`GetPredictiveScalingForecast`). Written out
/// here rather than taken from the crate, so this suite states the requirement itself.
const MIN_HISTORY_PERIODS: u64 = 24;

/// How many hours one day holds, which is the pattern a forecast is made from.
const PERIODS_PER_DAY: u64 = 24;

/// The load every observation this suite publishes carries.
const LOAD: f64 = 480.0;

/// How many hours the window each row asks about holds.
const WINDOW_HOURS: u64 = 3;

/// What the account holds of the policy's load series when the forecast is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum History {
    /// An observation in each of the given number of hours running back from the hour of the
    /// read, so a history of at least a day covers every hour of the day.
    ConsecutiveHours(u64),
    /// An observation in every hour of the two days before the read EXCEPT the hours of the
    /// day the window asks about — well past the minimum, and saying nothing about any hour
    /// the answer reports.
    EveryHourButTheWindowsOwn,
}

/// One row: what the account holds of the policy's series, and whether the answer must report
/// the time its forecast was made.
struct Row {
    case: &'static str,
    history: History,
    /// Whether the answer must carry `UpdateTime`.
    update_time: bool,
    /// How many of the window's hours must carry a load.
    predicted_hours: u64,
}

const ROWS: &[Row] = &[
    Row {
        case: "a policy created moments ago, with nothing published into its series",
        history: History::ConsecutiveHours(0),
        update_time: false,
        predicted_hours: 0,
    },
    Row {
        case: "one hour of history",
        history: History::ConsecutiveHours(1),
        update_time: false,
        predicted_hours: 0,
    },
    Row {
        case: "one hour short of the documented minimum",
        history: History::ConsecutiveHours(MIN_HISTORY_PERIODS - 1),
        update_time: false,
        predicted_hours: 0,
    },
    Row {
        case: "exactly the documented minimum",
        history: History::ConsecutiveHours(MIN_HISTORY_PERIODS),
        update_time: true,
        predicted_hours: WINDOW_HOURS,
    },
    Row {
        case: "twice the documented minimum",
        history: History::ConsecutiveHours(2 * MIN_HISTORY_PERIODS),
        update_time: true,
        predicted_hours: WINDOW_HOURS,
    },
    Row {
        case: "a history that observed none of the hours of the day the window asks about",
        history: History::EveryHourButTheWindowsOwn,
        update_time: true,
        predicted_hours: 0,
    },
];

/// RULE: the answer carries the time the forecast was made exactly when a forecast has been
/// made for the policy, whatever the window asked about predicts.
#[tokio::test]
async fn the_time_a_forecast_was_made_is_reported_only_once_one_was_made() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One emulator per row: the history a row publishes is its own.
        let router = emulator();
        let group = format!("asg-forecast-update-time-{index}");
        let policy = "forecast-policy";
        create_group(&router, &group).await;
        put_policy(&router, &group, policy, &customized_load_metric()).await;

        // A window that opens at the next whole hour: the hours it asks about are the ones a
        // history may or may not have observed.
        let hour = whole_hour(SystemTime::now());
        let start = hour + PERIOD;
        let end = start + Duration::from_secs(WINDOW_HOURS * PERIOD.as_secs());
        let window_slots: Vec<u64> = (1..=WINDOW_HOURS)
            .map(|ahead| hour_of_day(hour + Duration::from_secs(ahead * PERIOD.as_secs())))
            .collect();

        let published: Vec<SystemTime> = match row.history {
            History::ConsecutiveHours(hours) => (1..=hours)
                .map(|back| hour - Duration::from_secs(back * PERIOD.as_secs()))
                .collect(),
            History::EveryHourButTheWindowsOwn => (1..=2 * PERIODS_PER_DAY)
                .map(|back| hour - Duration::from_secs(back * PERIOD.as_secs()))
                .filter(|at| !window_slots.contains(&hour_of_day(*at)))
                .collect(),
        };
        if !published.is_empty() {
            publish(&router, &published, LOAD).await;
        }

        let (status, body) = get_forecast(&router, &group, policy, start, end).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the forecast must be served, got {status} with {body}"
        );

        let reported = element_or_absent(&body, "UpdateTime").map(str::to_string);
        assert_eq!(
            reported.is_some(),
            row.update_time,
            "case {case:?}: with {} observed hour(s) the answer must {} the time the forecast \
             was made, got {reported:?} in {body}",
            published.len(),
            if row.update_time {
                "report"
            } else {
                "leave out"
            }
        );
        if let Some(at) = reported.as_deref() {
            let parsed = ::aws_smithy_types::DateTime::from_str(
                at,
                ::aws_smithy_types::date_time::Format::DateTime,
            );
            assert!(
                parsed.is_ok(),
                "case {case:?}: the time the forecast was made must be an instant, got \
                 {at:?}: {parsed:?}"
            );
        }

        // The member's presence is not the forecast's values: the window is reported over
        // every one of its whole hours either way, and the row whose history observed none of
        // the window's hours of the day predicts no value for any of them while still
        // reporting when its forecast was made.
        let expected = hours_of(start, end);
        let ((load_at, loads), (capacity_at, capacities)) = forecasts(&body);
        assert_eq!(
            (load_at, capacity_at),
            (expected.clone(), expected),
            "case {case:?}: both series must cover every whole hour of the window, got {body}"
        );
        let predicted = loads.iter().filter(|load| !load.is_nan()).count();
        assert_eq!(
            u64::try_from(predicted).expect("a small window"),
            row.predicted_hours,
            "case {case:?}: expected {} of the window's hours to carry a load, got {loads:?} \
             needing {capacities:?}",
            row.predicted_hours
        );
    }
}

/// Which hour of the day `at` falls in, counted off the epoch exactly as a forecast period
/// is.
fn hour_of_day(at: SystemTime) -> u64 {
    (at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / PERIOD.as_secs())
        % PERIODS_PER_DAY
}
