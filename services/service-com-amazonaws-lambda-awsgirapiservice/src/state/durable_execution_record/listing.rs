// SPDX-License-Identifier: CC0-1.0

//! What ONE listing of a function's durable executions SELECTS, and how a page of it is
//! continued.
//!
//! `ListDurableExecutionsByFunction` "supports pagination for large result sets" and takes
//! both the filters that narrow the set (`DurableExecutionName`, `Statuses`, `StartedAfter`,
//! `StartedBefore`, `Qualifier`) and the `ReverseOrder` that picks the direction the remainder
//! is reported in (`smithy_query(query="operation",operation="ListDurableExecutionsByFunction")`).
//! Two rules of the request follow from that, and both are refused with the operation's
//! modelled `InvalidParameterValueException` (400) rather than answered with a page.
//!
//! # A window has to be a window
//!
//! `StartedAfter` filters "executions that started after this timestamp" and `StartedBefore`
//! "executions that started before this timestamp", so a request naming both describes the
//! span between them. A `StartedBefore` that is not after `StartedAfter` describes no span at
//! all — no instant can satisfy both halves — so it is a request the listing cannot express
//! and is refused as the parameter violation it is, naming the two members
//! ([`durable_execution_window_refusal`]), rather than answered with the empty page that pair
//! would otherwise select.
//!
//! # A `Marker` belongs to the listing that issued it
//!
//! `Marker` is a "pagination token from a previous request to continue retrieving results", so
//! what it names is a place in ONE order of ONE selection: the same position means a different
//! remainder under the other `ReverseOrder`, and a different remainder again under another
//! filter. A token therefore travels with the selection it was issued under — inside the token,
//! behind the authenticator every paginated listing of this service mints one with
//! ([`crate::state::page_marker`]) — and a request that replays it under any other selection is
//! refused with the sentence this API date words for a marker that names no place to continue
//! from ([`crate::state::INVALID_DURABLE_MARKER_MESSAGE`]), rather than served the tail of an order it
//! was never issued for ([`DurableExecutionListing::cursor`]).

use ::aws_smithy_types::DateTime;

use crate::state::{marker_cursor, minted_marker, PageTokenKey};

/// AWS's sentence for a start-time window whose end is not after its start: fixed text naming
/// the two members that describe the span, and nothing of the instants the request carried.
///
/// The members are the ONLY variable thing such a request could be told about, and they are
/// the same two every time, so the sentence has no variable part: what is wrong is the pair
/// rather than either value, and a caller reads which member to move from the names in it.
///
/// RECORDED behaviour: corpus `simparity-behavioral-aws-v1`, unit
/// `lambda.durable-list-window-not-after-its-start-rejected`, which names the error class, the
/// status and this whole sentence.
pub const DURABLE_EXECUTION_WINDOW_MESSAGE: &str =
    "StartedBefore must be greater than StartedAfter";

/// The refusal a listing owes for the start-time window it names, and `None` for every window
/// an execution could fall inside — including a request that names one end of it or neither.
///
/// A READ of both instants: it decides, and changes neither.
#[must_use]
pub fn durable_execution_window_refusal(
    started_after: Option<DateTime>,
    started_before: Option<DateTime>,
) -> Option<String> {
    let (after, before) = started_after.zip(started_before)?;
    (before.as_secs_f64() <= after.as_secs_f64())
        .then(|| DURABLE_EXECUTION_WINDOW_MESSAGE.to_string())
}

/// WHICH executions one request of this listing selects, and in which direction: everything a
/// `Marker` of it has to have been issued under to continue it.
///
/// Held by reference off the request the page is answered for, so nothing is cloned to decide
/// a marker, and rendered to ONE value ([`DurableExecutionListing::selection`]) that travels
/// inside the token.
#[derive(Debug, Clone, Copy)]
pub struct DurableExecutionListing<'a> {
    /// Whether the executions are reported oldest first, as `ReverseOrder` asked.
    pub reverse_order: bool,
    /// The `DurableExecutionName` the request filters by, when it names one.
    pub name: Option<&'a str>,
    /// The `Statuses` the request filters by, when it names any.
    pub statuses: Option<&'a [String]>,
    /// The version label the request filters by, when its `FunctionName` or `Qualifier` names
    /// one.
    pub version: Option<&'a str>,
    /// The `StartedAfter` instant the request filters by, in seconds, when it names one.
    pub started_after: Option<f64>,
    /// The `StartedBefore` instant the request filters by, in seconds, when it names one.
    pub started_before: Option<f64>,
}

