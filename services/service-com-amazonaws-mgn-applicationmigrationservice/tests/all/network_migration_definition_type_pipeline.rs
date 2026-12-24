// SPDX-License-Identifier: CC0-1.0

//! The `definitionType` a network migration definition is created under, end to end over
//! HTTP, and the pipeline the definition's execution then runs.
//!
//! The rule under test: an optional member the model declares on an operation's input is
//! part of the surface this service publishes — a request naming it is accepted, the value
//! is stored and every later read of the resource reports it (the value the model documents
//! the service maintains when the request named none) — and the member names a property of
//! the resource, not a different resource, so every stage the resource's execution runs
//! behaves the same whichever value of the member's catalog it carries.
//!
//! Here that member is `CreateNetworkMigrationDefinitionRequest.definitionType`
//! (`smithy_query(query="operation",operation="CreateNetworkMigrationDefinition")` →
//! `definitionType` → `DefinitionType`), whose own documentation states the value the
//! service maintains for a request that omits it, and the stages are the mapping run and
//! the code-generation run that follows it: a code-generation start is refused with the
//! modelled 409 `ConflictException` until the stage ahead of it has completed, and accepted
//! once it has.
//!
//! The rows span the class the rule generalises over: the omission, and each value the
//! model's `DefinitionType` catalog declares.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the service's state back
//! through its own operations. The store is reached directly only to move the clock past the
//! instant a started run's work is due to have finished — waiting for it would make the
//! outcome depend on how fast the host runs — and to prove a refused start recorded nothing.
//!
//! The harness (`Mgn`, `error_code`) is the one `application_lifecycle.rs` defines; the
//! definition and execution helpers are the ones `network_migration_mapping_start.rs`
//! defines, and the clock-rewind that carries a started mapping run to the instant its work
//! is due is the one `network_migration_pipeline_progress.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn};
use crate::network_migration_mapping_start::{
    definition_request, execution_id_of, is_uuid_shaped, job_id_of, staged_execution, start_mapping,
    START_MAPPING_SUCCESS,
};
use crate::network_migration_pipeline_progress::finish_mapping_job;

/// The modelled `http.uri` of each operation this suite drives, without the leading slash
/// the harness adds
/// (`smithy_query(query="operation",operation="CreateNetworkMigrationDefinition")` → `http`,
/// and the same for the others).
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const GET_DEFINITION: &str = "network-migration/GetNetworkMigrationDefinition";
const LIST_CODE_GENERATIONS: &str = "network-migration/ListNetworkMigrationCodeGenerations";
const START_CODE_GENERATION: &str = "network-migration/StartNetworkMigrationCodeGeneration";

/// The status `StartNetworkMigrationCodeGeneration` answers a success with: `201 Created`,
/// the status this service sends for the code-generation job the call creates, as the
/// mapping start answers for the job IT creates.
const START_CODE_GENERATION_SUCCESS: u16 = 201;

/// The model's `DefinitionType` values, in model order
/// (`smithy_query(query="shape",shape="DefinitionType")` → `values`).
const DEFINITION_TYPES: [&str; 2] = ["MIGRATION", "NEW_NETWORK"];

/// The `DefinitionType` a definition created without one is maintained under, as the
/// member's own documentation states ("If you omit this value, the definition type is
/// `MIGRATION`").
const MAINTAINED_DEFINITION_TYPE: &str = "MIGRATION";

/// A `CodeGenerationOutputFormatType` the code-generation start names. Source:
/// `smithy_query(query="shape",shape="CodeGenerationOutputFormatType")` → `values`.
const OUTPUT_FORMAT: &str = "CDK_L2";

/// The `ExecutionStatus` / `ExecutionStage` values this suite names. Source:
/// `smithy_query(query="shape",shape="ExecutionStatus")` → `values` and
/// `smithy_query(query="shape",shape="ExecutionStage")` → `values`.
const SUCCEEDED: &str = "SUCCEEDED";
const STAGE_MAPPING: &str = "MAPPING";
const STAGE_CODE_GENERATION: &str = "CODE_GENERATION";

/// The one sentence this service answers a start refused because the stage ahead of it has
/// not completed with: fixed text, with no part taken from the request.
const PREVIOUS_STAGE_INCOMPLETE_MESSAGE: &str =
    "The previous stage did not complete successfully; unable to start a new job.";

/// The rows: what the create named for `definitionType`, and the value the record must then
/// report.
fn definition_type_cases() -> Vec<(String, Option<&'static str>, &'static str)> {
    let mut cases = vec![(
        "no definitionType — the value the service maintains".to_string(),
        None,
        MAINTAINED_DEFINITION_TYPE,
    )];
    for definition_type in DEFINITION_TYPES {
        cases.push((
            format!("definitionType {definition_type}"),
            Some(definition_type),
            definition_type,
        ));
    }
    cases
}

/// `StartNetworkMigrationCodeGeneration` for one execution of one definition, naming one
/// output format.
async fn start_code_generation(mgn: &Mgn, definition_id: &str, execution_id: &str) -> (u16, Value) {
    mgn.call(
        START_CODE_GENERATION,
        &json!({
            "networkMigrationDefinitionID": definition_id,
            "networkMigrationExecutionID": execution_id,
            "codeGenerationOutputFormatTypes": [OUTPUT_FORMAT],
        }),
    )
    .await
}

