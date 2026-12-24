// SPDX-License-Identifier: CC0-1.0

//! What a Spark session's responses carry BESIDE its id and its state, driven end to end over
//! the same router the emulator boots (awsJson1_1, `x-amz-target: AmazonAthena.<Operation>`).
//!
//! THE RULES UNDER TEST, each the whole surface of a session read rather than one member:
//!
//! * every session response names the session by ARN — the start that created it and every
//!   later read of it report the one ARN the session's own record composes
//!   (`<partition>:athena:<region>:<account>:workgroup/<WorkGroup>/session/<SessionId>`), which
//!   is the form this service's own ARN-addressed operations resolve a session by;
//! * a session's status states the reason for the state it is in, which follows from the state
//!   and from WHAT put it there: a session acquiring its resources, one able to accept a
//!   calculation, a shutdown a caller asked for — stated in the sentence of the engine line the
//!   session runs on — and a shutdown the idle window the start configured caused each state
//!   their own reason, and every surface that reports a session's status states the same one;
//! * a session's status reports an end instant exactly for a session that has ENDED, dated at
//!   the transition that ended it;
//! * a session reports the log-delivery settings it runs under — the start's own, the
//!   workgroup's where the start named none, and managed log persistence where neither named
//!   any — and the data processing unit time its calculations have really accrued, as a
//!   structure carrying no duration while nothing has run in it;
//! * the session listing reports "the sessions in a workgroup that are in an active state", so
//!   a listing that names no state reports the workgroup's ACTIVE sessions alone (an ended one
//!   is no member of it), and a listing that names one reports the sessions in that state
//!   alone, which is what reports an ended session.
//!
//! Each rule is asserted over a TABLE rather than one request: the rows differ along the
//! workgroup and the engine line the session runs on, what the start configured, how the
//! session's lifecycle ended, and which state a listing filters on.
//!
//! Nothing here waits out a span on the wall clock: a session that must be at a given point of
//! its lifecycle is SEEDED with the instants that put it there, and the one test that drives a
//! calculation POLLS for the state it waits on under a deadline far above any span this
//! emulator owes.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_athena_amazonathena::state::{
    self, SessionRecord, ACTIVE_SESSION_STATES, APACHE_SPARK_ENGINE_VERSION, PYSPARK_ENGINE_VERSION, SESSION_CREATING_STATE_REASON,
    SESSION_CREATION, SESSION_IDLE_STATE_REASON, SESSION_IDLE_TIMEOUT_REASON,
    SESSION_MANAGED_LOGGING_ENABLED, SESSION_STATE_CREATING, SESSION_STATE_IDLE,
    SESSION_STATE_TERMINATED, SESSION_TERMINATED_ON_REQUEST_REASON, SESSION_TERMINATION,
    SESSION_TERMINATION_REQUESTED_REASON,
};

use crate::harness::{call, engine_and_router, request_token};

/// The Region every request of this suite is signed for, which is the Region the harness's
/// SigV4 credential scope names — and therefore the Region an ARN this service composes for a
/// resource it serves carries.
const REGION: &str = "us-east-1";

/// The execution role a Spark workgroup reaches a caller's resources through, inside the
/// modelled `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where the workgroups below write their query and calculation results: a bucket the shared
/// harness holds, as a client holds its results bucket before its first query.
const OUTPUT_LOCATION: &str = "s3://athena-results/spark-sessions/";

/// How often a poll for a transition the clock owes looks again, and how many times it looks.
/// Together a deadline far above the spans this emulator's transitions are due after, so the
/// CONDITION is what is waited on rather than a span of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(25);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 2_400;

