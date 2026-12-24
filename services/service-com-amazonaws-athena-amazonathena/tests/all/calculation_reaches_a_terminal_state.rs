// SPDX-License-Identifier: CC0-1.0

//! Every calculation submitted into a session reaches a TERMINAL state, driven end to end over
//! the same router the emulator boots.
//!
//! THE RULE UNDER TEST: `CalculationExecutionState` documents RUNNING as the state a
//! calculation "is running" in and COMPLETED, FAILED and CANCELED as the three states it is "no
//! longer running" in, so RUNNING is a state a calculation passes through and never one it
//! rests in. A submission therefore both ANSWERS the state it created the calculation in and
//! performs the run itself, so the run's outcome is recorded by the call that owes it rather
//! than by anything of this process outliving that call: a code block that runs to its end
//! settles COMPLETED and one that raises settles FAILED, each with the `CompletionDateTime`
//! that says when it stopped processing — and a calculation whose run never reported what it
//! came to at all stops running once nothing can still report for it, reporting FAILED with the
//! reason that change was made for.
//!
//! Each rule is asserted over a TABLE: the rows differ along the CODE BLOCK (a print of an
//! arithmetic expression, several lines, output outside ASCII, a block that raises) and, for
//! the second rule, along HOW FAR the clock has moved past the instant a run of the calculation
//! could still have reported.
//!
//! Nothing here waits on a span of the host's own speed: every transition is waited on by
//! POLLING the service for the state itself, under a deadline far above the span it is due
//! after, and a calculation that has to sit past a span this emulator owes is SEEDED with the
//! instants that put it there.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    self, CalculationRecord, CALCULATION_RUN_NOT_REPORTED, CALCULATION_RUN_REPORT_CEILING,
    CALCULATION_STATE_CANCELED, CALCULATION_STATE_COMPLETED, CALCULATION_STATE_CREATED,
    CALCULATION_STATE_FAILED, CALCULATION_STATE_RUNNING, PYSPARK_ENGINE_VERSION,
    SESSION_STATE_IDLE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::call;

/// The Spark enabled workgroup the sessions below run in.
const WORK_GROUP: &str = "spark-terminal-state";

/// The execution role a Spark workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where that workgroup writes, which is the working directory a session of it runs under.
const OUTPUT_LOCATION: &str = "s3://athena-results/terminal-state/";

/// How long a poll for a transition the clock owes keeps looking, and how long it waits
/// between looks. The deadline is far above the spans those transitions are due after, so what
/// is waited on is the CONDITION rather than a span of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 2_400;

/// Athena and Amazon S3 mounted on ONE shared engine, with the bucket the workgroup writes into
/// held in it: a calculation's output is SAVED as objects, so the run has somewhere to save
/// them.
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

