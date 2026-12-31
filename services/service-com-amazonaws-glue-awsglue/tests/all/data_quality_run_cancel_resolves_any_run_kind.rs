// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the id a data quality CANCEL resolves: one account-wide namespace of
//! run ids, read by both cancels of this surface.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE under test: this service's two kinds of data quality run — the rule recommendation run
//! a `StartDataQualityRuleRecommendationRun` records and the ruleset evaluation run a
//! `StartDataQualityRulesetEvaluationRun` records — are addressed by ids drawn from ONE
//! namespace, and neither cancel's `RunId` is modelled as narrower than the other's, so EITHER
//! cancel resolves the id against the account's whole registry of data quality runs and stops
//! the run it names: a run still in flight moves into `STOPPING` and is owed `STOPPED` by the
//! clock one span later, and the stopped run produces nothing further. Only an id no run of
//! ANY kind carries is the modelled `EntityNotFoundException`. The ANSWER belongs to the
//! endpoint: a cancel reports the run and its status when the run is of the kind that endpoint
//! reports on, and carries no member when it stopped a run of the other kind.
//!
//! The rows differ along which endpoint the cancel arrived on, which kind of run the id was
//! minted by, and whether the run was still in flight or had already finished.
//!
//! The due instants the lifecycle turns on are read and moved THROUGH THE STORE rather than
//! slept for, so what a row observes never depends on how fast the host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, ComAmazonawsGlueAwsglueState, DATA_QUALITY_RUN_ID_PREFIX,
    DATA_QUALITY_RUN_STATE_STARTING, DATA_QUALITY_RUN_STATE_STOPPED,
    DATA_QUALITY_RUN_STATE_STOPPING, DATA_QUALITY_RUN_STATE_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator_on, error_code, error_message, ok};

/// The IAM role every start below names: "An IAM role supplied to encrypt the results of the
/// run."
const ROLE: &str = "arn:aws:iam::000000000000:role/glue-data-quality-role";

/// The database every table of this suite lives in.
const DATABASE: &str = "dq_any_kind_db";

/// The bucket every table of this suite points its data at.
const DATA_BUCKET: &str = "dq-any-kind-data";

/// The ruleset every evaluation run below evaluates.
const RULESET: &str = "dq-any-kind-ruleset";

/// Which kind of data quality run a row's id was minted by: each kind has its own start and
/// its own single-run read, and the rule is that the CANCELS do not care which it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunKind {
    RuleRecommendation,
    RulesetEvaluation,
}

impl RunKind {
    /// The operation that cancels a run of this kind, i.e. the endpoint whose own answer names
    /// the run.
    fn cancel_operation(self) -> &'static str {
        match self {
            Self::RuleRecommendation => "CancelDataQualityRuleRecommendationRun",
            Self::RulesetEvaluation => "CancelDataQualityRulesetEvaluationRun",
        }
    }

    /// The single-run read of a run of this kind.
    fn get_operation(self) -> &'static str {
        match self {
            Self::RuleRecommendation => "GetDataQualityRuleRecommendationRun",
            Self::RulesetEvaluation => "GetDataQualityRulesetEvaluationRun",
        }
    }

    /// The member the finished run of this kind would report had it not been stopped: a
    /// recommendation run recommends a ruleset, an evaluation run publishes result ids.
    fn produced_member(self) -> &'static str {
        match self {
            Self::RuleRecommendation => "RecommendedRuleset",
            Self::RulesetEvaluation => "ResultIds",
        }
    }
}

/// An emulator plus the engine it runs on, so a test can move the due instants the run
/// lifecycle turns on instead of waiting for them.
///
/// Amazon S3 is mounted on the same engine because an evaluation run READS the objects behind
/// its data source's table, over the emulator's own in-process callback.
fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = emulator_on(engine.clone());
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Store the shared database holding `table`, with one object staged under the prefix the
/// table points at: the catalog state the starts below are resolved against.
async fn store_table(router: &MultiServiceRouter, table: &str) {
    let (status, parsed) = call(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert!(
        status == 200 || error_code(&parsed).ends_with("AlreadyExistsException"),
        "CreateDatabase must answer 200 or report the database is already stored, got {status} \
         with {parsed}"
    );
    let client = crate::wire::s3_client(router);
    // The bucket is shared by every row, so the create of an existing one is no failure.
    let _ = client.create_bucket().bucket(DATA_BUCKET).send().await;
    client
        .put_object()
        .bucket(DATA_BUCKET)
        .key(format!("{table}/rows.csv"))
        .body(aws_sdk_s3::primitives::ByteStream::from(
            b"row-1\n".to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("the data of {table} must be staged, got {error:?}"));
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": table,
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": {
                    "Location": format!("s3://{DATA_BUCKET}/{table}/"),
                    "Columns": [{ "Name": "id", "Type": "string" }],
                },
            },
        }),
    )
    .await;
}

