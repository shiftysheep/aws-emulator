// SPDX-License-Identifier: CC0-1.0

//! The ROSTER a workgroup's session listing answers with, driven end to end over the same
//! router the emulator boots, so every assertion is about what an SDK client observes.
//!
//! THE RULE UNDER TEST: `ListSessions` "lists the sessions in a workgroup that are in an active
//! state like CREATING, CREATED, IDLE, or BUSY", so a request that names no `StateFilter`
//! reports exactly the workgroup's sessions whose state is one of those active states — a
//! session that is shutting down, one whose resources are gone and one that is unhealthy are
//! not members of it, whatever ended them. `ListSessionsInput$StateFilter` is "a filter for a
//! specific session state", so a request that names one reports exactly the sessions in THAT
//! state, which is the only way an ended session is listed. A page and the continuation token
//! it hands back are cut from whichever of those two sets the request selected. A notebook's
//! own roster (`ListNotebookSessions`) is not a state-filtered view and keeps every session
//! the notebook has held.
//!
//! Each rule is asserted over a TABLE rather than one request: the rows differ along the state
//! the session is in, along what put it there (a caller's terminate, the idle window running
//! out, work in flight, resources not acquired yet), along the workgroup it runs in and along
//! the page size the request asks for.
//!
//! Nothing here waits on the wall clock: a session that must sit at a point of its lifecycle is
//! seeded with the instants that put it there, and the one state no stored instant holds a
//! session in for a whole run — a shutdown whose span is still running — is asserted only on
//! what holds whichever side of that span the clock is on.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::ops::types::SESSION_STATE_VALUES;
use service_com_amazonaws_athena_amazonathena::state::{
    self, CalculationRecord, SessionRecord, ACTIVE_SESSION_STATES, NOTEBOOK_TYPE_IPYNB,
    PYSPARK_ENGINE_VERSION, SESSION_STATE_BUSY, SESSION_STATE_CREATING, SESSION_STATE_IDLE,
    SESSION_STATE_TERMINATED, SESSION_STATE_TERMINATING,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, engine_and_router};

/// The Spark enabled workgroup the sessions below run in.
const WORK_GROUP: &str = "spark-active-roster";

/// A second Spark enabled workgroup of the same account, holding sessions no listing under
/// test addresses.
const OTHER_WORK_GROUP: &str = "spark-active-roster-elsewhere";

/// The execution role a Spark workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkRoster";

/// Where that workgroup writes its results.
const OUTPUT_LOCATION: &str = "s3://athena-results/active-roster/";

/// A span long enough that a record seeded with it is past every span this emulator owes — or,
/// used the other way, nowhere near due — for as long as any test run takes, so no assertion
/// here depends on how fast the host runs.
const WELL_PAST_ANY_RUN: Duration = Duration::from_secs(3_600);

/// How long ago a calculation whose run has reported NOTHING is seeded as submitted: past the
/// span a calculation is CREATED for ([`state::CALCULATION_CREATED`]) and far inside the span a
/// run of it could still report ([`state::CALCULATION_RUN_REPORT_CEILING`]), so the record is
/// work in flight for as long as any test run takes.
const SUBMITTED_WHILE_IN_FLIGHT: Duration =
    state::CALCULATION_CREATED.saturating_add(Duration::from_millis(500));

/// The shortest idle window a start may ask for: the floor of the modelled `@range` (1 to 480)
/// on `StartSessionRequest$SessionIdleTimeoutInMinutes`, which is what a row that needs the
/// window to have run out long ago configures.
const SHORTEST_IDLE_TIMEOUT_MINUTES: i32 = 1;

/// Where in its lifecycle a seeded session sits.
#[derive(Clone, Copy, Debug)]
enum Seeded {
    /// Started now, with its resources not due for another hour: still acquiring them.
    AcquiringResources,
    /// Started long ago with nothing submitted into it and its window far from running out.
    Idle,
    /// The same session with a calculation on it that has reported no outcome, so it is
    /// processing another task for the whole run.
    Occupied,
    /// Asked to shut down just now: shutting down until that span is complete, and ended
    /// after it.
    AskedToShutDown,
    /// Asked to shut down long ago, so the shutdown is long complete.
    ShutDownOnRequest,
    /// Started long ago under the shortest idle window, so the clock reclaimed it with nobody
    /// asking.
    ReclaimedWhenIdle,
}