/// Create the Spark enabled workgroup `name` on the engine line `engine_version`, with the
/// monitoring configuration `monitoring` where the row gives one.
async fn given_spark_work_group(
    router: &MultiServiceRouter,
    name: &str,
    engine_version: &str,
    monitoring: Option<Value>,
) {
    let mut configuration = json!({
        "EngineVersion": { "SelectedEngineVersion": engine_version },
        "ExecutionRole": EXECUTION_ROLE,
        // The workgroup does NOT override client-side settings, so a start of its own may
        // state the log destination it wants: a workgroup that enforces its configuration
        // refuses such a start.
        "EnforceWorkGroupConfiguration": false,
        "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION }
    });
    if let (Some(members), Some(monitoring)) = (configuration.as_object_mut(), monitoring) {
        members.insert("MonitoringConfiguration".to_string(), monitoring);
    }
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({ "Name": name, "Configuration": configuration }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup {name} must be created, got {status} with {created:?}"
    );
}

/// Start one session in `work_group` with the members `extra` carries beside the required
/// ones, and hand back the whole answer.
async fn start_session(router: &MultiServiceRouter, work_group: &str, extra: &Value) -> Value {
    let mut body = json!({
        "WorkGroup": work_group,
        "EngineConfiguration": { "MaxConcurrentDpus": 4 }
    });
    if let (Some(members), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (member, value) in extra {
            members.insert(member.clone(), value.clone());
        }
    }
    let (status, started) = call(router, "StartSession", &body).await;
    assert_eq!(
        status, 200,
        "StartSession in {work_group} must be accepted, got {status} with {started:?}"
    );
    started
}

