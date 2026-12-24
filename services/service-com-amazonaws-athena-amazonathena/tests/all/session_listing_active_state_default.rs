// SPDX-License-Identifier: CC0-1.0

//! WHICH sessions of a workgroup `ListSessions` reports, driven end to end over the same
//! router the emulator boots.
//!
//! THE RULE UNDER TEST: "Lists the sessions in a workgroup that are in an active state like
//! CREATING, CREATED, IDLE, or BUSY" — a listing that names no `ListSessionsInput$StateFilter`
//! reports the workgroup's sessions in an ACTIVE state and no other, so a session shutting
//! down and one whose resources are gone have left it; a listing that NAMES a state reports
//! the workgroup's sessions in that state alone, the states a session ends in among them.
//!
//! The rule is asserted over a TABLE whose rows are the states this service's own lifecycle
//! puts a session in — acquiring its resources, able to accept a calculation, processing one,
//! shutting down, and shut down — the first three active and the last two not. The catalog of
//! states is the modelled `SessionState` enumeration, which
//! `smithy_query(query="shape",shape="com.amazonaws.athena#SessionState")` lists; `CREATED`,
//! `DEGRADED` and `FAILED` follow from outcomes nothing in this service produces, so no row
//! can seed them.
//!
//! Nothing here waits out a span on the wall clock: a session that must sit at a given point
//! of its lifecycle is SEEDED with the instants that put it there, and every call under test
//! is made over the wire.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    self, CalculationRecord, SessionRecord, ACTIVE_SESSION_STATES, PYSPARK_ENGINE_VERSION,
    SESSION_STATE_BUSY, SESSION_STATE_CREATING, SESSION_STATE_IDLE, SESSION_STATE_TERMINATED,
    SESSION_STATE_TERMINATING,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, engine_and_router};

/// The Spark enabled workgroup every session below runs in.
const WORK_GROUP: &str = "spark-listing-states";

/// A second Spark workgroup of the same account, so what a listing reports is the addressed
/// workgroup's sessions rather than the account's.
const OTHER_WORK_GROUP: &str = "spark-listing-states-elsewhere";

/// The execution role a Spark workgroup reaches a caller's resources through, inside the
/// modelled `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where those workgroups write, which is the working directory a session started in one runs
/// under.
const OUTPUT_LOCATION: &str = "s3://athena-results/session-listing-states/";

/// A span long enough that a record seeded with it is past every span this emulator owes — or,
/// used the other way, nowhere near due — for as long as any test run takes.
const WELL_PAST_ANY_RUN: Duration = Duration::from_secs(3_600);

/// How long ago a calculation whose run has reported NOTHING is seeded as submitted: past the
/// span a calculation is CREATED for ([`state::CALCULATION_CREATED`]) and far inside the span a
/// run of it could still report ([`state::CALCULATION_RUN_REPORT_CEILING`]), so the record is
/// work in flight for as long as any test run takes.
const SUBMITTED_WHILE_IN_FLIGHT: Duration =
    state::CALCULATION_CREATED.saturating_add(Duration::from_millis(500));

/// Create one Spark enabled workgroup the sessions below run in.
async fn given_spark_work_group(router: &MultiServiceRouter, name: &str) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": name,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": EXECUTION_ROLE,
                "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION }
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup {name} must be created, got {status} with {created:?}"
    );
}

/// Seed one session of `work_group` sitting at the state `state` names, and hand back its
/// `SessionId`.
///
/// Seeding the stored INSTANTS is what puts a session at an exact point of its lifecycle
/// without waiting out the spans this emulator owes. The seed is checked against the state the
/// store itself composes for the record, so a mis-seeded row cannot pass by accident.
fn given_session(engine: &engine::InMemoryEngine, work_group: &str, state: &str) -> String {
    let id = state::new_session_id(None);
    let now = SystemTime::now();
    let long_ago = now
        .checked_sub(WELL_PAST_ANY_RUN)
        .expect("an instant this far back exists");
    let mut record = SessionRecord::started(id.clone(), work_group.to_string(), None, long_ago);
    match state {
        // Resources not acquired for another hour, so the session stays acquiring them
        // however long the row takes.
        SESSION_STATE_CREATING => {
            record.created_at = now;
            record.resources_due_at = now
                .checked_add(WELL_PAST_ANY_RUN)
                .expect("an instant this far ahead exists");
        }
        SESSION_STATE_IDLE | SESSION_STATE_BUSY => {}
        SESSION_STATE_TERMINATING => record.terminate(now),
        SESSION_STATE_TERMINATED => record.terminate(long_ago),
        other => panic!("a session cannot be seeded in the state {other:?}"),
    }
    let store = state::service_state(engine).expect("this service's state");
    store.lock().sessions.insert(record);
    // A session is BUSY exactly while work submitted into it has not settled, so the row that
    // wants that state seeds a calculation of this session that is still in flight.
    if state == SESSION_STATE_BUSY {
        let calculation = CalculationRecord::submitted(
            state::new_calculation_execution_id(),
            id.clone(),
            work_group.to_string(),
            "print('seeded')".to_string(),
            now.checked_sub(SUBMITTED_WHILE_IN_FLIGHT)
                .expect("an instant this far back exists"),
        );
        store.lock().calculations.insert(calculation, None);
    }
    let seeded = {
        let store = store.lock();
        let held = store
            .sessions
            .sessions_in(work_group)
            .into_iter()
            .find(|held| held.id == id)
            .map(|held| store.session_state_at(held, SystemTime::now()));
        held.expect("the seeded session is held by its workgroup")
    };
    assert_eq!(
        seeded, state,
        "a session seeded as {state:?} must report that state, got {seeded:?}"
    );
    id
}

