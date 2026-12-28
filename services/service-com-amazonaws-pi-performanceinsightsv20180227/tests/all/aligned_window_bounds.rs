// SPDX-License-Identifier: CC0-1.0

//! The ALIGNED WINDOW the time-series operations report, end to end over the
//! wire.
//!
//! RULE under test: both bounds are the REQUESTED window aligned outward to
//! granular boundaries measured from the Unix epoch. `AlignedStartTime` is the
//! requested `StartTime` floored to the effective period ("AlignedStartTime will
//! be less than or equal to the value of the user-specified StartTime") and
//! `AlignedEndTime` is the requested `EndTime` raised to the next boundary
//! ("AlignedEndTime will be greater than or equal to the value of the
//! user-specified Endtime"). What the service's own clock bounds is the SERIES
//! over that window: it never reaches a period the clock has not entered, and no
//! data point is reported for one either. The period the clock IS inside is
//! reported, with what has been measured in it so far, which is what lets a
//! client read back load its own session has just driven.
//!
//! The rows span what the rule generalises over: every documented
//! `PeriodInSeconds`, and requested ends in the past, inside the current period,
//! on a boundary and in the future — a window whose requested end rounds UP past
//! the clock's own period (the shape of the recorded unit: `PeriodInSeconds=300`,
//! `StartTime=now-37min`, `EndTime=now-2min`) is ONE row among them. Both
//! operations that report the window are checked, because the bound is the same
//! claim in both.

use serde_json::{json, Value};

use crate::pi_harness::{call, emulator};

/// The granularities `PeriodInSeconds` documents: 1 (one second), 60 (one
/// minute), 300 (five minutes), 3600 (one hour), 86400 (twenty-four hours).
const DOCUMENTED_PERIODS: &[i64] = &[1, 60, 300, 3600, 86400];

/// A monitored data source, in the form every `Identifier` member documents.
const IDENTIFIER: &str = "db-ABCDEFG1234567";

/// Epoch seconds, as the service reads its own clock.
fn unix_now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is at or after the Unix epoch")
            .as_secs(),
    )
    .expect("the current time fits in an i64")
}

/// `seconds` floored to a `period` boundary measured from the Unix epoch.
fn floor_to(seconds: i64, period: i64) -> i64 {
    seconds - seconds.rem_euclid(period)
}

/// `seconds` raised to a `period` boundary measured from the Unix epoch.
fn ceil_to(seconds: i64, period: i64) -> i64 {
    let remainder = seconds.rem_euclid(period);
    if remainder == 0 {
        seconds
    } else {
        seconds - remainder + period
    }
}

/// The end of the `period` the instant `seconds` falls in, measured from the
/// Unix epoch: the boundary the service reports metrics through.
fn through(seconds: i64, period: i64) -> i64 {
    floor_to(seconds, period) + period
}

fn metrics_input(start: i64, end: i64, period: i64) -> Value {
    json!({
        "ServiceType": "RDS",
        "Identifier": IDENTIFIER,
        "MetricQueries": [{"Metric": "db.load.avg"}],
        "StartTime": start,
        "EndTime": end,
        "PeriodInSeconds": period,
    })
}

fn dimension_keys_input(start: i64, end: i64, period: i64) -> Value {
    json!({
        "ServiceType": "RDS",
        "Identifier": IDENTIFIER,
        "StartTime": start,
        "EndTime": end,
        "Metric": "db.load.avg",
        "GroupBy": {"Group": "db.sql"},
        "PeriodInSeconds": period,
    })
}

/// How a row places the requested `EndTime` relative to the service's clock, in
/// seconds (negative is in the past).
struct Placement {
    case: &'static str,
    /// Where the window ends, as an offset from the current time.
    end_offset: i64,
    /// How wide the window is, held to at most a hundred periods by the caller so
    /// the finest granularity stays inside the emulator's data-point budget.
    span: i64,
}

/// The rows: an end two minutes in the past (the recorded unit's shape, whose
/// round-up at a 300 s period lands PAST the clock), an end a whole period and
/// several periods back, an end right at the current second, and an end in the
/// future — which no boundary the service holds may ever reach.
const PLACEMENTS: &[Placement] = &[
    Placement {
        case: "an end two minutes in the past",
        end_offset: -120,
        span: 37 * 60,
    },
    Placement {
        case: "an end an hour in the past",
        end_offset: -3_600,
        span: 7_200,
    },
    Placement {
        case: "an end a day in the past",
        end_offset: -86_400,
        span: 2 * 86_400,
    },
    Placement {
        case: "an end at the current second",
        end_offset: 0,
        span: 1_800,
    },
    Placement {
        case: "an end ten minutes in the future",
        end_offset: 600,
        span: 3_600,
    },
    Placement {
        case: "an end a day in the future",
        end_offset: 86_400,
        span: 2 * 86_400,
    },
];

