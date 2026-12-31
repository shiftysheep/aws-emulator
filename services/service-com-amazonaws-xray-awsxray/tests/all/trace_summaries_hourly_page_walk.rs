// SPDX-License-Identifier: CC0-1.0

//! Walking a `GetTraceSummaries` query over a window that spans several hours,
//! end to end over the wire (the `Xray` harness in [`super::xray_wire`]).
//!
//! RULE: a page of this read is one page-length BUCKET OF THE CLOCK the requested
//! window reaches over — "the start time of this page of
//! results" and "the first page
//! contains the most recent results, closest to the end of the time frame"
//! (`smithy_query(query="shape",shape="GetTraceSummariesResult",
//! model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`)
//! — so a walk of a window several page-lengths wide serves them
//! newest first, a trace of an older bucket NEVER shares a page with a trace of a
//! newer one, and each trace the window holds comes back exactly once. A window
//! SHORTER than one bucket holds no whole bucket a page could be cut
//! at, so it is answered in ONE page carrying everything it holds, whichever
//! boundary it happens to straddle.
//!
//! The rows differ along what the rule generalises over: how many page-lengths the
//! window reaches back through, where its `EndTime` sits relative to the clock's
//! own hour grid (just past a boundary, mid-hour, a second short of the next one,
//! exactly on one), and how many traces one bucket holds.
//!
//! The paging rule itself is written out once, in
//! [`super::trace_summaries_reported_instant`], and imported here, so no two
//! suites drift apart on the arithmetic.

use super::trace_summaries_reported_instant::{page_count, reported_instant, step_of};
use super::xray_wire::{
    close, next_token, reported, reported_trace_ids, root_document, summaries_body, trace_id,
    Answer, Xray, ALIGNED, HOUR,
};

/// Half a page-length: where inside its own stretch of the window a seeded trace
/// sits, so every trace is well clear of both boundaries of the stretch it falls
/// in.
const MID_STEP: f64 = 1_800.0;

/// One window walked page by page: how many page-length stretches it covers and
/// where its `EndTime` sits relative to the absolute hour grid, as an offset from
/// the hour boundary [`ALIGNED`].
struct Walk {
    label: &'static str,
    hours: usize,
    end_offset: f64,
    /// How many traces the window's NEWEST stretch holds; every older stretch it
    /// covers holds one.
    newest_holds: usize,
}

fn walks() -> Vec<Walk> {
    vec![
        Walk {
            label: "three hours, the window ending ten minutes into its own hour",
            hours: 3,
            end_offset: 600.0,
            newest_holds: 1,
        },
        Walk {
            label: "three hours, the window ending exactly on an hour boundary",
            hours: 3,
            end_offset: 0.0,
            newest_holds: 1,
        },
        Walk {
            label: "two hours, the window ending a second short of the next boundary",
            hours: 2,
            end_offset: HOUR - 1.0,
            newest_holds: 1,
        },
        Walk {
            label: "five hours, the window ending mid-hour",
            hours: 5,
            end_offset: 1_800.0,
            newest_holds: 1,
        },
        Walk {
            label: "three hours whose newest stretch holds three traces",
            hours: 3,
            end_offset: 1_200.0,
            newest_holds: 3,
        },
    ]
}

/// Store the traces `walk` describes and answer their ids, NEWEST FIRST.
///
/// Each trace is anchored to the WINDOW: one in the middle of each page-length
/// the window reaches back through from its own `EndTime`, and the newest
/// ones close to that end — so the rows seed traces that fall in buckets of the
/// clock the window's own bounds do not line up with, which is where a walk that
/// cut its pages anywhere but on the grid would order them differently. The
/// newest page-length holds `walk.newest_holds` of them, a minute apart, so
/// their order inside the bucket they share is decided by time rather than by
/// their ids.
async fn seed(xray: &Xray, walk: &Walk, end: f64) -> Vec<String> {
    let mut instants: Vec<f64> = Vec::new();
    for held in 0..walk.newest_holds {
        #[allow(clippy::cast_precision_loss)]
        let held = held as f64;
        instants.push(end - 30.0 - held * 60.0);
    }
    for step in 1..walk.hours {
        #[allow(clippy::cast_precision_loss)]
        let step = step as f64;
        instants.push(end - step * HOUR - MID_STEP);
    }

    let mut stored = Vec::new();
    for (index, at) in instants.iter().enumerate() {
        assert!(
            *at >= end - (walk.hours as f64) * HOUR && *at < end,
            "case {:?}: the row must seed {at} inside the window it asks about",
            walk.label
        );
        let id = trace_id(u32::try_from(index + 1).expect("the index fits"));
        let document = root_document(
            &format!("{:016x}", index + 1),
            &id,
            "svc",
            *at,
            Some(at + 0.25),
        )
        .to_string();
        let put = xray.put_segments(&[document]).await;
        assert_eq!(
            put.status, 200,
            "case {:?}: seeding {id} at {at} must be accepted, got {put:?}",
            walk.label
        );
        stored.push(id);
    }
    stored
}

