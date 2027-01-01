// SPDX-License-Identifier: CC0-1.0

//! The FIELD a statement takes out of a date and time (`EXTRACT`/`date_part`).
//!
//! PostgreSQL documents `extract(field FROM source)` as answering "the subfield" of a date and
//! time — the year, the month, the hour, the count of seconds since the epoch — and `date_part`
//! as the function that call is defined in terms of ("Date/Time Functions and Operators"). The
//! engine behind this data plane has neither, so this module is that reading, over the value
//! the database holds.
//!
//! WHICH CLOCK the fields are read against: a `timestamp with time zone` holds an INSTANT, and
//! its subfields are that instant's in the SESSION's own time zone — a day or an hour is a
//! local thing — while `epoch`, "the number of seconds since 1970-01-01 00:00:00 UTC", is the
//! instant itself and no zone moves it. So the session's zone is read per call, exactly as the
//! clock readings beside this one read it (`::service_common::sql_dialect_time`).
//!
//! Nothing here parses a calendar by hand: the instant comes from the one reading of a written
//! date and time this tree has, and the local fields from the maintained calendar crate the
//! rest of this service reads dates with.

use ::service_common::sql_dialect_time as dialect_time;

/// The function PostgreSQL defines `EXTRACT` in terms of, by its own name — which is also the
/// name a statement may call directly.
pub(super) const DATE_PART_FUNCTION: &str = "date_part";

/// Whether `function` is that function.
#[must_use]
pub(super) fn is_date_part(function: &str) -> bool {
    function.eq_ignore_ascii_case(DATE_PART_FUNCTION)
}

/// How PostgreSQL states a FIELD it has no reading for: "unit <field> not recognized for type
/// timestamp with time zone", which a client reads as the statement's own fault rather than as
/// a value.
#[must_use]
pub(super) fn unrecognized_field(field: &str) -> String {
    format!("unit \"{field}\" not recognized for type timestamp with time zone")
}

/// The FIELD `field` of the date and time `written`, read in the time zone `zone`, and `None`
/// for text that is no date and time at all — which has no fields.
///
/// `Err` names a field this reading does not have, which is what the server answers for one.
pub(super) fn field_of(
    field: &str,
    written: &str,
    zone: &str,
) -> Result<Option<f64>, String> {
    let named = field.trim().trim_matches('\'').to_ascii_lowercase();
    let Some(instant) = instant_of(written, zone) else {
        return Ok(None);
    };
    // The count of seconds since the epoch is the INSTANT itself, which no zone moves.
    if named == EPOCH_FIELD {
        return Ok(Some(instant));
    }
    // Every other field is a field of the LOCAL time: the instant as the session's own clock
    // reads it.
    let offset = dialect_time::zone_offset_seconds(zone, instant);
    let local = ::time::OffsetDateTime::from_unix_timestamp(instant.trunc() as i64)
        .ok()
        .and_then(|at| at.checked_add(::time::Duration::seconds(i64::from(offset))));
    let Some(local) = local else {
        return Ok(None);
    };
    let fraction = instant - instant.trunc();
    let answer = match named.as_str() {
        "microseconds" => f64::from(local.second()) * 1e6 + fraction * 1e6,
        "milliseconds" => f64::from(local.second()) * 1e3 + fraction * 1e3,
        "second" => f64::from(local.second()) + fraction,
        "minute" => f64::from(local.minute()),
        "hour" => f64::from(local.hour()),
        "day" => f64::from(local.day()),
        "month" => f64::from(u8::from(local.month())),
        "year" => f64::from(local.year()),
        "quarter" => f64::from(u8::from(local.month()).div_ceil(3)),
        "week" => f64::from(local.iso_week()),
        "isoyear" => f64::from(local.to_iso_week_date().0),
        "doy" => f64::from(local.ordinal()),
        // "the day of the week as Sunday (0) to Saturday (6)" and its ISO sibling, "Monday
        // (1) to Sunday (7)".
        "dow" => f64::from(local.weekday().number_days_from_sunday()),
        "isodow" => f64::from(local.weekday().number_from_monday()),
        "decade" => f64::from(local.year().div_euclid(10)),
        "century" => f64::from(century_of(local.year())),
        "millennium" => f64::from(millennium_of(local.year())),
        "timezone" => f64::from(offset),
        "timezone_hour" => f64::from(offset / 3_600),
        "timezone_minute" => f64::from((offset % 3_600) / 60),
        _ => return Err(unrecognized_field(field.trim().trim_matches('\''))),
    };
    Ok(Some(answer))
}

/// The field whose value is the instant itself.
const EPOCH_FIELD: &str = "epoch";