/// `definitionType` is accepted by the create, reported by the definition's own reader, and
/// changes none of the pipeline its execution runs: a code-generation start is refused until
/// the mapping run has completed and accepted once it has, whichever definition type the
/// definition carries.
#[tokio::test]
async fn every_definition_type_is_accepted_and_runs_the_same_pipeline() {
    for (index, (case, named, expected)) in definition_type_cases().into_iter().enumerate() {
        let case = case.as_str();
        // Neither operation models an `accountID` member or an
        // `UninitializedAccountException`, so no `InitializeService` runs here.
        let mgn = Mgn::new();

        // The create accepts the member the model declares, and answers the value the
        // record carries.
        let mut request = definition_request(&format!("definition-type-plan-{index}"));
        if let Some(definition_type) = named {
            request["definitionType"] = json!(definition_type);
        }
        let (status, created) = mgn.call(CREATE_DEFINITION, &request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
             {created:?}"
        );
        assert_eq!(
            created["definitionType"].as_str(),
            Some(expected),
            "case {case:?}: the create must answer the stored definitionType, got {:?}",
            created["definitionType"]
        );
        let definition_id = created["networkMigrationDefinitionID"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: no networkMigrationDefinitionID in {created:?}")
            })
            .to_string();

        // The definition's own reader reports it: the value is state, not something the
        // create computed for its answer.
        let (status, read_back) = mgn
            .call(
                GET_DEFINITION,
                &json!({"networkMigrationDefinitionID": definition_id}),
            )
            .await;
        assert_eq!(
            (status, read_back["definitionType"].as_str()),
            (200, Some(expected)),
            "case {case:?}: the get must report the stored definitionType, got {status} with \
             {read_back:?}"
        );

        let execution_id =
            execution_id_of(case, &staged_execution(&mgn, case, &definition_id).await);

        // Nothing has run for the execution yet: the code-generation start has no completed
        // stage to generate from, so it is refused and records nothing.
        let (status, refused) = start_code_generation(&mgn, &definition_id, &execution_id).await;
        assert_eq!(
            (status, error_code(&refused)),
            (409, "ConflictException"),
            "case {case:?}: a code-generation start before the mapping run must be refused, got \
             {status} with {refused:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(PREVIOUS_STAGE_INCOMPLETE_MESSAGE),
            "case {case:?}: expected the message {PREVIOUS_STAGE_INCOMPLETE_MESSAGE:?}, got {:?}",
            refused["message"]
        );
        assert!(
            mgn.store()
                .lock()
                .network_migration_code_generation_jobs
                .is_empty(),
            "case {case:?}: a refused start must record no code-generation job"
        );

        // The mapping run, carried to the instant its work is due to have finished.
        let (status, mapped) = start_mapping(&mgn, &definition_id, &execution_id, None).await;
        assert_eq!(
            status, START_MAPPING_SUCCESS,
            "case {case:?}: StartNetworkMigrationMapping expected {START_MAPPING_SUCCESS}, got \
             {status} with {mapped:?}"
        );
        finish_mapping_job(&mgn, &job_id_of(case, &mapped), &execution_id);
        let settled = staged_execution(&mgn, case, &definition_id).await;
        assert_eq!(
            (settled["status"].as_str(), settled["stage"].as_str()),
            (Some(SUCCEEDED), Some(STAGE_MAPPING)),
            "case {case:?}: the mapping run must have succeeded, got {settled:?}"
        );

        // With that stage completed the code-generation run is accepted, and is reported by
        // its own reader under the execution it runs for.
        let (status, generated) = start_code_generation(&mgn, &definition_id, &execution_id).await;
        assert_eq!(
            status, START_CODE_GENERATION_SUCCESS,
            "case {case:?}: StartNetworkMigrationCodeGeneration expected \
             {START_CODE_GENERATION_SUCCESS}, got {status} with {generated:?}"
        );
        let job_id = job_id_of(case, &generated);
        assert!(
            is_uuid_shaped(&job_id),
            "case {case:?}: jobID must be in the modelled shape, got {job_id:?}"
        );
        let (status, listed) = mgn
            .call(
                LIST_CODE_GENERATIONS,
                &json!({
                    "networkMigrationDefinitionID": definition_id,
                    "networkMigrationExecutionID": execution_id,
                }),
            )
            .await;
        assert_eq!(
            (status, listed["items"][0]["jobID"].as_str()),
            (200, Some(job_id.as_str())),
            "case {case:?}: the listing must report the started run, got {status} with {listed:?}"
        );
        let running = staged_execution(&mgn, case, &definition_id).await;
        assert_eq!(
            running["stage"].as_str(),
            Some(STAGE_CODE_GENERATION),
            "case {case:?}: the execution must be at the stage the start moved it onto, got \
             {running:?}"
        );

        // The definition still carries the definition type it was created under: running the
        // pipeline is no edit of the record.
        let (_, after) = mgn
            .call(
                GET_DEFINITION,
                &json!({"networkMigrationDefinitionID": definition_id}),
            )
            .await;
        assert_eq!(
            after["definitionType"].as_str(),
            Some(expected),
            "case {case:?}: the definitionType must survive the pipeline, got {after:?}"
        );
    }
}