/// The sessions `ListSessions` reports for `work_group`, by `(SessionId, State)`, narrowed by
/// `state_filter` where the request carries one.
async fn listed(
    router: &MultiServiceRouter,
    case: &str,
    work_group: &str,
    state_filter: Option<&str>,
) -> Vec<(String, String)> {
    let mut request = json!({ "WorkGroup": work_group, "MaxResults": 100 });
    if let (Some(members), Some(filter)) = (request.as_object_mut(), state_filter) {
        members.insert("StateFilter".to_string(), json!(filter));
    }
    let (status, body) = call(router, "ListSessions", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSessions({request}) must answer 200, got {status} with {body:?}"
    );
    summaries(&body)
        .iter()
        .map(|summary| {
            (
                summary["SessionId"]
                    .as_str()
                    .unwrap_or("<no SessionId>")
                    .to_string(),
                summary["Status"]["State"]
                    .as_str()
                    .unwrap_or("<no State>")
                    .to_string(),
            )
        })
        .collect()
}

/// The `Sessions` of one listing answer.
fn summaries(body: &Value) -> Vec<Value> {
    body["Sessions"].as_array().cloned().unwrap_or_default()
}

/// The state a listing reports for `session_id`, or `None` where it does not hold it at all.
fn state_of(listed: &[(String, String)], session_id: &str) -> Option<String> {
    listed
        .iter()
        .find(|(id, _)| id == session_id)
        .map(|(_, state)| state.clone())
}

/// The table: every state this service's own session lifecycle produces, with whether it is
/// one of the ACTIVE states the listing's own documentation names.
fn state_rows() -> [(&'static str, &'static str); 5] {
    [
        (
            "a session still acquiring its resources",
            SESSION_STATE_CREATING,
        ),
        ("a session able to accept a calculation", SESSION_STATE_IDLE),
        ("a session processing a calculation", SESSION_STATE_BUSY),
        ("a session shutting down", SESSION_STATE_TERMINATING),
        (
            "a session whose resources are gone",
            SESSION_STATE_TERMINATED,
        ),
    ]
}

/// RULE: a listing that names no state reports the workgroup's sessions in an ACTIVE state and
/// no other, while a listing that names a state reports the sessions in that state alone —
/// whether or not that state is an active one.
#[tokio::test]
async fn an_unfiltered_listing_reports_the_workgroups_active_sessions_only() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router, WORK_GROUP).await;

    for (case, seeded) in state_rows() {
        let session_id = given_session(&engine, WORK_GROUP, seeded);
        let active = ACTIVE_SESSION_STATES.contains(&seeded);

        let unfiltered = listed(&router, case, WORK_GROUP, None).await;
        assert_eq!(
            state_of(&unfiltered, &session_id).as_deref(),
            active.then_some(seeded),
            "case {case:?}: a listing naming no state reports a session in {seeded:?} only \
             while that is an active state, got {unfiltered:?}"
        );

        // The same session IS reported by a listing that names the state it is in, so what the
        // default leaves out is reachable rather than lost.
        let filtered = listed(&router, case, WORK_GROUP, Some(seeded)).await;
        assert_eq!(
            state_of(&filtered, &session_id).as_deref(),
            Some(seeded),
            "case {case:?}: a listing filtered on {seeded:?} must report this session, got \
             {filtered:?}"
        );

        // And a listing filtered on a state it is NOT in reports it not at all, so the filter
        // selects on the state the entries themselves carry.
        for (other_case, other) in state_rows() {
            if other == seeded {
                continue;
            }
            let narrowed = listed(&router, case, WORK_GROUP, Some(other)).await;
            assert_eq!(
                state_of(&narrowed, &session_id),
                None,
                "case {case:?}: a listing filtered on {other:?} must not report a session in \
                 {seeded:?} ({other_case}), got {narrowed:?}"
            );
        }
    }
}

