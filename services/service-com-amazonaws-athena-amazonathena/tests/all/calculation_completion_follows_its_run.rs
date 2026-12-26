// SPDX-License-Identifier: CC0-1.0

//! WHEN a calculation's terminal state falls due, driven over the same router the emulator
//! boots.
//!
//! THE RULE UNDER TEST: the span a calculation's completion is owed after runs from the
//! SUBMISSION that started it, so a calculation is in a state it can no longer leave from the
//! instant that span has passed or the instant the run of its code block ended, whichever is
//! LATER — and `CalculationStatus$CompletionDateTime`, "the date and time the calculation
//! completed processing", is that same instant. A run that ended inside the owed span therefore
//! adds no second span of its own, and one that ran past it settles the calculation when the
//! work itself ended, because a calculation is not finished while what it submitted is still
//! going. A run that answered that NOTHING is known about what the code block came to settles
//! it the same way: nothing is running it from that instant, so it is no longer RUNNING.
//!
//! The rule is asserted over a TABLE whose rows differ along HOW LONG THE SUBMITTED WORK TOOK —
//! inside the owed span, exactly at it, and well past it — and along what that work came to: an
//! outcome that completed, one that failed, and a run that reported no outcome at all. Every
//! read is made over the wire, and both readers of a calculation's status agree
//! (`GetCalculationExecutionStatus` and the `CalculationSummary` of
//! `ListCalculationExecutions`).
//!
//! Nothing here waits on a span of the host's own speed: every row of the table is SEEDED with
//! the instants that put the calculation where the rule is read, and the one calculation that
//! really runs a code block is waited on by POLLING the service for the state itself, under a
//! deadline far above the span it is due after.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    self, CalculationOutcome, CalculationRecord, CALCULATION_COMPLETION,
    CALCULATION_RUN_NOT_REPORTED, CALCULATION_STATE_COMPLETED, CALCULATION_STATE_FAILED,
    PYSPARK_ENGINE_VERSION, SESSION_STATE_IDLE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::call;

/// The Spark enabled workgroup the sessions below run in.
const WORK_GROUP: &str = "spark-completion-span";

/// The execution role a Spark workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where that workgroup writes, which is the working directory a session of it runs under.
const OUTPUT_LOCATION: &str = "s3://athena-results/completion-span/";

/// How long ago the seeded calculations below were submitted: far enough back that every
/// instant the rule puts their completion at has passed, so each row reads as the state it
/// rests in rather than one it is still walking.
const SEEDED_AGE: Duration = Duration::from_secs(600);

/// How long a poll for a transition the clock owes keeps looking, and how long it waits between
/// looks. The deadline is far above the span that transition is due after, so what is waited on
/// is the CONDITION rather than a span of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 2_400;

/// How close a reported instant has to be to the instant the rule puts it at: the members are
/// served at millisecond resolution, so two of them agree when they are inside one millisecond
/// of each other.
const REPORTED_INSTANT_TOLERANCE: f64 = 0.002;

/// Athena and Amazon S3 mounted on ONE shared engine, with the bucket the workgroup writes into
/// held in it: a calculation's output is SAVED as objects, so a run has somewhere to save them.
fn engine_and_emulator() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Pinned off so a suite does not depend on how the emulator process was started: these
    // tests assert Athena's behaviour, not the emulator's SigV4 check.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    crate::results_bucket::hold_results_bucket(&engine, OUTPUT_LOCATION);
    (engine, router)
}

/// Create the Spark enabled workgroup the sessions below are started in.
async fn given_spark_work_group(router: &MultiServiceRouter) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": WORK_GROUP,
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
        "setup: the Spark workgroup {WORK_GROUP} must be created, got {status} with {created:?}"
    );
}

/// Seed one session into `engine`'s store that is past the span its resources are due after,
/// and hand back its `SessionId`.
fn given_seeded_session(engine: &engine::InMemoryEngine) -> String {
    let id = state::new_session_id(None);
    let long_ago = SystemTime::now()
        .checked_sub(Duration::from_secs(3_600))
        .expect("an instant this far back exists");
    let mut record =
        state::SessionRecord::started(id.clone(), WORK_GROUP.to_string(), None, long_ago);
    record.configuration.working_directory = Some(OUTPUT_LOCATION.to_string());
    assert_eq!(
        record.state_at(SystemTime::now()),
        SESSION_STATE_IDLE,
        "setup: a seeded session must be running"
    );
    let store = state::service_state(engine).expect("setup: this service's state");
    store.lock().sessions.insert(record);
    id
}

/// What the run of one seeded calculation came to, as the table's rows state it.
enum SeededRun {
    /// The run ENDED `ran_for` after the submission, having produced an outcome that completed
    /// or failed.
    Ended { ran_for: Duration, failed: bool },
    /// The run answered `ran_for` after the submission that nothing is known about what the
    /// code block came to.
    ReportedNothing { ran_for: Duration },
}

