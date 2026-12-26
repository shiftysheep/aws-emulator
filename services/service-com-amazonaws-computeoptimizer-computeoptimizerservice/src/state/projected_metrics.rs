// SPDX-License-Identifier: CC0-1.0

//! The projected-metrics WINDOW rule, stated once.
//!
//! Every projected-metrics reader of this service — the Amazon EC2 instance, Amazon ECS
//! service and Amazon Aurora or RDS database ones — reports its series over a window the
//! request names with the same three members: `period`, "the granularity, in seconds, of the
//! projected metrics data points", and `startTime` and `endTime`, the first and the last data
//! point to return. Turning those three into the data points of a series is therefore ONE
//! question, so it is answered in ONE place: [`projected_metric_series`] hands back either the
//! timestamps of the series or the reason the three members name no series at all, and each
//! reader lifts that reason into its own `InvalidParameterValueException` channel. No two of
//! them can admit a window the others refuse, size a series differently, or word the same
//! refusal differently.
//!
//! Part of [`super`]'s one state module, in its own file so one concern lives in one place.

use super::*;

/// The most data points one projected-metrics response carries, whatever window and
/// granularity a request names: a ceiling applied by [`projected_metric_series`], so no number
/// a request carries can size a response or the allocation that builds it — the same rule
/// [`MAX_PAGE_SIZE`] states for a paged reader. A request that would cross it is refused
/// with the parameter named, because a coarser period or a shorter window asks for a
/// response this service can build.
pub const MAX_PROJECTED_METRIC_DATA_POINTS: usize = 1_440;

