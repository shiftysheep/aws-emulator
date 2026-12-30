// SPDX-License-Identifier: CC0-1.0

//! The weekly maintenance window a DB instance or DB cluster keeps: the form the service
//! STORES it in, and when the next occurrence of one begins.
//!
//! One module for both, because the window is one concept with two uses: it is the value
//! every operation that takes a `PreferredMaintenanceWindow` stores and reports back, and
//! it is the schedule a modification the caller did not ask to apply immediately waits for
//! ([`super::instance_modification`]).

use super::*;

/// The days a maintenance window may name, in the `ddd` form
/// `PreferredMaintenanceWindow` documents: "Valid Days: Mon | Tue | Wed | Thu | Fri | Sat
/// | Sun", which the service stores and reports folded to lower case. The order is the
/// week's, so a day's position in it is how far into the week that day begins — the same
/// Monday-first numbering the calendar crate's own `num_days_from_monday` gives.
const WINDOW_DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 60 * SECONDS_PER_MINUTE;
const SECONDS_PER_DAY: u64 = 24 * SECONDS_PER_HOUR;
const SECONDS_PER_WEEK: u64 = 7 * SECONDS_PER_DAY;

/// The form the service STORES a preferred maintenance window in: the window as the
/// request wrote it, with its day names folded to lower case
/// (`mon:00:00-mon:03:00`), which is what every read of the resource reports back
/// whatever case the request used.
///
/// Folding the whole value is folding the day names: the rest of the
/// `ddd:hh24:mi-ddd:hh24:mi` form the member documents is digits and separators, which
/// have no case to fold.
pub fn stored_maintenance_window(requested: &str) -> String {
    requested.to_ascii_lowercase()
}

/// The form a DB CLUSTER GROUP's preferred maintenance window is REPORTED in: the window as the
/// request wrote it, with each day abbreviation in the `Ddd` form the member publishes its valid
/// days in ("Valid Days: Mon, Tue, Wed, Thu, Fri, Sat, Sun").
///
/// A DB cluster group's envelopes carry the day abbreviations capitalized that way whatever case
/// the request used, so a caller that reads the window back — to diff its desired configuration
/// against the reported one, or to write it straight back — finds the published spelling rather
/// than one of its own. That is the one difference from the DB instance and DB cluster front
/// doors, which report the folded form ([`stored_maintenance_window`]).
///
/// Every day abbreviation is a run of ASCII letters and the rest of the
/// `ddd:hh24:mi-ddd:hh24:mi` form is digits and separators, so each run of letters is title-cased
/// and nothing else is touched: a value that is not a window at all is carried through unchanged
/// apart from that.
pub fn published_maintenance_window(window: &str) -> String {
    let mut published = String::with_capacity(window.len());
    let mut within_a_day = false;
    for character in window.chars() {
        if character.is_ascii_alphabetic() {
            published.push(match within_a_day {
                true => character.to_ascii_lowercase(),
                false => character.to_ascii_uppercase(),
            });
            within_a_day = true;
            continue;
        }
        published.push(character);
        within_a_day = false;
    }
    published
}

/// Whether `at` falls INSIDE an occurrence of `window` — whether the window is OPEN.
///
/// What a change "applied during the next maintenance window" waits for: the window is a
/// weekly span, so the change is owed from the moment the clock enters one of its
/// occurrences — and the window a resource keeps NOW is what decides it, so a resource whose
/// window moves has its pending changes applied in the window it has. That is what makes the
/// window CONTROL when a pending change is applied.
///
/// A span whose end is earlier in the week than its start wraps the week's end
/// (`sun:23:00-mon:01:00`) and is open on either side of it. `false` for a value that is not
/// a window at all, which schedules nothing: the caller leaves such a change pending rather
/// than applying it at a time no window names.
pub fn window_is_open(window: &str, at: SystemTime) -> bool {
    let Some((start, end)) = window_span_in_week(window) else {
        return false;
    };
    let Some(at_in_week) = seconds_into_week(at) else {
        return false;
    };
    if start <= end {
        (start..=end).contains(&at_in_week)
    } else {
        at_in_week >= start || at_in_week <= end
    }
}

/// Whether a change this service owes a resource is DUE: the instant an IMMEDIATE change was
/// owed has passed, or `window` has come round for one that waits for it.
///
/// The one rule every deferrable write of this service reads — the settings
/// [`super::instance_modification`] stages for a DB instance, and the start or stop of a
/// database activity stream ([`super::activity_stream`]) — because both are decided by the
/// same documented parameter: `ApplyImmediately` enabled asks for the change "as soon as
/// possible", which is the instant `apply_at` records, and disabled leaves it for "the next
/// maintenance window", which is open when [`window_is_open`] says so.
///
/// `false` for a resource whose window cannot be read as a schedule and that owes no instant,
/// which leaves the change pending rather than applying it at a time no window names.
pub fn change_is_due(apply_at: Option<Instant>, window: Option<&str>, now: Instant) -> bool {
    if apply_at.is_some_and(|due_at| now >= due_at) {
        return true;
    }
    window.is_some_and(|window| window_is_open(window, SystemTime::now()))
}

