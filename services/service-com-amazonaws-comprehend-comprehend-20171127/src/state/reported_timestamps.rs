// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is reported at.
//!
//! Each instant this store keeps is read off the host clock, which ticks at whatever
//! resolution the platform offers — microseconds or nanoseconds. The timestamps this API
//! serves carry MILLISECONDS, so a record's instant and the member it is reported as are
//! not the same resolution, and the conversion between the two lives here rather than at
//! each of the places a stored instant is turned into a modelled timestamp.
//!
//! One spelling for all of them, so no response of this service reports an instant at one
//! resolution while another reports the same kind of instant at a finer one, and the
//! instants a `List*` filter is compared against are the instants the responses report.

use std::time::SystemTime;

use ::aws_smithy_types::DateTime;

/// `at` as the modelled timestamp a response reports it as: an instant carrying at most
/// milliseconds.
///
/// The INSTANT is unchanged — only the resolution it is reported at is decided here — so a
/// record written once reads back with the same value on every read, and two records
/// written at the same instant report the same timestamp. An instant before the epoch,
/// which only a clock set before 1970 could produce, is reported as the epoch rather than
/// panicking.
#[must_use]
pub fn reported_instant(at: SystemTime) -> DateTime {
    let millis = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|since_epoch| i64::try_from(since_epoch.as_millis()).ok())
        .unwrap_or_default();
    DateTime::from_millis(millis)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// RULE: an instant this service reports carries at most millisecond resolution, and
    /// the milliseconds it carries are the instant's own, truncated rather than rounded.
    #[test]
    fn a_reported_instant_carries_whole_milliseconds() {
        // The rows differ along what the rule generalises over: how far past the epoch the
        // instant sits, and how fine the tick it carries below a second is.
        let rows = [
            ("the epoch", Duration::from_secs(0), 0, 0),
            (
                "a whole second",
                Duration::from_secs(1_700_000_000),
                1_700_000_000,
                0,
            ),
            (
                "a whole millisecond",
                Duration::from_millis(1_700_000_000_123),
                1_700_000_000,
                123_000_000,
            ),
            (
                "a microsecond past a millisecond",
                Duration::from_micros(1_700_000_000_123_456),
                1_700_000_000,
                123_000_000,
            ),
            (
                "a nanosecond past a millisecond",
                Duration::from_nanos(1_700_000_000_123_456_789),
                1_700_000_000,
                123_000_000,
            ),
            (
                "the last millisecond of a second",
                Duration::from_nanos(1_700_000_000_999_999_999),
                1_700_000_000,
                999_000_000,
            ),
        ];
        for (case, since_epoch, expected_secs, expected_nanos) in rows {
            let reported = reported_instant(SystemTime::UNIX_EPOCH + since_epoch);
            assert_eq!(
                reported.secs(),
                expected_secs,
                "case {case:?}: expected {expected_secs} epoch seconds, got {reported:?}"
            );
            assert_eq!(
                reported.subsec_nanos(),
                expected_nanos,
                "case {case:?}: expected {expected_nanos} subsecond nanoseconds, got \
                 {reported:?}"
            );
            assert_eq!(
                reported.subsec_nanos() % 1_000_000,
                0,
                "case {case:?}: expected no sub-millisecond part, got {reported:?}"
            );
        }
    }

    /// RULE: reporting an instant is stable — the same stored instant reports the same
    /// timestamp on every read, and a later instant never reports an earlier timestamp.
    #[test]
    fn reporting_an_instant_is_stable_and_ordered() {
        // The rows differ along the sub-millisecond tick the stored instant carries, which
        // is the part the resolution drops.
        let rows = [
            ("on a millisecond", Duration::from_millis(1_700_000_000_500)),
            (
                "a microsecond past one",
                Duration::from_micros(1_700_000_000_500_001),
            ),
            (
                "a nanosecond past one",
                Duration::from_nanos(1_700_000_000_500_000_001),
            ),
        ];
        for (case, since_epoch) in rows {
            let at = SystemTime::UNIX_EPOCH + since_epoch;
            let first = reported_instant(at);
            let again = reported_instant(at);
            assert_eq!(
                first, again,
                "case {case:?}: expected the same instant to report alike, got {first:?} then \
                 {again:?}"
            );
            for step in [Duration::from_millis(1), Duration::from_secs(1)] {
                let later = reported_instant(at + step);
                assert!(
                    later.to_millis().unwrap_or_default() > first.to_millis().unwrap_or_default(),
                    "case {case:?}: expected an instant {step:?} later to report after \
                     {first:?}, got {later:?}"
                );
            }
        }
    }
}