impl DurableExecutionListing<'_> {
    /// This selection as ONE value, so a token carries the whole of it.
    ///
    /// The fields are joined with ASCII separators no value of them can hold: a status is a
    /// value of the model's own `ExecutionStatus` enum, a name matches
    /// `^[a-zA-Z0-9-_]+$`, a version label is `$LATEST` or a number, and an instant is
    /// rendered from a number — so two different selections never render alike and the same
    /// selection always renders the same way.
    #[must_use]
    fn selection(&self) -> String {
        let statuses = self.statuses.map(|statuses| statuses.join(STATUS_SEPARATOR));
        [
            if self.reverse_order { "r" } else { "f" }.to_string(),
            self.name.unwrap_or_default().to_string(),
            statuses.unwrap_or_default(),
            self.version.unwrap_or_default().to_string(),
            instant(self.started_after),
            instant(self.started_before),
        ]
        .join(FIELD_SEPARATOR)
    }

    /// The `NextMarker` a page of this listing that ended at `arn` hands back: the position it
    /// ended on AND the selection it ended on, inside a token this store minted.
    #[must_use]
    pub fn marker(&self, key: &PageTokenKey, arn: &str) -> String {
        minted_marker(
            key,
            &[self.selection(), arn.to_string()].join(POSITION_SEPARATOR),
        )
    }

    /// The position `marker` names in THIS listing, or `None` for every value that names none:
    /// one this store never minted, and one minted for another selection — another
    /// `ReverseOrder`, another filter, another version — whose position names a different
    /// remainder here.
    #[must_use]
    pub fn cursor(&self, key: &PageTokenKey, marker: &str) -> Option<String> {
        let carried = marker_cursor(key, marker)?;
        let (selection, arn) = carried.split_once(POSITION_SEPARATOR)?;
        (selection == self.selection()).then(|| arn.to_string())
    }
}

/// `instant` as a page token spells it: the seconds it names, and nothing at all for an
/// instant the request did not name.
fn instant(seconds: Option<f64>) -> String {
    seconds.map(|seconds| seconds.to_string()).unwrap_or_default()
}

/// What one field of a rendered selection is separated from the next by: the ASCII UNIT
/// SEPARATOR, which no value of this request's members can hold.
const FIELD_SEPARATOR: &str = "\u{1f}";

/// What one status of a rendered selection is separated from the next by: the ASCII RECORD
/// SEPARATOR, for the same reason.
const STATUS_SEPARATOR: &str = "\u{1e}";

/// What the rendered selection is separated from the POSITION by: the ASCII GROUP SEPARATOR,
/// for the same reason.
const POSITION_SEPARATOR: &str = "\u{1d}";

#[cfg(test)]
mod tests {
    use super::*;

    /// One instant, as a request's `ExecutionTimestamp` carries one.
    fn at(seconds: f64) -> DateTime {
        DateTime::from_secs_f64(seconds)
    }