/// Store the ruleset every evaluation run below evaluates.
async fn store_ruleset(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateDataQualityRuleset",
        &json!({ "Name": RULESET, "Ruleset": "Rules = [\n    ColumnExists \"id\"\n]" }),
    )
    .await;
}

/// Start a run of `kind` over `table` and answer the `RunId` it minted.
async fn start_run(router: &MultiServiceRouter, kind: RunKind, table: &str) -> String {
    let data_source = json!({ "GlueTable": { "DatabaseName": DATABASE, "TableName": table } });
    let (operation, body) = match kind {
        RunKind::RuleRecommendation => (
            "StartDataQualityRuleRecommendationRun",
            json!({ "DataSource": data_source, "Role": ROLE }),
        ),
        RunKind::RulesetEvaluation => (
            "StartDataQualityRulesetEvaluationRun",
            json!({ "DataSource": data_source, "Role": ROLE, "RulesetNames": [RULESET] }),
        ),
    };
    let started = ok(router, operation, &body).await;
    started
        .get("RunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation} must answer the RunId it minted, got {started}"))
        .to_string()
}

/// What the single-run read of `kind` reports for one run.
async fn get_run(router: &MultiServiceRouter, kind: RunKind, run_id: &str) -> Value {
    ok(router, kind.get_operation(), &json!({ "RunId": run_id })).await
}

/// The `Status` a reported run carries.
fn reported_status(run: &Value) -> &str {
    run.get("Status").and_then(Value::as_str).unwrap_or_default()
}

/// Move the due instant of every unsettled run of BOTH kinds to `at`, so a row can hold the
/// transient window open or make the owed transition due without sleeping.
fn set_due_instant(engine: &Arc<engine::InMemoryEngine>, at: SystemTime) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    for run in &mut store.data_quality_rule_recommendation_runs {
        if run.settles_at.is_some() {
            run.settles_at = Some(at);
        }
    }
    for run in &mut store.data_quality_ruleset_evaluation_runs {
        if run.settles_at.is_some() {
            run.settles_at = Some(at);
        }
    }
}

/// An instant far enough out that no owed transition falls due during a test.
fn far_future() -> SystemTime {
    SystemTime::now() + Duration::from_secs(3600)
}

/// An instant already past, so the next call settles what the clock owed.
fn already_past() -> SystemTime {
    SystemTime::now() - Duration::from_secs(1)
}

// ---------------------------------------------------------------------------
// Either cancel stops the run the id names
// ---------------------------------------------------------------------------

