// SPDX-License-Identifier: CC0-1.0

//! The calendar dates the hours-of-operation plane reads its date parameters as, Connect's
//! refusal for one it cannot read, and the schedule those dates are reported against.
//!
//! One concern, so one file: every date this plane takes is the one form its model publishes —
//! `com.amazonaws.connect#HoursOfOperationOverrideYearMonthDayDateFormat`,
//! `@pattern ^\d{4}-\d{2}-\d{2}$`
//! (`smithy_query(query="shape",shape="HoursOfOperationOverrideYearMonthDayDateFormat")`) — so
//! the form is read ONCE here and every operation of the plane that takes a date asks this
//! module.
//!
//! The plane reads these dates in its OWN handler rather than at the request boundary
//! (`skip_validation` in `crate::ops::types`): a date it cannot read is answered with the fixed
//! sentence this plane states for that cause ([`super::invalid_date`]) under one of the
//! operation's own modelled errors, where the boundary's walk would instead report the member
//! path, the expression the value had to match and the value itself.
//!
//! What a date is FOR lives here too, because it is the same concern: a stored
//! `HoursOfOperationConfig` says which hours a WEEKDAY is open, so reporting the hours a
//! calendar date is open is the calendar's question — which weekday that date falls on
//! ([`day_of_week`]) and which dates a pair of them spans
//! ([`effective_hours_of_operations`]).

use chrono::{Datelike, NaiveDate, Weekday};

use crate::ops::types::{
    EffectiveHoursOfOperations, HoursOfOperationConfig, HoursOfOperationTimeSlice,
    InvalidRequestException, OperationalHour, OverrideTimeSlice,
};

/// How many digits each part of the published date form carries: the year, then the month, then
/// the day, separated by `-`. Read off that form's own `@pattern` (see the module header), which
/// is the whole of what the plane accepts.
const YEAR_MONTH_DAY_DIGITS: [usize; 3] = [4, 2, 2];

/// What separates the parts of the published date form.
const YEAR_MONTH_DAY_SEPARATOR: char = '-';

/// Whether `date` has the form the hours-of-operation plane publishes for a date: four digits, a
/// `-`, two digits, a `-`, two digits, and nothing else.
///
/// The predicate, not the expression: a caller asks this rather than matching the pattern itself,
/// so the two operations of this plane that take a date cannot come to read two different forms.
#[must_use]
pub fn is_year_month_day(date: &str) -> bool {
    let mut parts = date.split(YEAR_MONTH_DAY_SEPARATOR);
    YEAR_MONTH_DAY_DIGITS.iter().all(|digits| {
        parts.next().is_some_and(|part| {
            part.len() == *digits && part.bytes().all(|byte| byte.is_ascii_digit())
        })
    }) && parts.next().is_none()
}

/// How this plane judges one date parameter a request carried, or `None` for a date it can read.
///
/// A value of any other form is the parameter the caller has to correct, answered with the one
/// fixed sentence this plane states for it; the value is not quoted back and neither is the form
/// it had to take.
#[must_use]
pub fn year_month_day_refusal(date: &str) -> Option<InvalidRequestException> {
    (!is_year_month_day(date)).then(super::invalid_date)
}

/// The same layout as the published form above, spelled as the calendar reader below spells
/// it: a four-digit year, the month and the day, separated by [`YEAR_MONTH_DAY_SEPARATOR`].
/// It is also how a date this plane REPORTS is written, so a date read and a date reported
/// are the same form.
const YEAR_MONTH_DAY_FORMAT: &str = "%Y-%m-%d";

/// The calendar day `date` names, or this plane's refusal for a value it cannot read as one.
///
/// Two gates, one sentence: the published form ([`year_month_day_refusal`]) and then the
/// calendar itself, because a value of that form need name no day at all (a `00` month, a
/// thirty-first of February). Both are the same cause — a date parameter this plane cannot
/// read — so both carry the one fixed sentence it states for that cause, and the caller is
/// told nothing more about the value it sent.
///
/// # Errors
///
/// The plane's fixed date refusal, for a value that is not a day of the calendar.
pub fn year_month_day(date: &str) -> Result<NaiveDate, InvalidRequestException> {
    if let Some(refusal) = year_month_day_refusal(date) {
        return Err(refusal);
    }
    NaiveDate::parse_from_str(date, YEAR_MONTH_DAY_FORMAT).map_err(|_| super::invalid_date())
}

/// How a date this plane reports is written: the published form (see
/// [`YEAR_MONTH_DAY_FORMAT`]).
#[must_use]
pub fn written(date: NaiveDate) -> String {
    date.format(YEAR_MONTH_DAY_FORMAT).to_string()
}