/// The timestamps of the projected metric data points of the CLOSED window
/// `[start_time, end_time]` at a granularity of `period` seconds — the first data point at
/// `start_time` and one every `period` seconds after it for as long as the data point falls at
/// or before `end_time`, so a window that divides into whole periods ends ON `end_time` — or the
/// reason those three members name no series this service can report, worded as every
/// projected-metrics reader words it:
///
/// * `period` is a span of time, so a granularity that is not a positive number of seconds —
///   including the member's modelled default `0`, which a request omitting it carries — divides
///   the window into no data points at all;
/// * `startTime` is "the first projected metrics data point to return" and `endTime` "the last",
///   so the window runs forwards, and BOTH of those data points are reported: the series is
///   inclusive of its end, and `end_time` is the last timestamp whenever the window divides into
///   whole periods;
/// * the series is never longer than [`MAX_PROJECTED_METRIC_DATA_POINTS`] data points, so no
///   window and granularity a request carries can size a response or the allocation that builds
///   it.
///
/// The window is read off the request's own timestamps and the granularity off its own `period`,
/// so the comparison that refuses a granularity and the one that steps the series are made on
/// the same value: a positive `period` widened to the seconds the window is measured in. That
/// ceiling also bounds the walk itself, so a window so wide that a step of its granularity does
/// not advance it is refused rather than walked forever.
pub fn projected_metric_series(
    start_time: &DateTime,
    end_time: &DateTime,
    period: i32,
) -> Result<Vec<DateTime>, String> {
    if period <= 0 {
        return Err(format!(
            "The value supplied for parameter period is not valid: the granularity of the \
             projected metrics data points must be a positive number of seconds, not {period}."
        ));
    }
    let start = start_time.as_secs_f64();
    let end = end_time.as_secs_f64();
    if end <= start {
        return Err("The value supplied for parameter startTime is not valid: it must be \
                    earlier than endTime."
            .to_string());
    }
    let granularity = f64::from(period);
    let mut timestamps = Vec::new();
    let mut at = start;
    // `end_time` is "the timestamp of the last projected metrics data point to return", so the
    // walk stops only once a data point would fall PAST it: a data point AT `end_time` is one
    // the request asked for.
    while at <= end {
        if timestamps.len() >= MAX_PROJECTED_METRIC_DATA_POINTS {
            return Err(format!(
                "The value supplied for parameter period is not valid: a window of {} seconds \
                 at a granularity of {period} seconds covers more than {} projected metrics \
                 data points; ask for a coarser period or a shorter window.",
                end - start,
                MAX_PROJECTED_METRIC_DATA_POINTS
            ));
        }
        timestamps.push(DateTime::from_secs_f64(at));
        at += granularity;
    }
    Ok(timestamps)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first data point every window below asks for, in epoch seconds.
    const START: i64 = 1_761_000_000;

    /// The series of one window, as epoch seconds.
    fn series(period: i32, start: i64, end: i64) -> Result<Vec<f64>, String> {
        projected_metric_series(
            &DateTime::from_secs(start),
            &DateTime::from_secs(end),
            period,
        )
        .map(|timestamps| {
            timestamps
                .iter()
                .map(DateTime::as_secs_f64)
                .collect::<Vec<f64>>()
        })
    }

    /// A window runs from its first data point to its last INCLUSIVE: `startTime` is "the
    /// timestamp of the first projected metrics data point to return" and `endTime` "the
    /// timestamp of the last", so a window that divides into whole periods ends ON `endTime` and
    /// one that does not ends at the last period that falls at or before it. The rows differ
    /// along the granularity, the length of the window, and whether the window divides into
    /// whole periods.
    #[test]
    fn the_series_runs_from_start_time_to_end_time_inclusive() {
        // (case, period in seconds, the window's length in seconds, the data points expected)
        let rows: [(&str, i32, i64, usize); 8] = [
            ("the smallest granularity there is", 1, 10, 11),
            ("one hour at an hourly granularity", 3_600, 3_600, 2),
            ("four hours of hourly points", 3_600, 4 * 3_600, 5),
            ("an hour of five-minute points", 300, 3_600, 13),
            ("a window shorter than one period", 600, 599, 1),
            ("a window exactly one period long", 600, 600, 2),
            ("a window that is not whole periods", 60, 90, 2),
            ("a fortnight of daily points", 86_400, 14 * 86_400, 15),
        ];

        for (case, period, length, points) in rows {
            let end = START + length;
            let reported = series(period, START, end)
                .unwrap_or_else(|error| panic!("case {case:?}: expected a series, got {error:?}"));
            assert_eq!(
                reported.len(),
                points,
                "case {case:?}: expected {points} data points, got {reported:?}"
            );
            let wanted: Vec<f64> = (0..points)
                .map(|index| (START + i64::from(period) * index as i64) as f64)
                .collect();
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected a data point every {period}s from {START}, got \
                 {reported:?}"
            );
            let last = reported.last().copied().unwrap_or(f64::NAN);
            assert!(
                last <= end as f64,
                "case {case:?}: no data point falls past endTime ({end}), got {last}"
            );
            assert!(
                last + f64::from(period) > end as f64,
                "case {case:?}: the next period would fall past endTime ({end}), got {last}"
            );
        }
    }

    /// The last data point IS `endTime` whenever the window divides into whole periods, whatever
    /// the granularity and however many periods the window holds.
    #[test]
    fn a_window_of_whole_periods_ends_on_end_time() {
        // (case, period in seconds, how many whole periods the window holds)
        let rows: [(&str, i32, i64); 5] = [
            ("one second-by-second period", 1, 1),
            ("ten five-minute periods", 300, 10),
            ("one hourly period", 3_600, 1),
            ("a day of hourly periods", 3_600, 24),
            ("a week of daily periods", 86_400, 7),
        ];

        for (case, period, periods) in rows {
            let end = START + i64::from(period) * periods;
            let reported = series(period, START, end)
                .unwrap_or_else(|error| panic!("case {case:?}: expected a series, got {error:?}"));
            assert_eq!(
                reported.len(),
                periods as usize + 1,
                "case {case:?}: expected {} data points, got {reported:?}",
                periods + 1
            );
            assert_eq!(
                reported.last().copied(),
                Some(end as f64),
                "case {case:?}: expected the last data point at endTime ({end}), got \
                 {reported:?}"
            );
        }
    }

    /// The data-point ceiling counts the series the window names, end point included: a window
    /// whose closed series fits is served in full, and the first window past it is refused with
    /// the parameter named. The bounds come from [`MAX_PROJECTED_METRIC_DATA_POINTS`].
    #[test]
    fn the_series_is_never_longer_than_the_data_point_ceiling() {
        let ceiling = MAX_PROJECTED_METRIC_DATA_POINTS as i64;
        // (case, period in seconds, the window's length in seconds, the data points expected)
        let served: [(&str, i32, i64, usize); 2] = [
            (
                "one data point short of the ceiling",
                60,
                60 * (ceiling - 2),
                MAX_PROJECTED_METRIC_DATA_POINTS - 1,
            ),
            (
                "the ceiling itself",
                60,
                60 * (ceiling - 1),
                MAX_PROJECTED_METRIC_DATA_POINTS,
            ),
        ];
        for (case, period, length, points) in served {
            let reported = series(period, START, START + length)
                .unwrap_or_else(|error| panic!("case {case:?}: expected a series, got {error:?}"));
            assert_eq!(
                reported.len(),
                points,
                "case {case:?}: expected {points} data points, got {}",
                reported.len()
            );
        }

        // (case, period in seconds, the window's length in seconds)
        let refused: [(&str, i32, i64); 2] = [
            ("one data point past the ceiling", 60, 60 * ceiling),
            ("a second-by-second window past the ceiling", 1, ceiling),
        ];
        for (case, period, length) in refused {
            let error = series(period, START, START + length).expect_err(&format!(
                "case {case:?}: a window past the ceiling names no series this service reports"
            ));
            let wanted = format!(
                "The value supplied for parameter period is not valid: a window of {length} \
                 seconds at a granularity of {period} seconds covers more than \
                 {MAX_PROJECTED_METRIC_DATA_POINTS} projected metrics data points; ask for a \
                 coarser period or a shorter window."
            );
            assert_eq!(
                error, wanted,
                "case {case:?}: expected the sentence {wanted:?}, got {error:?}"
            );
        }
    }
}