/// A cancel stops the data quality run its `RunId` names whichever kind of run that is and
/// whichever of the two cancels it arrived on: the run moves into `STOPPING`, the clock owes it
/// `STOPPED`, and the stopped run produces nothing.
///
/// The rows are the four pairings of the endpoint the cancel arrived on with the kind of run
/// the id was minted by — the two matching pairs and the two crossed ones.
#[tokio::test]
async fn either_cancel_stops_a_run_of_either_kind() {
    let (router, engine) = emulator_with_engine();
    store_ruleset(&router).await;

    let cases = [
        (
            "a recommendation run cancelled through its own endpoint",
            RunKind::RuleRecommendation,
            RunKind::RuleRecommendation,
            "own_recommendation",
        ),
        (
            "an evaluation run cancelled through its own endpoint",
            RunKind::RulesetEvaluation,
            RunKind::RulesetEvaluation,
            "own_evaluation",
        ),
        (
            "a recommendation run cancelled through the evaluation endpoint",
            RunKind::RuleRecommendation,
            RunKind::RulesetEvaluation,
            "crossed_recommendation",
        ),
        (
            "an evaluation run cancelled through the recommendation endpoint",
            RunKind::RulesetEvaluation,
            RunKind::RuleRecommendation,
            "crossed_evaluation",
        ),
    ];

    for (case, started, cancelled_through, table) in cases {
        store_table(&router, table).await;
        let run_id = start_run(&router, started, table).await;

        // The run is held in flight, so what the cancel moves is a run the clock has not
        // finished.
        set_due_instant(&engine, far_future());
        let in_flight = get_run(&router, started, &run_id).await;
        assert_eq!(
            reported_status(&in_flight),
            DATA_QUALITY_RUN_STATE_STARTING,
            "case {case}: the run must still be in flight before the cancel, got {in_flight}"
        );

        let (status, answered) = call(
            &router,
            cancelled_through.cancel_operation(),
            &json!({ "RunId": &run_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: the cancel of a run this account holds is served, got {status} with \
             {answered}"
        );
        // The answer is the endpoint's own: the run and its status when the run is of the kind
        // this endpoint reports on, and no member at all when it is of the other kind.
        if cancelled_through == started {
            assert_eq!(
                answered,
                json!({ "RunId": &run_id, "Status": DATA_QUALITY_RUN_STATE_STOPPING }),
                "case {case}: the cancel answers the run it stopped and the status it left it \
                 in, got {answered}"
            );
        } else {
            assert!(
                answered.get("RunId").is_none() && answered.get("Status").is_none(),
                "case {case}: a cancel that stopped a run of the other kind answers no member, \
                 got {answered}"
            );
        }

        let stopping = get_run(&router, started, &run_id).await;
        assert_eq!(
            reported_status(&stopping),
            DATA_QUALITY_RUN_STATE_STOPPING,
            "case {case}: a cancelled run is draining, got {stopping}"
        );

        // The stop the clock owes it: once due, the run is STOPPED and produced nothing.
        set_due_instant(&engine, already_past());
        let stopped = get_run(&router, started, &run_id).await;
        assert_eq!(
            reported_status(&stopped),
            DATA_QUALITY_RUN_STATE_STOPPED,
            "case {case}: the clock owes a cancelled run its stop, got {stopped}"
        );
        assert!(
            stopped.get(started.produced_member()).is_none(),
            "case {case}: a run that was stopped reports no {}, got {stopped}",
            started.produced_member()
        );
    }
}

/// A cancel through EITHER endpoint of a run that has already finished is served and changes
/// nothing: the run keeps the status it finished in and everything it reported before the
/// cancel it reports after it.
///
/// The rows are the kind of run that finished crossed with the endpoint the cancel arrived on.
#[tokio::test]
async fn either_cancel_of_a_finished_run_of_either_kind_changes_nothing() {
    let (router, engine) = emulator_with_engine();
    store_ruleset(&router).await;

    for (case, started, cancelled_through, table) in [
        (
            "a finished recommendation run through the evaluation endpoint",
            RunKind::RuleRecommendation,
            RunKind::RulesetEvaluation,
            "finished_recommendation",
        ),
        (
            "a finished evaluation run through the recommendation endpoint",
            RunKind::RulesetEvaluation,
            RunKind::RuleRecommendation,
            "finished_evaluation",
        ),
    ] {
        store_table(&router, table).await;
        let run_id = start_run(&router, started, table).await;
        set_due_instant(&engine, already_past());
        let before = get_run(&router, started, &run_id).await;
        assert_eq!(
            reported_status(&before),
            DATA_QUALITY_RUN_STATE_SUCCEEDED,
            "case {case}: the run must have finished before the cancel, got {before}"
        );

        let (status, answered) = call(
            &router,
            cancelled_through.cancel_operation(),
            &json!({ "RunId": &run_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: the cancel of a finished run is served, got {status} with {answered}"
        );
        let after = get_run(&router, started, &run_id).await;
        assert_eq!(
            after, before,
            "case {case}: a cancel of a finished run changes nothing, got {after} after {before}"
        );
    }
}

/// An id no run of EITHER kind carries is the only miss left: both cancels answer 400 with
/// their modelled `EntityNotFoundException`, naming the account and the id the request sent —
/// and a run of the other kind that DOES exist is not what they report.
///
/// The rows are the token behind the prefix: one nothing drew, one of a single character, and
/// one of the minted width.
#[tokio::test]
async fn an_id_no_run_of_either_kind_carries_is_the_modelled_miss() {
    let (router, engine) = emulator_with_engine();
    store_ruleset(&router).await;
    // Both kinds of run exist in this account, so a miss below is a miss of the ID and not of
    // an empty registry.
    store_table(&router, "present_recommendation").await;
    store_table(&router, "present_evaluation").await;
    let recommendation = start_run(
        &router,
        RunKind::RuleRecommendation,
        "present_recommendation",
    )
    .await;
    let evaluation =
        start_run(&router, RunKind::RulesetEvaluation, "present_evaluation").await;
    set_due_instant(&engine, far_future());

    for (case, token) in [
        ("a token nothing drew", "0123456789abcdef".to_string()),
        ("a single character of token", "f".to_string()),
        ("a token of the minted width", "e".repeat(40)),
    ] {
        let run_id = format!("{DATA_QUALITY_RUN_ID_PREFIX}{token}");
        for kind in [RunKind::RuleRecommendation, RunKind::RulesetEvaluation] {
            let operation = kind.cancel_operation();
            let (status, body) = call(&router, operation, &json!({ "RunId": &run_id })).await;
            assert_eq!(
                status, 400,
                "case {case} through {operation}: a cancel of a run nothing minted is refused, \
                 got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with("EntityNotFoundException"),
                "case {case} through {operation}: expected EntityNotFoundException, got {} in \
                 {body}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                messages::data_quality_run_not_found(&run_id),
                "case {case} through {operation}: the miss must name the requested id, got {:?}",
                error_message(&body)
            );
        }
    }

    // Neither refusal touched the runs this account does hold: both are still in flight.
    for (kind, run_id) in [
        (RunKind::RuleRecommendation, &recommendation),
        (RunKind::RulesetEvaluation, &evaluation),
    ] {
        let run = get_run(&router, kind, run_id).await;
        assert_eq!(
            reported_status(&run),
            DATA_QUALITY_RUN_STATE_STARTING,
            "case {kind:?}: a refused cancel leaves the stored run in flight, got {run}"
        );
    }
}
