// SPDX-License-Identifier: CC0-1.0

//! WHICH page of a `GetTraceSummaries` walk a trace is served on, end to end over
//! the wire (the `Xray` harness in [`super::xray_wire`]).
//!
//! RULE: a page of this read is one page-length BUCKET OF THE CLOCK inside the
//! requested window — "the start time of this page of results" and "the first page
//! contains the most recent results, closest to the end of the time frame"
//! (`smithy_query(query="shape",shape="GetTraceSummariesResult",
//! model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`)
//! — so the page a trace lands on follows from WHEN it falls in the window and
//! from nothing else: not from how many summaries the query selects, not from how
//! many traces the narrowing term excludes, and not from how crowded a newer
//! bucket is. A bucket holding more summaries than one page carries is served over
//! as many pages as it takes, every one of them reading that one bucket, before
//! the walk steps back to the bucket before it.
//!
//! What this adds to its siblings: the walks in
//! [`super::trace_summaries_hourly_page_walk`] serve a window holding only traces
//! the query reports, so they cannot tell a partition of the window's TIME from a
//! partition of its RESULTS. Here every window also holds traces the filter
//! expression excludes — the shape of a real query, which narrows what it reports
//! without narrowing the stretch of time a page reads — so a read that cut its
//! pages by how many traces it selected or looked at would answer a different
//! partition of the same traces.
//!
//! The rows differ along what the rule generalises over: how many buckets of the
//! clock the window reaches back through, where its `EndTime` sits inside the
//! bucket it ends in, how the selected traces are spread over those buckets (one
//! each, bunched in the newest, only in the oldest, more than one page carries),
//! and how much traffic the filter excludes sits beside them.
//!
//! The paging arithmetic itself is written out once, in
//! [`super::trace_summaries_reported_instant`], and imported here, so no two
//! suites drift apart on it.

use std::collections::BTreeMap;

use service_com_amazonaws_xray_awsxray::ops::get_trace_summaries::TRACE_SUMMARIES_PAGE_SIZE;

use super::trace_summaries_reported_instant::{bucket_start, page_count, reported_instant, step_of};
use super::xray_wire::{
    close, reported, reported_trace_ids, root_document, summaries_body, trace_id, Answer, Xray,
    ALIGNED, HOUR,
};

/// The service whose traces the query selects.
const SELECTED_SERVICE: &str = "paged-service";

/// Another service, whose traces the same windows hold and the query's filter
/// expression excludes: what makes each case a query whose results are fewer than
/// the traces its window covers.
const OTHER_SERVICE: &str = "other-service";

/// The filter expression every query here carries — the documented form
/// `service("api.example.com")`
/// (`smithy_query(query="doc",shape="GetTraceSummariesRequest",member="FilterExpression",
/// model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`),
/// naming the one service the case reports on.
fn selecting_filter() -> String {
    format!("service(\"{SELECTED_SERVICE}\")")
}

/// What one case seeded: the instant each SELECTED trace falls in the window at,
/// and the ids the filter excludes, which no page may carry.
struct Seeded {
    selected: BTreeMap<String, f64>,
    excluded: Vec<String>,
}

impl Seeded {
    /// The selected ids in the order a walk of the whole window must serve them:
    /// newest first, "the most recent results, closest to the end of the time
    /// frame", the ids breaking a tie so the order is total.
    fn newest_first(&self) -> Vec<String> {
        let mut ids: Vec<(&String, &f64)> = self.selected.iter().collect();
        ids.sort_by(|left, right| {
            right
                .1
                .total_cmp(left.1)
                .then_with(|| left.0.cmp(right.0))
        });
        ids.into_iter().map(|(id, _)| id.clone()).collect()
    }
}

/// Which bucket of the clock inside `[start, end)` the instant `at` falls in.
fn bucket_of(start: f64, end: f64, at: f64) -> usize {
    (0..page_count(start, end))
        .find(|bucket| {
            let (from, to) = step_of(start, end, *bucket);
            at >= from && at < to
        })
        .unwrap_or_else(|| panic!("the instant {at} must fall inside [{start}, {end})"))
}

/// Which bucket of the clock each page of the walk reads, by the rule: one page
/// per bucket the window reaches back through, plus one more for every page-full
/// of SELECTED summaries a bucket holds past the first — a bucket holding none
/// still being a page of the walk, since a client that stopped at an empty page
/// would have read only the end of the range it asked about.
///
/// Written out here rather than read off what the service answered, so an
/// assertion cannot agree with an implementation that is wrong.
fn buckets_by_page(start: f64, end: f64, selected: &[usize]) -> Vec<usize> {
    let mut buckets = Vec::new();
    for bucket in 0..page_count(start, end) {
        let held = selected.get(bucket).copied().unwrap_or_default();
        for _ in 0..held.div_ceil(TRACE_SUMMARIES_PAGE_SIZE).max(1) {
            buckets.push(bucket);
        }
    }
    buckets
}

