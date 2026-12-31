// SPDX-License-Identifier: CC0-1.0

//! How a trace query PAGES the window it is asked about.
//!
//! `GetTraceSummaries` reports "the start time of this page of results" and a
//! token for when "the requested time frame contained more than one page of
//! results … the first page contains the most recent results, closest to the end
//! of the time frame"
//! (`smithy_query(query="shape",shape="GetTraceSummariesResult")`), so the pages
//! of one query are the [`TRACE_PAGE_SECONDS`]-long BUCKETS OF THE CLOCK the
//! requested window reaches over: the first page serves the bucket the window's
//! own `EndTime` falls in, each further page the bucket before it, and the bucket
//! that reaches `StartTime` is the last page the query has. The FIRST page
//! therefore always serves up to the `EndTime` the request named, so a trace
//! recorded moments before that bound is in the answer however WIDE the window is
//! — a client that writes a segment and then asks what the last day holds reads
//! it, exactly as the client asking what the last few minutes hold does. A trace
//! of an older bucket is never served on the same page as one of a newer bucket,
//! whatever either page holds, so a caller that walks the query reads the newest
//! results first and can stop once a page's own stretch of time falls before the
//! point it cares about — and two traces recorded in different clock buckets are
//! never read off one page, whatever the hour happens to read when the query is
//! made.
//!
//! A window no longer than ONE stretch is the same rule with nothing left to cut:
//! it is shorter than the buckets the grid is drawn in, so it is answered in ONE
//! page carrying every trace it holds, whatever clock boundary it happens to
//! straddle and whatever the clock happens to read. The minutes-wide window a
//! client reads just after writing is complete in its first answer instead of
//! being deferred to a page the caller had no reason to ask for, and the identical
//! short window answers the identical way whenever it is asked.
//!
//! Every page's own stretch lies inside the requested window by construction (it is
//! clipped to `StartTime` and to `EndTime`), so no page ever selects a trace the
//! window excludes.
//!
//! WHICH stretch a page serves is one thing; the instant the answer is LABELLED
//! with is another. "The start time of this page of results"
//! (`smithy_query(query="shape",shape="GetTraceSummariesResult")`) is where the
//! stretch of time THAT PAGE reads its results out of begins
//! ([`WindowPage::approximate_time`]): the start of the bucket of the clock that
//! stretch ends in, for a page that reads a whole page-length — recorded
//! behaviour, an hour-aligned instant lying inside the requested window — and
//! where the stretch begins for a page that reads less than one, which is what the
//! page reaching the requested `StartTime` and the one page of a window no longer
//! than a stretch are. So each
//! page of one query is labelled one bucket before the page ahead of it, every
//! page cut out of ONE stretch carries that stretch's one label, the label lies
//! inside the window asked about — never before its `StartTime`, never at or after
//! its `EndTime` — and it follows from the requested bounds and the cursor alone,
//! so the identical query is labelled identically whatever is stored and whenever
//! it is asked. It is never the clock either: when a response was built is not a
//! time any result was recorded at.
//!
//! WHY the label follows the LENGTH of the stretch a page reads rather than the
//! bucket boundary alone is recorded behaviour, the model constraining nothing
//! about it: a window of a few minutes straddling a bucket boundary is answered as
//! ONE page labelled with the `StartTime` the request named — not with the boundary
//! that falls inside it — while a window of a page-length or more ending part way
//! through a bucket is answered labelled with the start of that bucket. A
//! label that always read the boundary would lose the first; one that always read
//! the stretch's own start would lose the second. Both are held here, in the one
//! place either answer is decided.
//!
//! WITHIN one page's stretch the summaries are served NEWEST FIRST — "the first
//! page contains the most recent results, closest to the end of the time frame" —
//! so the order a stretch's summaries are cut into pages in is the order of the
//! time each trace falls in the window at, descending from the end of the stretch,
//! with the traces sharing one instant ordered by their ids so that order is total
//! ([`step_order`]). A stretch holding more summaries than one page carries
//! therefore puts its most recent ones on the first page, never the ones whose
//! ids happen to spell lowest, and what a page holds does not change as
//! unrelated traces are written.
//!
//! One concern, one file: how a window is cut into stretches, the order a stretch
//! is served in, the
//! instant a page reports and the form of the token that resumes it are stated
//! once here, so the handler that serves a page and the one that resumes one
//! cannot disagree about which stretch a token names or where inside it the next
//! page starts.
//!
//! The token itself is OPAQUE. `NextToken` is "the pagination token returned by a
//! previous request"
//! (`smithy_query(query="doc",shape="GetTraceSummariesRequest",member="NextToken")`)
//! and nothing of its format is published, so a caller hands it back exactly as
//! it arrived and reads nothing out of it: the step the next page serves and the
//! trace it resumes at travel INSIDE the token, behind the authenticator the
//! issuing store's secret computes over them
//! ([`::service_common::page_tokens`]), rendered as base64. No instant, ordinal
//! or trace id is therefore legible on the wire, and a value this store never
//! minted — a cursor a caller assembled, one minted by another store — names no
//! page at all, which is what the caller refuses
//! ([`super::invalid_next_token_message`]).

