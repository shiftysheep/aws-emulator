// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the instants a time-ranged read STATES: the window it was asked
//! for, reported back in the documented wire form.
//!
//! The rule under test: a read serves the period it was given — it reports `StartTime` and
//! `EndTime` as the epoch-seconds number the members document, for the instants the request
//! carried, whichever documented form they arrived in (the RFC-3339 `date-time` a query string
//! carries, the epoch seconds a JSON body carries). The instants a read states are therefore
//! the request's own, and a read that states none is a read that was refused: the refusal
//! carries one fixed sentence and no instant at all, which the sibling suite
//! (`period_ordering_refusal`) pins.
//!
//! The rows are that suite's — instants across the calendar, a leap day, two before the epoch
//! and one carrying a sub-second part — driven here in the order that makes the period run
//! forwards, so one table covers both what a served read states and what a refused one does
//! not.

use serde_json::json;

use crate::period_ordering_refusal::{call, cases, query_value, router, service_entity};

/// A period that runs forwards is served, whatever calendar date its bounds fall on, and the
/// window it reports is the one the request named — to the sub-second part the caller sent.
#[tokio::test]
async fn a_served_read_states_the_instants_it_was_given() {
    let router = router();
    let entity = service_entity("checkout");
    for served in cases() {
        // The rows are refused periods, so the bounds are swapped to make each run forwards —
        // except for the row whose bounds share a second, where only the sub-second part
        // orders them.
        let case = format!("GetService with {} reversed", served.case);
        let uri = format!(
            "/service?StartTime={}&EndTime={}",
            query_value(&served.end),
            query_value(&served.start)
        );
        let (status, answer) = call(
            &router,
            "POST",
            &uri,
            Some(json!({ "KeyAttributes": entity })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {answer:?}"
        );
        assert_eq!(
            answer["StartTime"].as_f64(),
            Some(served.end.seconds),
            "case {case:?}: expected the requested StartTime back, got {:?}",
            answer["StartTime"]
        );
        assert_eq!(
            answer["EndTime"].as_f64(),
            Some(served.start.seconds),
            "case {case:?}: expected the requested EndTime back, got {:?}",
            answer["EndTime"]
        );
    }
}

/// The same window, stated by a read that takes the period in the JSON BODY: the form the
/// instants arrived in does not change the instants the answer states.
#[tokio::test]
async fn a_body_bound_period_is_stated_as_the_request_sent_it() {
    let router = router();
    let entity = service_entity("checkout");
    for served in cases() {
        let case = format!("ListEntityEvents with {} reversed", served.case);
        let body = json!({
            "Entity": entity,
            "StartTime": served.end.seconds,
            "EndTime": served.start.seconds,
        });
        let (status, answer) = call(&router, "POST", "/events", Some(body)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {answer:?}"
        );
        assert_eq!(
            answer["StartTime"].as_f64(),
            Some(served.end.seconds),
            "case {case:?}: expected the requested StartTime back, got {:?}",
            answer["StartTime"]
        );
        assert_eq!(
            answer["EndTime"].as_f64(),
            Some(served.start.seconds),
            "case {case:?}: expected the requested EndTime back, got {:?}",
            answer["EndTime"]
        );
    }
}
