// SPDX-License-Identifier: CC0-1.0

//! The CURSOR every paginated listing of this service pages with, and the instants a
//! record reports.
//!
//! A cursor is a row's POSITION in the order a listing is sorted in, rendered so byte order
//! over cursors IS that order — which is what lets a page resume relative to a cursor even
//! when the row the previous page ended on has since been deleted. It lives in its own file
//! because every listing of this service pages with the same one, and because what it
//! renders has to stay inside `PaginationToken`'s own constraint (`^\S*$`).

use super::*;

/// Nanoseconds in one millisecond, the resolution [`date_time`] reports an instant at.
const NANOS_PER_MILLISECOND: u32 = 1_000_000;

/// A `SystemTime` this service RECORDED as the wire timestamp type the response shapes
/// carry, at the resolution a record of this service holds.
///
/// The instant is truncated towards the epoch to whole MILLISECONDS: Amazon Bedrock writes a
/// control-plane record's instants at millisecond resolution, so a `@timestampFormat(
/// "date-time")` member reporting one renders at most three fractional-second digits —
/// never the finer resolution of whatever clock the instant was read from, which a strict
/// RFC 3339 reader either refuses or silently shortens. Every member that reports a stored
/// instant — on a create, an update, a read and a listing alike — projects it through here,
/// so one resource's instants are the same text wherever they are read.
///
/// `at` is an instant this service read off the host clock while serving a call, so it lies
/// after the epoch and well inside the seconds a wire timestamp states: the epoch and the
/// saturating second below are unreachable floors, taken rather than panicking on a clock
/// set behind 1970.
pub fn date_time(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    ::aws_smithy_types::DateTime::from_secs_and_nanos(
        i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX),
        since_epoch.subsec_millis() * NANOS_PER_MILLISECOND,
    )
}

/// Whether the `lastUpdatedAt` concurrency token a request carried names the write the
/// addressed resource holds at `held`.
///
/// Stated once here because every resource of this service that is written under such a
/// token is held against it the same way, so two renderings of the comparison could drift
/// and one operation would then accept a token another refuses.
///
/// The comparison is at MILLISECOND resolution, and not finer: the token is a value the
/// caller echoes back from a read of the same resource, and a `date-time` instant travels
/// through clients that carry milliseconds, so holding the echoed value to the nanosecond
/// the store minted would refuse a caller naming the very write it just read. A millisecond
/// still distinguishes two writes, which is what the token is for.
#[must_use]
pub fn names_write_at(token: &::aws_smithy_types::DateTime, held: SystemTime) -> bool {
    epoch_millis(token) == epoch_millis(&date_time(held))
}

/// The instant a wire timestamp names, in whole milliseconds since the epoch.
pub(crate) fn epoch_millis(at: &::aws_smithy_types::DateTime) -> i128 {
    i128::from(at.secs()) * 1_000 + i128::from(at.subsec_nanos() / 1_000_000)
}

// =============================================================================
// The cursor every creation-time listing of this service pages with
// =============================================================================
//
// `ops/list_provisioned_model_throughputs.rs` and `ops/list_custom_models.rs` sort by the
// one instant their `sortBy` admits and page with a `nextToken`, and
// `ops/list_inference_profiles.rs` pages the same way over the instant its profiles were
// created, so they need the SAME cursor: stated once here, because two renderings of it
// could drift and a token issued by one shape would then not resume the listing it came
// from.

/// The number of decimal digits a listing cursor's instant half carries.
///
/// Fixed-width so BYTE order over cursors IS the listing's order: nanoseconds since the
/// epoch need 19 digits for any instant this emulator can mint, and 20 leaves the width
/// stable past them.
pub const CURSOR_INSTANT_DIGITS: usize = 20;

/// The cursor of the row a listing resumes at: the instant the resource was created, then
/// its ARN.
///
/// Rendered so byte order over cursors is the `(creationTime, arn)` order such a listing is
/// sorted by — the instant half is fixed-width and `:` sorts below every character the rest
/// of an ARN can carry after it — which is what lets a page resume at "the first row at or
/// after this cursor" even when the row the previous page ended on has since been deleted.
/// It carries no whitespace, as `PaginationToken` (`^\S*$`) requires.
#[must_use]
pub fn listing_cursor(created_at: SystemTime, arn: &str) -> String {
    let nanos = created_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{nanos:0width$}:{arn}", width = CURSOR_INSTANT_DIGITS)
}