use ::std::cmp::Ordering;

use ::service_common::page_tokens::PageTokenKey;

/// How long one page of a window is, in seconds — which is also how long the
/// buckets of the clock a page is LABELLED by are.
///
/// The model declares no page size for `GetTraceSummaries`, so the length is the
/// service's own, and it is stated here as the one place that decides both how a
/// window is cut into pages and the instant each page reports.
pub const TRACE_PAGE_SECONDS: i64 = 60 * 60;

/// The separator between the parts of the CURSOR a page token carries: the step
/// the next page serves, and — when that step still has summaries left in it —
/// where inside the step's own order that page resumes ([`StepCursor`]). Neither
/// a trace id (`smithy_query(query="shape",shape="TraceId")`) nor a rendered
/// instant carries a colon, so the split is unambiguous.
///
/// It is a detail of what travels INSIDE the token, never of the token's own
/// text: the cursor is authenticated and encoded before it reaches the wire
/// ([`page_token`]).
const TOKEN_SEPARATOR: char = ':';

/// The most pages one window is cut into: the widest window a trace query serves
/// ([`super::MAX_TRACE_SUMMARIES_WINDOW_HOURS`]) is that many page-lengths long,
/// and a page is one bucket of the clock, so such a window reaches over one bucket
/// more than that whenever neither of its bounds sits on the grid. A wider window
/// is refused before any page is cut, so the cap only bounds the walk below; it
/// never decides an answer.
const MAX_WINDOW_PAGES: usize = super::MAX_TRACE_SUMMARIES_WINDOW_HOURS as usize + 1;

/// What a page reading its results out of the stretch `[start, end)` is LABELLED
/// with — "the start time of this page of results": the start of the bucket of
/// the clock that stretch ends in, which for a stretch shorter than one bucket is
/// where the stretch itself begins.
///
/// A stretch a whole page-length long is one whole bucket of the clock, so the
/// label is where that bucket — and therefore that stretch — begins; a shorter
/// stretch ends in a bucket it does not fill and is read out as the stretch it is,
/// so the label is the `start` it begins at. The model constrains no granularity
/// for the member, so this is the granularity the service reports.
///
/// The label is a function of the stretch ALONE: every page cut out of one stretch
/// carries that stretch's one label, and the identical query reports the identical
/// label, whatever is stored and whenever it is asked. It always lies inside the
/// stretch, never before `start` and never at or after `end`, and it is never the
/// clock: when a response was built is not a time any result was recorded at.
#[must_use]
pub fn window_approximate_time(start: f64, end: f64) -> f64 {
    // A bound that is no instant at all — one that compares with nothing, or one
    // reaching past every instant there is — names no bucket, the same
    // judgement the window itself is read with ([`window_page_count`]), so such
    // a stretch is labelled by the start it names.
    if !start.is_finite() || !end.is_finite() {
        return start;
    }
    // And a stretch shorter than one page-length — one naming no interval at all
    // included — is the stretch it is.
    if end - start < page_seconds() {
        return start;
    }
    // The bucket of the clock the stretch ends in. An `end` sitting exactly on a
    // bucket boundary ends in the bucket BEFORE it, the stretch being half open:
    // the boundary itself is an instant no result it serves falls at. A stretch
    // this long always ends in a bucket that begins at or after its own start,
    // so the clip below is a belt rather than a case: it is reachable only at
    // equality, where it changes nothing.
    bucket_start(end).max(start)
}

/// The start of the bucket of the clock that the instant before `end` falls in, the
/// buckets being [`TRACE_PAGE_SECONDS`] long and measured from the epoch.
fn bucket_start(end: f64) -> f64 {
    let seconds = page_seconds();
    let floor = (end / seconds).floor() * seconds;
    if floor < end {
        floor
    } else {
        floor - seconds
    }
}

impl WindowPage {
    /// What this page is LABELLED with — "the start time of this page of
    /// results": where the stretch of time it reads its results out of begins
    /// ([`window_approximate_time`]).
    #[must_use]
    pub fn approximate_time(&self) -> f64 {
        window_approximate_time(self.start, self.end)
    }
}

/// One page-length, as the seconds every instant here is measured
/// in.
fn page_seconds() -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let seconds = TRACE_PAGE_SECONDS as f64;
    seconds
}

