// SPDX-License-Identifier: CC0-1.0

//! The `StateFilter` of Athena's calculation listing, driven end to end over the same router
//! the emulator boots, so every assertion is about what an SDK client observes.
//!
//! THE RULE UNDER TEST: `ListCalculationExecutions$StateFilter` targets the enumerated type
//! `CalculationExecutionState`, so a value that type does not hold is refused as a bad
//! request — this service's `InvalidRequestException` carrying the validation clause that
//! names the WIRE member and lists the type's value set — rather than answered with an empty
//! page or taken as a filter that matches nothing. What each accepted value then REPORTS is
//! asserted elsewhere, over a session whose calculations have settled
//! (`calculation_execution_listing::a_state_filter_reports_only_the_calculations_in_that_state`,
//! beside the terminal state a settled calculation reaches in
//! `calculation_reaches_a_terminal_state`); this suite is about which values the member admits
//! of at all.
//!
//! The rule is asserted over a TABLE rather than one request: the rows differ along HOW the
//! value sits outside the type — a word no enumerated type of this service holds, a state of
//! the session lifecycle, a member of the type in the wrong case, a member with trailing
//! space, and the empty value.
//!
//! Nothing here waits on the wall clock: the session is seeded with the instants that put it
//! past every span this emulator owes.

use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_athena_amazonathena::ops::types::CALCULATION_EXECUTION_STATE_VALUES;
use service_com_amazonaws_athena_amazonathena::state::{
    self, SessionRecord, ERROR_CODE_INVALID_INPUT, PYSPARK_ENGINE_VERSION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, engine_and_router};

/// The operation under test.
const OPERATION: &str = "ListCalculationExecutions";

/// The Spark enabled workgroup the session below runs in.
const WORK_GROUP: &str = "spark-calculation-state-filter";

/// The execution role a Spark workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// A span long enough that a session seeded as started that long ago is past every span this
/// emulator owes, for as long as any test run takes.
const WELL_PAST_ANY_RUN: Duration = Duration::from_secs(3_600);

/// The value set a clause about a calculation's state lists, in the order this service states
/// it: the members of `CalculationExecutionState`
/// (`smithy_query(query="shape",shape="CalculationExecutionState")` declares CREATING, CREATED,
/// QUEUED, RUNNING, CANCELING, CANCELED, COMPLETED, FAILED) as the front door in front of this
/// service lists them. The membership is checked against the model below, so this row cannot
/// name a value the type does not hold or miss one it does.
const STATED_CALCULATION_EXECUTION_STATE_SET: &[&str] = &[
    "CANCELING", "CREATED", "COMPLETED", "QUEUED", "CANCELED", "CREATING", "FAILED", "RUNNING",
];

/// Create the Spark enabled workgroup the session runs in.
async fn given_spark_work_group(router: &MultiServiceRouter) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": WORK_GROUP,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": EXECUTION_ROLE,
                "ResultConfiguration": { "OutputLocation": "s3://athena-results/calculations/" }
            }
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
/// Seeding through this service's own [`SessionRecord`] is what puts the session past the span
/// its resources are due after without waiting for it; every call below is made over the wire.
fn given_session(engine: &engine::InMemoryEngine) -> String {
    let id = state::new_session_id(None);
    let started_at = SystemTime::now()
        .checked_sub(WELL_PAST_ANY_RUN)
        .expect("an instant this far back exists");
    let record = SessionRecord::started(id.clone(), WORK_GROUP.to_string(), None, started_at);
    assert!(
        record.is_active_at(SystemTime::now()),
        "a seeded session must be running, got the state {:?}",
        record.state_at(SystemTime::now())
    );
    let store = state::service_state(engine).expect("this service's state");
    store.lock().sessions.insert(record);
    id
}

/// RULE: a `StateFilter` the enumerated type `CalculationExecutionState` does not hold is a bad
/// request, stated in this service's validation wording with the wire member and the type's
/// value set — not an empty page and not a filter that matches nothing.
///
/// The loop that follows the rows establishes ONLY that the member itself is not refused: each
/// value the model declares is accepted where the rows above are refused, so what the rows show
/// is a fact of the value they carried. What an accepted filter then reports is asserted over a
/// session holding settled calculations in
/// `calculation_execution_listing::a_state_filter_reports_only_the_calculations_in_that_state`,
/// which this suite does not repeat.
#[tokio::test]
async fn a_state_filter_outside_the_calculation_state_enum_is_refused() {
    // The value set the clause lists is the MODEL's set, whatever order it is stated in, so the
    // sentence below cannot drift from the type the member targets.
    let mut stated: Vec<&str> = STATED_CALCULATION_EXECUTION_STATE_SET.to_vec();
    stated.sort_unstable();
    let mut declared: Vec<&str> = CALCULATION_EXECUTION_STATE_VALUES.to_vec();
    declared.sort_unstable();
    assert_eq!(
        stated, declared,
        "case \"the stated value set\": expected the values the model declares: {declared:?}, \
         got {stated:?}"
    );

    let (engine, router) = engine_and_router();
    given_spark_work_group(&router).await;
    // A session this account holds throughout, so each refusal below is about the value the
    // filter carried rather than about the session the request named.
    let session = given_session(&engine);

    let expected = format!(
        "1 validation error detected: Value at 'stateFilter' failed to satisfy constraint: \
         Member must satisfy enum value set: [{}]",
        STATED_CALCULATION_EXECUTION_STATE_SET.join(", ")
    );

    // (case, the value the filter carried)
    let rows: Vec<(&str, &str)> = vec![
        (
            "a word no enumerated type of this service holds",
            "FINISHED",
        ),
        ("a state of the session lifecycle", "IDLE"),
        ("a member of the type in the wrong case", "completed"),
        ("a member of the type with trailing space", "COMPLETED "),
        ("the empty value", ""),
    ];
    for (case, filter) in &rows {
        let (status, refused) = call(
            &router,
            OPERATION,
            &json!({ "SessionId": session, "StateFilter": filter }),
        )
        .await;
        assert_refusal(case, status, &refused, ERROR_CODE_INVALID_INPUT, &expected);
    }

    // Every value the type holds is ACCEPTED on the same listing, so the rows above are refused
    // for the value they carried and not because the member is refused at all. This asserts
    // nothing about what such a filter reports — see the suite named in the doc comment.
    for state in CALCULATION_EXECUTION_STATE_VALUES {
        let (status, listed) = call(
            &router,
            OPERATION,
            &json!({ "SessionId": session, "StateFilter": state }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {state:?}: a value the model declares must be accepted, got {status} with \
             {listed:?}"
        );
    }
}
