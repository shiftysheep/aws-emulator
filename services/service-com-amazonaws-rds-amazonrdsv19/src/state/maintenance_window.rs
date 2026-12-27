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
}
