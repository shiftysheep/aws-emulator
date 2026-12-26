// SPDX-License-Identifier: CC0-1.0

//! How ONE refused request states the constraints its members broke, end to end over the
//! wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test, asserted over a table that spans the members and the operations it
//! reaches rather than one request: a refusal aggregates EVERY constraint each member's
//! value broke, counts them in its envelope, and states each one in the same frame — the
//! member path and the requirement, with no value half at all, not even for a member the
//! request carried no value for. Within one member the `@pattern` clause comes first,
//! because the expression is the shape of the value and a `@length` bound is a measure of
//! it; and a value carrying NO characters breaks the expression (which admits no empty
//! value) as well as the floor, so both are stated and counted.
//!
//! The rows differ along what the rule generalises over: the operation, the member and its
//! depth in the input (a top-level member, a member of a nested structure, a member reached
//! through one list of structures and through two of them), which constraints the value
//! breaks (the expression alone, a bound alone, both, or none) and which its target declares
//! at all (one row's target declares an expression and no bound), how the member fails (a
//! value the constraints refuse, a required member nothing was carried for) and how MANY
//! members one request gets wrong.
//!
//! The harness comes from `tests/all/pipeline_lifecycle.rs`, so every assertion goes
//! through the same router the production emulator builds.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{declaration, Emulator};

/// The pipeline each row addresses, created first so a refusal cannot be a lookup failing.
const FIXTURE: &str = "aggregate-clauses";

/// The `@pattern` `PipelineName`, `StageName` and `ActionName` share, as a refusal quotes
/// it: the expression without the `^`/`$` anchors the model spells it with
/// (`smithy_query(query="shape", shape="PipelineName,StageName,ActionName")`, each
/// `length 1..100` with this pattern).
const NAME_PATTERN: &str = r"[A-Za-z0-9.@\-_]+";

/// The `@pattern` `Version` and `ActionProvider` share, quoted the same way
/// (`smithy_query(query="shape", shape="Version")`: `length 1..9`, pattern
/// `^[0-9A-Za-z_-]+$`; `ActionTypeId$provider` reports `length 1..35` with the same
/// expression).
const VERSION_PATTERN: &str = r"[0-9A-Za-z_-]+";

/// The longest `PipelineName` the model takes
/// (`smithy_query(query="shape", shape="PipelineName")`).
const NAME_MAX_LENGTH: usize = 100;

/// The `@pattern` `ActionTypeOwner` declares, quoted the same way
/// (`smithy_query(query="shape", shape="ActionTypeOwner")`: pattern `^AWS|ThirdParty$` and
/// no `@length` at all, so a value this expression refuses earns that one clause).
const OWNER_PATTERN: &str = r"AWS|ThirdParty";

/// The longest `Version` the model takes
/// (`smithy_query(query="shape", shape="Version")`: `length 1..9`).
const VERSION_MAX_LENGTH: usize = 9;

/// The longest `ActionProvider` the model takes
/// (`smithy_query(query="shape", shape="ActionProvider")`: `length 1..35`).
const PROVIDER_MAX_LENGTH: usize = 35;

/// A `PipelineExecutionId` the modelled pattern admits, so a row about ANOTHER member of
/// the retry input is not also reported against this one.
const EXECUTION_ID: &str = "00000000-0000-4000-8000-00000000000a";

/// The requirement clause for a value outside its member's `@pattern`.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement clause for a value under its member's `@length` minimum.
fn min_length_requirement(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement clause for a value over its member's `@length` maximum.
fn max_length_requirement(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// One failure as the refusal frames it: the member path and the requirement, and nothing
/// of the value.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The whole message for `clauses`: AWS's counted envelope over them, joined by `"; "`.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        count => format!(
            "{count} validation errors detected: {}",
            clauses.join("; ")
        ),
    }
}

/// The two clauses an EMPTY value for `member` earns: the expression no empty value
/// satisfies, then the floor it is under.
fn empty_value_clauses(member: &str) -> Vec<String> {
    vec![
        clause(member, &pattern_requirement(NAME_PATTERN)),
        clause(member, &min_length_requirement(1)),
    ]
}