/// RULE, with every state standing side by side in one workgroup: the unfiltered listing is
/// exactly the workgroup's active sessions, each under the state a read of it reports, and the
/// sessions of another workgroup are reported by neither.
#[tokio::test]
async fn one_workgroups_listing_is_its_own_active_sessions() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router, WORK_GROUP).await;
    given_spark_work_group(&router, OTHER_WORK_GROUP).await;

    let mut expected_active: Vec<String> = Vec::new();
    let mut ended: Vec<String> = Vec::new();
    for (_, seeded) in state_rows() {
        let here = given_session(&engine, WORK_GROUP, seeded);
        // A session of ANOTHER workgroup at the same point of its lifecycle.
        given_session(&engine, OTHER_WORK_GROUP, seeded);
        if ACTIVE_SESSION_STATES.contains(&seeded) {
            expected_active.push(here);
        } else {
            ended.push(here);
        }
    }

    let case = "every state side by side in one workgroup";
    let unfiltered = listed(&router, case, WORK_GROUP, None).await;
    let mut reported: Vec<String> = unfiltered.iter().map(|(id, _)| id.clone()).collect();
    reported.sort();
    let mut wanted = expected_active.clone();
    wanted.sort();
    assert_eq!(
        reported, wanted,
        "case {case:?}: expected exactly this workgroup's active sessions, got {unfiltered:?}"
    );
    for (id, listed_state) in &unfiltered {
        let (status, read) = call(&router, "GetSession", &json!({ "SessionId": id })).await;
        assert_eq!(
            (status, read["Status"]["State"].as_str()),
            (200, Some(listed_state.as_str())),
            "case {case:?}: the listing and a read of {id} must agree, got {status} with \
             {read:?}"
        );
    }
    for id in &ended {
        assert_eq!(
            state_of(&unfiltered, id),
            None,
            "case {case:?}: the session {id} is no longer running, so the listing leaves it \
             out, got {unfiltered:?}"
        );
        // It is still READ, so leaving the listing is the listing's own filter rather than the
        // session being gone.
        let (status, read) = call(&router, "GetSession", &json!({ "SessionId": id })).await;
        assert_eq!(
            (status, read["SessionId"].as_str()),
            (200, Some(id.as_str())),
            "case {case:?}: a read must still resolve {id}, got {status} with {read:?}"
        );
    }

    // A listing READS: asking twice reports the same sessions, so the filter moves nothing on.
    let again = listed(&router, case, WORK_GROUP, None).await;
    assert_eq!(
        again, unfiltered,
        "case {case:?}: a second listing must report what the first did, got {again:?}"
    );
}

/// RULE: the page a listing hands out is cut from the sessions it reports, so paging an
/// unfiltered listing walks the workgroup's active sessions and nothing else.
#[tokio::test]
async fn paging_an_unfiltered_listing_walks_the_active_sessions() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router, WORK_GROUP).await;

    let mut active: Vec<String> = Vec::new();
    for (_, seeded) in state_rows() {
        let id = given_session(&engine, WORK_GROUP, seeded);
        if ACTIVE_SESSION_STATES.contains(&seeded) {
            active.push(id);
        }
    }

    // The rows differ along the page size: one session at a time, two, and a page wider than
    // the set of active sessions.
    for page_size in [1_i64, 2, 10] {
        let case = format!("an unfiltered listing paged {page_size} at a time");
        let mut walked: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut request = json!({ "WorkGroup": WORK_GROUP, "MaxResults": page_size });
            if let (Some(members), Some(token)) = (request.as_object_mut(), next.as_deref()) {
                members.insert("NextToken".to_string(), json!(token));
            }
            let (status, body) = call(&router, "ListSessions", &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListSessions({request}) must answer 200, got {status} with \
                 {body:?}"
            );
            let page = summaries(&body);
            assert!(
                page.len() <= usize::try_from(page_size).unwrap_or_default(),
                "case {case:?}: a page carries at most {page_size} sessions, got {page:?}"
            );
            for summary in &page {
                let state = summary["Status"]["State"].as_str().unwrap_or("<no State>");
                assert!(
                    ACTIVE_SESSION_STATES.contains(&state),
                    "case {case:?}: every page of an unfiltered listing carries active \
                     sessions only, got {state:?} in {summary:?}"
                );
                walked.push(
                    summary["SessionId"]
                        .as_str()
                        .unwrap_or("<no SessionId>")
                        .to_string(),
                );
            }
            match body["NextToken"].as_str() {
                Some(token) => next = Some(token.to_string()),
                None => break,
            }
        }
        walked.sort();
        let mut wanted = active.clone();
        wanted.sort();
        assert_eq!(
            walked, wanted,
            "case {case:?}: paging must walk exactly the workgroup's active sessions"
        );
    }
}