/// The `com.amazonaws.connect#HoursOfOperationDays` member the calendar day `date` falls on
/// (`smithy_query(query="shape",shape="HoursOfOperationDays")` -> the seven weekday names).
///
/// A stored `HoursOfOperationConfig` entry says which hours one of those members is open, so
/// this is the step from a date to the entries that speak for it.
#[must_use]
pub fn day_of_week(date: NaiveDate) -> &'static str {
    match date.weekday() {
        Weekday::Mon => "MONDAY",
        Weekday::Tue => "TUESDAY",
        Weekday::Wed => "WEDNESDAY",
        Weekday::Thu => "THURSDAY",
        Weekday::Fri => "FRIDAY",
        Weekday::Sat => "SATURDAY",
        Weekday::Sun => "SUNDAY",
    }
}

/// The member a span too long to report is sent back against, spelled as the model spells it:
/// the end of the span is the one a caller shortens to bring it inside the bound below.
const TO_DATE_MEMBER: &str = "ToDate";

/// How many calendar days one report may cover: a leap year's worth, so a whole year of any
/// kind is reported in one call.
///
/// Neither the model nor any AWS document states a bound on how far apart the two dates may be,
/// so this one is the emulator's own, and it is here because a report holds one entry per day
/// of the span — the two dates a request carries are what decide how much this emulator builds
/// for it, and that has to be decided before anything is built.
pub const REPORTED_DAYS_MAXIMUM: i64 = 366;