/// RULE: `AlignedEndTime` is the requested `EndTime` raised to the next period
/// boundary, so it is never before the end the caller asked for;
/// `AlignedStartTime` is the requested start floored to the same period.
#[tokio::test]
async fn the_window_bounds_are_the_requested_ones_aligned_outward() {
    let emulator = emulator();

    for placement in PLACEMENTS {
        for &period in DOCUMENTED_PERIODS {
            let before = unix_now();
            let end = before + placement.end_offset;
            // The window is the row's span, held to at most a hundred periods so
            // the finest granularity stays inside the emulator's data-point
            // budget, and at least one period longer than the row's offset so the
            // window STARTS in the past: the bound under test is the end of the
            // window, not its width.
            let span = placement
                .span
                .min(period * 100)
                .max(period)
                .max(placement.end_offset + period);
            let start = end - span;
            let case = format!("{} / period={period}", placement.case);

            let answer = call(&emulator, "GetResourceMetrics", metrics_input(start, end, period)).await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected 200, got {} {:?}",
                answer.status, answer.body
            );

            let aligned_start = answer.member("AlignedStartTime").as_i64().unwrap_or(-1);
            let aligned_end = answer.member("AlignedEndTime").as_i64().unwrap_or(-1);

            assert_eq!(
                aligned_start,
                floor_to(start, period),
                "case {case}: expected AlignedStartTime at the {period}s boundary at or before \
                 StartTime {start}, got {aligned_start}"
            );
            assert_eq!(
                aligned_end,
                ceil_to(end, period),
                "case {case}: expected AlignedEndTime at the {period}s boundary at or after \
                 EndTime {end}, got {aligned_end}"
            );
            // The documented guarantee the bound carries, which holds however far
            // ahead of or behind the clock the caller asked the window to stop.
            assert!(
                aligned_end >= end,
                "case {case}: expected an end bound at or after the requested EndTime {end}, \
                 got {aligned_end}"
            );
        }
    }
}

/// The sub-second remainders a requested `EndTime` carries: none, the finest a
/// microsecond-precision client sends, a remainder in the middle of a second, and
/// all but a microsecond of one.
const REMAINDERS: &[(&str, f64)] = &[
    ("no remainder", 0.0),
    ("a microsecond", 0.000_001),
    ("half a second", 0.508_235),
    ("all but a microsecond", 0.999_999),
];

/// RULE: the end bound is read off the REQUEST — an `EndTime` the caller never
/// aligned is raised to the boundary of the period its own remainder falls in, so
/// the published bound is at or after the requested end and within one period of
/// it, rather than a boundary derived from the service's clock (which, for a
/// requested end minutes or hours back, lies many periods away from it).
#[tokio::test]
async fn an_unaligned_end_is_raised_to_the_boundary_of_its_own_period() {
    let emulator = emulator();

    for &period in DOCUMENTED_PERIODS {
        for (remainder_case, remainder) in REMAINDERS {
            // Two placements of the whole-second part: one the caller already
            // aligned to the period (where a dropped remainder would be visible,
            // because the bound then has to move a whole period) and one left
            // unaligned, the shape of an end read off a client's clock.
            let before = unix_now();
            for (placement, end_secs) in [
                ("an end already on a boundary", floor_to(before - 23, period)),
                ("an end the caller never aligned", before - 23),
            ] {
                let case = format!("{placement} / {remainder_case} / period={period}");
                let requested_end = end_secs as f64 + remainder;
                let start = end_secs - period * 10;
                let answer = call(
                    &emulator,
                    "GetResourceMetrics",
                    json!({
                        "ServiceType": "RDS",
                        "Identifier": IDENTIFIER,
                        "MetricQueries": [{"Metric": "db.load.avg"}],
                        "StartTime": start,
                        "EndTime": requested_end,
                        "PeriodInSeconds": period,
                    }),
                )
                .await;
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected 200, got {} {:?}",
                    answer.status, answer.body
                );

                let aligned_end = answer.member("AlignedEndTime").as_f64().unwrap_or(-1.0);
                // A remainder belongs to the period holding it, so a whole second
                // of it rounds the bound up with that second.
                let expected = ceil_to(end_secs + i64::from(*remainder > 0.0), period) as f64;
                assert_eq!(
                    aligned_end, expected,
                    "case {case}: expected AlignedEndTime at {expected}, the {period}s boundary at \
                     or after the requested end {requested_end}, got {aligned_end}"
                );
                assert!(
                    aligned_end >= requested_end,
                    "case {case}: expected an end bound at or after the requested EndTime \
                     {requested_end}, got {aligned_end}"
                );
                assert!(
                    aligned_end <= (end_secs + period) as f64,
                    "case {case}: expected an end bound within one period of the requested EndTime \
                     {requested_end}, got {aligned_end}"
                );
            }
        }
    }
}

