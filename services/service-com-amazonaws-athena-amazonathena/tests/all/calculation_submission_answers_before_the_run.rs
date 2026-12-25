// SPDX-License-Identifier: CC0-1.0

//! WHEN a submitted calculation's run happens, driven end to end over the same router the
//! emulator boots (`restJson1`: the method and URI the model binds each operation to), so every
//! assertion is about what an SDK client observes.
//!
//! THE RULE UNDER TEST: `StartCalculationExecution` "submits calculations for execution within
//! a session" — the submission is ANSWERED with the calculation it created, in the state it
//! created it in ("CREATED - The calculation has been created and is ready to run",
//! `CalculationExecutionState`), and the run of the code block proceeds on its own from there.
//! So at the instant the submission is answered the calculation has not reached a terminal
//! state and the session it was submitted into is PROCESSING it: "BUSY - The session is
//! processing another task and is unable to accept a calculation" (`SessionStatus$State`),
//! which is what every read of the session reports and what a second submission into it is
//! refused by. The calculation then SETTLES on its own, in the terminal state its run came to,
//! with the result and the statistics that run produced — so the outcome a read reports is the
//! work the engine really did and not something the submitting call waited for.
//!
//! A call that performed the run itself cannot satisfy that rule: it answers only once the code
//! block is over, by which time the calculation has already left every non-terminal state a
//! client is supposed to observe and the session is free again.
//!
//! Each rule is asserted over a TABLE rather than one request: the rows differ along what the
//! cell DOES and what it comes to — a cell that prints, a cell that produces nothing, a cell
//! that computes a value, a cell that raises, and a cell that WAITS longer than the span a
//! calculation's completion is owed after — and the terminal state each one must settle in, so
//! the rule is read over the class rather than over one code block.
//!
//! The waiting row is what separates the rule from a submission that performs the run itself. A
//! cell that finishes in under the completion span leaves a calculation in flight either way,
//! because the completion is owed from the submission and is pushed out again when a longer run
//! reports ([`state::CalculationRecord::report`]) — so no reading of a STATE can tell the two
//! apart. What tells them apart is WHEN the submission is answered: the clock a calculation's
//! engine is given really waits out a wait the cell asks for (the `waiting` clock
//! `state::calculation_engine` builds, which "is for a run a client observes WHILE IT IS IN
//! FLIGHT"), so a submission carrying a cell that waits several times the completion span could
//! not be answered for at least that long if it ran the cell itself. Every submission in this
//! suite is therefore bounded by [`SUBMISSION_ANSWERED_WITHIN`], which that row exceeds by
//! multiples while an answer that only persists a record is three orders of magnitude inside it.
//!
//! Nothing here sleeps outside a poll loop and nothing asserts on elapsed time: the session is
//! seeded with the instants that put it past the span its resources are due after, the waiting
//! cell states its wait in the RUN's own seconds derived from [`state::CALCULATION_COMPLETION`],
//! and the one transition that is waited for — the calculation settling — is waited on by
//! POLLING for the state itself under a deadline far above the span it is due after.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    self, SessionRecord, CALCULATION_RUN_NOT_REPORTED, CALCULATION_STATE_CANCELED,
    CALCULATION_STATE_COMPLETED, CALCULATION_STATE_CREATED, CALCULATION_STATE_FAILED,
    ERROR_CODE_INVALID_INPUT, PYSPARK_ENGINE_VERSION, SESSION_STATE_BUSY, SESSION_STATE_IDLE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, engine_and_router};

/// The Spark enabled workgroup the session below runs in.
const WORK_GROUP: &str = "calculation-submission-answer";

/// The execution role that workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where that workgroup writes, which is the working directory a session started in it runs
/// under and therefore the folder its calculations save their output under.
const OUTPUT_LOCATION: &str = "s3://athena-results/submission-answer/";

/// A span long enough that a record seeded with it is past every span this emulator owes, for
/// as long as any test run takes.
const WELL_PAST_ANY_RUN: Duration = Duration::from_secs(3_600);

/// How long a poll for a transition the clock owes keeps looking, and how long it waits between
/// looks. The deadline is far above the span the transition is due after
/// ([`state::CALCULATION_COMPLETION`]), so what is waited on is the CONDITION rather than a span
/// of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 1_200;