/// Seed one calculation of `session_id` submitted [`SEEDED_AGE`] ago whose run came to `run`,
/// and hand back its `CalculationExecutionId` beside the instant it was submitted at.
///
/// Seeding the stored instants is what puts a calculation at an exact point of its own clock
/// without waiting any span out; every call under test is made over the wire.
fn given_seeded_calculation(
    engine: &engine::InMemoryEngine,
    session_id: &str,
    run: &SeededRun,
) -> (String, SystemTime) {
    let submitted_at = SystemTime::now()
        .checked_sub(SEEDED_AGE)
        .expect("an instant this far back exists");
    let mut record = CalculationRecord::submitted(
        state::new_calculation_execution_id(),
        session_id.to_string(),
        WORK_GROUP.to_string(),
        "print(8 * 8)".to_string(),
        submitted_at,
    );
    match run {
        SeededRun::Ended { ran_for, failed } => record.report(
            CalculationOutcome {
                failed: *failed,
                run_time: *ran_for,
                stdout_uri: None,
                stderr_uri: None,
                result_uri: None,
            },
            submitted_at
                .checked_add(*ran_for)
                .expect("an instant this far on exists"),
        ),
        SeededRun::ReportedNothing { ran_for } => record.run_reported_nothing(
            submitted_at
                .checked_add(*ran_for)
                .expect("an instant this far on exists"),
        ),
    }
    let id = record.id.clone();
    let store = state::service_state(engine).expect("setup: this service's state");
    store.lock().calculations.insert(record, None);
    (id, submitted_at)
}

/// The `CalculationStatus` `GetCalculationExecutionStatus` reports for `id`.
async fn status_of(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(
        router,
        "GetCalculationExecutionStatus",
        &json!({ "CalculationExecutionId": id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCalculationExecutionStatus({id}) must answer 200, got {status} with \
         {body:?}"
    );
    body["Status"].clone()
}

/// The `CalculationSummary$Status` `ListCalculationExecutions` reports for `id` in `session`.
async fn listed_status_of(
    router: &MultiServiceRouter,
    case: &str,
    session: &str,
    id: &str,
) -> Value {
    let (code, listed) = call(
        router,
        "ListCalculationExecutions",
        &json!({ "SessionId": session, "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListCalculationExecutions must answer 200, got {code} with {listed:?}"
    );
    listed["Calculations"]
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["CalculationExecutionId"].as_str() == Some(id))
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected {id} to be listed, got {listed:?}"))["Status"]
        .clone()
}

/// `at` as the epoch seconds a modelled timestamp member carries on this wire.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// Assert that `member` of `status` reports the instant `expected`.
fn assert_reports_instant(case: &str, status: &Value, member: &str, expected: SystemTime) {
    let reported = status[member].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} to be reported, got {status:?}")
    });
    let wanted = epoch_seconds(expected);
    assert!(
        (reported - wanted).abs() < REPORTED_INSTANT_TOLERANCE,
        "case {case:?}: expected {member} at {wanted}, got {reported} ({status:?})"
    );
}

/// RULE: a calculation's completion falls due at the instant the span its SUBMISSION owes has
/// passed or the instant its run ended, whichever is later — and that is the instant it reports
/// as having completed processing at, whatever the run came to.
#[tokio::test]
async fn a_calculations_completion_follows_the_work_it_submitted() {
    let (engine, router) = engine_and_emulator();
    given_spark_work_group(&router).await;
    let session = given_seeded_session(&engine);

    // (case, what the run came to, the state the calculation rests in, the reason it reports,
    // how long after the submission it completed processing) — the rows straddle the span the
    // submission owes: a run inside it, one ending exactly at it, and runs well past it.
    let rows: Vec<(&str, SeededRun, &str, Option<&str>, Duration)> = vec![
        (
            "a cell quicker than the span its submission owes",
            SeededRun::Ended {
                ran_for: Duration::from_millis(400),
                failed: false,
            },
            CALCULATION_STATE_COMPLETED,
            None,
            CALCULATION_COMPLETION,
        ),
        (
            "a cell that ended exactly at that span",
            SeededRun::Ended {
                ran_for: CALCULATION_COMPLETION,
                failed: false,
            },
            CALCULATION_STATE_COMPLETED,
            None,
            CALCULATION_COMPLETION,
        ),
        (
            "a cell that ran well past it",
            SeededRun::Ended {
                ran_for: Duration::from_secs(45),
                failed: false,
            },
            CALCULATION_STATE_COMPLETED,
            None,
            Duration::from_secs(45),
        ),
        (
            "a cell that raised past it",
            SeededRun::Ended {
                ran_for: Duration::from_secs(12),
                failed: true,
            },
            CALCULATION_STATE_FAILED,
            None,
            Duration::from_secs(12),
        ),
        (
            "a run that reported nothing past it",
            SeededRun::ReportedNothing {
                ran_for: Duration::from_secs(7),
            },
            CALCULATION_STATE_FAILED,
            Some(CALCULATION_RUN_NOT_REPORTED),
            Duration::from_secs(7),
        ),
        (
            "a run that reported nothing inside it",
            SeededRun::ReportedNothing {
                ran_for: Duration::from_millis(900),
            },
            CALCULATION_STATE_FAILED,
            Some(CALCULATION_RUN_NOT_REPORTED),
            CALCULATION_COMPLETION,
        ),
    ];

    for (case, run, expected, reason, completed_after) in &rows {
        let (id, submitted_at) = given_seeded_calculation(&engine, &session, run);
        let completed_at = submitted_at
            .checked_add(*completed_after)
            .expect("an instant this far on exists");

        let status = status_of(&router, case, &id).await;
        assert_eq!(
            status["State"].as_str(),
            Some(*expected),
            "case {case:?}: expected the state {expected:?}, got {status:?}"
        );
        assert_eq!(
            status["StateChangeReason"].as_str(),
            *reason,
            "case {case:?}: expected the reason {reason:?}, got {status:?}"
        );
        assert_reports_instant(case, &status, "SubmissionDateTime", submitted_at);
        assert_reports_instant(case, &status, "CompletionDateTime", completed_at);

        // The listing reports the same status out of the same record, so a client reading the
        // session's calculations sees what a status read reports.
        let listed = listed_status_of(&router, case, &session, &id).await;
        assert_eq!(
            listed, status,
            "case {case:?}: the listing must report what a status read does, got {listed:?}"
        );
    }
}