/// The hours each calendar day from `from` to `to` — both ends included — is open under the
/// schedule `config`, one entry per day in date order.
///
/// A day is reported whether or not the schedule covers it: a day the schedule names no hours
/// for is a day with no operational hours, which is what a closed day is. A `to` before `from`
/// spans no day at all, so it reports nothing.
///
/// # Errors
///
/// The sentence this service states for a parameter value it cannot act on, naming
/// [`TO_DATE_MEMBER`], for a span of more than [`REPORTED_DAYS_MAXIMUM`] days.
pub fn effective_hours_of_operations(
    config: &[HoursOfOperationConfig],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<EffectiveHoursOfOperations>, InvalidRequestException> {
    if (to - from).num_days() >= REPORTED_DAYS_MAXIMUM {
        return Err(super::invalid_parameter_value(TO_DATE_MEMBER));
    }
    let mut effective = Vec::new();
    let mut date = from;
    while date <= to {
        effective.push(EffectiveHoursOfOperations {
            date: Some(written(date)),
            operational_hours: Some(operational_hours(config, date)),
        });
        let Some(next) = date.succ_opt() else { break };
        date = next;
    }
    Ok(effective)
}

/// The entries of `config` that speak for the calendar day `date`, as the modelled
/// `OperationalHour` list, in the order the schedule holds them.
fn operational_hours(config: &[HoursOfOperationConfig], date: NaiveDate) -> Vec<OperationalHour> {
    let day = day_of_week(date);
    config
        .iter()
        .filter(|entry| entry.day == day)
        .map(|entry| OperationalHour {
            start: Some(time_slice(&entry.start_time)),
            end: Some(time_slice(&entry.end_time)),
        })
        .collect()
}

/// One stored `HoursOfOperationTimeSlice` as the `OverrideTimeSlice` the effective report
/// carries: the same hour and minute, which is all either shape holds.
fn time_slice(slice: &HoursOfOperationTimeSlice) -> OverrideTimeSlice {
    OverrideTimeSlice {
        hours: slice.hours,
        minutes: slice.minutes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `HoursOfOperationConfig` entry opening `day` from `open`:00 to `close`:30.
    fn entry(day: &str, open: i32, close: i32) -> HoursOfOperationConfig {
        HoursOfOperationConfig {
            day: day.to_string(),
            start_time: HoursOfOperationTimeSlice {
                hours: open,
                minutes: 0,
            },
            end_time: HoursOfOperationTimeSlice {
                hours: close,
                minutes: 30,
            },
        }
    }

    /// A date of the published form, read as the calendar day it names.
    fn day(date: &str) -> NaiveDate {
        year_month_day(date).unwrap_or_else(|refusal| panic!("{date} is a calendar day: {refusal:?}"))
    }

    /// RULE: a value of the published form that names no day of the calendar is refused for the
    /// same cause, in the same fixed sentence, as one of another form.
    #[test]
    fn a_well_formed_value_that_names_no_day_is_refused_too() {
        // (case, the value, whether it names a calendar day). Rows span the ends of the month
        // and day parts and a February of each kind of year.
        let rows: [(&str, &str, bool); 10] = [
            ("a day of the calendar", "2027-03-01", true),
            ("the last day of a long month", "2027-12-31", true),
            ("the last day of a short month", "2027-04-30", true),
            ("the leap day of a leap year", "2028-02-29", true),
            ("a zero month", "2027-00-01", false),
            ("a zero day", "2027-03-00", false),
            ("a thirteenth month", "2027-13-01", false),
            ("a thirty-second day", "2027-03-32", false),
            ("a thirty-first of a short month", "2027-04-31", false),
            ("the leap day of a common year", "2027-02-29", false),
        ];
        for (case, date, names_a_day) in rows {
            let read = year_month_day(date);
            assert_eq!(
                read.is_ok(),
                names_a_day,
                "case {case:?}: expected a calendar day={names_a_day}, got {read:?}"
            );
            if let Err(refusal) = read {
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(super::super::INVALID_DATE_MESSAGE),
                    "case {case:?}: expected this plane's fixed sentence, got {:?}",
                    refusal.message
                );
            } else if let Ok(read) = read {
                assert_eq!(
                    written(read),
                    date,
                    "case {case:?}: expected the date to be written back as sent, got {}",
                    written(read)
                );
            }
        }
    }

    /// RULE: the weekday a date falls on is the Gregorian calendar's, named as the model names
    /// the days a schedule covers.
    #[test]
    fn a_date_falls_on_the_calendars_weekday() {
        // (the date, the weekday it falls on) — the Gregorian calendar, written out here rather
        // than computed, spanning a whole week, both sides of a leap day, both sides of a common
        // year's end of February, and a year boundary.
        let rows: [(&str, &str); 13] = [
            ("2027-03-01", "MONDAY"),
            ("2027-03-02", "TUESDAY"),
            ("2027-03-03", "WEDNESDAY"),
            ("2027-03-04", "THURSDAY"),
            ("2027-03-05", "FRIDAY"),
            ("2027-03-06", "SATURDAY"),
            ("2027-03-07", "SUNDAY"),
            ("2027-02-28", "SUNDAY"),
            ("2028-02-28", "MONDAY"),
            ("2028-02-29", "TUESDAY"),
            ("2028-03-01", "WEDNESDAY"),
            ("2027-12-31", "FRIDAY"),
            ("2028-01-01", "SATURDAY"),
        ];
        for (date, weekday) in rows {
            let fell_on = day_of_week(day(date));
            assert_eq!(
                fell_on, weekday,
                "case {date:?}: expected {weekday}, got {fell_on}"
            );
            assert!(
                crate::ops::types::HOURS_OF_OPERATION_DAYS_VALUES.contains(&fell_on),
                "case {date:?}: expected a modelled HoursOfOperationDays member, got {fell_on}"
            );
        }
    }

    /// RULE: every calendar day the two dates span, both ends included, is reported once in date
    /// order, carrying the hours its weekday is open under the schedule — none at all for a day
    /// the schedule does not cover.
    #[test]
    fn every_day_in_the_span_carries_its_weekdays_hours() {
        let config = [entry("MONDAY", 9, 17), entry("SATURDAY", 10, 14)];
        // (case, from, to, the dates reported and how many open spells each carries). Rows span
        // one day, a whole week, a leap day, a common year's February, a year boundary and a
        // span that runs backwards.
        /// One row below: the case, the two dates the span is bounded by, and the days it
        /// should report with how many open spells each carries.
        type Row = (
            &'static str,
            &'static str,
            &'static str,
            &'static [(&'static str, usize)],
        );
        let rows: [Row; 6] = [
            ("one open day", "2027-03-01", "2027-03-01", &[("2027-03-01", 1)]),
            (
                "one closed day",
                "2027-03-02",
                "2027-03-02",
                &[("2027-03-02", 0)],
            ),
            (
                "a whole week",
                "2027-03-01",
                "2027-03-07",
                &[
                    ("2027-03-01", 1),
                    ("2027-03-02", 0),
                    ("2027-03-03", 0),
                    ("2027-03-04", 0),
                    ("2027-03-05", 0),
                    ("2027-03-06", 1),
                    ("2027-03-07", 0),
                ],
            ),
            (
                "across a leap day",
                "2028-02-28",
                "2028-03-01",
                &[
                    ("2028-02-28", 1),
                    ("2028-02-29", 0),
                    ("2028-03-01", 0),
                ],
            ),
            (
                "across a common year's end of February",
                "2027-02-28",
                "2027-03-01",
                &[("2027-02-28", 0), ("2027-03-01", 1)],
            ),
            ("a span that runs backwards", "2027-03-07", "2027-03-01", &[]),
        ];
        for (case, from, to, expected) in rows {
            let effective = effective_hours_of_operations(&config, day(from), day(to))
                .unwrap_or_else(|refusal| panic!("case {case:?}: expected a report, got {refusal:?}"));
            let reported: Vec<(String, usize)> = effective
                .iter()
                .map(|entry| {
                    (
                        entry.date.clone().unwrap_or_default(),
                        entry.operational_hours.as_ref().map_or(0, Vec::len),
                    )
                })
                .collect();
            let want: Vec<(String, usize)> = expected
                .iter()
                .map(|(date, spells)| ((*date).to_string(), *spells))
                .collect();
            assert_eq!(
                reported, want,
                "case {case:?} ({from}..{to}): expected {want:?}, got {reported:?}"
            );
        }
    }

    /// RULE: an open spell is reported as the hour and minute the stored schedule holds for it.
    #[test]
    fn an_open_spell_carries_the_stored_hour_and_minute() {
        // Two spells on one weekday, so the rule holds for a schedule that names a day twice.
        let config = [entry("MONDAY", 0, 11), entry("MONDAY", 13, 23)];
        let effective = effective_hours_of_operations(&config, day("2027-03-01"), day("2027-03-01"))
            .expect("a report of one day");
        let hours = effective
            .first()
            .and_then(|entry| entry.operational_hours.clone())
            .unwrap_or_default();
        let reported: Vec<(i32, i32, i32, i32)> = hours
            .iter()
            .map(|hour| {
                let start = hour.start.clone().unwrap_or_default();
                let end = hour.end.clone().unwrap_or_default();
                (start.hours, start.minutes, end.hours, end.minutes)
            })
            .collect();
        assert_eq!(
            reported,
            vec![(0, 0, 11, 30), (13, 0, 23, 30)],
            "expected both stored spells of the weekday, got {reported:?}"
        );
    }

    /// RULE: a span of at most [`REPORTED_DAYS_MAXIMUM`] days is reported day by day; a longer one
    /// is refused against the member whose value closes it, in the sentence this service states
    /// for a parameter value it cannot act on.
    #[test]
    fn a_span_longer_than_the_report_covers_is_refused() {
        let config = [entry("MONDAY", 9, 17)];
        let from = day("2028-01-01");
        // (case, the last day of the span, how many days it covers, whether it is reported)
        let rows: [(&str, i64, bool); 4] = [
            ("one day", 1, true),
            ("one day short of the bound", REPORTED_DAYS_MAXIMUM - 1, true),
            ("exactly the bound, a leap year", REPORTED_DAYS_MAXIMUM, true),
            ("one day past it", REPORTED_DAYS_MAXIMUM + 1, false),
        ];
        for (case, days, reported) in rows {
            let to = from + chrono::TimeDelta::days(days - 1);
            let effective = effective_hours_of_operations(&config, from, to);
            assert_eq!(
                effective.is_ok(),
                reported,
                "case {case:?} ({days} days): expected reported={reported}, got {effective:?}"
            );
            match effective {
                Ok(effective) => assert_eq!(
                    i64::try_from(effective.len()).unwrap_or_default(),
                    days,
                    "case {case:?}: expected one entry per day, got {}",
                    effective.len()
                ),
                Err(refusal) => assert_eq!(
                    refusal.message.as_deref(),
                    Some(format!("Invalid parameter value for {TO_DATE_MEMBER}").as_str()),
                    "case {case:?}: expected the parameter-value sentence, got {:?}",
                    refusal.message
                ),
            }
        }
    }

    /// The published form is read, every other form is refused, and the refusal is the plane's one
    /// fixed sentence whatever was sent.
    #[test]
    fn only_the_published_date_form_is_read() {
        // (case, the value, whether this plane reads it). The rows span the separator, the width
        // of each part, the characters in them and the length of the whole.
        let rows: [(&str, &str, bool); 14] = [
            ("the published form", "2027-03-01", true),
            ("the first day this plane could name", "0000-00-00", true),
            ("a four-digit year far ahead", "9999-12-31", true),
            ("slashes for separators", "2027/03/01", false),
            ("no separators at all", "20270301", false),
            ("a two-digit year", "27-03-01", false),
            ("a one-digit month", "2027-3-01", false),
            ("a one-digit day", "2027-03-1", false),
            ("a trailing time", "2027-03-01T00:00:00Z", false),
            ("a trailing separator", "2027-03-01-", false),
            ("a leading separator", "-2027-03-01", false),
            ("letters in the day", "2027-03-ab", false),
            ("a blank date", "", false),
            ("whitespace around the date", " 2027-03-01 ", false),
        ];
        for (case, date, read) in rows {
            assert_eq!(
                is_year_month_day(date),
                read,
                "case {case:?}: expected read={read}, got {}",
                is_year_month_day(date)
            );
            let refusal = year_month_day_refusal(date);
            assert_eq!(
                refusal.is_none(),
                read,
                "case {case:?}: expected refused={}, got {refusal:?}",
                !read
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(super::super::INVALID_DATE_MESSAGE),
                    "case {case:?}: expected this plane's fixed sentence, got {:?}",
                    refusal.message
                );
            }
        }
    }
}