/// Whether `token` is a cursor [`listing_cursor`] renders, so a token from somewhere else
/// is refused rather than silently read as an empty or wrong page.
#[must_use]
pub fn cursor_belongs(token: &str) -> bool {
    let Some((instant, arn)) = token.split_once(':') else {
        return false;
    };
    instant.len() == CURSOR_INSTANT_DIGITS
        && instant.bytes().all(|byte| byte.is_ascii_digit())
        && !arn.is_empty()
}

/// Whether the row at `cursor` belongs to the page a request carrying `token` asks for: the
/// row comes STRICTLY AFTER the row the page that handed `token` back ended on.
///
/// A token names the LAST row its page reported ([`page_continuation_token`]), so the next
/// page starts at the first row after it — which is what makes the pages partition the
/// listing with neither a gap nor a repeat, and still does when that row has since been
/// deleted, because the cursor names its POSITION in the order rather than the row itself.
#[must_use]
pub fn resumes_after(cursor: &str, token: &str) -> bool {
    cursor > token
}

/// The `nextToken` a page hands back: the cursor of the LAST row the page reported when the
/// page is FULL, and nothing when it carries fewer rows than the caller asked for.
///
/// A FULL page is one the listing cannot report as the last: the caller asked for
/// `page_size` rows and got `page_size` rows, so the position reached is handed back and
/// whether anything follows is what the NEXT page answers — a page shorter than `page_size`
/// is the last one there can be, so it ends the walk by carrying no token. RECORDED
/// behaviour of this control plane: the `simparity-wire-aws-v1` wire corpus has a policy
/// listing hand back a token on a page that exactly exhausts the revisions it reports, so a
/// token is NOT a promise that a further row exists; it is the position the walk resumes
/// at. A walk therefore ends on a short page, which may be empty.
///
/// `last_cursor` is the cursor of the last row the page reports and `reported` how many rows
/// it carries, so a page of nothing hands back nothing whatever its size.
#[must_use]
pub fn page_continuation_token(
    last_cursor: Option<&str>,
    reported: usize,
    page_size: usize,
) -> Option<String> {
    if reported < page_size {
        return None;
    }
    last_cursor.map(ToString::to_string)
}