/// The `ApproximateTime` of one answer.
fn approximate_time(answer: &Answer) -> Option<f64> {
    answer.get("ApproximateTime").as_f64()
}

/// Which page of `pages` reports `trace`.
fn page_of(pages: &[Answer], trace: &str) -> Option<usize> {
    pages
        .iter()
        .position(|page| reported(page).iter().any(|id| id == trace))
}

/// RULE: the walk of a multi-hour window serves one page-length stretch of it per
/// page, newest first, so each older stretch's trace comes back on a strictly
/// later page than every newer one's, each trace exactly once.
#[tokio::test]
async fn an_older_hours_trace_comes_on_a_later_page_than_a_newer_hours() {
    for walk in walks() {
        let label = walk.label;
        let xray = Xray::new();
        let end = ALIGNED + walk.end_offset;
        #[allow(clippy::cast_precision_loss)]
        let start = end - walk.hours as f64 * HOUR;
        let stored = seed(&xray, &walk, end).await;

        let pages = xray.trace_summary_pages(&summaries_body(start, end, None)).await;
        assert_eq!(
            pages.len(),
            page_count(start, end),
            "case {label:?}: the window must be served in one page per page-length it reaches \
             back through, got {} pages",
            pages.len()
        );

        // Every trace the window holds, exactly once and newest first.
        let seen = reported_trace_ids(&pages);
        assert_eq!(
            seen, stored,
            "case {label:?}: the walk must serve every trace of the window exactly once, newest \
             first, got {seen:?}"
        );

        // The stretches' own traces — the newest stretch's last one and one per
        // older stretch — come back on strictly increasing pages.
        let hourly: Vec<&String> = stored.iter().skip(walk.newest_holds - 1).collect();
        let positions: Vec<usize> = hourly
            .iter()
            .map(|id| {
                page_of(&pages, id)
                    .unwrap_or_else(|| panic!("case {label:?}: {id} must be served somewhere"))
            })
            .collect();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "case {label:?}: each older stretch's trace must come on a later page than the newer \
             ones, pages for the newest-to-oldest traces were {positions:?} of {}",
            pages.len()
        );

        for (index, page) in pages.iter().enumerate() {
            // The page's own stretch of time: everything it carries falls inside
            // it, which is what makes the pages a partition of the window.
            let (step_start, step_end) = step_of(start, end, index);
            let at = approximate_time(page);
            let expected = reported_instant(start, end, index);
            assert!(
                at.is_some_and(|at| close(at, expected)),
                "case {label:?}: page {index} must report {expected}, the start of the stretch \
                 [{step_start}, {step_end}) it reads, got {at:?}"
            );
            assert!(
                at.is_some_and(|at| at >= start && at < end || close(start, end)),
                "case {label:?}: page {index} must report an instant inside [{start}, {end}), got \
                 {at:?}"
            );
            // A token is due on every page but the last, which is what lets a
            // client stop walking.
            assert_eq!(
                next_token(page).is_some(),
                index + 1 < pages.len(),
                "case {label:?}: page {index} of {}: a token is due on every page but the last",
                pages.len()
            );
        }

        // And the identical query walks the identical pages: what a page holds is
        // a function of the window and the stored traces, never of the clock.
        let again = xray.trace_summary_pages(&summaries_body(start, end, None)).await;
        let (first, second): (Vec<Vec<String>>, Vec<Vec<String>>) = (
            pages.iter().map(reported).collect(),
            again.iter().map(reported).collect(),
        );
        assert_eq!(
            first, second,
            "case {label:?}: walking the identical query again must serve the identical pages"
        );
    }
}

