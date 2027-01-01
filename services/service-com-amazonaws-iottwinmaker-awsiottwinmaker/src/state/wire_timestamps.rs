// SPDX-License-Identifier: CC0-1.0

//! The PRECISION every instant this service reports is kept to, and the one
//! conversion a stored instant becomes a wire timestamp through.
//!
//! WHAT THE SERVICE REPORTS. Every timestamp member of this API targets the
//! service's own `Timestamp` shape, documented as "supports epoch seconds value"
//! and carrying no `@timestampFormat`, so `restJson1` renders it in the
//! protocol's default form: an epoch-seconds JSON NUMBER. That rendering writes
//! out every fractional digit the value holds (trailing zeros trimmed), so the
//! precision of what reaches the wire is the precision of the value handed to
//! the encoder — and the finest fraction the service states an instant at is the
//! MILLISECOND, three fractional digits of a second.
//!
//! WHY THE CONVERSION TRUNCATES. A record keeps the instant it was written at as
//! a [`SystemTime`] read off this host's clock, which resolves to NANOSECONDS.
//! Handed to the encoder as-is, such an instant leaves with six or seven
//! fractional digits — a resolution this API never emits, which a client that
//! round-trips the number, hashes the serialized body, or parses the value into
//! a millisecond-precision date type cannot hold without changing it. So the
//! sub-millisecond remainder is dropped HERE, at the one place a stored instant
//! becomes a reported one, rather than per operation: every `creationDateTime`,
//! `updateDateTime`, `effectiveDateTime` and row-data instant of every response
//! is encoded from a value this module handed back, so one rule covers all of
//! them.
//!
//! Truncation and not rounding: the instant a timestamp names never moves
//! FORWARD, so a reported `creationDateTime` still precedes everything that
//! happened after the write it belongs to.
//!
//! The stored [`SystemTime`] keeps its full resolution: it is what the
//! clock-owed transitions of this service are compared against
//! (`ComponentType::settles_at` and the spans beside it), and blunting the store
//! would blunt those comparisons for no gain.

use std::time::SystemTime;

/// A stored instant as the modelled `Timestamp` the wire carries: the same
/// instant, with its sub-millisecond remainder dropped (see the module note).
///
/// Counted in whole milliseconds rather than through a seconds-since-the-epoch
/// FLOAT: an `f64` holds about sixteen significant digits, so a present-day
/// instant resolves to a few hundred nanoseconds in that form and a value a
/// fraction below a millisecond boundary would come back one millisecond
/// EARLIER than it was written.
pub fn timestamp(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    // `as_millis` truncates, which is the quantisation the module note calls for.
    ::aws_smithy_types::DateTime::from_millis(
        i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX),
    )
}

/// A stored instant as the epoch-seconds NUMBER a document value carries — the
/// same instant [`timestamp`] reports, for the reader that hands the wire a bare
/// number rather than a modelled `Timestamp` (`ExecuteQuery`'s row data).
pub fn epoch_seconds(at: SystemTime) -> f64 {
    timestamp(at).as_secs_f64()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ::aws_smithy_types::date_time::Format;

    use super::*;

    /// A second whose instants are well inside the range the epoch-seconds form
    /// renders, and close enough to now that an `f64` rendering of it carries
    /// the precision a present-day instant is reported with.
    const BASE_SECS: u64 = 1_798_579_653;

    /// Nanoseconds in one millisecond, the quantum a reported instant is kept
    /// to.
    const NANOS_PER_MILLI: u32 = 1_000_000;

    /// The fractional-second digits a rendering carries: the digits that follow
    /// the decimal point of the epoch-seconds number.
    fn fractional_digits(rendered: &str) -> usize {
        rendered
            .split_once('.')
            .map(|(_, tail)| tail.chars().take_while(char::is_ascii_digit).count())
            .unwrap_or_default()
    }

    /// The sub-second remainders a host's clock can hand over: none at all, a
    /// remainder below one millisecond (which truncates to nothing), the largest
    /// such remainder, exactly one millisecond, a remainder with digits in every
    /// decimal place, one just under a millisecond boundary, and the largest a
    /// nanosecond clock can produce.
    const REMAINDERS: [(&str, u32); 7] = [
        ("a whole second", 0),
        ("one nanosecond", 1),
        ("just under one millisecond", 999_999),
        ("exactly one millisecond", 1_000_000),
        ("digits in every decimal place", 123_456_789),
        ("just under a millisecond boundary", 499_999_999),
        ("the largest remainder a nanosecond clock gives", 999_999_999),
    ];

    /// RULE: every instant this service reports is rendered at no more than
    /// millisecond resolution, whatever the host clock handed over.
    #[test]
    fn a_reported_instant_carries_at_most_three_fractional_digits() {
        for (case, nanos) in REMAINDERS {
            let at = SystemTime::UNIX_EPOCH + Duration::new(BASE_SECS, nanos);
            let reported = timestamp(at);

            assert_eq!(
                reported.secs(),
                i64::try_from(BASE_SECS).expect("a representable second"),
                "case {case:?}: expected the whole second to survive, got {}",
                reported.secs()
            );
            assert_eq!(
                reported.subsec_nanos(),
                nanos / NANOS_PER_MILLI * NANOS_PER_MILLI,
                "case {case:?}: expected the remainder truncated and never rounded up, got {}",
                reported.subsec_nanos()
            );

            let rendered = reported
                .fmt(Format::EpochSeconds)
                .unwrap_or_else(|error| panic!("case {case:?}: the epoch-seconds form ({error})"));
            assert!(
                fractional_digits(&rendered) <= 3,
                "case {case:?}: expected at most three fractional digits, got {rendered:?}"
            );
        }
    }

    /// RULE: the bare epoch-seconds number a document value carries names the
    /// same instant, at the same resolution.
    #[test]
    fn a_document_instant_carries_the_same_millisecond_instant() {
        for (case, nanos) in REMAINDERS {
            let at = SystemTime::UNIX_EPOCH + Duration::new(BASE_SECS, nanos);
            let written = epoch_seconds(at).to_string();
            let millis = nanos / NANOS_PER_MILLI;
            // A whole second carries no fraction at all, and a fraction is
            // written without its trailing zeros — the shortest decimal the
            // number round-trips through.
            let expected = if millis == 0 {
                BASE_SECS.to_string()
            } else {
                format!("{BASE_SECS}.{millis:03}")
                    .trim_end_matches('0')
                    .to_string()
            };

            assert!(
                fractional_digits(&written) <= 3,
                "case {case:?}: expected at most three fractional digits, got {written:?}"
            );
            assert_eq!(
                written, expected,
                "case {case:?}: expected the instant's whole milliseconds, got {written:?}"
            );
        }
    }
}