/// Whether `token` has the FORM of a cursor a listing cut on an Automated Reasoning policy
/// TEST id pages with: a bare `AutomatedReasoningPolicyTestCaseId` (`^[0-9A-Z]{12}$`), which
/// carries no whitespace as `PaginationToken` (`^\S*$`) requires.
///
/// Stated once here because the tests of one policy and the runs of those tests against one
/// of its build workflows are both ordered by that id, so both listings page with the same
/// cursor and a token either hands back names a position in the same order. The form is all
/// such a cursor's grammar can decide, and all it needs to: a well-formed token names a
/// POSITION — the page resumes at the first row at or after it — so one carried over from
/// another listing of the same order resumes at that position rather than being refused,
/// exactly as a token whose own row has since been deleted does. What the check rules out is
/// a token no such listing could have issued, which would otherwise be read as an empty or
/// arbitrary page.
#[must_use]
pub fn test_case_cursor_belongs(token: &str) -> bool {
    token.len() == 12
        && token
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

/// The trailing half of the cursor of a PUBLISHED row of a listing: its position in the
/// order the published catalogue is reported in.
///
/// A published row is created by no call of this service, so there is no minted ARN to
/// order it by — it is reported in the order its own catalogue publishes it, which for the
/// cross-region inference profiles is the instant each one was published, then the name it
/// is published under ([`system_defined_inference_profiles`]). A name carries whitespace and
/// `PaginationToken` is `^\S*$`, so the POSITION in that order is what the cursor's trailing
/// half carries: fixed-width, so byte order over cursors is still the listing's order, and
/// whitespace-free, so the token a page hands back is one the next request may send. The
/// cursor's leading half is the profile's own publication instant, as it is for a row a call
/// created.
#[must_use]
pub fn published_row_cursor_key(position: usize) -> String {
    format!("published-{position:0width$}", width = CURSOR_INSTANT_DIGITS)
}

/// `at` as epoch seconds, the scale a `creationTime` filter carries on the wire
/// (`@timestampFormat("date-time")`), so a filter and a record are compared on one scale.
#[must_use]
pub fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// The sub-second offsets the recorded-instant rule is driven over, and the readers a test
/// of it needs.
///
/// Here rather than inside one test module because two of this crate's test modules drive the
/// SAME rule over the same span — the projection itself ([`date_time`]) and the summary
/// projection a listing reports its rows through
/// (`crate::ops::list_automated_reasoning_policies`) — so one table is what keeps the two
/// from drifting apart.
#[cfg(test)]
pub mod recorded_instant_fixture {
    use ::std::time::{Duration, SystemTime};

    /// The most fractional-second digits a member reporting a recorded instant may carry.
    pub const MILLISECOND_DIGITS: usize = 3;

    /// The whole seconds the offsets are crossed with: the epoch itself, an instant of this
    /// decade, and one well past this century — so no row depends on the host's clock.
    pub const SECONDS: &[(&str, u64)] = &[
        ("the epoch itself", 0),
        ("an instant of this decade", 1_730_743_341),
        ("an instant past this century", 4_102_444_800),
    ];

    /// One row of the offset table: a sub-second offset a clock can hand the service, and the
    /// whole milliseconds the served instant must then name.
    pub struct OffsetCase {
        /// What the row contributes: the sub-second offset it stands for.
        pub case: &'static str,
        /// The nanoseconds past the whole second the clock reading carries.
        pub nanos: u32,
        /// The whole milliseconds past that second the served instant must name.
        pub millis: u32,
    }

    impl OffsetCase {
        /// The instant a record of this row holds, at the whole second `seconds`.
        #[must_use]
        pub fn stored(&self, seconds: u64) -> SystemTime {
            SystemTime::UNIX_EPOCH + Duration::new(seconds, self.nanos)
        }

        /// The instant a member reporting that record's instant must serve, in whole
        /// milliseconds since the epoch.
        #[must_use]
        pub fn served_millis(&self, seconds: u64) -> i128 {
            i128::from(seconds) * 1_000 + i128::from(self.millis)
        }
    }

    /// The span a millisecond truncation can move: none at all, a single nanosecond, one
    /// nanosecond short of a millisecond, exactly a millisecond, a millisecond and a half,
    /// offsets of the width a wall clock hands over, a whole tenth of a second, and one
    /// nanosecond short of a whole second.
    pub const OFFSETS: &[OffsetCase] = &[
        OffsetCase {
            case: "a whole second",
            nanos: 0,
            millis: 0,
        },
        OffsetCase {
            case: "a single nanosecond",
            nanos: 1,
            millis: 0,
        },
        OffsetCase {
            case: "one nanosecond short of a millisecond",
            nanos: 999_999,
            millis: 0,
        },
        OffsetCase {
            case: "exactly one millisecond",
            nanos: 1_000_000,
            millis: 1,
        },
        OffsetCase {
            case: "a millisecond and a half",
            nanos: 1_500_000,
            millis: 1,
        },
        OffsetCase {
            case: "a sub-second offset a wall clock hands over",
            nanos: 802_244_238,
            millis: 802,
        },
        OffsetCase {
            case: "another sub-second offset a wall clock hands over",
            nanos: 330_251_714,
            millis: 330,
        },
        OffsetCase {
            case: "a whole tenth of a second",
            nanos: 900_000_000,
            millis: 900,
        },
        OffsetCase {
            case: "one nanosecond short of a whole second",
            nanos: 999_999_999,
            millis: 999,
        },
    ];

    /// The fractional-second digits of an RFC 3339 instant, empty when it carries none.
    #[must_use]
    pub fn fraction_of(instant: &str) -> &str {
        instant
            .strip_suffix('Z')
            .unwrap_or(instant)
            .split_once('.')
            .map_or("", |(_, fraction)| fraction)
    }

    /// Assert `text` is a UTC RFC 3339 instant whose fractional-second part is at most
    /// [`MILLISECOND_DIGITS`] digits wide, and hand back the instant it names in whole
    /// milliseconds since the epoch, read the way a client reading such a member reads it.
    pub fn assert_millisecond_instant(case: &str, text: &str) -> i128 {
        assert!(
            text.ends_with('Z'),
            "case {case}: a date-time member reports a UTC instant, got {text:?}"
        );
        let fraction = fraction_of(text);
        assert!(
            fraction.len() <= MILLISECOND_DIGITS
                && fraction.bytes().all(|byte| byte.is_ascii_digit()),
            "case {case}: expected at most {MILLISECOND_DIGITS} fractional-second digits, got \
             {fraction:?} in {text:?}"
        );
        let parsed = ::aws_smithy_types::DateTime::from_str(
            text,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .unwrap_or_else(|error| {
            panic!("case {case}: {text:?} does not parse as an RFC 3339 date-time: {error}")
        });
        super::epoch_millis(&parsed)
    }
}

#[cfg(test)]
mod recorded_instant_fraction {
    //! The FRACTION a `date-time` member reporting a RECORDED instant of this service is
    //! written with, pinned at the seam the whole crate shares: the projection out of state
    //! ([`super::date_time`]) followed by the rendering every such member's text is written
    //! by (`crate::ops::types::date_time_wire`).
    //!
    //! # The rule under test
    //!
    //! An Amazon Bedrock control-plane record holds its instants at MILLISECOND resolution,
    //! so every `@timestampFormat("date-time")` member reporting one is written as a UTC RFC
    //! 3339 instant whose fractional-second part names whole milliseconds and is therefore at
    //! most three digits wide — never the finer reading of whatever clock the instant came
    //! from, which a strict RFC 3339 reader either refuses or silently shortens, and which a
    //! client round-tripping the value through a millisecond clock can never reproduce.
    //!
    //! The rule holds for every member of every shape of this crate that reports a stored
    //! instant — a create, an update, a read of one resource and a listing's summaries alike
    //! — because this projection is the one place such an instant becomes a wire timestamp:
    //! it is this crate's only `DateTime` built from a clock reading, while a PUBLISHED
    //! catalogue row carries the instant its own published text states
    //! (`crate::state::foundation_models` parses that text rather than reading a clock).
    //!
    //! # What the table generalises over
    //!
    //! The sub-second offset a clock hands the service, spanning the span a millisecond
    //! truncation can move — none at all, a single nanosecond, one nanosecond short of a
    //! millisecond, exactly a millisecond, a millisecond and a half, offsets a wall clock
    //! hands over, a whole tenth of a second, and one nanosecond short of a whole second —
    //! crossed with the whole second the instant sits at, from the epoch itself to one past
    //! this century, so no row depends on the host's clock.
    //!
    //! `tests/all/served_instant_fraction.rs` and `tests/all/recorded_instant_precision.rs`
    //! drive the same rule end to end, over the operations that report such a member.

    use super::recorded_instant_fixture::{
        assert_millisecond_instant, fraction_of, MILLISECOND_DIGITS, OFFSETS, SECONDS,
    };
    use crate::ops::types::date_time_wire::{date_time_text, millis_text};

    #[test]
    fn a_recorded_instant_is_written_with_at_most_millisecond_digits() {
        for (second_case, seconds) in SECONDS {
            for row in OFFSETS {
                let case = format!("{second_case} / {}", row.case);
                let at = row.stored(*seconds);
                let projected = super::date_time(at);
                let expected_millis = row.served_millis(*seconds);

                assert_eq!(
                    projected.subsec_nanos() % super::NANOS_PER_MILLISECOND,
                    0,
                    "case {case}: the projection must hold whole milliseconds, got {} ns",
                    projected.subsec_nanos()
                );
                assert_eq!(
                    super::epoch_millis(&projected),
                    expected_millis,
                    "case {case}: expected the instant {expected_millis} ms after the epoch, got \
                     {} ms",
                    super::epoch_millis(&projected)
                );
                assert!(
                    projected.subsec_nanos() <= row.nanos,
                    "case {case}: the projection truncates towards the epoch, so it is never \
                     later than the {} ns it projects, got {} ns",
                    row.nanos,
                    projected.subsec_nanos()
                );

                // The member's own text: the fraction it carries, and the instant a client
                // reads back out of it.
                let text = date_time_text(&projected)
                    .unwrap_or_else(|error| panic!("case {case}: the member must render: {error}"));
                let reported = assert_millisecond_instant(&case, &text);
                assert_eq!(
                    reported, expected_millis,
                    "case {case}: expected {text:?} to name the instant {expected_millis} ms \
                     after the epoch, got {reported} ms"
                );

                // The fixed-width rendering a prompt router's two instants take: the same
                // instant, always exactly three fractional digits.
                let fixed = millis_text(&projected)
                    .unwrap_or_else(|error| panic!("case {case}: the member must render: {error}"));
                let fixed_fraction = fraction_of(&fixed);
                assert_eq!(
                    fixed_fraction.len(),
                    MILLISECOND_DIGITS,
                    "case {case}: a fixed-width rendering states exactly {MILLISECOND_DIGITS} \
                     fractional-second digits, got {fixed_fraction:?} in {fixed:?}"
                );
                let fixed_reported = assert_millisecond_instant(&case, &fixed);
                assert_eq!(
                    fixed_reported, expected_millis,
                    "case {case}: expected {fixed:?} to name the instant {expected_millis} ms \
                     after the epoch, got {fixed_reported} ms"
                );
            }
        }
    }
}
