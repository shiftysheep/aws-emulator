// SPDX-License-Identifier: CC0-1.0

//! The off-peak window a domain comes up with when its create named no start time.
//!
//! `OffPeakWindow` is "a custom 10-hour, low-traffic window during which OpenSearch Service
//! can perform mandatory configuration changes on the domain", and states the rule for a
//! domain that asked for none: "If you don't specify a window start time, it defaults to
//! 10:00 P.M. local time" (`smithy_query(query="doc",shape="OffPeakWindow")`). The window is
//! REPORTED as a time of the UTC day — `WindowStartTime$Hours` is "the start hour of the
//! window in Coordinated Universal Time (UTC), using 24-hour time" and `$Minutes` "the start
//! minute of the window, in UTC" (`smithy_query(query="shape",shape="WindowStartTime")`) —
//! so the hour a domain reports is ten at night of the Region the domain lives in, read as a
//! UTC time of day.
//!
//! That is one derivation, not one number: the local time the rule is stated in is the time
//! the Region's own place keeps, so the same rule gives a different UTC hour for a Region
//! four hours behind UTC, one five and a half hours ahead, and one that shifts its clocks
//! twice a year — and, for that last one, a different hour on either side of the shift. The
//! local time is therefore READ, at the instant the window is assigned, out of the published
//! time-zone database (`chrono_tz`), rather than restated as a per-Region number here: the
//! database is what carries each place's offset and every transition of it.
//!
//! The reading happens ONCE, where the service assigns the window — the create path's
//! `super::apply_server_defaults`, at the domain's own creation instant — and the result is
//! stored on the domain's record. So every later read of that domain reports the window the
//! domain was given, and no read moves it: a window a caller scheduled its own work around
//! does not walk when the Region's clocks change.

use ::std::time::SystemTime;

use ::chrono::{DateTime, Offset, TimeZone, Utc};
use ::chrono_tz::Tz;

use crate::ops::types::WindowStartTime;

/// The hour of the DOMAIN'S OWN Region's day the service opens an off-peak window it chose
/// itself: "it defaults to 10:00 P.M. local time", which on the 24-hour clock
/// `WindowStartTime` is read in is this hour.
const DEFAULT_LOCAL_START_HOUR: i64 = 22;

const SECONDS_PER_MINUTE: i32 = 60;

const MINUTES_PER_HOUR: i64 = 60;

const MINUTES_PER_DAY: i64 = 24 * MINUTES_PER_HOUR;