impl Seeded {
    /// The states this seed can have the session in for the whole of a run.
    ///
    /// One state for every row but the shutdown a caller just asked for: the span a shutdown
    /// takes is deliberately short, so that row is shutting down or already ended depending on
    /// how much of the span the clock has spent — and both of those are states an active
    /// roster excludes, which is what the row is for.
    fn states(self) -> &'static [&'static str] {
        match self {
            Self::AcquiringResources => &[SESSION_STATE_CREATING],
            Self::Idle => &[SESSION_STATE_IDLE],
            Self::Occupied => &[SESSION_STATE_BUSY],
            Self::AskedToShutDown => &[SESSION_STATE_TERMINATING, SESSION_STATE_TERMINATED],
            Self::ShutDownOnRequest | Self::ReclaimedWhenIdle => &[SESSION_STATE_TERMINATED],
        }
    }

    /// Whether a session this seed placed is ACTIVE, which is what an unfiltered listing
    /// reports.
    fn active(self) -> bool {
        self.states()
            .iter()
            .all(|state| ACTIVE_SESSION_STATES.contains(state))
    }
}

/// The table: one session at each point of its lifecycle this service's own instants put a
/// session at, the two causes of a shutdown among them.
fn session_rows() -> Vec<(&'static str, Seeded)> {
    vec![
        (
            "a session still acquiring its resources",
            Seeded::AcquiringResources,
        ),
        ("an idle session", Seeded::Idle),
        ("a session processing a calculation", Seeded::Occupied),
        (
            "a session a caller has just asked to shut down",
            Seeded::AskedToShutDown,
        ),
        (
            "a session whose requested shutdown is long complete",
            Seeded::ShutDownOnRequest,
        ),
        (
            "a session the idle window reclaimed with nobody asking",
            Seeded::ReclaimedWhenIdle,
        ),
    ]
}

/// The rows whose state no span of the clock can change mid-run: every row but the one whose
/// shutdown span is still running.
fn settled_rows() -> Vec<(&'static str, Seeded)> {
    session_rows()
        .into_iter()
        .filter(|(_, row)| row.states().len() == 1)
        .collect()
}

/// Create one Spark enabled workgroup: a PySpark engine version, an execution role and an
/// output location, which is the workgroup Athena documents sessions run in.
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