/// Whether a weekly MAINTENANCE window and a daily BACKUP window share any minute.
///
/// The rule "the DB cluster's maintenance window can't overlap the backup window of the DB
/// cluster group" holds two windows of different forms against each other: a maintenance window
/// is the weekly `ddd:hh24:mi-ddd:hh24:mi` span above, and a backup window is the DAILY
/// `hh24:mi-hh24:mi` span `PreferredBackupWindow` documents ("the daily time range during which
/// automated backups are created … Format: hh24:mi-hh24:mi"). A daily span recurs on every day
/// of the week, so what decides the question is whether the two cover a common TIME OF DAY.
///
/// Either span may wrap — midnight for the backup window, the week's end for the maintenance
/// one — and both ends are treated as a half-open span, so two windows that merely touch at an
/// endpoint (one ends where the other begins) do not overlap. A maintenance window that runs a
/// whole day or more covers every time of day, so it overlaps any backup window. `false` where
/// either value is not a window at all, which names no span to overlap.
pub fn maintenance_window_overlaps_backup_window(maintenance: &str, backup: &str) -> bool {
    let (Some((week_start, week_end)), Some((backup_start, backup_end))) = (
        window_span_in_week(maintenance),
        backup_window_span_in_day(backup),
    ) else {
        return false;
    };
    let maintenance_length = (week_end + SECONDS_PER_WEEK - week_start) % SECONDS_PER_WEEK;
    if maintenance_length >= SECONDS_PER_DAY {
        return true;
    }
    let backup_length = (backup_end + SECONDS_PER_DAY - backup_start) % SECONDS_PER_DAY;
    spans_of_the_day_overlap(
        week_start % SECONDS_PER_DAY,
        maintenance_length,
        backup_start,
        backup_length,
    )
}

/// Whether two spans of ONE day, each given as its start and its length in seconds, share a
/// second — on the day's own circle, so a span that wraps midnight is one span rather than two.
fn spans_of_the_day_overlap(
    left_start: u64,
    left_length: u64,
    right_start: u64,
    right_length: u64,
) -> bool {
    let within = |start: u64, length: u64, point: u64| {
        (point + SECONDS_PER_DAY - start) % SECONDS_PER_DAY < length
    };
    within(left_start, left_length, right_start) || within(right_start, right_length, left_start)
}

/// How far into the day each end of a `hh24:mi-hh24:mi` backup window falls, in seconds from
/// midnight, or `None` where the value is not of that documented form.
fn backup_window_span_in_day(window: &str) -> Option<(u64, u64)> {
    let (start, end) = window.split_once('-')?;
    Some((point_in_day(start)?, point_in_day(end)?))
}

/// How far into the day one `hh24:mi` point falls, in seconds from midnight.
fn point_in_day(point: &str) -> Option<u64> {
    let (hour, minute) = point.split_once(':')?;
    let hour: u64 = hour.parse().ok()?;
    let minute: u64 = minute.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some(hour * SECONDS_PER_HOUR + minute * SECONDS_PER_MINUTE)
}

/// How far into the week each end of `window` falls, in seconds from the start of Monday,
/// or `None` where the value is not of the documented `ddd:hh24:mi-ddd:hh24:mi` form.
fn window_span_in_week(window: &str) -> Option<(u64, u64)> {
    let (start, end) = window.split_once('-')?;
    Some((point_in_week(start)?, point_in_week(end)?))
}

/// How far into the week one `ddd:hh24:mi` point falls, in seconds from the start of Monday.
fn point_in_week(point: &str) -> Option<u64> {
    let mut parts = point.split(':');
    let day = parts.next()?.to_ascii_lowercase();
    let hour: u64 = parts.next()?.parse().ok()?;
    let minute: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || hour > 23 || minute > 59 {
        return None;
    }
    let day_index = WINDOW_DAYS.iter().position(|known| *known == day)? as u64;
    Some(day_index * SECONDS_PER_DAY + hour * SECONDS_PER_HOUR + minute * SECONDS_PER_MINUTE)
}

