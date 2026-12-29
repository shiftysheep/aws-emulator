// SPDX-License-Identifier: CC0-1.0

//! When an accepted delete of a detector-scoped set ENDS.
//!
//! A delete that a set family ACCEPTS takes the set off the detector at once, and the
//! id it named stays READABLE: every family keeps a record reporting the delete members
//! of its own status enum, so the deletion is reported rather than being an absence.
//!
//! Either way the deletion FINISHES. A record kept to be reported is kept for a
//! BOUNDED span: once the clock has owed its removal the id resolves to nothing, so a
//! caller polling the read to confirm its delete reaches the family's absence refusal
//! instead of reading the same terminal status for as long as it cares to ask. The
//! span is what makes that end a clock-owed step rather than a count: a record the
//! clock has not taken away yet is still reported, and no sequence of calls is needed
//! to retire one.

/// How long the record of a deleted set stays in the store after it has reached its
/// terminal deleted status, before the CLOCK owes its removal.
///
/// AWS documents no duration for retiring the record of a deleted set, so this span
/// is CHOSEN, like the spans the set families' own transitions take
/// ([`super::ENTITY_SET_TRANSITION_MILLIS`], [`super::IP_SET_TRANSITION_MILLIS`]). Two
/// requirements fix its size, and it is the SAME span for every family so none of them
/// can drift on either:
///
/// * it outlasts the interval a confirm-delete poll asks on, so the terminal status a
///   family reports for a deletion is OBSERVABLE: a caller that deletes a set and then
///   polls the read every few seconds sees that status rather than finding the id gone
///   before it ever looked, which would make the delete members of each `Status` enum
///   (`smithy_query(shape="ThreatEntitySetStatus")`) unreachable through the API;
/// * it is short, so the poll that follows still ends in the family's absence refusal
///   within seconds rather than running until the caller's own timeout.
pub const DELETED_SET_RETENTION_MILLIS: i64 = 15_000;

/// Does the CLOCK already owe the REMOVAL of the record of a set that reached its
/// terminal deleted status at `terminal_since_millis`?
///
/// Asked by every set family's settle, so none of them can drift on when an accepted
/// deletion is over: the removal was owed at that instant plus
/// [`DELETED_SET_RETENTION_MILLIS`] whether or not anybody called, which is why a
/// reporting operation may materialise it — the record it takes away is one no later
/// reader would have been shown either.
pub fn deleted_set_reaped(terminal_since_millis: i64, now: i64) -> bool {
    now.saturating_sub(terminal_since_millis) >= DELETED_SET_RETENTION_MILLIS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant every case below measures from. Any instant does: the rule is
    /// about the SPAN between a record's terminal deleted status and its removal, not
    /// about a date.
    const TERMINAL_AT: i64 = 1_700_000_000_000;

    /// The removal is owed exactly once the span has passed: not before it, at the
    /// instant it comes due, and from then on — both ends of the span and one
    /// millisecond past each.
    #[test]
    fn the_removal_of_a_deleted_record_is_owed_once_the_span_has_passed() {
        let cases: [(&str, i64, bool); 6] = [
            ("the instant the record settled", 0, false),
            ("one millisecond later", 1, false),
            (
                "one millisecond before the span is up",
                DELETED_SET_RETENTION_MILLIS - 1,
                false,
            ),
            (
                "the instant the span is up",
                DELETED_SET_RETENTION_MILLIS,
                true,
            ),
            (
                "one millisecond past the span",
                DELETED_SET_RETENTION_MILLIS + 1,
                true,
            ),
            (
                "long past the span",
                DELETED_SET_RETENTION_MILLIS * 1_000,
                true,
            ),
        ];
        for (case, elapsed, want) in cases {
            let got = deleted_set_reaped(TERMINAL_AT, TERMINAL_AT + elapsed);
            assert_eq!(
                got, want,
                "case {case:?}: expected reaped={want} {elapsed} ms after the record \
                 settled, got {got}"
            );
        }
    }

    /// A clock that reads BEFORE the instant the record settled owes nothing: the
    /// span is a forward one, so a reader whose clock has not reached it yet still
    /// finds the record.
    #[test]
    fn a_clock_before_the_terminal_instant_owes_no_removal() {
        for behind in [1, DELETED_SET_RETENTION_MILLIS, i64::MAX / 2] {
            let got = deleted_set_reaped(TERMINAL_AT, TERMINAL_AT.saturating_sub(behind));
            assert!(
                !got,
                "case {behind} ms before the record settled: expected reaped=false, got {got}"
            );
        }
    }
}