/// Where inside its own clock hour each trace of the sweep below sits, as an
/// offset from the boundary that hour begins at: the recorded shape is one trace
/// part way into the hour the query ends in and one part way into each of the two
/// hours before it.
const WITHIN_THE_HOUR: f64 = 1_800.0;

/// How far past `ALIGNED` the sweep's `EndTime` sits — where "now" falls inside
/// its own clock hour when the query is made.
///
/// The rows span that hour: its first minute, a point before the half hour (the
/// placement where a page cut anywhere but on the grid puts the hour's own trace
/// beside the previous hour's), the half hour, and a second short of the next
/// boundary.
const ASKED_AT: [(&str, f64); 5] = [
    ("asked on the hour", 0.0),
    ("asked a minute into the hour", 60.0),
    ("asked twenty minutes into the hour", 1_200.0),
    ("asked on the half hour", 1_800.0),
    ("asked a second short of the next hour", HOUR - 1.0),
];

/// The service the sweep's segments report, which its queries narrow to — the
/// documented form `service("api.example.com")`
/// (`smithy_query(query="doc",shape="GetTraceSummariesRequest",member="FilterExpression",
/// model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`).
const SWEPT_SERVICE: &str = "hourly-publisher";

/// RULE at the axis the window-anchored walk above cannot reach: the traces are
/// anchored to the CLOCK'S OWN HOURS rather than to the window, so a trace of an
/// older clock hour comes on a strictly later page than every newer hour's
/// whatever point of its own hour the query was made at, each trace exactly once
/// and each page labelled one hour before the page ahead of it.
///
/// This is the shape a console-style "most recent traces first" reader has: it
/// writes a segment now, asks about the last few hours, and follows `NextToken`.
/// A read that cut its pages measured back from the `EndTime` instead would put
/// this hour's trace and the previous hour's on ONE page whenever the query is
/// made early in an hour, which is what the rows around the half hour pin down.
#[tokio::test]
async fn an_older_clock_hours_trace_comes_on_a_later_page_whenever_the_query_is_made() {
    /// How many consecutive clock hours the sweep seeds a trace in.
    const HOURS: usize = 3;

    for (label, asked_at) in ASKED_AT {
        let xray = Xray::new();
        // "Now" inside its own hour, and the window a reader asks about: the two
        // whole hours before this one, plus the part of this one that has
        // happened, read a minute past the clock as a client reads it.
        let end = ALIGNED + asked_at + 60.0;
        #[allow(clippy::cast_precision_loss)]
        let start = ALIGNED - (HOURS as f64 - 1.0) * HOUR;

        // One trace part way into each clock hour the window reaches over, newest
        // first — the current hour's placed inside the part of it that has passed.
        let mut instants: Vec<f64> = vec![ALIGNED + asked_at / 2.0];
        for hour in 1..HOURS {
            #[allow(clippy::cast_precision_loss)]
            let hour = hour as f64;
            instants.push(ALIGNED - hour * HOUR + WITHIN_THE_HOUR);
        }
        let mut stored: Vec<String> = Vec::new();
        for (index, at) in instants.iter().enumerate() {
            assert!(
                *at >= start && *at < end,
                "case {label:?}: the row must seed {at} inside [{start}, {end})"
            );
            let id = trace_id(u32::try_from(index + 1).expect("the index fits"));
            let document = root_document(
                &format!("{:016x}", index + 1),
                &id,
                SWEPT_SERVICE,
                *at,
                Some(at + 0.25),
            )
            .to_string();
            let put = xray.put_segments(&[document]).await;
            assert_eq!(
                put.status, 200,
                "case {label:?}: seeding {id} at {at} must be accepted, got {put:?}"
            );
            stored.push(id);
        }

        let query = summaries_body(start, end, Some(&format!("service(\"{SWEPT_SERVICE}\")")));
        let pages = xray.trace_summary_pages(&query).await;

        // Each trace exactly once, newest first, across the whole walk.
        let seen = reported_trace_ids(&pages);
        assert_eq!(
            seen, stored,
            "case {label:?}: the walk must serve every trace exactly once, newest first, got \
             {seen:?}"
        );

        // And each older hour's trace on a strictly later page than every newer
        // hour's, which is what a reader that stops walking relies on.
        let positions: Vec<usize> = stored
            .iter()
            .map(|id| {
                page_of(&pages, id)
                    .unwrap_or_else(|| panic!("case {label:?}: {id} must be served somewhere"))
            })
            .collect();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "case {label:?}: each older hour's trace must come on a later page than the newer \
             ones, pages for the newest-to-oldest traces were {positions:?} of {}",
            pages.len()
        );

        // The labels walk the clock's own hours back, one per page, and the count
        // is of the whole window on every page of the one query.
        let mut previous: Option<f64> = None;
        for (index, page) in pages.iter().enumerate() {
            let at = approximate_time(page);
            let expected = reported_instant(start, end, index);
            assert!(
                at.is_some_and(|at| close(at, expected)),
                "case {label:?}: page {index} must report {expected}, the start of the stretch \
                 {:?} it reads, got {at:?}",
                step_of(start, end, index)
            );
            if let (Some(previous), Some(at)) = (previous, at) {
                assert!(
                    at < previous,
                    "case {label:?}: page {index} must be labelled before the page ahead of it, \
                     got {at} after {previous}"
                );
            }
            previous = at;
            let held = i64::try_from(stored.len()).expect("the case is small");
            assert_eq!(
                page.get("TracesProcessedCount").as_i64(),
                Some(held),
                "case {label:?}: page {index} must report the {held} traces the window holds, got \
                 {page:?}"
            );
            assert_eq!(
                next_token(page).is_some(),
                index + 1 < pages.len(),
                "case {label:?}: page {index} of {}: a token is due on every page but the last",
                pages.len()
            );
        }

        // Re-walking the identical query serves the identical pages.
        let again = xray.trace_summary_pages(&query).await;
        let (first, second): (Vec<Vec<String>>, Vec<Vec<String>>) = (
            pages.iter().map(reported).collect(),
            again.iter().map(reported).collect(),
        );
        assert_eq!(
            first, second,
            "case {label:?}: re-walking the identical query must serve the identical pages"
        );
    }
}

