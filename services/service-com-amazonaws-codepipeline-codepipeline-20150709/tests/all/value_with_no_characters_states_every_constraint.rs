// SPDX-License-Identifier: CC0-1.0

//! What a refusal states about a value that carries NO characters, driven end to end over
//! the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! THE RULE: one refusal states EVERY constraint a member's value broke and counts them in
//! its envelope, so a value carrying no characters — which satisfies neither the expression
//! its member declares (each one needs at least one character from its class) nor the
//! member's length minimum — is reported against both, the expression clause first. The one
//! member this service states the floor for alone is `reason`.
//!
//! The rows span what the rule generalises over: the operation and the member (a top-level
//! member, a member reached through a nested structure, and a member whose floor the model
//! leaves unstated and this service supplies) and how many members of one request carry
//! nothing. The boundary of the rule — what a value that DOES carry characters earns — and
//! the one member carved out of it are asserted in
//! `tests/all/value_with_no_characters_states_the_floor.rs`.
//!
//! The harness comes from `tests/all/pipeline_lifecycle.rs`, so every assertion goes through
//! the same router the production emulator builds.

use serde_json::{json, Value};
use service_com_amazonaws_codepipeline_codepipeline_20150709::state::RESOURCE_ARN_MIN_LENGTH;

use crate::pipeline_lifecycle::{declaration, Emulator};

/// The pipeline every row addresses, created first so a refusal cannot be a lookup failing.
const FIXTURE: &str = "every-constraint";

/// The `@pattern` `PipelineName` and `StageName` share, quoted the same way
/// (`smithy_query(query="shape", shape="PipelineName,StageName")`: each `length 1..100`
/// with this expression).
const NAME_PATTERN: &str = r"[A-Za-z0-9.@\-_]+";

/// The `@pattern` `ResourceArn` declares, quoted the same way
/// (`smithy_query(query="shape", shape="ResourceArn")`: pattern
/// `^arn:aws(-[\w]+)*:codepipeline:.+:[0-9]{12}:.+$` and no `@length` at all).
const RESOURCE_ARN_PATTERN: &str = r"arn:aws(-[\w]+)*:codepipeline:.+:[0-9]{12}:.+";

/// A `PipelineExecutionId` the modelled pattern admits, so a row about ANOTHER member of
/// the retry input is not also reported against this one.
const EXECUTION_ID: &str = "00000000-0000-4000-8000-00000000000a";

/// One failure as this service frames it: the member path and the requirement, and nothing
/// of the value.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement clause for a value under its member's length floor.
fn floor_requirement(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement clause for a value outside its member's expression.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The two clauses a value carrying no characters earns on `member`: the expression it does
/// not satisfy, then the floor it is under.
fn empty_value_clauses(member: &str, pattern: &str, min: usize) -> Vec<String> {
    vec![
        clause(member, &pattern_requirement(pattern)),
        clause(member, &floor_requirement(min)),
    ]
}

/// The whole message for `clauses`: AWS's counted envelope over them, joined by `"; "`.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        count => format!("{count} validation errors detected: {}", clauses.join("; ")),
    }
}

/// An `ActionRevision` every constraint admits, so a row about `actionName` is reported
/// against that member alone (`smithy_query(query="shape", shape="ActionRevision")`:
/// `revisionId`, `revisionChangeId` and `created`, all `@required`).
fn action_revision() -> Value {
    json!({
        "revisionId": "rev-1",
        "revisionChangeId": "change-1",
        "created": 1_700_000_000,
    })
}

/// An emulator holding the fixture pipeline.
async fn emulator_with_fixture() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreatePipeline",
            &json!({ "pipeline": declaration(FIXTURE) }),
        )
        .await;
    emulator
}

/// RULE: a value carrying no characters is reported against the expression it does not
/// satisfy AND the floor it is under, on every member that declares both, however the member
/// is reached.
#[tokio::test]
async fn a_value_carrying_no_characters_is_reported_against_every_constraint() {
    let emulator = emulator_with_fixture().await;

    // (case, operation, request, the clauses the refusal states)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a top-level member whose target declares a floor and an expression",
            "GetPipeline",
            json!({"name": ""}),
            empty_value_clauses("name", NAME_PATTERN, 1),
        ),
        (
            "another operation's top-level member",
            "PutActionRevision",
            json!({
                "pipelineName": FIXTURE,
                "stageName": "Source",
                "actionName": "",
                "actionRevision": action_revision(),
            }),
            empty_value_clauses("actionName", NAME_PATTERN, 1),
        ),
        (
            "a member reached through a nested structure",
            "ListPipelineExecutions",
            json!({"pipelineName": FIXTURE,
                   "filter": {"succeededInStage": {"stageName": ""}}}),
            empty_value_clauses("filter.succeededInStage.stageName", NAME_PATTERN, 1),
        ),
        (
            "a member whose floor the model leaves unstated",
            "ListTagsForResource",
            json!({"resourceArn": ""}),
            empty_value_clauses(
                "resourceArn",
                RESOURCE_ARN_PATTERN,
                RESOURCE_ARN_MIN_LENGTH as usize,
            ),
        ),
        (
            "two members of one request carrying nothing",
            "RetryStageExecution",
            json!({"pipelineName": "", "stageName": "",
                   "pipelineExecutionId": EXECUTION_ID,
                   "retryMode": "FAILED_ACTIONS"}),
            [
                empty_value_clauses("pipelineName", NAME_PATTERN, 1),
                empty_value_clauses("stageName", NAME_PATTERN, 1),
            ]
            .concat(),
        ),
    ];

    for (case, operation, body, clauses) in rows {
        let expected = envelope(&clauses);
        let (status, code, message) = emulator.refusal(operation, &body).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} on {operation}: expected every constraint stated, got {status} \
             {code} {message:?}"
        );
    }
}