/// One page of a `[start, end)` window: the stretch of that window it serves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowPage {
    /// Which page of the window this is, counted back from the end of
    /// the window: `0` is the page the window ends in, which is the first page.
    /// This is what a token names a page by.
    pub index: usize,
    /// Where the page's own stretch starts: the start of the bucket of the clock
    /// it reads, or the start of the requested window when that falls later. This
    /// SELECTS the traces the page carries; which instant the answer is LABELLED
    /// with is a separate question ([`WindowPage::approximate_time`]).
    pub start: f64,
    /// Where the page's own stretch ends, exclusive: the end of the requested
    /// window for the first page, and the start of the page before it after
    /// that.
    pub end: f64,
    /// The index of the next page — the bucket of the clock before this one —
    /// while the requested window reaches into one, and `None` for the page that
    /// reaches the start of the window, after which the query has nothing left to
    /// serve.
    pub earlier: Option<usize>,
}

/// Where the `index`th page's own stretch BEGINS: `index` buckets of the clock
/// back from the bucket the `end` of the requested WINDOW falls in.
///
/// Read off the clock's own grid rather than measured back from the window's end,
/// because a page of this read is one bucket of the clock: that is what makes two
/// traces recorded in different buckets fall on different pages whatever the hour
/// reads when the query is made, and it is the instant the page is then LABELLED
/// with ([`window_approximate_time`]). The first page still serves up to the
/// `EndTime` the request named — it is the bucket that bound falls in, clipped to
/// it — so a trace recorded just before that end is on the first page of a window
/// of any width.
///
/// Both the start and the end of every page are read from this one expression,
/// so the instant one page ends at is bit-for-bit the instant the page before it
/// starts at: a trace sitting exactly on a page boundary is served by exactly one
/// page of the query.
///
/// Every arithmetic step of this module is taken on instants converted from a
/// modelled timestamp, which this service bounds
/// ([`super::MAX_SEGMENT_EPOCH_SECONDS`]), so a window naming an instant at the
/// far edge of that range answers rather than ending the request.
fn page_start(end: f64, index: usize) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let buckets = index as f64;
    bucket_start(end) - page_seconds() * buckets
}

/// How many pages the window `[start, end)` is served in.
///
/// A window no longer than one page-length is ONE page; a longer one is one page
/// per bucket of the clock it reaches over, with the first page clipped to the
/// end of the window and the last one to its start ([`window_page`]).
///
/// Zero for a window that names no interval (an `EndTime` at or before the
/// `StartTime`): there is no step to serve, which the caller answers as the one
/// empty page such a window has.
#[must_use]
pub fn window_page_count(start: f64, end: f64) -> usize {
    // A window that names no interval — and one naming an instant that is no
    // instant at all, which compares with nothing — has no step to serve.
    if end <= start || end.is_nan() || start.is_nan() {
        return 0;
    }
    // A window shorter than one page-length — and one naming a bound that is no
    // instant at all, which names no length either — reaches back through no
    // boundary of its own to cut a page at: it is answered whole.
    if !start.is_finite() || !end.is_finite() || end - start < page_seconds() {
        return 1;
    }
    // The smallest number of pages whose last one reaches back to the start of the
    // window. Walked rather than divided, so the count cannot disagree with the
    // boundaries [`page_start`] produces and a sliver of the window be left on
    // no page at all. `page_start(end, 0)` is the start of the bucket `end` falls
    // in, so a window that does not reach past it is the one page that bucket is.
    (1..MAX_WINDOW_PAGES)
        .find(|pages| page_start(end, *pages - 1) <= start)
        .unwrap_or(MAX_WINDOW_PAGES)
}

/// The `index`th page of the window `[start, end)`, or `None` when the window is
/// served in fewer pages than that — which is what a token naming a page of some
/// other window looks like here.
///
/// The step is clipped to the requested window at both ends, so a page never
/// selects a trace the window excludes.
#[must_use]
pub fn window_page(start: f64, end: f64, index: usize) -> Option<WindowPage> {
    let pages = window_page_count(start, end);
    if index >= pages {
        return None;
    }
    // A window served in ONE page is read out whole: it is no longer than one
    // page-length, so the stretch that page reads is the window the request
    // named.
    if pages == 1 {
        return Some(WindowPage {
            index,
            start,
            end,
            earlier: None,
        });
    }
    // The first page ends at the `EndTime` asked about rather than at the top of
    // the bucket it falls in, the window naming no instant past it; every later
    // page ends where the page ahead of it begins.
    Some(WindowPage {
        index,
        start: page_start(end, index).max(start),
        end: match index {
            0 => end,
            later => page_start(end, later - 1),
        },
        earlier: (index + 1 < pages).then_some(index + 1),
    })
}