/// The states a calculation can no longer leave.
const TERMINAL_CALCULATION_STATES: &[&str] = &[
    CALCULATION_STATE_COMPLETED,
    CALCULATION_STATE_FAILED,
    CALCULATION_STATE_CANCELED,
];

/// The most a SUBMISSION may take to be answered, however long the cell it carries runs for.
///
/// The deadline the promptness of the answer is read against, and the one bound in this suite
/// that is deliberately not generous, because it is the bound the rule is about. It is still
/// three orders of magnitude above what persisting a record costs, and a fraction of the wait
/// the cell below asks for, so neither side of it depends on how fast the host runs.
const SUBMISSION_ANSWERED_WITHIN: Duration = state::CALCULATION_COMPLETION;

/// How long the waiting cell below asks to wait, in the RUN's own seconds: several times the
/// deadline above, and several times the span a calculation's completion is owed after
/// ([`state::CALCULATION_COMPLETION`]), from which it is derived.
///
/// The clock a calculation's engine is given really waits such a wait out on the host, so a
/// submission that performed the run itself could not answer for at least this long.
const WAIT_PAST_THE_COMPLETION_SPAN: u64 = state::CALCULATION_COMPLETION.as_secs() * 5;

/// A cell that asks for that wait and then prints, so the run has work after the wait too.
fn waiting_cell() -> String {
    format!("import time\ntime.sleep({WAIT_PAST_THE_COMPLETION_SPAN})\nprint('woke')")
}

/// Submit `code_block` into `session_id` and answer `(status, body)` — refusing to wait longer
/// than [`SUBMISSION_ANSWERED_WITHIN`] for the answer, because a submission that waited for the
/// run is exactly the defect under test.
async fn submit(
    router: &MultiServiceRouter,
    case: &str,
    session_id: &str,
    code_block: &str,
) -> (u16, Value) {
    ::tokio::time::timeout(
        SUBMISSION_ANSWERED_WITHIN,
        call(
            router,
            "StartCalculationExecution",
            &json!({ "SessionId": session_id, "CodeBlock": code_block }),
        ),
    )
    .await
    .unwrap_or_else(|_| {
        panic!(
            "case {case:?}: the submission must be answered as the calculation it created, not \
             once the cell has run; nothing answered within {SUBMISSION_ANSWERED_WITHIN:?}"
        )
    })
}

/// Create the Spark enabled workgroup the session below runs in.
async fn given_spark_work_group(router: &MultiServiceRouter) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": WORK_GROUP,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": EXECUTION_ROLE,
                "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup {WORK_GROUP} must be created, got {status} with {created:?}"
    );
}

/// Seed one running session into `engine`'s store and hand back its `SessionId`.
///
/// Seeded through this service's own [`SessionRecord`] so the session is past the span its
/// resources are due after without waiting for it, and under the workgroup's output location so
/// a calculation of it has somewhere to save what its run wrote; every call under test is made
/// over the wire.
fn given_session(engine: &engine::InMemoryEngine) -> String {
    let id = state::new_session_id(None);
    let started_at = SystemTime::now()
        .checked_sub(WELL_PAST_ANY_RUN)
        .expect("an instant this far back exists");
    let mut record = SessionRecord::started(id.clone(), WORK_GROUP.to_string(), None, started_at);
    record.configuration.working_directory = Some(OUTPUT_LOCATION.to_string());
    let seeded = record.state_at(SystemTime::now());
    assert_eq!(
        seeded, SESSION_STATE_IDLE,
        "a seeded session must be able to accept a calculation, got {seeded:?}"
    );
    let store = state::service_state(engine).expect("this service's state");
    store.lock().sessions.insert(record);
    id
}