/// The whole `GetSession` answer for `session_id`.
async fn read_session(router: &MultiServiceRouter, case: &str, session_id: &str) -> Value {
    let (status, read) = call(router, "GetSession", &json!({ "SessionId": session_id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSession({session_id}) must answer 200, got {status} with {read:?}"
    );
    read
}

/// The whole `GetSessionStatus` answer for `session_id`.
async fn read_status(router: &MultiServiceRouter, case: &str, session_id: &str) -> Value {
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
    read
}

/// The summaries `ListSessions` reports for `work_group`, under `state_filter` where the
/// request names one.
async fn listed_sessions(
    router: &MultiServiceRouter,
    case: &str,
    work_group: &str,
    state_filter: Option<&str>,
) -> Vec<Value> {
    let mut request = json!({ "WorkGroup": work_group, "MaxResults": 100 });
    if let (Some(members), Some(state)) = (request.as_object_mut(), state_filter) {
        members.insert("StateFilter".to_string(), json!(state));
    }
    let (status, listed) = call(router, "ListSessions", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSessions({request}) must answer 200, got {status} with {listed:?}"
    );
    listed["Sessions"].as_array().cloned().unwrap_or_default()
}

/// The summary `ListSessions` reports for one session, or `None` where the listing does not
/// hold it at all.
async fn listed_summary(
    router: &MultiServiceRouter,
    case: &str,
    work_group: &str,
    state_filter: Option<&str>,
    session_id: &str,
) -> Option<Value> {
    listed_sessions(router, case, work_group, state_filter)
        .await
        .into_iter()
        .find(|summary| summary["SessionId"].as_str() == Some(session_id))
}

/// The state `session_id` is in and the summary the workgroup's listing reports for it under
/// that state.
///
/// `ListSessions` reports "the sessions in a workgroup that are in an active state", so a
/// session that has ended is read back by naming the state it is in. A session whose shutdown
/// span is still running moves on while it is being read, so the state and the listing are read
/// again until the listing still holds the session under the state asked for — which the clock
/// reaches, every shutdown settling in a state it cannot leave.
async fn listed_under_its_own_state(
    router: &MultiServiceRouter,
    case: &str,
    work_group: &str,
    session_id: &str,
) -> (String, Value) {
    for _ in 0..POLL_LOOKS {
        let read = read_status(router, case, session_id).await;
        let state = read["Status"]["State"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a status read reports a state, got {read:?}"))
            .to_string();
        if let Some(summary) =
            listed_summary(router, case, work_group, Some(&state), session_id).await
        {
            return (state, summary);
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the session {session_id} was never listed under the state it is in");
}

/// The ARN the session `session_id` of `work_group` is addressed by: the form this service
/// composes from the Region the call was signed for, the canonical account id this emulator
/// presents, the workgroup the session belongs to and the session's own id.
fn expected_arn(work_group: &str, session_id: &str) -> String {
    format!(
        "arn:aws:athena:{REGION}:{}:workgroup/{work_group}/session/{session_id}",
        ::engine::emulator_account_id()
    )
}

/// Poll until `session_id` reports `wanted`, and hand back the status that reported it.
async fn settled_in(
    router: &MultiServiceRouter,
    case: &str,
    session_id: &str,
    wanted: &str,
) -> Value {
    for _ in 0..POLL_LOOKS {
        let read = read_status(router, case, session_id).await;
        if read["Status"]["State"].as_str() == Some(wanted) {
            return read["Status"].clone();
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the session {session_id} never reached {wanted}");
}

/// RULE: every response about a session names it by the ONE ARN its record composes — the
/// start that created the session, a detailed read and a status read all report that same
/// value — and the ARN is one this service's own ARN-addressed operations resolve back to that
/// session.
#[tokio::test]
async fn every_session_response_reports_the_one_arn_of_its_session() {
    let (_engine, router) = engine_and_router();
    // The rows differ along the engine line the workgroup selected, which is what decides the
    // FORM of the id a session is minted under, and along what the start configured.
    given_spark_work_group(&router, "arn-pyspark", PYSPARK_ENGINE_VERSION, None).await;
    given_spark_work_group(&router, "arn-spark", APACHE_SPARK_ENGINE_VERSION, None).await;
    let rows: Vec<(&str, &str, Value)> = vec![
        ("a bare start on the PySpark line", "arn-pyspark", json!({})),
        (
            "a described start on the Apache Spark line",
            "arn-spark",
            json!({ "Description": "a session to address by ARN" }),
        ),
        (
            "a start under an idle timeout and an execution role of its own",
            "arn-spark",
            json!({
                "SessionIdleTimeoutInMinutes": 480,
                "ExecutionRole": EXECUTION_ROLE
            }),
        ),
    ];

    for (index, (case, work_group, extra)) in rows.into_iter().enumerate() {
        let started = start_session(&router, work_group, &extra).await;
        let session_id = started["SessionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a start answers with an id, got {started:?}"))
            .to_string();
        let expected = expected_arn(work_group, &session_id);
        assert_eq!(
            started["SessionARN"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the start to answer with {expected}, got {started:?}"
        );

        let read = read_session(&router, case, &session_id).await;
        assert_eq!(
            read["SessionARN"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected a read to report {expected}, got {read:?}"
        );
        let status = read_status(&router, case, &session_id).await;
        assert_eq!(
            status["SessionARN"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected a status read to report {expected}, got {status:?}"
        );

        // A repeat of a start under the same token is answered with the session it minted,
        // and with that session's ARN.
        let token = request_token(&format!("arn-token-{index}"));
        let mut with_token = extra.clone();
        if let Some(members) = with_token.as_object_mut() {
            members.insert("ClientRequestToken".to_string(), json!(token));
        }
        let minted = start_session(&router, work_group, &with_token).await;
        let repeated = start_session(&router, work_group, &with_token).await;
        assert_eq!(
            (
                repeated["SessionId"].as_str(),
                repeated["SessionARN"].as_str()
            ),
            (minted["SessionId"].as_str(), minted["SessionARN"].as_str()),
            "case {case:?}: a repeat under the same token is answered with the session it \
             minted, got {repeated:?} against {minted:?}"
        );
        let minted_id = minted["SessionId"].as_str().unwrap_or_default();
        assert_eq!(
            minted["SessionARN"].as_str(),
            Some(expected_arn(work_group, minted_id).as_str()),
            "case {case:?}: expected the minted session's own ARN, got {minted:?}"
        );

        // The ARN a response hands out is one this service reads back: a session of the
        // Apache Spark line is minted under an id the published `ResourceARN` expression
        // admits, so its dashboard is served for exactly that value.
        if work_group == "arn-spark" {
            let (code, dashboard) = call(
                &router,
                "GetResourceDashboard",
                &json!({ "ResourceARN": expected }),
            )
            .await;
            assert_eq!(
                (code, dashboard["Url"].is_string()),
                (200, true),
                "case {case:?}: the ARN a session response reports must resolve that session, \
                 got {code} with {dashboard:?}"
            );
        }
    }
}

/// One session seeded at a point of its lifecycle, and the reason its status must state.
struct ReasonCase {
    case: &'static str,
    /// The engine line the session's workgroup selected, which is what decides WHICH sentence a
    /// shutdown a caller asked for is stated in.
    engine_version: &'static str,
    /// How long ago the session was started.
    started_ago: Duration,
    /// The idle window the start configured, in minutes.
    idle_timeout_minutes: i32,
    /// How long ago a CALLER asked for the shutdown, where one did.
    asked_ago: Option<Duration>,
    /// The reason EVERY surface that reports this session's status must state for it.
    reason: &'static str,
}

/// The workgroup the sessions of the engine line `engine_version` are seeded into.
fn reason_work_group(engine_version: &str) -> &'static str {
    if engine_version == APACHE_SPARK_ENGINE_VERSION {
        "reason-spark"
    } else {
        "reason-pyspark"
    }
}

/// Seed one session of `work_group` at the point `row` describes, on the engine line the row
/// names, and hand back its id.
fn given_session(
    engine: &Arc<engine::InMemoryEngine>,
    work_group: &str,
    row: &ReasonCase,
) -> String {
    let now = SystemTime::now();
    let started_at = now
        .checked_sub(row.started_ago)
        .expect("an instant inside the clock's range");
    let work_group = work_group.to_string();
    let id = state::new_session_id(Some(row.engine_version));
    let mut record = SessionRecord::started(id.clone(), work_group, None, started_at);
    record.configuration.session_idle_timeout_in_minutes = Some(row.idle_timeout_minutes);
    record.description = Some(format!("seeded for {:?}", row.case));
    record.engine_version = Some(row.engine_version.to_string());
    if let Some(ago) = row.asked_ago {
        record.terminate_requested_at = Some(
            now.checked_sub(ago)
                .expect("an instant inside the clock's range"),
        );
    }
    let store = state::service_state(&**engine).expect("the Athena store is reachable");
    store.lock().sessions.insert(record);
    id
}

/// A window of one minute, as a span: the shortest idle timeout the model admits, which is
/// what a row that needs the idle window to have run out configures.
const SHORTEST_IDLE_WINDOW: Duration = Duration::from_secs(60);

/// The rows: a session at each point its own instants can put it at, on EACH engine line the
/// service publishes a Spark offer for, with the reason its status states.
fn reason_cases() -> Vec<ReasonCase> {
    vec![
        ReasonCase {
            case: "a session still acquiring its resources",
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            started_ago: Duration::ZERO,
            idle_timeout_minutes: 480,
            asked_ago: None,
            reason: SESSION_CREATING_STATE_REASON,
        },
        ReasonCase {
            case: "a session able to accept a calculation",
            engine_version: PYSPARK_ENGINE_VERSION,
            started_ago: SESSION_CREATION * 2,
            idle_timeout_minutes: 480,
            asked_ago: None,
            reason: SESSION_IDLE_STATE_REASON,
        },
        ReasonCase {
            case: "a session of the Apache Spark line a caller has just asked to shut down",
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            started_ago: SESSION_CREATION * 2,
            idle_timeout_minutes: 480,
            asked_ago: Some(Duration::ZERO),
            reason: SESSION_TERMINATION_REQUESTED_REASON,
        },
        ReasonCase {
            case: "a session of the notebook line a caller has just asked to shut down",
            engine_version: PYSPARK_ENGINE_VERSION,
            started_ago: SESSION_CREATION * 2,
            idle_timeout_minutes: 480,
            asked_ago: Some(Duration::ZERO),
            reason: SESSION_TERMINATED_ON_REQUEST_REASON,
        },
        ReasonCase {
            case: "an Apache Spark session whose requested shutdown is long complete",
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            started_ago: SESSION_CREATION * 2 + SESSION_TERMINATION * 20,
            idle_timeout_minutes: 480,
            asked_ago: Some(SESSION_TERMINATION * 20),
            reason: SESSION_TERMINATION_REQUESTED_REASON,
        },
        ReasonCase {
            case: "a notebook-line session whose requested shutdown is long complete",
            engine_version: PYSPARK_ENGINE_VERSION,
            started_ago: SESSION_CREATION * 2 + SESSION_TERMINATION * 20,
            idle_timeout_minutes: 480,
            asked_ago: Some(SESSION_TERMINATION * 20),
            reason: SESSION_TERMINATED_ON_REQUEST_REASON,
        },
        ReasonCase {
            case: "an Apache Spark session the idle window reclaimed with nobody asking",
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            started_ago: SESSION_CREATION
                + SHORTEST_IDLE_WINDOW
                + Duration::from_secs(1)
                + SESSION_TERMINATION * 20,
            idle_timeout_minutes: 1,
            asked_ago: None,
            reason: SESSION_IDLE_TIMEOUT_REASON,
        },
        ReasonCase {
            case: "a notebook-line session the idle window reclaimed with nobody asking",
            engine_version: PYSPARK_ENGINE_VERSION,
            started_ago: SESSION_CREATION
                + SHORTEST_IDLE_WINDOW
                + Duration::from_secs(1)
                + SESSION_TERMINATION * 20,
            idle_timeout_minutes: 1,
            asked_ago: None,
            reason: SESSION_IDLE_TIMEOUT_REASON,
        },
    ]
}

/// Assert the end instant `status` reports follows the STATE it reports: "The date and time
/// that the session ended" is the instant of the transition that ended the session, which is
/// the instant that session last changed, and a session that has not ended carries the epoch
/// instant there rather than no member. Hands back whether this status was that of an ended
/// session, so a table can assert it spanned both.
fn assert_end_instant(case: &str, surface: &str, status: &Value) -> bool {
    let ended = status["State"].as_str() == Some(SESSION_STATE_TERMINATED);
    if ended {
        assert_eq!(
            status["EndDateTime"].as_f64(),
            status["LastModifiedDateTime"].as_f64(),
            "case {case:?}: expected {surface} to date the session's end at the transition it \
             last changed in, got {status:?}"
        );
        assert!(
            status["EndDateTime"].as_f64().is_some_and(|ended| ended > 0.0),
            "case {case:?}: expected {surface} to report when the session ended, got {status:?}"
        );
    } else {
        assert_eq!(
            status["EndDateTime"].as_f64(),
            Some(0.0),
            "case {case:?}: expected {surface} to report the epoch instant as the end of a \
             session that has not ended, got {status:?}"
        );
    }
    ended
}

/// RULE: a session's status states the reason for the state it is in, and that reason follows
/// from the state, from what put the session in it — acquiring its resources, able to accept a
/// calculation, shut down because a caller asked, or shut down because the idle window the
/// start configured ran out — and, for a shutdown a caller asked for, from the ENGINE LINE the
/// session runs on, each of the two Spark offers stating its own sentence. Every surface that
/// reports a session's status states the same sentence for the same session, and reports an end
/// instant exactly for a session that has ENDED.
#[tokio::test]
async fn the_state_change_reason_follows_the_state_and_what_caused_it() {
    let (engine, router) = engine_and_router();
    for engine_version in [APACHE_SPARK_ENGINE_VERSION, PYSPARK_ENGINE_VERSION] {
        given_spark_work_group(&router, reason_work_group(engine_version), engine_version, None)
            .await;
    }

    // What the rows must span between them, so the end-instant rule is measured on both sides
    // of the transition rather than on whichever side the table happens to produce.
    let mut saw_ended = false;
    let mut saw_running = false;

    for row in reason_cases() {
        let case = row.case;
        let work_group = reason_work_group(row.engine_version);
        let session_id = given_session(&engine, work_group, &row);

        let read = read_session(&router, case, &session_id).await;
        assert_eq!(
            read["Status"]["StateChangeReason"].as_str(),
            Some(row.reason),
            "case {case:?}: expected GetSession to state {:?}, got {read:?}",
            row.reason
        );
        let status = read_status(&router, case, &session_id).await;
        assert_eq!(
            status["Status"]["StateChangeReason"].as_str(),
            Some(row.reason),
            "case {case:?}: expected GetSessionStatus to state {:?}, got {status:?}",
            row.reason
        );
        // The workgroup's listing states that same sentence: the reason follows the session,
        // not the surface reporting it. It is read under the state the session is in, because
        // an active listing reports only the sessions in an active state and these rows span
        // the ended ones too.
        let (listed_under, summary) =
            listed_under_its_own_state(&router, case, work_group, &session_id).await;
        assert_eq!(
            summary["Status"]["StateChangeReason"].as_str(),
            Some(row.reason),
            "case {case:?}: expected the listing of the sessions in {listed_under} to state \
             {:?}, got {summary:?}",
            row.reason
        );

        // Every surface reports the instant the session started, and reports an end instant
        // exactly for a session that has ended — asserted against the state the SAME response
        // reports, so the clock moving a session on between two reads cannot decide the
        // assertion.
        for (surface, reported) in [
            ("GetSession", &read["Status"]),
            ("GetSessionStatus", &status["Status"]),
            ("ListSessions", &summary["Status"]),
        ] {
            let ended = assert_end_instant(case, surface, reported);
            saw_ended |= ended;
            saw_running |= !ended;
            assert!(
                reported["StartDateTime"].as_f64().is_some(),
                "case {case:?}: expected {surface} to report the instant the session started, \
                 got {reported:?}"
            );
        }
        // The listing carries the rest of the summary beside that status: the description the
        // start persisted and the engine version the session runs on.
        assert_eq!(
            (
                summary["Description"].as_str(),
                summary["EngineVersion"]["SelectedEngineVersion"].as_str()
            ),
            (read["Description"].as_str(), Some(row.engine_version)),
            "case {case:?}: expected the listing to describe the session the read describes, \
             got {summary:?} against {read:?}"
        );
    }

    assert!(
        saw_ended && saw_running,
        "the rows must span a session that has ended and one that has not, got ended={saw_ended} \
         and running={saw_running}"
    );
}

/// RULE: a session reports the log-delivery settings it was started under — the start's own,
/// the workgroup's where the start named none, and managed log persistence where neither named
/// any — and the data processing unit time its calculations have accrued, as a structure
/// carrying no duration while nothing has run in it.
#[tokio::test]
async fn a_session_reports_the_logging_it_runs_under_and_the_dpu_time_it_accrued() {
    let (_engine, router) = engine_and_router();
    let work_group_logging = json!({
        "CloudWatchLoggingConfiguration": {
            "Enabled": true,
            "LogGroup": "/aws/athena/spark-sessions"
        }
    });
    let session_logging = json!({
        "S3LoggingConfiguration": {
            "Enabled": true,
            "LogLocation": "s3://athena-results/session-logs/"
        }
    });
    given_spark_work_group(&router, "logs-default", PYSPARK_ENGINE_VERSION, None).await;
    given_spark_work_group(
        &router,
        "logs-work-group",
        PYSPARK_ENGINE_VERSION,
        Some(work_group_logging.clone()),
    )
    .await;

    // (case, the workgroup, what the start configures, the settings the read must report)
    let rows: Vec<(&str, &str, Value, Value)> = vec![
        (
            "neither the start nor the workgroup configured any log delivery",
            "logs-default",
            json!({}),
            json!({ "ManagedLoggingConfiguration": { "Enabled": SESSION_MANAGED_LOGGING_ENABLED } }),
        ),
        (
            "the workgroup configured log delivery and the start named none",
            "logs-work-group",
            json!({}),
            work_group_logging.clone(),
        ),
        (
            "the start configured log delivery of its own",
            "logs-work-group",
            json!({ "MonitoringConfiguration": session_logging.clone() }),
            session_logging.clone(),
        ),
    ];

    for (case, work_group, extra, expected) in rows {
        let started = start_session(&router, work_group, &extra).await;
        let session_id = started["SessionId"].as_str().unwrap_or_default().to_string();
        let read = read_session(&router, case, &session_id).await;
        assert_eq!(
            read["MonitoringConfiguration"], expected,
            "case {case:?}: expected the log delivery {expected}, got {read:?}"
        );
        // "Contains the DPU execution time": nothing has run in this session, so the
        // structure carries no duration — but it IS reported, because every session has
        // statistics for a client to read.
        assert_eq!(
            read["Statistics"],
            json!({}),
            "case {case:?}: expected empty statistics for a session nothing ran in, got \
             {read:?}"
        );
    }

    // And once a calculation HAS run in a session, the session's statistics carry the time
    // that work really spent: the same measurement the calculation itself reports.
    let case = "a session one calculation has run in";
    let started = start_session(&router, "logs-default", &json!({})).await;
    let session_id = started["SessionId"].as_str().unwrap_or_default().to_string();
    settled_in(&router, case, &session_id, SESSION_STATE_IDLE).await;
    let (code, submitted) = call(
        &router,
        "StartCalculationExecution",
        &json!({ "SessionId": session_id, "CodeBlock": "print(6 * 7)" }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the submission must be accepted, got {code} with {submitted:?}"
    );
    let calculation = submitted["CalculationExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a submission answers with an id, got {submitted:?}"))
        .to_string();

    let mut measured = None;
    for _ in 0..POLL_LOOKS {
        let (code, read) = call(
            &router,
            "GetCalculationExecution",
            &json!({ "CalculationExecutionId": calculation }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the calculation must be readable, got {code} with {read:?}"
        );
        if let Some(millis) = read["Statistics"]["DpuExecutionInMillis"].as_i64() {
            measured = Some(millis);
            break;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    let measured = measured
        .unwrap_or_else(|| panic!("case {case:?}: the calculation {calculation} never reported"));
    let read = read_session(&router, case, &session_id).await;
    assert_eq!(
        read["Statistics"]["DpuExecutionInMillis"].as_i64(),
        Some(measured),
        "case {case:?}: expected the session to report the {measured} ms its calculation \
         spent, got {read:?}"
    );
}

/// RULE: the session listing reports "the sessions in a workgroup that are in an active state",
/// so a listing that names no state reports the workgroup's ACTIVE sessions and no session that
/// has ended, while a listing that names a state reports the sessions in that state alone —
/// which is what reports an ended one.
#[tokio::test]
async fn a_listing_reports_the_active_sessions_and_a_filter_the_state_it_names() {
    let (engine, router) = engine_and_router();
    let work_group = "listed-sessions";
    let elsewhere = "listed-sessions-elsewhere";
    given_spark_work_group(&router, work_group, APACHE_SPARK_ENGINE_VERSION, None).await;
    given_spark_work_group(&router, elsewhere, APACHE_SPARK_ENGINE_VERSION, None).await;

    // The rows are the states a session's own instants settle in, so what each row asserts
    // holds however long the host takes to answer: a session still acquiring its resources, an
    // idle session, a session a caller shut down, and one the idle window reclaimed.
    let rows: Vec<(&'static str, Duration, i32, Option<Duration>, &'static str)> = vec![
        (
            "a session still acquiring its resources",
            Duration::ZERO,
            480,
            None,
            SESSION_STATE_CREATING,
        ),
        (
            "an idle session",
            SESSION_CREATION * 2,
            480,
            None,
            SESSION_STATE_IDLE,
        ),
        (
            "a session a caller shut down",
            SESSION_CREATION * 2 + SESSION_TERMINATION * 20,
            480,
            Some(SESSION_TERMINATION * 20),
            SESSION_STATE_TERMINATED,
        ),
        (
            "a session the idle window reclaimed",
            SESSION_CREATION + SHORTEST_IDLE_WINDOW + SESSION_TERMINATION * 20,
            1,
            None,
            SESSION_STATE_TERMINATED,
        ),
    ];

    let mut seeded: Vec<(&'static str, String, &'static str)> = Vec::new();
    for (case, started_ago, idle_timeout_minutes, asked_ago, expected_state) in rows {
        let row = ReasonCase {
            case,
            engine_version: APACHE_SPARK_ENGINE_VERSION,
            started_ago,
            idle_timeout_minutes,
            asked_ago,
            reason: SESSION_IDLE_STATE_REASON,
        };
        let id = given_session(&engine, work_group, &row);
        // A session of ANOTHER workgroup at the same point, so what the listing below reports
        // is this workgroup's sessions rather than the account's.
        given_session(&engine, elsewhere, &row);
        seeded.push((case, id, expected_state));
    }

    let unfiltered = listed_sessions(&router, "no state filter", work_group, None).await;
    let active: Vec<&(&str, String, &str)> = seeded
        .iter()
        .filter(|(_, _, state)| ACTIVE_SESSION_STATES.contains(state))
        .collect();
    assert_eq!(
        unfiltered.len(),
        active.len(),
        "case \"no state filter\": expected the {} active sessions of {work_group} and no \
         other, got {unfiltered:?}",
        active.len()
    );
    for (case, session_id, expected_state) in &seeded {
        let is_active = ACTIVE_SESSION_STATES.contains(expected_state);
        let summary = unfiltered
            .iter()
            .find(|summary| summary["SessionId"].as_str() == Some(session_id.as_str()));
        assert_eq!(
            summary.is_some(),
            is_active,
            "case {case:?}: expected a listing naming no state to report {session_id} only \
             while it is active (active={is_active}), got {unfiltered:?}"
        );
        if let Some(summary) = summary {
            assert_eq!(
                summary["Status"]["State"].as_str(),
                Some(*expected_state),
                "case {case:?}: expected the listing to report {expected_state}, got {summary:?}"
            );
            // The listing reports the state a read of that session reports, so a client cannot
            // see one state in the listing and another in the read.
            let read = read_status(&router, case, session_id).await;
            assert_eq!(
                summary["Status"]["State"], read["Status"]["State"],
                "case {case:?}: the listing and a status read must agree, got {summary:?} \
                 against {read:?}"
            );
        }

        // A listing FILTERED on that state reports the session whether it is active or ended;
        // one filtered on a state it is not in does not.
        let under = listed_summary(
            &router,
            case,
            work_group,
            Some(expected_state),
            session_id,
        )
        .await;
        assert_eq!(
            under
                .as_ref()
                .and_then(|summary| summary["Status"]["State"].as_str()),
            Some(*expected_state),
            "case {case:?}: a listing filtered on {expected_state} must report {session_id} \
             under that state, got {under:?}"
        );
        let other_state = if *expected_state == SESSION_STATE_IDLE {
            SESSION_STATE_CREATING
        } else {
            SESSION_STATE_IDLE
        };
        assert!(
            listed_summary(&router, case, work_group, Some(other_state), session_id)
                .await
                .is_none(),
            "case {case:?}: a listing filtered on {other_state} must not report {session_id}"
        );
    }
}