/// Import an ipynb notebook called `name` into the Spark workgroup and hand back the
/// `NotebookId` it minted.
async fn given_notebook(router: &MultiServiceRouter, name: &str) -> String {
    let (status, imported) = call(
        router,
        "ImportNotebook",
        &json!({
            "WorkGroup": WORK_GROUP,
            "Name": name,
            "Type": NOTEBOOK_TYPE_IPYNB,
            "Payload": "{\"cells\": []}",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the notebook {name} must be imported, got {status} with {imported:?}"
    );
    imported["NotebookId"]
        .as_str()
        .unwrap_or_else(|| panic!("an import must answer with a NotebookId, got {imported:?}"))
        .to_string()
}

/// Seed one calculation of `session_id` that is still processing.
///
/// A calculation that has reported no outcome has not reached a terminal state while a run of
/// it could still report ([`SUBMITTED_WHILE_IN_FLIGHT`]), so the session it was submitted into
/// is occupied for the whole run.
fn given_calculation_in_flight(
    engine: &engine::InMemoryEngine,
    work_group: &str,
    session_id: &str,
) {
    let submitted_at = SystemTime::now()
        .checked_sub(SUBMITTED_WHILE_IN_FLIGHT)
        .expect("an instant this far back exists");
    let record = CalculationRecord::submitted(
        state::new_calculation_execution_id(),
        session_id.to_string(),
        work_group.to_string(),
        "print('occupying the session')".to_string(),
        submitted_at,
    );
    let store = state::service_state(engine).expect("this service's state");
    store.lock().calculations.insert(record, None);
}

/// Seed one session of `work_group` — of the notebook `notebook_id` where it names one — at the
/// point of its lifecycle `seeded` describes, and hand back its `SessionId`.
///
/// Seeding the stored INSTANTS is what places a session at an exact point of its lifecycle
/// without waiting for the spans this emulator owes; every call under test is made over the
/// wire. The seed is checked against the state this service composes for the session, so a
/// mis-seeded row cannot pass by accident.
fn given_session(
    engine: &engine::InMemoryEngine,
    work_group: &str,
    notebook_id: Option<&str>,
    seeded: Seeded,
) -> String {
    let now = SystemTime::now();
    let long_ago = now
        .checked_sub(WELL_PAST_ANY_RUN)
        .expect("an instant this far back exists");
    let id = state::new_session_id(None);
    let mut record = SessionRecord::started(
        id.clone(),
        work_group.to_string(),
        notebook_id.map(str::to_string),
        long_ago,
    );
    match seeded {
        Seeded::AcquiringResources => {
            record.created_at = now;
            record.resources_due_at = now
                .checked_add(WELL_PAST_ANY_RUN)
                .expect("an instant this far ahead exists");
        }
        Seeded::Idle | Seeded::Occupied => {}
        Seeded::AskedToShutDown => record.terminate(now),
        Seeded::ShutDownOnRequest => record.terminate(long_ago),
        Seeded::ReclaimedWhenIdle => {
            record.configuration.session_idle_timeout_in_minutes =
                Some(SHORTEST_IDLE_TIMEOUT_MINUTES);
        }
    }
    let store = state::service_state(engine).expect("this service's state");
    store.lock().sessions.insert(record);
    if matches!(seeded, Seeded::Occupied) {
        given_calculation_in_flight(engine, work_group, &id);
    }
    let held = store.lock();
    let session = held
        .sessions
        .session(&id)
        .expect("the session just seeded is held");
    let state = held.session_state_at(session, SystemTime::now());
    assert!(
        seeded.states().contains(&state),
        "a session seeded as {seeded:?} must be in one of {:?}, got {state:?}",
        seeded.states()
    );
    id
}

/// Seed `rows` into `work_group`, in the order given, and hand back each row's case, session id
/// and seed.
fn given_sessions(
    engine: &engine::InMemoryEngine,
    work_group: &str,
    rows: &[(&'static str, Seeded)],
) -> Vec<(&'static str, String, Seeded)> {
    rows.iter()
        .map(|(case, row)| (*case, given_session(engine, work_group, None, *row), *row))
        .collect()
}

/// The session ids of `seeded` an unfiltered listing must report, in the order it must report
/// them: the ACTIVE ones, newest first ("Newer sessions are listed first; older sessions are
/// listed later"), which is the reverse of the order they were started in.
fn expected_active(seeded: &[(&'static str, String, Seeded)]) -> Vec<String> {
    seeded
        .iter()
        .rev()
        .filter(|(_, _, row)| row.active())
        .map(|(_, id, _)| id.clone())
        .collect()
}

/// One page of a session listing: the `(SessionId, Status.State)` pairs it reported, in the
/// order it reported them, and the continuation token it handed back.
async fn page(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
) -> (Vec<(String, String)>, Option<String>) {
    let (status, listed) = call(router, "ListSessions", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSessions({request}) must answer 200, got {status} with {listed:?}"
    );
    let sessions = listed["Sessions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            (
                summary["SessionId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: every summary names its session, got {listed:?}")
                    })
                    .to_string(),
                summary["Status"]["State"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: every summary carries a state, got {listed:?}")
                    })
                    .to_string(),
            )
        })
        .collect();
    (
        sessions,
        listed["NextToken"].as_str().map(str::to_string),
    )
}

/// Every session the listing of `work_group` reports under `state_filter`, in the order it
/// reports them, following every continuation token it hands back.
async fn listed_sessions(
    router: &MultiServiceRouter,
    case: &str,
    work_group: &str,
    state_filter: Option<&str>,
) -> Vec<(String, String)> {
    let mut request = json!({ "WorkGroup": work_group, "MaxResults": 100 });
    if let Some(filter) = state_filter {
        request["StateFilter"] = json!(filter);
    }
    let mut walked = Vec::new();
    loop {
        let (reported, token) = page(router, case, &request).await;
        walked.extend(reported);
        match token {
            Some(token) => request["NextToken"] = json!(token),
            None => return walked,
        }
    }
}

/// The ids of what [`listed_sessions`] reported.
fn ids(listed: &[(String, String)]) -> Vec<String> {
    listed.iter().map(|(id, _)| id.clone()).collect()
}

/// The `SessionState` `GetSessionStatus` reports for `session_id`.
async fn reported_state(router: &MultiServiceRouter, case: &str, session_id: &str) -> String {
    let (status, read) = call(
        router,
        "GetSessionStatus",
        &json!({ "SessionId": session_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSessionStatus({session_id}) must answer 200, got {status} with \
         {read:?}"
    );
    read["Status"]["State"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a status read reports a state, got {read:?}"))
        .to_string()
}

/// RULE: a listing that names no state reports exactly the workgroup's sessions in an ACTIVE
/// state, newest first — so a session that has ended, is ending or is unhealthy is no member of
/// it, however it got there — and each one is reported under the state its own reads report.
#[tokio::test]
async fn an_unfiltered_listing_reports_exactly_the_workgroups_active_sessions() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router, WORK_GROUP).await;
    given_spark_work_group(&router, OTHER_WORK_GROUP).await;

    let rows = session_rows();
    let seeded = given_sessions(&engine, WORK_GROUP, &rows);
    // A session at each of those points in ANOTHER workgroup of the same account, so what the
    // listing reports is this workgroup's roster rather than the account's.
    let elsewhere: Vec<String> = given_sessions(&engine, OTHER_WORK_GROUP, &rows)
        .into_iter()
        .map(|(_, id, _)| id)
        .collect();

    let case = "a listing that names no state";
    let listed = listed_sessions(&router, case, WORK_GROUP, None).await;
    assert_eq!(
        ids(&listed),
        expected_active(&seeded),
        "case {case:?}: expected the workgroup's active sessions newest first, got {listed:?}"
    );

    for (row_case, id, row) in &seeded {
        let reported = listed.iter().find(|(listed_id, _)| listed_id == id);
        assert_eq!(
            reported.is_some(),
            row.active(),
            "case {row_case:?}: expected the unfiltered listing to report {id} only while it is \
             active (active={}), got {reported:?}",
            row.active()
        );
        if let Some((_, state)) = reported {
            // The state the listing reports is one of the active states, and it is the state a
            // read of that one session reports, so a client cannot see one state in the listing
            // and another in the read.
            assert!(
                ACTIVE_SESSION_STATES.contains(&state.as_str()),
                "case {row_case:?}: expected a listed state among {ACTIVE_SESSION_STATES:?}, got \
                 {state:?}"
            );
            assert_eq!(
                state,
                &reported_state(&router, row_case, id).await,
                "case {row_case:?}: the listing and a status read must agree about {id}"
            );
        }
    }
    for id in &elsewhere {
        assert!(
            !ids(&listed).contains(id),
            "case {case:?}: another workgroup's session {id} is no member of this listing, got \
             {listed:?}"
        );
    }
}

/// RULE: a listing that names a state reports exactly the workgroup's sessions in THAT state —
/// so an ended session is reported under the state it ended in, and a state this service never
/// puts a session in reports none at all — and every session the workgroup holds is reported
/// under the one state it is in.
#[tokio::test]
async fn a_state_filter_selects_exactly_the_sessions_in_the_state_it_names() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router, WORK_GROUP).await;
    let seeded = given_sessions(&engine, WORK_GROUP, &session_rows());

    // The catalog of states a filter may name is the modelled `SessionState` enum
    // (`SESSION_STATE_VALUES` in this service's `ops::types`, generated from its Smithy model),
    // so the states this service never puts a session in — CREATED, DEGRADED, FAILED — are
    // asked for too.
    let mut under: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for &state in SESSION_STATE_VALUES {
        let case = format!("a listing filtered on {state}");
        for (id, reported) in listed_sessions(&router, &case, WORK_GROUP, Some(state)).await {
            assert_eq!(
                reported, state,
                "case {case:?}: a filtered listing reports only sessions in that state, got \
                 {reported:?} for {id}"
            );
            under.entry(id).or_default().push(state);
        }
    }

    for (case, id, row) in &seeded {
        let reported = under.get(id).map(Vec::as_slice).unwrap_or_default();
        assert!(
            !reported.is_empty() && reported.iter().all(|state| row.states().contains(state)),
            "case {case:?}: expected {id} to be reported under the state it is in (one of {:?}), \
             got {reported:?}"
            ,
            row.states()
        );
    }
}