/// The `State` every read of the session `session_id` reports, asserted to be the one state:
/// `GetSession`, `GetSessionStatus` and the `SessionSummary` of `ListSessions` project the same
/// composed state, so a row that read only one of them would not be reading the session's state.
async fn session_state(router: &MultiServiceRouter, case: &str, session_id: &str) -> String {
    let (status, read) = call(router, "GetSession", &json!({ "SessionId": session_id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSession({session_id}) must answer 200, got {status} with {read:?}"
    );
    let state = read["Status"]["State"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a read must report a state, got {read:?}"))
        .to_string();

    let (status, status_read) = call(
        router,
        "GetSessionStatus",
        &json!({ "SessionId": session_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSessionStatus({session_id}) must answer 200, got {status} with \
         {status_read:?}"
    );
    assert_eq!(
        status_read["Status"]["State"].as_str(),
        Some(state.as_str()),
        "case {case:?}: GetSessionStatus must report {state:?}, got {status_read:?}"
    );

    let (status, listed) = call(
        router,
        "ListSessions",
        &json!({ "WorkGroup": WORK_GROUP, "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSessions must answer 200, got {status} with {listed:?}"
    );
    let in_listing = listed["Sessions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|entry| entry["SessionId"].as_str() == Some(session_id))
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry the session, got {listed:?}"));
    assert_eq!(
        in_listing["Status"]["State"].as_str(),
        Some(state.as_str()),
        "case {case:?}: the listing must report {state:?}, got {in_listing:?}"
    );

    state
}

/// `GetCalculationExecution` for `id`, which must be served.
async fn read_calculation(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(
        router,
        "GetCalculationExecution",
        &json!({ "CalculationExecutionId": id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCalculationExecution({id}) must answer 200, got {status} with {body:?}"
    );
    body
}

/// Poll the calculation `id` until it reaches a state it can no longer leave, and answer that
/// read.
async fn until_settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let mut last = Value::Null;
    for _ in 0..POLL_LOOKS {
        last = read_calculation(router, case, id).await;
        let state = last["Status"]["State"].as_str().unwrap_or_default();
        if TERMINAL_CALCULATION_STATES.contains(&state) {
            return last;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the calculation {id} never settled, last read {last:?}");
}

/// RULE: the submission answers with the calculation it CREATED and the run proceeds from
/// there, so the session is processing that calculation at the instant the submission is
/// answered and the calculation settles on its own in the state its run came to.
#[tokio::test]
async fn a_submission_is_answered_as_the_calculation_it_created_and_the_run_follows() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router).await;
    // ONE session for every row: it is idle again once the row's calculation has settled, which
    // is what makes each row a submission into a session able to accept one.
    let session = given_session(&engine);

    // (case, the code block, the terminal state its run must bring the calculation to)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a cell that prints",
            "print('submitted')".to_string(),
            CALCULATION_STATE_COMPLETED,
        ),
        (
            "a cell that produces no output at all",
            "x = 1 + 1".to_string(),
            CALCULATION_STATE_COMPLETED,
        ),
        (
            "an empty cell, which the modelled CodeBlock length admits",
            String::new(),
            CALCULATION_STATE_COMPLETED,
        ),
        (
            "a cell that computes a value and prints it",
            "print(sum(range(1000)))".to_string(),
            CALCULATION_STATE_COMPLETED,
        ),
        (
            "a cell that raises",
            "raise ValueError('no')".to_string(),
            CALCULATION_STATE_FAILED,
        ),
        (
            // The row the rule turns on: the run outlives the span the completion is owed
            // after, so a submission that performed it could only have answered once the
            // calculation was already terminal.
            "a cell whose wait outlives the span a completion is owed after",
            waiting_cell(),
            CALCULATION_STATE_COMPLETED,
        ),
    ];

    for (case, code_block, settles_in) in &rows {
        let case = *case;
        let settles_in = *settles_in;
        assert_eq!(
            session_state(&router, case, &session).await,
            SESSION_STATE_IDLE,
            "case {case:?}: the row starts on a session able to accept a calculation"
        );

        let (status, submitted) = submit(&router, case, &session, code_block).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the submission must be accepted, got {status} with {submitted:?}"
        );
        let id = submitted["CalculationExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a submission must answer with an id, got {submitted:?}")
            })
            .to_string();
        // What the submission REPORTS is the state it created the calculation in, never a state
        // the run brought it to.
        assert_eq!(
            submitted["State"].as_str(),
            Some(CALCULATION_STATE_CREATED),
            "case {case:?}: the submission must answer with the state it created the \
             calculation in, got {submitted:?}"
        );

        // At the instant the submission is answered the calculation has not reached a terminal
        // state and its session is processing it — which is only true of a submission that did
        // not wait for the run.
        let caught = read_calculation(&router, case, &id).await;
        let caught_state = caught["Status"]["State"].as_str().unwrap_or_default();
        assert!(
            !TERMINAL_CALCULATION_STATES.contains(&caught_state),
            "case {case:?}: a calculation read straight back from its submission must not have \
             settled yet, got {caught_state:?} in {caught:?}"
        );
        assert_eq!(
            session_state(&router, case, &session).await,
            SESSION_STATE_BUSY,
            "case {case:?}: the session must be processing the calculation it was just handed"
        );
        // And a session processing one accepts no second one, refused by the state it is in.
        let (refused_status, refused) = call(
            &router,
            "StartCalculationExecution",
            &json!({ "SessionId": session, "CodeBlock": "print('second')" }),
        )
        .await;
        assert_refusal(
            case,
            refused_status,
            &refused,
            ERROR_CODE_INVALID_INPUT,
            &state::session_not_accepting_calculations(SESSION_STATE_BUSY),
        );

        // The run then reports, on its own, and the calculation settles in the state that run
        // came to — with the result and the statistics of work that was really performed, not
        // the failure of a run nothing answered for.
        let settled = until_settled(&router, case, &id).await;
        assert_eq!(
            settled["Status"]["State"].as_str(),
            Some(settles_in),
            "case {case:?}: expected the calculation to settle in {settles_in:?}, got {settled:?}"
        );
        assert_ne!(
            settled["Status"]["StateChangeReason"].as_str(),
            Some(CALCULATION_RUN_NOT_REPORTED),
            "case {case:?}: the run must have reported what the code block came to, got \
             {settled:?}"
        );
        assert!(
            !settled["Result"]["StdOutS3Uri"].is_null()
                && !settled["Result"]["StdErrorS3Uri"].is_null(),
            "case {case:?}: a settled calculation must name the objects its run wrote, got \
             {settled:?}"
        );
        assert!(
            settled["Statistics"]["DpuExecutionInMillis"]
                .as_i64()
                .is_some_and(|millis| millis > 0),
            "case {case:?}: a settled calculation must report the time its run really took, got \
             {settled:?}"
        );

        // Nothing is processing on the session any more, so it takes the next row's submission.
        assert_eq!(
            session_state(&router, case, &session).await,
            SESSION_STATE_IDLE,
            "case {case:?}: the session must be free again once its calculation settled"
        );
    }
}

/// RULE (the other side of it): a calculation a client STOPS straight after the submission was
/// answered is CANCELLED rather than left in the state its run came to — a cancellation "on a
/// calculation that is already in a terminal state […] succeeds but has no effect", so a stop
/// that takes effect at all is one the client could make while the calculation was still in
/// flight.
#[tokio::test]
async fn a_calculation_can_be_stopped_straight_after_its_submission_was_answered() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router).await;

    // The rows differ along the cell submitted: what makes the stop take effect is the point of
    // the calculation's life, not what its code block does.
    let rows: &[(&str, &str)] = &[
        ("a cell that prints", "print('stop me')"),
        ("a cell that computes", "print(sum(range(1000)))"),
        ("a cell that raises", "raise ValueError('no')"),
    ];
    for &(case, code_block) in rows {
        let session = given_session(&engine);
        let (status, submitted) = submit(&router, case, &session, code_block).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the submission must be accepted, got {status} with {submitted:?}"
        );
        let id = submitted["CalculationExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a submission must answer with an id, got {submitted:?}")
            })
            .to_string();

        let (status, stopped) = call(
            &router,
            "StopCalculationExecution",
            &json!({ "CalculationExecutionId": id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the cancellation must be accepted, got {status} with {stopped:?}"
        );

        // The calculation the caller stopped ends CANCELED whatever its run went on to do, and
        // its session is free once that cancellation is complete.
        let settled = until_settled(&router, case, &id).await;
        assert_eq!(
            settled["Status"]["State"].as_str(),
            Some(CALCULATION_STATE_CANCELED),
            "case {case:?}: a calculation the caller stopped must end cancelled, got {settled:?}"
        );
        assert_eq!(
            session_state(&router, case, &session).await,
            SESSION_STATE_IDLE,
            "case {case:?}: the session must be free again once the cancellation is complete"
        );
    }
}
