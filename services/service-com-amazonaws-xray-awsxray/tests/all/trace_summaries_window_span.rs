// SPDX-License-Identifier: CC0-1.0

//! What the SPAN of a `GetTraceSummaries` window decides, end to end over the
//! wire (the `Xray` harness in [`super::xray_wire`]).
//!
//! One rule: the span of the requested window decides only how far back the query
//! reaches and whether it is served at all — never whether a trace the window
//! holds is reported. "The first page contains the most recent results, closest
//! to the end of the time frame"
//! (`smithy_query(query="doc",shape="GetTraceSummariesResult",member="NextToken",
//! model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`),
//! and the pages of a query are the page-length stretches of its own window
//! measured back from its own `EndTime`, so
//!
//! * a trace recorded inside the last page-length before `EndTime` is on the
//!   FIRST page of the query, for every span the read serves — the minutes-wide
//!   window a client reads just after writing and the day-wide "what happened
//!   today" window alike;
//! * and it is there wherever the window's bounds fall relative to the absolute
//!   hour grid: the clock's own hours are where a page is LABELLED, never what a
//!   query answers, so the same read-after-write query answers the same way a
//!   second before an hour boundary as a second after it;
//! * a `NextToken` is due only while the window reaches back past the stretch it
//!   ends in, so a window no longer than one page-length is complete in its first
//!   answer;
//! * the window's own bounds still decide what it holds: a trace before
//!   `StartTime` is in no page of the query and is not counted among the traces
//!   the window processed;
//! * and a span WIDER than the one this read publishes
//!   ([`MAX_TRACE_SUMMARIES_WINDOW_HOURS`]) is refused as an invalid request
//!   rather than answered over part of it, in that bound's own fixed sentence.
//!
//! The rows differ along what the rule generalises over: the SPAN of the window
//! (a minute, ten minutes, exactly one page-length, a second more, six hours, the
//! widest span the read serves), where the window's `EndTime` falls relative to
//! the absolute hour grid (exactly on a boundary, a second past it, half a minute
//! past, ten minutes past, half an hour past, a second short of the next one),
//! and how long before `EndTime` each trace was recorded.

use service_com_amazonaws_xray_awsxray::state::MAX_TRACE_SUMMARIES_WINDOW_HOURS;

use super::xray_wire::{
    close, next_token, reported, root_document, trace_id, Xray, ALIGNED, HOUR,
};

/// The service every seeded root segment reports, which the filtered leg of each
/// case selects on — the documented form `service("api.example.com")`
/// (`smithy_query(query="doc",shape="GetTraceSummariesRequest",member="FilterExpression",
/// model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`).
const SERVICE: &str = "frame-publisher";

/// The refusal a span wider than the published bound is answered with: fixed text
/// naming that bound, and nothing from the request.
const TOO_LONG: &str = "Time range cannot be longer than 24 hours";

/// How long before a window's `EndTime` each seeded trace started, newest first:
/// a second, the shape of a segment submitted moments earlier, and five minutes.
/// A row seeds the ones its own span covers.
const RECORDED_BEFORE: [f64; 3] = [1.0, 26.0, 300.0];

/// Where a window's `EndTime` sits relative to the absolute hour boundary
/// [`ALIGNED`]: on it, and at placements inside the hour it opens that put the
/// traces above on the far side of that boundary or on the near side of it.
const END_OFFSETS: [(&str, f64); 6] = [
    ("ending exactly on an hour boundary", 0.0),
    ("ending a second past an hour boundary", 1.0),
    ("ending half a minute past an hour boundary", 30.0),
    ("ending ten minutes past an hour boundary", 600.0),
    ("ending half an hour past an hour boundary", 1_800.0),
    ("ending a second short of the next boundary", HOUR - 1.0),
];