/// RULE, over the wire end to end: a calculation really submitted into a session that accepts
/// one settles once its code block has run, and the instant it reports as having completed
/// processing at is no earlier than the span its submission owed — the span runs from the
/// submission, so nothing settles before it has passed.
#[tokio::test]
async fn a_submitted_calculation_settles_no_sooner_than_the_span_it_owes() {
    let (_engine, router) = engine_and_emulator();
    given_spark_work_group(&router).await;

    let (status, started) = call(
        &router,
        "StartSession",
        &json!({
            "WorkGroup": WORK_GROUP,
            "EngineConfiguration": {
                "CoordinatorDpuSize": 1,
                "MaxConcurrentDpus": 2,
                "DefaultExecutorDpuSize": 1
            },
            "SessionIdleTimeoutInMinutes": 10
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: StartSession must be accepted, got {status} with {started:?}"
    );
    let session = started["SessionId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("setup: StartSession must answer with a SessionId, got {started:?}")
        })
        .to_string();
    let mut accepted = None;
    for _ in 0..POLL_LOOKS {
        let (status, read) = call(
            &router,
            "GetSessionStatus",
            &json!({ "SessionId": session }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: GetSessionStatus must answer 200 while polling, got {status} with {read:?}"
        );
        if read["Status"]["State"].as_str() == Some(SESSION_STATE_IDLE) {
            accepted = Some(());
            break;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        accepted.is_some(),
        "setup: the session {session} never reached {SESSION_STATE_IDLE}"
    );

    let case = "a print of an arithmetic expression";
    let (status, answer) = call(
        &router,
        "StartCalculationExecution",
        &json!({ "SessionId": session, "CodeBlock": "print(8 * 8)" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the submission must be accepted, got {status} with {answer:?}"
    );
    let id = answer["CalculationExecutionId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a submission must answer with an id, got {answer:?}")
        })
        .to_string();

    // The CONDITION is what is waited on: every look asks the service what state the calculation
    // is in, under a deadline far above the span the transition is due after.
    let mut last = Value::Null;
    let mut settled = None;
    for _ in 0..POLL_LOOKS {
        last = status_of(&router, case, &id).await;
        if last["State"].as_str() == Some(CALCULATION_STATE_COMPLETED) {
            settled = Some(last.clone());
            break;
        }
        assert_ne!(
            last["State"].as_str(),
            Some(CALCULATION_STATE_FAILED),
            "case {case:?}: this code block runs to its end, got {last:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    let settled = settled.unwrap_or_else(|| {
        panic!("case {case:?}: the calculation {id} never completed, last status {last:?}")
    });
    let submitted = settled["SubmissionDateTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: the instant it was submitted at must stand, got {settled:?}")
    });
    let completed = settled["CompletionDateTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: a settled calculation reports its completion, got {settled:?}")
    });
    assert!(
        completed - submitted >= CALCULATION_COMPLETION.as_secs_f64()
            - REPORTED_INSTANT_TOLERANCE,
        "case {case:?}: expected at least {} seconds between the submission and the completion, \
         got {} ({settled:?})",
        CALCULATION_COMPLETION.as_secs_f64(),
        completed - submitted
    );
}
