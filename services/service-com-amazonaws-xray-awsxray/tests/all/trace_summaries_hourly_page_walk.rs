// SPDX-License-Identifier: CC0-1.0

//! Walking a `GetTraceSummaries` query over a window that spans several hours,
//! end to end over the wire (the `Xray` harness in [`super::xray_wire`]).
//!
//! RULE: a page of this read is one page-length STRETCH of the requested window,
//! measured back from the window's own `EndTime` — "the start time of this page of
//! results" and "the first page
//! contains the most recent results, closest to the end of the time frame"
//! (`smithy_query(query="shape",shape="GetTraceSummariesResult",
//! model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`)
//! — so a walk of a window several page-lengths wide serves them
//! newest first, a trace of an older stretch NEVER shares a page with a trace of a
//! newer one, and each trace the window holds comes back exactly once. A window
//! no longer than one stretch reaches back through no boundary of its own a page
//! could be cut
//! at, so it is answered in ONE page carrying everything it holds, whichever
//! boundaries it happens to straddle.
//!
//! The rows differ along what the rule generalises over: how many stretches the
//! window reaches back through, where its `EndTime` sits relative to the clock's
//! own hour grid (just past a boundary, mid-hour, a second short of the next one,
//! exactly on one), and how many traces one stretch holds.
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
/// stretch the window reaches back through from its own `EndTime`, and the newest
/// ones close to that end. That is what tells the rule apart from one that cut the
/// window on the absolute hour grid: under such a cut, where the window's own end
/// sits inside an hour decides which page a trace recorded just before it lands
/// on. The newest stretch holds `walk.newest_holds` of them, a minute apart, so
/// their order inside that stretch is decided by time rather than by their ids.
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