/// The spans each placement above is read over: both sides of one page-length,
/// and the widest span the read serves.
const SPANS: [(&str, f64); 6] = [
    ("a minute", 60.0),
    ("ten minutes", 600.0),
    ("exactly one page-length", HOUR),
    ("a second longer than one page-length", HOUR + 1.0),
    ("six hours", 6.0 * HOUR),
    ("the widest span the read serves", 24.0 * HOUR),
];

/// Store one trace per entry of [`RECORDED_BEFORE`] that `span` covers, plus one
/// the window excludes, and answer the ids the query must report in the order it
/// must report them: newest first.
///
/// The excluded one starts a minute before the window's own `StartTime`, so each
/// case asserts the window's bounds still select as well as that its span does
/// not hide what they select.
async fn seed(xray: &Xray, case: &str, end: f64, span: f64) -> Vec<String> {
    // Each trace the span covers, and then the one it excludes: what the window
    // holds, in the order the query must report it.
    let mut placed: Vec<(f64, bool)> = RECORDED_BEFORE
        .iter()
        .filter(|before| **before < span)
        .map(|before| (end - before, true))
        .collect();
    placed.push((end - span - 60.0, false));

    let mut due: Vec<String> = Vec::new();
    for (index, (at, inside)) in placed.iter().enumerate() {
        let n = u32::try_from(index + 1).expect("the case is small");
        let id = trace_id(n);
        let put = xray
            .put_segments(&[
                root_document(&format!("{n:016x}"), &id, SERVICE, *at, Some(at + 0.25)).to_string(),
            ])
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: seeding {id} at {at} must be accepted, got {put:?}"
        );
        if *inside {
            due.push(id);
        }
    }
    due
}

/// RULE: a trace recorded inside the last page-length before `EndTime` is on the
/// first page of the query whatever the window's span and wherever its bounds
/// fall on the absolute hour grid — the read-after-write shape a client uses to
/// find a segment it has just submitted.
#[tokio::test]
async fn a_recent_trace_is_on_the_first_page_of_a_window_of_any_span() {
    for (placement, offset) in END_OFFSETS {
        for (width, span) in SPANS {
            let case = format!("{width}, {placement}");
            let xray = Xray::new();
            let end = ALIGNED + offset;
            let start = end - span;
            let due = seed(&xray, &case, end, span).await;

            // Both legs of the same query: a client that narrows to the service
            // it published under, and one that narrows nothing. Which traces are
            // REPORTED is the filter's business; which part of the window a page
            // reads is not.
            for (leg, filter) in [
                ("filtered to the publisher", Some(format!("service(\"{SERVICE}\")"))),
                ("unfiltered", None),
            ] {
                let leg = format!("{case}, {leg}");
                let answered = xray
                    .query_summaries(start, end, filter.as_deref(), None)
                    .await;
                assert_eq!(
                    answered.status, 200,
                    "case {leg:?}: the window [{start}, {end}) must be answered, got {answered:?}"
                );
                assert_eq!(
                    reported(&answered),
                    due,
                    "case {leg:?}: expected the traces recorded just before {end} on the first \
                     page, newest first, got {:?}",
                    reported(&answered)
                );
                // The count is of the traces the WINDOW holds, so the one seeded
                // before its `StartTime` is no part of this query.
                let held = i64::try_from(due.len()).expect("the case is small");
                assert_eq!(
                    answered.get("TracesProcessedCount").as_i64(),
                    Some(held),
                    "case {leg:?}: the window holds {held} traces, got {answered:?}"
                );
                // A token is due only while the window reaches back past the
                // stretch it ends in, so a window no longer than one page-length
                // is complete in this one answer.
                assert_eq!(
                    next_token(&answered).is_some(),
                    span > HOUR,
                    "case {leg:?}: a token is due only while an earlier stretch of the window \
                     remains, got {answered:?}"
                );
                // And the label still lies inside the window the request named.
                let at = answered.get("ApproximateTime").as_f64();
                assert!(
                    at.is_some_and(|at| at >= start && at < end),
                    "case {leg:?}: the page must be labelled inside [{start}, {end}), got {at:?}"
                );
            }
        }
    }
}