/// RULE, at the boundary the rule turns on: a window no longer than one
/// page-length reaches back through no boundary of its own a page could be cut at,
/// so it is
/// answered in ONE page carrying everything it holds — including a window that
/// straddles the top of an hour, whose traces then sit in two different hours.
///
/// The rows differ along where the window sits relative to the boundary: astride
/// it, wholly inside one hour, and ending exactly on it.
#[tokio::test]
async fn a_window_holding_no_whole_hour_is_one_page_whichever_boundary_it_straddles() {
    let rows = [
        ("astride the top of an hour", -600.0, 600.0),
        ("wholly inside one hour", 600.0, 1_800.0),
        ("ending exactly on the boundary", -1_200.0, 0.0),
    ];
    for (label, from, to) in rows {
        let xray = Xray::new();
        let (start, end) = (ALIGNED + from, ALIGNED + to);
        // Two traces inside the window, a minute apart at each end of it, so a
        // window astride a boundary holds one trace on either side of it.
        let instants = [end - 60.0, start + 60.0];
        let mut stored = Vec::new();
        for (index, at) in instants.iter().enumerate() {
            let id = trace_id(u32::try_from(index + 1).expect("the index fits"));
            let document = root_document(
                &format!("{:016x}", index + 1),
                &id,
                "svc",
                *at,
                Some(at + 0.25),
            )
            .to_string();
            let put = xray.put_segments(&[document]).await;
            assert_eq!(
                put.status, 200,
                "case {label:?}: seeding {id} at {at} must be accepted, got {put:?}"
            );
            stored.push(id);
        }

        let answered = xray.summaries(start, end, None).await;
        assert_eq!(
            answered.status, 200,
            "case {label:?}: the window must be answered, got {answered:?}"
        );
        assert_eq!(
            reported(&answered),
            stored,
            "case {label:?}: one page must carry every trace the window holds, newest first, got \
             {answered:?}"
        );
        assert!(
            next_token(&answered).is_none(),
            "case {label:?}: the complete answer to a window holding no whole hour carries no \
             token, got {answered:?}"
        );
        let at = approximate_time(&answered);
        let expected = reported_instant(start, end, 0);
        assert!(
            at.is_some_and(|at| close(at, expected)),
            "case {label:?}: expected ApproximateTime {expected}, the start of the stretch the \
             one page reads, got {at:?}"
        );
    }
}