/// WHERE inside one step's own order a page resumes: the position of the first
/// summary that page serves.
///
/// A step is served newest first ([`step_order`]), so a position in it is the
/// instant the trace falls in the window at together with that trace's id, which
/// orders the traces sharing one instant. A position rather than a trace alone,
/// so a page resumes at the right place in that time order even when the trace
/// the previous page stopped at has since been evicted.
#[derive(Debug, Clone, PartialEq)]
pub struct StepCursor {
    /// The instant the trace this page starts at falls in the window at — the
    /// time the query's `TimeRangeType` selects.
    pub instant: f64,
    /// That trace's id, which decides the order among the traces sharing one
    /// instant.
    pub trace: String,
}

impl StepCursor {
    /// The position of the trace `trace` falling in the window at `instant`.
    #[must_use]
    pub fn new(instant: f64, trace: &str) -> Self {
        Self {
            instant,
            trace: trace.to_string(),
        }
    }
}

/// The ORDER the summaries of one step are served in: by the instant each trace
/// falls in the window at, DESCENDING — the most recent first, closest to the
/// end of the step — with the traces sharing one instant ordered by their ids,
/// so the order is total and a page of a step is the same page whenever that
/// step is asked for.
///
/// Compared with [`f64::total_cmp`], so two instants always have an order and no
/// trace falls out of the ordering it is cut into pages by.
#[must_use]
pub fn step_order(left: &StepCursor, right: &StepCursor) -> Ordering {
    right
        .instant
        .total_cmp(&left.instant)
        .then_with(|| left.trace.cmp(&right.trace))
}

/// Whether the summary at `position` is one a page resuming at `cursor` serves:
/// the positions from that cursor onwards in the step's own order.
#[must_use]
pub fn at_or_after(position: &StepCursor, cursor: &StepCursor) -> bool {
    step_order(position, cursor) != Ordering::Less
}

/// The token that resumes a query at the page `index`, at `resume` when that
/// page's step still holds summaries past the page just served.
///
/// The step and that position are the CURSOR; the token is that cursor
/// authenticated under the issuing store's secret `key` and rendered base64,
/// which is the one opaque spelling this read hands a cursor out in: a caller
/// sends it back unread, and nothing about which step or position it names can be
/// read off it.
#[must_use]
pub fn page_token(key: &PageTokenKey, index: usize, resume: Option<&StepCursor>) -> String {
    let cursor = match resume {
        Some(at) => {
            // Rendered so the instant read back is the instant written: the
            // position a page resumes at has to compare exactly as it did when
            // the page before it stopped there.
            let instant = at.instant;
            format!(
                "{index}{TOKEN_SEPARATOR}{instant:?}{TOKEN_SEPARATOR}{trace}",
                trace = at.trace
            )
        }
        None => index.to_string(),
    };
    ::service_common::page_tokens::page_token(key, &cursor)
}

/// The page and the position inside it that a token issued by [`page_token`]
/// names, or `None` for a value no page of any window ever handed out — which the caller refuses as
/// the uninterpretable token it is
/// ([`super::invalid_next_token_message`]).
///
/// A value `key` did not mint carries no cursor at all: text that is not base64,
/// a cursor behind an authenticator a caller assembled, and a token minted by
/// another store all resolve to nothing, so a page is served only for a cursor
/// this store itself handed out.
///
/// Whether the page it names is one the REQUESTED window has is the caller's
/// check ([`window_page`]): a token is a cursor into the query that issued it, so
/// one naming a page beyond the window now being asked about did not come from
/// it, however well formed it looks.
#[must_use]
pub fn parse_page_token(key: &PageTokenKey, token: &str) -> Option<(usize, Option<StepCursor>)> {
    let cursor = ::service_common::page_tokens::page_cursor(key, token)?;
    let mut parts = cursor.splitn(3, TOKEN_SEPARATOR);
    let index: usize = parts.next()?.parse().ok()?;
    let resume = match (parts.next(), parts.next()) {
        (None, _) => None,
        (Some(instant), Some(trace)) if !trace.is_empty() => {
            // An instant at all: a value that is no instant — one that compares
            // with nothing, or one reaching past every instant there is — names
            // no position in any step's order, the same judgement the window
            // itself is read with above.
            let instant: f64 = instant.parse().ok()?;
            if !instant.is_finite() {
                return None;
            }
            Some(StepCursor::new(instant, trace))
        }
        // A cursor carrying a position with no trace, or a trace with no
        // instant, names no position in any step's order.
        _ => return None,
    };
    (index < MAX_WINDOW_PAGES).then_some((index, resume))
}