/// The place each Region is in, as the time zone whose clocks that place keeps.
///
/// The rule above is stated in the Region's local time, and what a place's local time IS —
/// its offset from UTC and the dates it changes that offset on — is published time-zone
/// data, read here from `chrono_tz`'s copy of it. This catalog therefore carries only the
/// Region's published location, named beside each entry, mapped to that location's zone.
const REGION_TIME_ZONES: &[(&str, Tz)] = &[
    // North America
    ("us-east-1", Tz::America__New_York),      // N. Virginia
    ("us-east-2", Tz::America__New_York),      // Ohio
    ("us-west-1", Tz::America__Los_Angeles),   // N. California
    ("us-west-2", Tz::America__Los_Angeles),   // Oregon
    ("us-gov-east-1", Tz::America__New_York),  // Virginia
    ("us-gov-west-1", Tz::America__Los_Angeles), // Oregon
    ("ca-central-1", Tz::America__Toronto),    // Montreal
    ("ca-west-1", Tz::America__Edmonton),      // Calgary
    ("mx-central-1", Tz::America__Mexico_City), // Queretaro
    // South America
    ("sa-east-1", Tz::America__Sao_Paulo), // Sao Paulo
    // Europe
    ("eu-west-1", Tz::Europe__Dublin),       // Ireland
    ("eu-west-2", Tz::Europe__London),       // London
    ("eu-west-3", Tz::Europe__Paris),        // Paris
    ("eu-central-1", Tz::Europe__Berlin),    // Frankfurt
    ("eu-central-2", Tz::Europe__Zurich),    // Zurich
    ("eu-south-1", Tz::Europe__Rome),        // Milan
    ("eu-south-2", Tz::Europe__Madrid),      // Spain
    ("eu-north-1", Tz::Europe__Stockholm),   // Stockholm
    // Middle East and Africa
    ("af-south-1", Tz::Africa__Johannesburg), // Cape Town
    ("il-central-1", Tz::Asia__Jerusalem),    // Tel Aviv
    ("me-south-1", Tz::Asia__Bahrain),        // Bahrain
    ("me-central-1", Tz::Asia__Dubai),        // UAE
    // Asia Pacific
    ("ap-south-1", Tz::Asia__Kolkata),         // Mumbai
    ("ap-south-2", Tz::Asia__Kolkata),         // Hyderabad
    ("ap-southeast-3", Tz::Asia__Jakarta),     // Jakarta
    ("ap-southeast-7", Tz::Asia__Bangkok),     // Thailand
    ("ap-east-1", Tz::Asia__Hong_Kong),        // Hong Kong
    ("ap-east-2", Tz::Asia__Taipei),           // Taipei
    ("ap-southeast-1", Tz::Asia__Singapore),   // Singapore
    ("ap-southeast-5", Tz::Asia__Kuala_Lumpur), // Malaysia
    ("cn-north-1", Tz::Asia__Shanghai),        // Beijing
    ("cn-northwest-1", Tz::Asia__Shanghai),    // Ningxia
    ("ap-northeast-1", Tz::Asia__Tokyo),       // Tokyo
    ("ap-northeast-2", Tz::Asia__Seoul),       // Seoul
    ("ap-northeast-3", Tz::Asia__Tokyo),       // Osaka
    ("ap-southeast-2", Tz::Australia__Sydney), // Sydney
    ("ap-southeast-4", Tz::Australia__Melbourne), // Melbourne
];

/// The zone whose clocks `region`'s own place keeps, and `None` for a Region this catalog
/// does not name.
fn time_zone_of(region: &str) -> Option<Tz> {
    REGION_TIME_ZONES
        .iter()
        .find(|(named, _)| *named == region)
        .map(|(_, zone)| *zone)
}

/// How far ahead of UTC `region`'s own clocks are AT `at`, in minutes — negative for a
/// Region behind UTC, and the offset in force at that instant for a Region whose place
/// changes it through the year.
///
/// A Region this catalog does not name is read at UTC itself: the local time the rule is
/// stated in is the only thing an unnamed Region withholds, and reading it at UTC still
/// gives a window on the documented hour rather than no window at all.
fn local_offset_minutes(region: &str, at: SystemTime) -> i64 {
    let Some(zone) = time_zone_of(region) else {
        return 0;
    };
    let instant = DateTime::<Utc>::from(at);
    let offset = zone
        .offset_from_utc_datetime(&instant.naive_utc())
        .fix()
        .local_minus_utc();
    i64::from(offset / SECONDS_PER_MINUTE)
}

/// The start time the service assigns a domain in `region` created at `at` that named none:
/// ten at night of that Region's own day, as a time of the UTC day.
pub fn default_window_start_time(region: &str, at: SystemTime) -> WindowStartTime {
    let into_utc_day = (DEFAULT_LOCAL_START_HOUR * MINUTES_PER_HOUR
        - local_offset_minutes(region, at))
    .rem_euclid(MINUTES_PER_DAY);
    WindowStartTime {
        hours: into_utc_day / MINUTES_PER_HOUR,
        minutes: into_utc_day % MINUTES_PER_HOUR,
    }
}

#[cfg(test)]
mod tests {
    use ::std::time::Duration;

    use super::*;

    /// Midday UTC on 15 January 2026 and on 15 July 2026 — one instant in each half of the
    /// year, so a Region whose place shifts its clocks is read on both sides of the shift
    /// and a Region whose place keeps one offset is read at that offset twice.
    const MIDWINTER: i64 = 1_768_478_400;
    const MIDSUMMER: i64 = 1_784_116_800;