/// The same two clauses for a member whose target declares the `Version` expression.
fn empty_version_clauses(member: &str) -> Vec<String> {
    vec![
        clause(member, &pattern_requirement(VERSION_PATTERN)),
        clause(member, &min_length_requirement(1)),
    ]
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

/// The fixture declaration with `mutate` applied, wrapped as a whole `CreatePipeline`
/// request: how a row reaches a member through the stage and action LISTS a declaration
/// carries, rather than through the input's own members.
fn declaration_with(mutate: impl FnOnce(&mut Value)) -> Value {
    let mut pipeline = declaration(FIXTURE);
    mutate(&mut pipeline);
    json!({ "pipeline": pipeline })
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

#[tokio::test]
async fn one_refusal_states_every_constraint_each_member_broke() {
    let emulator = emulator_with_fixture().await;

    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "an empty name, whose target declares both an expression and a floor",
            "DeletePipeline",
            json!({"name": ""}),
            empty_value_clauses("name"),
        ),
        (
            "an empty version on another operation",
            "GetActionType",
            json!({"category": "Source", "owner": "AWS", "provider": "S3", "version": ""}),
            empty_version_clauses("version"),
        ),
        (
            "an empty provider, another member of that same operation",
            "GetActionType",
            json!({"category": "Source", "owner": "AWS", "provider": "", "version": "1"}),
            empty_version_clauses("provider"),
        ),
        (
            "an empty stage name reached through a nested structure",
            "ListPipelineExecutions",
            json!({
                "pipelineName": FIXTURE,
                "filter": {"succeededInStage": {"stageName": ""}},
            }),
            empty_value_clauses("filter.succeededInStage.stageName"),
        ),
        (
            "an empty action name",
            "PutActionRevision",
            json!({
                "pipelineName": FIXTURE,
                "stageName": "Source",
                "actionName": "",
                "actionRevision": action_revision(),
            }),
            empty_value_clauses("actionName"),
        ),
        (
            "a version only the expression refuses",
            "GetActionType",
            json!({"category": "Source", "owner": "AWS", "provider": "S3", "version": "1 2"}),
            vec![clause("version", &pattern_requirement(VERSION_PATTERN))],
        ),
        (
            "a value only the expression refuses",
            "DeletePipeline",
            json!({"name": "no spaces allowed"}),
            vec![clause("name", &pattern_requirement(NAME_PATTERN))],
        ),
        (
            "a value only the ceiling refuses",
            "DeletePipeline",
            json!({"name": "n".repeat(NAME_MAX_LENGTH + 1)}),
            vec![clause("name", &max_length_requirement(NAME_MAX_LENGTH))],
        ),
        (
            "a value past its ceiling that the expression refuses too",
            "DeletePipeline",
            json!({"name": "n n".repeat(NAME_MAX_LENGTH)}),
            vec![
                clause("name", &pattern_requirement(NAME_PATTERN)),
                clause("name", &max_length_requirement(NAME_MAX_LENGTH)),
            ],
        ),
        (
            "an empty stage name reached through a list of structures",
            "CreatePipeline",
            declaration_with(|pipeline| pipeline["stages"][1]["name"] = json!("")),
            empty_value_clauses("pipeline.stages.2.member.name"),
        ),
        (
            "an empty action name reached through two nested lists",
            "CreatePipeline",
            declaration_with(|pipeline| {
                pipeline["stages"][1]["actions"][0]["name"] = json!("")
            }),
            empty_value_clauses("pipeline.stages.2.member.actions.1.member.name"),
        ),
        (
            "an empty owner, whose target declares an expression and no bound at all",
            "GetActionType",
            json!({"category": "Source", "owner": "", "provider": "S3", "version": "1"}),
            vec![clause("owner", &pattern_requirement(OWNER_PATTERN))],
        ),
        (
            "an owner outside that expression",
            "GetActionType",
            json!({"category": "Source", "owner": "Nobody", "provider": "S3", "version": "1"}),
            vec![clause("owner", &pattern_requirement(OWNER_PATTERN))],
        ),
        (
            "a version one character past its ceiling",
            "GetActionType",
            json!({"category": "Source", "owner": "AWS", "provider": "S3",
                   "version": "v".repeat(VERSION_MAX_LENGTH + 1)}),
            vec![clause("version", &max_length_requirement(VERSION_MAX_LENGTH))],
        ),
        (
            "two empty members of one request, each breaking both its constraints",
            "GetActionType",
            json!({"category": "Source", "owner": "AWS", "provider": "", "version": ""}),
            [
                empty_version_clauses("provider"),
                empty_version_clauses("version"),
            ]
            .concat(),
        ),
        (
            "a required member the request carried no value for",
            "RetryStageExecution",
            json!({
                "pipelineName": FIXTURE,
                "stageName": "Source",
                "pipelineExecutionId": EXECUTION_ID,
            }),
            vec![clause("retryMode", "Member must not be null")],
        ),
        (
            "another operation's required member, also carried for",
            "GetActionType",
            json!({"category": "Source", "owner": "AWS", "provider": "S3"}),
            vec![clause("version", "Member must not be null")],
        ),
        (
            "two empty members in a single request",
            "RetryStageExecution",
            json!({
                "pipelineName": "",
                "stageName": "",
                "pipelineExecutionId": EXECUTION_ID,
                "retryMode": "FAILED_ACTIONS",
            }),
            [
                empty_value_clauses("pipelineName"),
                empty_value_clauses("stageName"),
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
            "case {case:?} on {operation}: expected the aggregate refusal, got {status} \
             {code} {message:?}"
        );
        assert!(
            !message.contains("Value null at"),
            "case {case:?} on {operation}: every clause carries the same frame, got \
             {message:?}"
        );
    }

    // The BOUNDARY of the bounds the rows above state: a value AT its member's published
    // ceiling is past validation, so the call is answered by the handler — which holds no
    // definition for the action type those values name — instead of being refused for its
    // length.
    let provider = "p".repeat(PROVIDER_MAX_LENGTH);
    let version = "v".repeat(VERSION_MAX_LENGTH);
    let (status, code, message) = emulator
        .refusal(
            "GetActionType",
            &json!({
                "category": "Source",
                "owner": "AWS",
                "provider": provider,
                "version": version,
            }),
        )
        .await;
    assert_eq!(
        (
            status,
            code.as_str(),
            message.as_str()
        ),
        (
            400,
            "ActionTypeNotFoundException",
            format!(
                "Action type with owner=AWS, category=Source, provider={provider} and \
                 version={version} does not exist."
            )
            .as_str()
        ),
        "values at their ceilings are past validation and reach the read, got {status} {code} \
         {message:?}"
    );

    // The control: a request every constraint admits is past validation entirely, so the
    // fixture is deleted rather than refused.
    emulator
        .ok("DeletePipeline", &json!({"name": FIXTURE}))
        .await;
}