/// Store, inside each bucket of `[start, end)`, the traces that bucket is to
/// hold: `selected[bucket]` of the service the query selects and `other[bucket]`
/// of the service it excludes, spread evenly across the bucket's own stretch and
/// INTERLEAVED, so the traces one bucket holds are neither contiguous in time nor
/// grouped by service.
async fn seed(
    xray: &Xray,
    label: &str,
    start: f64,
    end: f64,
    selected: &[usize],
    other: &[usize],
) -> Seeded {
    let mut seeded = Seeded {
        selected: BTreeMap::new(),
        excluded: Vec::new(),
    };
    let mut minted: u32 = 0;
    for bucket in 0..selected.len() {
        let (from, to) = step_of(start, end, bucket);
        let mut places: Vec<bool> = Vec::new();
        let (mut selects, mut excluded) = (selected[bucket], other[bucket]);
        while selects > 0 || excluded > 0 {
            if selects > 0 {
                places.push(true);
                selects -= 1;
            }
            if excluded > 0 {
                places.push(false);
                excluded -= 1;
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let spacing = (to - from) / (places.len() + 1) as f64;
        for (place, selects) in places.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let at = from + spacing * (place + 1) as f64;
            assert!(
                at >= from && at < to,
                "case {label:?}: the row must seed {at} inside the bucket [{from}, {to}) it \
                 describes"
            );
            minted += 1;
            let id = trace_id(minted);
            let service = if *selects {
                SELECTED_SERVICE
            } else {
                OTHER_SERVICE
            };
            let document = root_document(
                &format!("{minted:016x}"),
                &id,
                service,
                at,
                Some(at + 0.25),
            )
            .to_string();
            let put = xray.put_segments(&[document]).await;
            assert_eq!(
                put.status, 200,
                "case {label:?}: seeding {id} of {service} at {at} must be accepted, got {put:?}"
            );
            if *selects {
                seeded.selected.insert(id, at);
            } else {
                seeded.excluded.push(id);
            }
        }
    }
    seeded
}

/// The `ApproximateTime` of one answer.
fn approximate_time(answer: &Answer) -> Option<f64> {
    answer.get("ApproximateTime").as_f64()
}

/// Whether one answer carries a `NextToken`.
fn has_token(answer: &Answer) -> bool {
    answer.get("NextToken").as_str().is_some()
}

/// One window walked page by page: how many buckets of the clock it reaches back
/// through, where its `EndTime` sits inside the bucket it ends in, and what each
/// of those buckets holds.
struct Walk {
    label: &'static str,
    /// Where the window ends, as an offset from the hour boundary [`ALIGNED`]:
    /// `0.0` ends exactly on a boundary, and anything up to one bucket reaches
    /// that far into the bucket that boundary opens.
    end_offset: f64,
    /// How many traces the query SELECTS each bucket holds, the bucket the window
    /// ends in first.
    selected: Vec<usize>,
    /// How many traces the query EXCLUDES each of those buckets holds.
    other: Vec<usize>,
}

fn walks() -> Vec<Walk> {
    vec![
        Walk {
            label: "three hours, one selected trace an hour, nothing else stored",
            end_offset: 600.0,
            selected: vec![1, 1, 1],
            other: vec![0, 0, 0],
        },
        Walk {
            label: "three hours whose newest is crowded with traces the filter excludes",
            end_offset: 600.0,
            selected: vec![1, 1, 1],
            other: vec![5, 0, 0],
        },
        Walk {
            label: "three hours holding selected traces only in the oldest",
            end_offset: 1_800.0,
            selected: vec![0, 0, 3],
            other: vec![2, 2, 2],
        },
        Walk {
            label: "four hours, the selected traces bunched in the newest, ending on a boundary",
            end_offset: 0.0,
            selected: vec![3, 0, 0, 1],
            other: vec![1, 1, 1, 1],
        },
        Walk {
            label: "two hours whose newest holds more selected traces than one page carries",
            end_offset: HOUR,
            selected: vec![TRACE_SUMMARIES_PAGE_SIZE + 2, 1],
            other: vec![4, 1],
        },
    ]
}

/// RULE: every page of the walk reads ONE bucket of the clock — it reports that
/// bucket's start and serves only traces falling in it — the walk steps back one
/// bucket at a time from the one the window ends in, and each selected trace comes
/// back exactly once however the window's traffic is spread over its buckets.
#[tokio::test]
async fn every_page_of_a_filtered_walk_reads_one_bucket_of_the_clock() {
    for walk in walks() {
        let label = walk.label;
        assert_eq!(
            walk.selected.len(),
            walk.other.len(),
            "case {label:?}: a row describes both services for every bucket it names"
        );
        let xray = Xray::new();
        let end = ALIGNED + walk.end_offset;
        // The window starts exactly on the hour grid, so the buckets it reaches
        // back through are the ones the row describes: the (possibly partial)
        // bucket its end falls in, and whole buckets before that.
        #[allow(clippy::cast_precision_loss)]
        let start = bucket_start(end) - (walk.selected.len() - 1) as f64 * HOUR;
        assert_eq!(
            page_count(start, end),
            walk.selected.len(),
            "case {label:?}: the window [{start}, {end}) must reach back through the buckets the \
             row describes"
        );
        let seeded = seed(&xray, label, start, end, &walk.selected, &walk.other).await;

        let query = summaries_body(start, end, Some(&selecting_filter()));
        let pages = xray.trace_summary_pages(&query).await;

        let buckets = buckets_by_page(start, end, &walk.selected);
        assert_eq!(
            pages.len(),
            buckets.len(),
            "case {label:?}: the walk must serve one page per bucket of the clock, and one more \
             per page-full a bucket holds past the first, got {} pages",
            pages.len()
        );

        // Every selected trace exactly once, newest first — and nothing the
        // filter excludes, so the pages below are a partition of the matches.
        let served = reported_trace_ids(&pages);
        let expected = seeded.newest_first();
        assert_eq!(
            served, expected,
            "case {label:?}: the walk must serve every selected trace exactly once, newest first, \
             got {served:?}"
        );
        for id in &seeded.excluded {
            assert!(
                !served.contains(id),
                "case {label:?}: {id} is not selected by the query, so no page may serve it, got \
                 {served:?}"
            );
        }

        for (index, page) in pages.iter().enumerate() {
            let bucket = buckets[index];
            let (from, to) = step_of(start, end, bucket);
            for id in reported(page) {
                let at = seeded.selected.get(&id).copied().unwrap_or_else(|| {
                    panic!("case {label:?}: page {index} served {id}, which the query does not select")
                });
                assert!(
                    at >= from && at < to,
                    "case {label:?}: page {index} reads the stretch [{from}, {to}), so it must not \
                     serve {id}, which falls at {at}"
                );
            }
            let reported_at = approximate_time(page);
            let expected_at = reported_instant(start, end, bucket);
            assert!(
                reported_at.is_some_and(|at| close(at, expected_at)),
                "case {label:?}: page {index} must report {expected_at}, the start of the stretch \
                 [{from}, {to}) it reads, got {reported_at:?}"
            );
            assert_eq!(
                has_token(page),
                index + 1 < pages.len(),
                "case {label:?}: page {index} of {}: a token is due on every page but the last, \
                 got {page:?}",
                pages.len()
            );
        }
    }
}

/// How much traffic the filter excludes each bucket holds, per row of the case
/// below: none, one, a handful, and more than one page carries — the last of which
/// would fill a page on its own if the read cut its pages by how many traces it
/// looked at rather than by the clock.
const CROWDS: [usize; 4] = [0, 1, 7, TRACE_SUMMARIES_PAGE_SIZE + 1];

/// RULE, stated as the invariant it is: the page a trace is served on is the
/// bucket of the clock it falls in, so traffic the query does NOT report cannot
/// move it — the same three selected traces walk the same three pages whether
/// their buckets hold nothing else or more excluded traces than a page carries.
#[tokio::test]
async fn traffic_the_filter_excludes_does_not_move_a_trace_to_another_page() {
    // Three whole buckets of the clock, the window ending mid-bucket, so each
    // selected trace sits well clear of both boundaries of the bucket it falls
    // in.
    let end = ALIGNED + 1_800.0;
    let start = ALIGNED - 2.0 * HOUR;
    let selected = [1, 1, 1];

    let mut partitions: Vec<Vec<(usize, usize)>> = Vec::new();
    for crowd in CROWDS {
        let label = format!("{crowd} excluded traces a bucket");
        let xray = Xray::new();
        let seeded = seed(&xray, &label, start, end, &selected, &[crowd; 3]).await;
        let query = summaries_body(start, end, Some(&selecting_filter()));
        let pages = xray.trace_summary_pages(&query).await;
        assert_eq!(
            pages.len(),
            selected.len(),
            "case {label:?}: the window must still be served in one page per bucket, got {} pages",
            pages.len()
        );

        // Which page each selected trace came back on, against the bucket of the
        // clock it falls in: the partition the walk answered.
        let mut partition: Vec<(usize, usize)> = Vec::new();
        for (id, at) in &seeded.selected {
            let page = pages
                .iter()
                .position(|page| reported(page).iter().any(|served| served == id))
                .unwrap_or_else(|| {
                    panic!("case {label:?}: {id} must be served somewhere, got {pages:?}")
                });
            partition.push((bucket_of(start, end, *at), page));
        }
        partition.sort_unstable();
        assert!(
            partition
                .iter()
                .all(|(bucket, page)| bucket == page),
            "case {label:?}: each selected trace must come on the page that reads its own bucket, \
             got (bucket, page) pairs {partition:?}"
        );
        partitions.push(partition);
    }

    for (row, partition) in partitions.iter().enumerate() {
        assert_eq!(
            partition, &partitions[0],
            "case {crowd} excluded traces a bucket: the partition must not depend on traffic the \
             query does not report, got {partition:?} against {:?}",
            partitions[0],
            crowd = CROWDS[row]
        );
    }
}