/// How far into the week `at` falls, in seconds from the start of Monday UTC, read through
/// the calendar of the `chrono` crate rather than by hand.
///
/// `None` for an instant that calendar cannot place, which names no point in any week.
fn seconds_into_week(at: SystemTime) -> Option<u64> {
    use ::chrono::{DateTime, Timelike, Utc};

    let epoch_seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let at = DateTime::<Utc>::from_timestamp(i64::try_from(epoch_seconds).ok()?, 0)?;
    let weekday = u64::from(
        ::chrono::Datelike::weekday(&at).num_days_from_monday(),
    );
    Some(
        weekday * SECONDS_PER_DAY
            + u64::from(at.hour()) * SECONDS_PER_HOUR
            + u64::from(at.minute()) * SECONDS_PER_MINUTE
            + u64::from(at.second()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The day abbreviations a maintenance window may name, in the form the member PUBLISHES
    /// them in.
    ///
    /// Source: the `PreferredMaintenanceWindow` member's own documentation — "Valid Days: Mon,
    /// Tue, Wed, Thu, Fri, Sat, Sun" — read with
    /// `smithy_query(query="doc", shape="com.amazonaws.rds#CreateDBClusterGroupMessage",
    /// member="PreferredMaintenanceWindow")`. The whole published week is here, not only the
    /// day a recording happens to carry.
    const PUBLISHED_DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

    /// The spellings a request may write one of those days in: as published, folded, shouted
    /// and in a mixed case no front door uses.
    const SPELLINGS: [fn(&str) -> String; 4] = [
        |day| day.to_string(),
        |day| day.to_ascii_lowercase(),
        |day| day.to_ascii_uppercase(),
        // `mON`: the first letter folded and the rest shouted, which is neither of the two
        // forms either front door reports.
        |day| {
            let mut mixed = day.to_ascii_uppercase();
            mixed.replace_range(0..1, &day[0..1].to_ascii_lowercase());
            mixed
        },
    ];

    /// RULE: the published form of a window carries each day abbreviation exactly as the member
    /// publishes its valid days, whatever case the request wrote it in, and touches nothing
    /// else in the `ddd:hh24:mi-ddd:hh24:mi` form — so publishing an already-published window
    /// changes nothing.
    #[test]
    fn a_window_is_published_with_the_day_abbreviations_the_member_publishes() {
        for (index, day) in PUBLISHED_DAYS.iter().enumerate() {
            // The window's other end is the NEXT published day, so a window that spans two of
            // them is covered as well as one that names a single day twice.
            let next = PUBLISHED_DAYS[(index + 1) % PUBLISHED_DAYS.len()];
            for spelling in SPELLINGS {
                for (start, end, times) in [
                    (day, day, ("10:00", "10:30")),
                    (day, &next, ("23:45", "00:15")),
                ] {
                    let requested = format!(
                        "{}:{}-{}:{}",
                        spelling(start),
                        times.0,
                        spelling(end),
                        times.1
                    );
                    let expected = format!("{start}:{}-{end}:{}", times.0, times.1);
                    let published = published_maintenance_window(&requested);
                    assert_eq!(
                        published, expected,
                        "case {requested:?}: expected {expected:?}, got {published:?}"
                    );
                    let again = published_maintenance_window(&published);
                    assert_eq!(
                        again, expected,
                        "case {requested:?}: publishing a published window changed it to \
                         {again:?}"
                    );
                    // The form the DB instance and DB cluster front doors store is the folded
                    // one, and it is the SAME window: the case of a day abbreviation is not
                    // part of what the window names.
                    let stored = stored_maintenance_window(&requested);
                    assert_eq!(
                        stored,
                        expected.to_ascii_lowercase(),
                        "case {requested:?}: expected the folded form, got {stored:?}"
                    );
                }
            }
        }
    }

    /// RULE: the case of a day abbreviation does not change WHEN the window is open — the
    /// published and the folded spelling of one window name the same weekly span.
    #[test]
    fn the_case_of_a_day_abbreviation_does_not_move_the_window() {
        for (index, day) in PUBLISHED_DAYS.iter().enumerate() {
            let window = format!("{day}:10:00-{day}:10:30");
            let folded = stored_maintenance_window(&window);
            for (hour, open) in [(10, true), (11, false)] {
                let at = instant_in_week(index as u64, hour);
                for spelling in [window.clone(), folded.clone()] {
                    let is_open = window_is_open(&spelling, at);
                    assert_eq!(
                        is_open, open,
                        "case {spelling:?} at day {index} hour {hour}: expected open={open}, \
                         got {is_open}"
                    );
                }
            }
            // ... and no other day of the week is inside it.
            let elsewhere = instant_in_week(((index + 3) % PUBLISHED_DAYS.len()) as u64, 10);
            assert!(
                !window_is_open(&window, elsewhere),
                "case {window:?}: expected it to be shut three days later, got open"
            );
        }
    }

    /// A fixed instant of the Monday-first week: `hour` o'clock UTC on the day at `day_index`,
    /// counted from the epoch rather than from the clock, so every assertion above holds
    /// whenever the suite runs.
    fn instant_in_week(day_index: u64, hour: u64) -> SystemTime {
        // 1970-01-01 was a Thursday, the fourth day of that week.
        const EPOCH_DAY_INDEX: u64 = 3;
        let week = WINDOW_DAYS.len() as u64;
        let days = (day_index + week - EPOCH_DAY_INDEX) % week;
        SystemTime::UNIX_EPOCH
            + ::std::time::Duration::from_secs(days * SECONDS_PER_DAY + hour * SECONDS_PER_HOUR)
    }

    /// RULE: a weekly maintenance window overlaps a DAILY backup window exactly when the two
    /// cover a common time of day — on whatever day of the week the maintenance window falls,
    /// across midnight on either side of it, and never where they merely touch at an endpoint.
    ///
    /// The rows span what the rule generalises over: the windows this service defaults to, the
    /// same clock time on each day of the week (the daily recurrence), spans that wrap midnight
    /// and the week's end, windows that touch end-to-start in both orders, one that spans a
    /// whole day and more, and values that are no window at all.
    #[test]
    fn a_maintenance_window_overlaps_a_backup_window_when_they_share_a_time_of_day() {
        // (case, maintenance window, backup window, whether they overlap)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the windows this service defaults to: a maintenance window half an hour after \
                 the backup window",
                "mon:08:00-mon:08:30",
                "07:00-07:30",
                false,
            ),
            (
                "the same clock time on the same day",
                "mon:07:10-mon:07:20",
                "07:00-07:30",
                true,
            ),
            (
                "a maintenance window that starts inside the backup window",
                "wed:07:15-wed:07:45",
                "07:00-07:30",
                true,
            ),
            (
                "a maintenance window that ends inside the backup window",
                "sat:06:45-sat:07:15",
                "07:00-07:30",
                true,
            ),
            (
                "a backup window entirely inside the maintenance window's time of day",
                "thu:06:00-thu:09:00",
                "07:00-07:30",
                true,
            ),
            (
                "end to start: the maintenance window begins where the backup window ends",
                "fri:07:30-fri:08:00",
                "07:00-07:30",
                false,
            ),
            (
                "start to end: the maintenance window ends where the backup window begins",
                "fri:06:30-fri:07:00",
                "07:00-07:30",
                false,
            ),
            (
                "a maintenance window that wraps the week's end into the backup window",
                "sun:23:45-mon:00:15",
                "00:00-00:30",
                true,
            ),
            (
                "a backup window that wraps midnight into the maintenance window",
                "tue:00:10-tue:00:40",
                "23:45-00:15",
                true,
            ),
            (
                "a backup window that wraps midnight and misses the maintenance window",
                "tue:02:00-tue:02:30",
                "23:45-00:15",
                false,
            ),
            (
                "a maintenance window of a whole day, which covers every time of day",
                "mon:00:00-tue:00:00",
                "13:00-13:30",
                true,
            ),
            (
                "a maintenance window of more than a day",
                "mon:00:00-wed:00:00",
                "21:00-21:30",
                true,
            ),
            (
                "a maintenance window that is not a window at all",
                "whenever",
                "07:00-07:30",
                false,
            ),
            (
                "a backup window that is not a window at all",
                "mon:08:00-mon:08:30",
                "nightly",
                false,
            ),
            (
                "a backup window with an hour no clock has",
                "mon:08:00-mon:08:30",
                "24:00-24:30",
                false,
            ),
        ];

        for (case, maintenance, backup, expected) in rows {
            let overlaps = maintenance_window_overlaps_backup_window(maintenance, backup);
            assert_eq!(
                overlaps, *expected,
                "case {case:?}: expected overlap={expected} for maintenance {maintenance:?} and \
                 backup {backup:?}, got {overlaps}"
            );
            // The case of a day abbreviation does not move the window, so the published and the
            // folded spelling of one maintenance window answer alike.
            let published = published_maintenance_window(maintenance);
            let again = maintenance_window_overlaps_backup_window(&published, backup);
            assert_eq!(
                again, *expected,
                "case {case:?}: the published spelling {published:?} answered {again}, expected \
                 {expected}"
            );
        }
    }

    /// RULE: the daily backup window recurs on EVERY day, so one maintenance window's clock
    /// time decides the overlap whichever day of the week it names.
    #[test]
    fn a_backup_window_recurs_on_every_day_of_the_week() {
        for day in PUBLISHED_DAYS {
            let inside = format!("{day}:07:10-{day}:07:20");
            let outside = format!("{day}:09:10-{day}:09:20");
            for (window, expected) in [(inside, true), (outside, false)] {
                let overlaps = maintenance_window_overlaps_backup_window(&window, "07:00-07:30");
                assert_eq!(
                    overlaps, expected,
                    "case {window:?}: expected overlap={expected} against 07:00-07:30, got \
                     {overlaps}"
                );
            }
        }
    }
}