/// Start one session over the wire and poll it to the state it accepts a calculation in,
/// handing back its `SessionId`.
async fn given_started_session(router: &MultiServiceRouter) -> String {
    let (status, started) = call(
        router,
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
    let session_id = started["SessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: StartSession must answer with a SessionId, got {started:?}"))
        .to_string();
    for _ in 0..POLL_LOOKS {
        let (status, read) = call(
            router,
            "GetSessionStatus",
            &json!({ "SessionId": session_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: GetSessionStatus must answer 200 while polling, got {status} with {read:?}"
        );
        if read["Status"]["State"].as_str() == Some(SESSION_STATE_IDLE) {
            return session_id;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("setup: the session {session_id} never reached {SESSION_STATE_IDLE}");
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

/// Poll the calculation `id` until it is in a state it can no longer leave, and answer the
/// status that reported it.
///
/// The CONDITION is what is waited on: every look asks the service what state the calculation
/// is in, under a deadline far above the span the transition is due after.
async fn settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let mut last = Value::Null;
    for _ in 0..POLL_LOOKS {
        last = status_of(router, case, id).await;
        if matches!(
            last["State"].as_str(),
            Some(CALCULATION_STATE_COMPLETED)
                | Some(CALCULATION_STATE_FAILED)
                | Some(CALCULATION_STATE_CANCELED)
        ) {
            return last;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the calculation {id} never stopped running, last status {last:?}");
}

/// RULE 1: a calculation submitted into a session that accepts one is answered with the state it
/// was created in and then STOPS RUNNING — COMPLETED for a code block that ran to its end,
/// FAILED for one that raised — reporting when it stopped processing.
#[tokio::test]
async fn every_submitted_calculation_stops_running() {
    let (_engine, router) = engine_and_emulator();
    given_spark_work_group(&router).await;
    let session = given_started_session(&router).await;

    // (case, the cell, the terminal state its code block comes to)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a print of an arithmetic expression",
            "print(8 * 8)",
            CALCULATION_STATE_COMPLETED,
        ),
        (
            "several lines",
            "total = 0\nfor n in range(1, 11):\n    total += n\nprint(total)",
            CALCULATION_STATE_COMPLETED,
        ),
        (
            "output outside ASCII",
            "print('Grüße ✓')",
            CALCULATION_STATE_COMPLETED,
        ),
        (
            "a code block that raises",
            "raise ValueError('no')",
            CALCULATION_STATE_FAILED,
        ),
    ];

    for (case, cell, expected) in &rows {
        let (status, answer) = call(
            &router,
            "StartCalculationExecution",
            &json!({ "SessionId": session, "CodeBlock": cell }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the submission must be accepted, got {status} with {answer:?}"
        );
        // What the submission ANSWERS is the state it created the calculation in, whatever the
        // run it performed came to.
        assert_eq!(
            answer["State"].as_str(),
            Some(CALCULATION_STATE_CREATED),
            "case {case:?}: expected the state {CALCULATION_STATE_CREATED:?}, got {answer:?}"
        );
        let id = answer["CalculationExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a submission must answer with an id, got {answer:?}")
            })
            .to_string();

        let status = settled(&router, case, &id).await;
        assert_eq!(
            status["State"].as_str(),
            Some(*expected),
            "case {case:?}: expected the state {expected:?}, got {status:?}"
        );
        assert!(
            status["CompletionDateTime"].as_f64().is_some(),
            "case {case:?}: a calculation that is no longer running reports when it stopped \
             processing, got {status:?}"
        );
        assert!(
            status["SubmissionDateTime"]
                .as_f64()
                .is_some_and(|instant| instant > 0.0),
            "case {case:?}: the instant it was submitted at must stand, got {status:?}"
        );
    }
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

/// Seed one calculation of `session_id` submitted `age` ago whose run reported NOTHING, and
/// hand back its `CalculationExecutionId`.
///
/// Seeding the stored instants is what puts a calculation at an exact point of its own clock
/// without waiting the span out; every call under test is made over the wire.
fn given_unreported_calculation(
    engine: &engine::InMemoryEngine,
    session_id: &str,
    age: Duration,
) -> String {
    let submitted_at = SystemTime::now()
        .checked_sub(age)
        .expect("an instant this far back exists");
    let record = CalculationRecord::submitted(
        state::new_calculation_execution_id(),
        session_id.to_string(),
        WORK_GROUP.to_string(),
        "print(8 * 8)".to_string(),
        submitted_at,
    );
    let id = record.id.clone();
    let store = state::service_state(engine).expect("setup: this service's state");
    store.lock().calculations.insert(record, None);
    id
}

/// RULE 2: a calculation whose run never reported what it came to is RUNNING only for as long
/// as a run of it could still report, and FAILED with the reason that change was made for from
/// then on — which every read of it agrees on.
#[tokio::test]
async fn a_calculation_nothing_reported_for_stops_running() {
    let (engine, router) = engine_and_emulator();
    given_spark_work_group(&router).await;
    let session = given_seeded_session(&engine);

    // (case, how long ago the calculation was submitted, the state it reads as, the reason it
    // reports) — the rows straddle the instant a run of it can no longer report
    // (`CALCULATION_RUN_REPORT_CEILING`): just inside it, at it, and well past it.
    let rows: Vec<(&str, Duration, &str, Option<&str>)> = vec![
        (
            "a run that could still report",
            CALCULATION_RUN_REPORT_CEILING
                .checked_sub(Duration::from_secs(10))
                .expect("a span inside the ceiling"),
            CALCULATION_STATE_RUNNING,
            None,
        ),
        (
            "a run that can no longer report",
            CALCULATION_RUN_REPORT_CEILING,
            CALCULATION_STATE_FAILED,
            Some(CALCULATION_RUN_NOT_REPORTED),
        ),
        (
            "a run nothing reported for long ago",
            CALCULATION_RUN_REPORT_CEILING
                .checked_mul(10)
                .expect("a span this far back exists"),
            CALCULATION_STATE_FAILED,
            Some(CALCULATION_RUN_NOT_REPORTED),
        ),
    ];

    for (case, age, expected, reason) in &rows {
        let id = given_unreported_calculation(&engine, &session, *age);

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
        // A calculation that is no longer running reports when it stopped processing; one that
        // still is reports no completion at all.
        assert_eq!(
            status["CompletionDateTime"].is_null(),
            *expected == CALCULATION_STATE_RUNNING,
            "case {case:?}: the completion instant must follow the state {expected:?}, got \
             {status:?}"
        );
        // The listing reports the same status out of the same record, so a client reading the
        // session's calculations sees the state a status read reports.
        let (code, listed) = call(
            &router,
            "ListCalculationExecutions",
            &json!({ "SessionId": session, "MaxResults": 100 }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ListCalculationExecutions must answer 200, got {code} with {listed:?}"
        );
        let entry = listed["Calculations"]
            .as_array()
            .and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| entry["CalculationExecutionId"].as_str() == Some(id.as_str()))
            })
            .unwrap_or_else(|| panic!("case {case:?}: expected {id} to be listed, got {listed:?}"))
            .clone();
        assert_eq!(
            (
                entry["Status"]["State"].as_str(),
                entry["Status"]["StateChangeReason"].as_str()
            ),
            (Some(*expected), *reason),
            "case {case:?}: the listing must report what a status read does, got {entry:?}"
        );
    }
}