    /// `seconds` after the epoch as an instant.
    fn at(seconds: i64) -> SystemTime {
        let seconds = u64::try_from(seconds).expect("the instants below are after the epoch");
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// Ten at night, Region-local, read as a UTC time of day — one row per kind of place the
    /// catalog holds, each read in both halves of the year: places behind UTC where the
    /// window lands on the next UTC day, a place at UTC for part of the year, places ahead
    /// of it, one whose offset has a half hour in it, one far enough ahead that the window
    /// lands earlier the same UTC day, and places that keep one offset all year beside
    /// places that do not.
    #[test]
    fn the_window_opens_at_ten_at_night_of_the_region_s_own_day() {
        // (case, Region, the window in the winter half, the window in the summer half)
        let rows = [
            ("Oregon", "us-west-2", (6, 0), (5, 0)),
            ("N. Virginia", "us-east-1", (3, 0), (2, 0)),
            ("Calgary", "ca-west-1", (5, 0), (4, 0)),
            // Brazil keeps one offset all year.
            ("Sao Paulo", "sa-east-1", (1, 0), (1, 0)),
            ("Ireland", "eu-west-1", (22, 0), (21, 0)),
            ("Frankfurt", "eu-central-1", (21, 0), (20, 0)),
            ("Tel Aviv", "il-central-1", (20, 0), (19, 0)),
            // The Gulf, India and east Asia keep one offset all year.
            ("UAE", "me-central-1", (18, 0), (18, 0)),
            ("Mumbai", "ap-south-1", (16, 30), (16, 30)),
            ("Singapore", "ap-southeast-1", (14, 0), (14, 0)),
            ("Tokyo", "ap-northeast-1", (13, 0), (13, 0)),
            // Southern-hemisphere clocks shift the other way round.
            ("Sydney", "ap-southeast-2", (11, 0), (12, 0)),
            // A Region the catalog does not name is read at UTC itself.
            ("a Region this build does not know", "zz-nowhere-9", (22, 0), (22, 0)),
        ];
        for (case, region, winter, summer) in rows {
            for (half, seconds, expected) in [
                ("the winter half of the year", MIDWINTER, winter),
                ("the summer half of the year", MIDSUMMER, summer),
            ] {
                let start = default_window_start_time(region, at(seconds));
                assert_eq!(
                    (start.hours, start.minutes),
                    expected,
                    "case {case:?} ({region}) in {half}: expected {:02}:{:02} UTC, got \
                     {:02}:{:02}",
                    expected.0,
                    expected.1,
                    start.hours,
                    start.minutes
                );
            }
        }
    }

    /// Whatever the Region and whenever it is read, the start time is a time of day:
    /// `WindowStartTime$Hours` is ranged 0..23 and `$Minutes` 0..59, so no catalogued Region
    /// can produce a window outside the shape's own bounds.
    #[test]
    fn every_region_s_window_is_a_time_of_day() {
        for (region, _) in REGION_TIME_ZONES {
            for seconds in [MIDWINTER, MIDSUMMER] {
                let start = default_window_start_time(region, at(seconds));
                assert!(
                    (0..=23).contains(&start.hours) && (0..=59).contains(&start.minutes),
                    "case {region} at {seconds}: expected a time of day, got {start:?}"
                );
            }
        }
    }

    /// Ten at night Region-local is the SAME instant whatever Region reports it: reading
    /// each Region's reported window back into that Region's own local time, at the instant
    /// the window was read at, gives that hour again.
    #[test]
    fn the_reported_window_reads_back_as_the_documented_local_hour() {
        for (region, _) in REGION_TIME_ZONES {
            for seconds in [MIDWINTER, MIDSUMMER] {
                let start = default_window_start_time(region, at(seconds));
                let local = (start.hours * MINUTES_PER_HOUR
                    + start.minutes
                    + local_offset_minutes(region, at(seconds)))
                .rem_euclid(MINUTES_PER_DAY);
                assert_eq!(
                    local,
                    DEFAULT_LOCAL_START_HOUR * MINUTES_PER_HOUR,
                    "case {region} at {seconds}: expected the reported window {start:?} to \
                     be {DEFAULT_LOCAL_START_HOUR}:00 local, got minute {local} of the local \
                     day"
                );
            }
        }
    }
}