/// RULE: a page and the continuation token it hands back are cut from the set the request
/// selected — the active roster where it named no state, the sessions in that one state where
/// it named one — so a caller following tokens walks exactly that set, whatever page size it
/// asked for, and the last page hands back no token.
#[tokio::test]
async fn pages_and_tokens_are_cut_from_the_set_the_listing_selects() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router, WORK_GROUP).await;
    // The rows whose state is settled for the whole run, so the set each page is cut from does
    // not move under the walk.
    let rows = settled_rows();
    let seeded = given_sessions(&engine, WORK_GROUP, &rows);
    let active = expected_active(&seeded);
    let ended: Vec<String> = seeded
        .iter()
        .rev()
        .filter(|(_, _, row)| row.states() == [SESSION_STATE_TERMINATED])
        .map(|(_, id, _)| id.clone())
        .collect();

    // (case, the state named, the page size asked for, the set the walk must report) — the page
    // sizes span one entry per page, several, and a page wider than the workgroup holds.
    let cases: Vec<(String, Option<&str>, usize, &Vec<String>)> = vec![
        ("no state, one session per page".to_string(), None, 1, &active),
        ("no state, two sessions per page".to_string(), None, 2, &active),
        (
            "no state, a page wider than the roster".to_string(),
            None,
            100,
            &active,
        ),
        (
            "the ended sessions, one per page".to_string(),
            Some(SESSION_STATE_TERMINATED),
            1,
            &ended,
        ),
        (
            "the ended sessions, a page wider than the set".to_string(),
            Some(SESSION_STATE_TERMINATED),
            100,
            &ended,
        ),
    ];
    for (case, state_filter, page_size, expected) in cases {
        let mut request = json!({ "WorkGroup": WORK_GROUP, "MaxResults": page_size });
        if let Some(filter) = state_filter {
            request["StateFilter"] = json!(filter);
        }
        let mut walked: Vec<String> = Vec::new();
        loop {
            let (reported, token) = page(&router, &case, &request).await;
            assert!(
                reported.len() <= page_size,
                "case {case:?}: expected at most {page_size} per page, got {reported:?}"
            );
            walked.extend(ids(&reported));
            match token {
                Some(token) => {
                    assert!(
                        walked.len() < expected.len(),
                        "case {case:?}: a token is handed back only while entries remain behind \
                         the page, got it after {walked:?} of {expected:?}"
                    );
                    request["NextToken"] = json!(token);
                }
                None => break,
            }
        }
        assert_eq!(
            &walked, expected,
            "case {case:?}: expected the walk to report {expected:?}, got {walked:?}"
        );
    }
}