/// The CENTURY a year is in, as PostgreSQL counts them: "the twenty-first century starts on
/// 2001-01-01".
fn century_of(year: i32) -> i32 {
    match year > 0 {
        true => (year - 1) / 100 + 1,
        false => (year - 100) / 100 + 1,
    }
}

/// And the MILLENNIUM, counted the same way: "years in the 1900s are in the second
/// millennium. The third millennium started January 1, 2001".
fn millennium_of(year: i32) -> i32 {
    match year > 0 {
        true => (year - 1) / 1_000 + 1,
        false => (year - 1_000) / 1_000 + 1,
    }
}

/// The INSTANT the written date and time `written` names, as epoch seconds: the offset it
/// carries where it carries one, and the session's zone `zone` where it does not — the same
/// reading an input of that type is held to (`super::dialect_builtins`).
fn instant_of(written: &str, zone: &str) -> Option<f64> {
    let text = written.trim();
    let (local, offset) = super::dialect_builtins::split_written_offset(text);
    let seconds = dialect_time::epoch_seconds_of(local)?;
    let read_in = match offset.is_empty() {
        true => zone,
        false => offset,
    };
    let from_utc = dialect_time::zone_offset_seconds(read_in, seconds as f64);
    Some(seconds as f64 - f64::from(from_utc) + super::dialect_builtins::fraction_of(local))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the subfields of a date and time are the fields of the instant it names AS THE
    /// SESSION'S CLOCK READS IT, while `epoch` is the instant itself, which no zone moves — and
    /// a field this reading does not have is the server's own refusal.
    ///
    /// The rows span the fields a client asks for, the zone the session reads them in and the
    /// form the value is written in (with an offset of its own and without one).
    #[test]
    fn a_field_is_read_off_the_instant_in_the_sessions_own_zone() {
        // The instant below is 2026-03-04 18:15:00+00, which is 23:45 in a zone five and a
        // half hours ahead and 10:15 in one eight hours behind.
        const WRITTEN: &str = "2026-03-04 18:15:00+00";
        /// One row of the table below: the case, the field asked for, the value, the zone the
        /// session holds, and what the reading answers — `Err` for a field it does not have.
        type Row = (
            &'static str,
            &'static str,
            &'static str,
            &'static str,
            Result<Option<f64>, ()>,
        );

        // (case, the field, the value, the zone the session holds, what it answers)
        let rows: &[Row] = &[
            (
                "the instant itself, in UTC",
                "epoch",
                WRITTEN,
                "UTC",
                Ok(Some(1_772_648_100.0)),
            ),
            (
                "the instant itself, in another zone",
                "epoch",
                WRITTEN,
                "Asia/Kolkata",
                Ok(Some(1_772_648_100.0)),
            ),
            ("the hour in UTC", "hour", WRITTEN, "UTC", Ok(Some(18.0))),
            (
                "the hour in a zone half an hour ahead",
                "hour",
                WRITTEN,
                "Asia/Kolkata",
                Ok(Some(23.0)),
            ),
            (
                "the minute in that zone, which its half hour moves",
                "minute",
                WRITTEN,
                "Asia/Kolkata",
                Ok(Some(45.0)),
            ),
            (
                "the day in a zone behind UTC",
                "day",
                WRITTEN,
                "America/Los_Angeles",
                Ok(Some(4.0)),
            ),
            (
                "the hour in that zone",
                "hour",
                WRITTEN,
                "America/Los_Angeles",
                Ok(Some(10.0)),
            ),
            ("the year", "year", WRITTEN, "UTC", Ok(Some(2026.0))),
            ("the month", "month", WRITTEN, "UTC", Ok(Some(3.0))),
            ("the quarter", "quarter", WRITTEN, "UTC", Ok(Some(1.0))),
            ("the century", "century", WRITTEN, "UTC", Ok(Some(21.0))),
            (
                "a value written with no zone of its own, read in the session's",
                "epoch",
                "2026-03-04 23:45:00",
                "Asia/Kolkata",
                Ok(Some(1_772_648_100.0)),
            ),
            (
                "a value that is no date and time at all",
                "epoch",
                "not a timestamp",
                "UTC",
                Ok(None),
            ),
            (
                "a field the server has no reading for",
                "fortnight",
                WRITTEN,
                "UTC",
                Err(()),
            ),
        ];
        for (case, field, written, zone, expected) in rows {
            let answered = field_of(field, written, zone);
            match expected {
                Ok(value) => assert_eq!(
                    answered.as_ref().ok().copied().flatten(),
                    *value,
                    "case {case:?}: expected {value:?}, got {answered:?}"
                ),
                Err(()) => assert_eq!(
                    answered.as_ref().err().map(String::as_str),
                    Some(unrecognized_field(field).as_str()),
                    "case {case:?}: expected the server's refusal of the field, got {answered:?}"
                ),
            }
        }
    }
}