/// RULE: the span the read publishes is the widest it serves — a window at that
/// span is answered and still reports what it holds, and any wider one is refused
/// as an invalid request in the bound's own fixed sentence.
///
/// The rows differ along how the span relates to that bound: a minute short of
/// it, exactly it, a second over, a minute over, and twice it.
#[tokio::test]
async fn a_span_wider_than_the_published_bound_is_refused_in_its_own_sentence() {
    assert_eq!(
        MAX_TRACE_SUMMARIES_WINDOW_HOURS, 24,
        "the sentence this suite asserts names the bound the read publishes"
    );
    #[allow(clippy::cast_precision_loss)]
    let bound = MAX_TRACE_SUMMARIES_WINDOW_HOURS as f64 * HOUR;

    let rows: [(&str, f64); 5] = [
        ("a minute short of the bound", bound - 60.0),
        ("exactly the bound", bound),
        ("a second past the bound", bound + 1.0),
        ("a minute past the bound", bound + 60.0),
        ("twice the bound", 2.0 * bound),
    ];

    for (label, span) in rows {
        // The window ends half a minute past an hour boundary, the placement that
        // puts the trace it holds on the far side of that boundary.
        let xray = Xray::new();
        let end = ALIGNED + 30.0;
        let start = end - span;
        let due = seed(&xray, label, end, span).await;

        let answered = xray
            .query_summaries(start, end, Some(&format!("service(\"{SERVICE}\")")), None)
            .await;
        if span <= bound {
            assert_eq!(
                answered.status, 200,
                "case {label:?}: a span the read serves must be answered, got {answered:?}"
            );
            assert_eq!(
                reported(&answered),
                due,
                "case {label:?}: a served span must still report what the window holds, got {:?}",
                reported(&answered)
            );
        } else {
            assert_eq!(
                (
                    answered.status,
                    answered.error_type.as_deref(),
                    answered.message()
                ),
                (400, Some("InvalidRequestException"), Some(TOO_LONG)),
                "case {label:?}: a span wider than the bound must be refused naming it, got \
                 {answered:?}"
            );
        }
    }
}

/// RULE, at the invariant it rests on: the same read-after-write query answers
/// the same way wherever the clock's hour boundary falls inside it, so what a
/// client reads back does not depend on the minute it asked in.
#[tokio::test]
async fn the_hour_boundary_inside_a_window_moves_nothing_it_answers() {
    let span = 24.0 * HOUR;
    let mut answers: Vec<(String, Vec<String>, bool)> = Vec::new();
    for (placement, offset) in END_OFFSETS {
        let xray = Xray::new();
        let end = ALIGNED + offset;
        let due = seed(&xray, placement, end, span).await;
        let answered = xray.summaries(end - span, end, None).await;
        assert_eq!(
            answered.status, 200,
            "case {placement:?}: the window must be answered, got {answered:?}"
        );
        assert_eq!(
            reported(&answered),
            due,
            "case {placement:?}: the day-wide window must report the traces recorded just before \
             its end, got {answered:?}"
        );
        // Labelled on the clock's own hour grid, which is what the boundary
        // decides — and still inside the window asked about.
        let at = answered
            .get("ApproximateTime")
            .as_f64()
            .unwrap_or_else(|| panic!("case {placement:?}: a page reports an instant"));
        assert!(
            close(at % HOUR, 0.0) && at >= end - span && at < end,
            "case {placement:?}: the page must be labelled on an hour boundary inside the window, \
             got {at}"
        );
        answers.push((
            placement.to_string(),
            reported(&answered),
            next_token(&answered).is_some(),
        ));
    }
    let (first, due, token) = answers
        .first()
        .cloned()
        .expect("the sweep asks about at least one placement");
    for (placement, served, paged) in &answers {
        assert_eq!(
            (served, paged),
            (&due, &token),
            "case {placement:?}: the identical query must answer as it does at {first:?}, got \
             {served:?} with a token: {paged}"
        );
    }
}