/// RULE: the same bound is the same claim in `DescribeDimensionKeys`, which
/// reports the aligned window of the same Active Session History data.
#[tokio::test]
async fn the_dimension_key_window_reports_the_same_end_bound() {
    let emulator = emulator();

    for placement in PLACEMENTS {
        for &period in DOCUMENTED_PERIODS {
            let before = unix_now();
            let end = before + placement.end_offset;
            // The same window as the row above, so the two operations' bounds are
            // comparable.
            let span = placement
                .span
                .min(period * 100)
                .max(period)
                .max(placement.end_offset + period);
            let start = end - span;
            let case = format!("{} / period={period}", placement.case);

            let answer = call(
                &emulator,
                "DescribeDimensionKeys",
                dimension_keys_input(start, end, period),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected 200, got {} {:?}",
                answer.status, answer.body
            );

            let aligned_start = answer.member("AlignedStartTime").as_i64().unwrap_or(-1);
            let aligned_end = answer.member("AlignedEndTime").as_i64().unwrap_or(-1);
            assert_eq!(
                aligned_start,
                floor_to(start, period),
                "case {case}: expected AlignedStartTime at the {period}s boundary at or before \
                 StartTime {start}, got {aligned_start}"
            );
            assert_eq!(
                aligned_end,
                ceil_to(end, period),
                "case {case}: expected AlignedEndTime at the {period}s boundary at or after \
                 EndTime {end}, got {aligned_end}"
            );
        }
    }
}

/// RULE: no data point is reported for a period the clock has not entered, so
/// the series stops at the latest boundary the service reports through — a caller
/// that stitches successive windows is never handed buckets the service does not
/// claim to cover.
#[tokio::test]
async fn the_series_stops_at_the_latest_boundary_the_service_reports_through() {
    let emulator = emulator();

    // The rows differ in how far past the clock the requested window reaches:
    // ending just inside the current period, one period past it, and a day
    // past it.
    for &period in &[60_i64, 300, 3_600] {
        for end_offset in [-period / 2, period, period * 3, 86_400] {
            let before = unix_now();
            let end = before + end_offset;
            let start = end - period * 10;
            let case = format!("period={period} / end_offset={end_offset}");

            let answer =
                call(&emulator, "GetResourceMetrics", metrics_input(start, end, period)).await;
            let after = unix_now();
            assert_eq!(
                answer.status, 200,
                "case {case}: expected 200, got {} {:?}",
                answer.status, answer.body
            );

            let aligned_start = answer.member("AlignedStartTime").as_i64().unwrap_or(-1);
            let stamps: Vec<i64> = answer
                .member("MetricList")
                .as_array()
                .and_then(|list| list.first())
                .and_then(|entry| entry.get("DataPoints"))
                .and_then(Value::as_array)
                .map(|points| {
                    points
                        .iter()
                        .filter_map(|point| point.get("Timestamp").and_then(Value::as_i64))
                        .collect()
                })
                .unwrap_or_default();

            // Every point is stamped at a period boundary of the window, in
            // order, and none of them past the latest boundary the service
            // reports through (the default `END_TIME` alignment stamps a point
            // with its period's END, so the last stamp is that boundary itself).
            for (index, stamp) in stamps.iter().enumerate() {
                assert_eq!(
                    *stamp,
                    aligned_start + (index as i64 + 1) * period,
                    "case {case}: expected point {index} on the grid from {aligned_start}, got \
                     {stamp}"
                );
            }
            if let Some(last) = stamps.last() {
                assert!(
                    *last <= through(after, period),
                    "case {case}: expected the last point no further out than the period the \
                     clock is inside ({}), got {last}",
                    through(after, period)
                );
            }
            // The series covers the requested window up to that boundary, so
            // nothing inside the reported part of the window is dropped either.
            let expected = (ceil_to(end, period).min(through(before, period)) - aligned_start)
                / period;
            assert!(
                (stamps.len() as i64) >= expected,
                "case {case}: expected at least {expected} points across the held part of the \
                 window, got {}",
                stamps.len()
            );
        }
    }
}
