// SPDX-License-Identifier: CC0-1.0

//! The resolution this service's `Date` members are reported at.
//!
//! The service's timestamps are carried on the `awsJson1_1` wire as epoch SECONDS, and AWS
//! renders them to the MILLISECOND — every recorded response of this service carries a
//! `Date` with at most three fractional digits — while the clock a handler reads is finer
//! than that. [`reported_date`] is the one place that difference is resolved, so a stored
//! instant keeps the resolution the call that stamped it had (which is what the write-side
//! rules are stated against) and every read reports it at the resolution the service
//! publishes.

use super::*;

/// `at` at the resolution this service reports a `Date` at: whole milliseconds, the
/// fraction of a second below one dropped rather than rounded, so a reported instant is
/// never later than the one the record holds.
///
/// Every projection of a stored timestamp onto a modelled `Date` member goes through here —
/// an instance's `CreatedDate`, a Region's `AddedDate`, an application's `CreatedDate`, a
/// permission set's, and the `CreatedDate` of every operation status this service records —
/// so no two reads of one service can report one instant at two resolutions.
pub fn reported_date(at: DateTime) -> DateTime {
    // `to_millis` fails only for an instant outside the millisecond range of an `i64`,
    // which is ~292 million years from the epoch: a clock that far out is reported as it
    // was stored rather than silently moved.
    at.to_millis().map_or(at, DateTime::from_millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sub-millisecond fraction is dropped, a whole millisecond is kept, and an instant
    /// that is already whole seconds is untouched — over instants spanning the sub-second
    /// fraction (none, a millisecond, a microsecond, a nanosecond, and just under the next
    /// millisecond).
    #[test]
    fn a_reported_date_carries_whole_milliseconds() {
        // (case, seconds, sub-second nanos, the sub-second nanos the report carries)
        let rows: [(&str, i64, u32, u32); 6] = [
            ("a whole second", 1_700_000_000, 0, 0),
            ("a whole millisecond", 1_700_000_000, 651_000_000, 651_000_000),
            ("a microsecond past a millisecond", 1_700_000_000, 651_001_000, 651_000_000),
            ("a nanosecond past a millisecond", 1_700_000_000, 651_000_001, 651_000_000),
            ("just under the next millisecond", 1_700_000_000, 651_999_999, 651_000_000),
            ("under the first millisecond", 1_700_000_000, 999_999, 0),
        ];
        for (case, secs, nanos, expected) in rows {
            let reported = reported_date(DateTime::from_secs_and_nanos(secs, nanos));
            assert_eq!(
                (reported.secs(), reported.subsec_nanos()),
                (secs, expected),
                "case {case:?}: expected {secs}s + {expected}ns, got {reported:?}"
            );
        }
    }
}