/// RULE: a notebook's own roster is not a state-filtered view — it keeps every session the
/// notebook has held — while the workgroup's active listing drops the ended ones and a listing
/// filtered on the state they ended in still carries them.
#[tokio::test]
async fn an_ended_session_stays_on_its_notebooks_roster() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router, WORK_GROUP).await;
    let notebook = given_notebook(&router, "active-roster-notebook").await;

    for (case, row) in settled_rows() {
        let session_id = given_session(&engine, WORK_GROUP, Some(&notebook), row);
        let (status, roster) = call(
            &router,
            "ListNotebookSessions",
            &json!({ "NotebookId": notebook, "MaxResults": 10 }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListNotebookSessions must answer 200, got {status} with {roster:?}"
        );
        let held: Vec<String> = roster["NotebookSessionsList"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| entry["SessionId"].as_str().map(str::to_string))
            .collect();
        assert!(
            held.contains(&session_id),
            "case {case:?}: the notebook keeps every session it has held, got {held:?}"
        );

        let unfiltered = ids(&listed_sessions(&router, case, WORK_GROUP, None).await);
        assert_eq!(
            unfiltered.contains(&session_id),
            row.active(),
            "case {case:?}: expected the workgroup's active listing to report {session_id} only \
             while it is active (active={}), got {unfiltered:?}",
            row.active()
        );
        let state = row.states()[0];
        let filtered = ids(&listed_sessions(&router, case, WORK_GROUP, Some(state)).await);
        assert!(
            filtered.contains(&session_id),
            "case {case:?}: a listing filtered on {state} must report {session_id}, got \
             {filtered:?}"
        );
    }
}