    /// RULE: a start-time window whose `StartedBefore` is not after its `StartedAfter`
    /// describes no span and is refused; every other pair of ends is served.
    ///
    /// The rows differ along what the rule generalises over: which ends the request names, how
    /// far apart they are, which way round they are, and the boundary where they meet — at the
    /// epoch, at a whole second and at a fractional one.
    #[test]
    fn a_start_time_window_has_to_end_after_it_starts() {
        // (case, StartedAfter, StartedBefore, whether it is refused)
        let rows: &[(&str, Option<f64>, Option<f64>, bool)] = &[
            ("a window of an hour", Some(1_000.0), Some(4_600.0), false),
            ("a window of one second", Some(1_000.0), Some(1_001.0), false),
            (
                "a window of a fraction of a second",
                Some(1_000.0),
                Some(1_000.5),
                false,
            ),
            ("the two ends at one instant", Some(1_000.0), Some(1_000.0), true),
            (
                "the two ends at one fractional instant",
                Some(1_000.5),
                Some(1_000.5),
                true,
            ),
            ("the ends transposed", Some(4_600.0), Some(1_000.0), true),
            (
                "the ends transposed by a fraction of a second",
                Some(1_000.5),
                Some(1_000.25),
                true,
            ),
            ("both ends at the epoch", Some(0.0), Some(0.0), true),
            ("a window opening at the epoch", Some(0.0), Some(1.0), false),
            ("one end only, the start", Some(1_000.0), None, false),
            ("one end only, the end", None, Some(1_000.0), false),
            ("no window at all", None, None, false),
        ];
        for (case, after, before, refused) in rows {
            let stated = durable_execution_window_refusal(after.map(at), before.map(at));
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused {refused}, got {stated:?}"
            );
            if *refused {
                assert_eq!(
                    stated.as_deref(),
                    Some(DURABLE_EXECUTION_WINDOW_MESSAGE),
                    "case {case:?}: expected the sentence naming both members, got {stated:?}"
                );
            }
        }
    }

    /// Every listing below, as the selections a marker may be issued under.
    fn selections() -> Vec<(&'static str, DurableExecutionListing<'static>)> {
        let plain = DurableExecutionListing {
            reverse_order: false,
            name: None,
            statuses: None,
            version: None,
            started_after: None,
            started_before: None,
        };
        vec![
            ("the default order, no filter", plain),
            (
                "the reverse order, no filter",
                DurableExecutionListing {
                    reverse_order: true,
                    ..plain
                },
            ),
            (
                "a name filter",
                DurableExecutionListing {
                    name: Some("alpha"),
                    ..plain
                },
            ),
            (
                "another name filter",
                DurableExecutionListing {
                    name: Some("bravo"),
                    ..plain
                },
            ),
            (
                "a version filter",
                DurableExecutionListing {
                    version: Some("1"),
                    ..plain
                },
            ),
            (
                "the unpublished version filter",
                DurableExecutionListing {
                    version: Some("$LATEST"),
                    ..plain
                },
            ),
            (
                "a window's start",
                DurableExecutionListing {
                    started_after: Some(1_000.0),
                    ..plain
                },
            ),
            (
                "a later window start",
                DurableExecutionListing {
                    started_after: Some(2_000.0),
                    ..plain
                },
            ),
            (
                "a window's end",
                DurableExecutionListing {
                    started_before: Some(2_000.0),
                    ..plain
                },
            ),
            (
                "a whole window, reversed",
                DurableExecutionListing {
                    reverse_order: true,
                    started_after: Some(1_000.0),
                    started_before: Some(2_000.0),
                    ..plain
                },
            ),
        ]
    }

    /// RULE: a `Marker` names a position in the ONE selection it was issued under, so it
    /// round-trips under that selection and names no position under any other — another order,
    /// another filter, another window — nor under another store's key.
    ///
    /// The rows span what the rule generalises over: each kind of filter the listing takes,
    /// each direction of its order, two values of the same filter, and the positions a page can
    /// end on.
    #[test]
    fn a_marker_names_a_position_only_in_the_selection_that_issued_it() {
        let key = PageTokenKey::new();
        let other = PageTokenKey::new();
        let positions = [
            "arn:aws:lambda:us-west-2:000000000000:function:orders:1/durable-execution/alpha/0",
            "arn:aws:lambda:us-west-2:000000000000:function:orders:$LATEST/durable-execution/b/1",
        ];
        for (case, listing) in selections() {
            for position in positions {
                let marker = listing.marker(&key, position);
                assert_eq!(
                    listing.cursor(&key, &marker).as_deref(),
                    Some(position),
                    "case {case:?}: a marker must name the position it was minted for, got {:?}",
                    listing.cursor(&key, &marker)
                );
                assert!(
                    marker != position && marker.bytes().all(|byte| byte.is_ascii_hexdigit()),
                    "case {case:?}: a marker is a token of this store's own, never the \
                     position it continues after, got {marker:?}"
                );
                assert_eq!(
                    listing.cursor(&other, &marker),
                    None,
                    "case {case:?}: another store's key names no position in this listing"
                );
                for (elsewhere, under) in selections() {
                    if elsewhere == case {
                        continue;
                    }
                    assert_eq!(
                        under.cursor(&key, &marker),
                        None,
                        "case {case:?} replayed under {elsewhere:?}: a marker issued for one \
                         selection names no position under another, got {:?}",
                        under.cursor(&key, &marker)
                    );
                }
            }
        }
    }

    /// A `Marker` of one status filter names no position under another, and the status set is
    /// read as the request stated it: the same statuses in the same order are the same
    /// selection.
    #[test]
    fn a_marker_binds_to_the_status_filter_it_was_issued_under() {
        let key = PageTokenKey::new();
        let running = vec!["RUNNING".to_string()];
        let succeeded = vec!["SUCCEEDED".to_string()];
        let plain = DurableExecutionListing {
            reverse_order: false,
            name: None,
            statuses: None,
            version: None,
            started_after: None,
            started_before: None,
        };
        let listing = DurableExecutionListing {
            statuses: Some(&running),
            ..plain
        };
        let position = "arn:aws:lambda:us-west-2:000000000000:function:orders:1/durable-execution/alpha/0";
        let marker = listing.marker(&key, position);
        assert_eq!(
            listing.cursor(&key, &marker).as_deref(),
            Some(position),
            "a marker must name the position it was minted for"
        );
        let same = DurableExecutionListing {
            statuses: Some(&running),
            ..plain
        };
        assert_eq!(
            same.cursor(&key, &marker).as_deref(),
            Some(position),
            "the same status filter is the same selection"
        );
        for (case, under) in [
            (
                "another status",
                DurableExecutionListing {
                    statuses: Some(&succeeded),
                    ..plain
                },
            ),
            ("no status filter at all", plain),
        ] {
            assert_eq!(
                under.cursor(&key, &marker),
                None,
                "case {case:?}: a marker issued under one status filter names no position \
                 under another"
            );
        }
    }
}
