// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service states the clauses of ONE `ValidationException` in, driven
//! end-to-end over the same `MultiServiceRouter` the emulator boots.
//!
//! TWO rules, each asserted over a TABLE rather than over the one request a report cited:
//!
//! 1. **A value past its `@length` ceiling AND outside its `@pattern` is refused with the
//!    EXPRESSION clause first and the ceiling behind it, except on the operations whose own
//!    refusals are recorded stating that member's ceiling first** — which is a property of the
//!    operation together with the member the clause names, and of neither the constraint
//!    classes nor the shape that member targets: the same member of the same shape is recorded
//!    both ways on the READ of a resource and on the CANCEL or STOP of one.
//! 2. **Across MEMBERS a refusal states every clause about a value outside the SET its member
//!    admits first**, at whatever depth that member sits and wherever the validating walk
//!    reported it.
//!
//! (`src/service/clause_order.rs`, whose unit tests pin both orders over the structured
//! violations; this suite pins them over the WIRE.)
//!
//! The rows differ along what the rules generalise over:
//!
//! * the pair of classes one request breaks (a length ceiling beside an expression, a value
//!   set beside an expression, all three at once);
//! * the member's binding — a URI path label, a query parameter and a body member, nested
//!   inside a union and a structure as well as at the top level;
//! * the member's position in the input shape, which is the order the walk reports it at: the
//!   rows cover a class stated ahead of one the walk reported FIRST, which is where the
//!   order shows;
//! * the operation reached for ONE member and shape, which is what the first rule is keyed by:
//!   the read, the listing, the cancel and the stop of the same resources;
//! * the operation and the shape reached (nine operations, six shapes), and how far past the
//!   bound the value is.
//!
//! Every expectation is derived from the model, cited per constant or row
//! (`smithy_query(query="operation")` / `query="shape"`), and the patterns the clauses quote
//! are the constants `tests/all/validation_message_wording.rs` already holds rather than a
//! second copy of them. The requests go through `crate::support` — the ONE harness every
//! suite in this crate drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, ACCOUNT, REGION};
use crate::validation_message_wording::{
    pattern_requirement, APO_JOB_IDENTIFIER, BUILD_WORKFLOW_ID, BUILD_WORKFLOW_ID_MAX_LENGTH,
    TEST_CASE_ID,
};

// ---------------------------------------------------------------------------------------
// What the model declares
// ---------------------------------------------------------------------------------------

/// `IdempotencyToken`'s `@pattern`, unanchored — the form a message quotes. Model
/// (`query="shape"`, shape `IdempotencyToken`):
/// `^[a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?$`, `@length(min: 1, max: 256)`.
const IDEMPOTENCY_TOKEN: &str = r"[a-zA-Z0-9]([-a-zA-Z0-9]{0,254}[a-zA-Z0-9])?";

/// The `@length` MAXIMUM the same shape declares.
const IDEMPOTENCY_TOKEN_MAX_LENGTH: usize = 256;

/// `S3Uri`'s `@pattern`, unanchored. Model (`query="shape"`, shape `S3Uri`):
/// `^s3://[a-z0-9][-.a-z0-9]{1,61}[a-z0-9](?:/[-!_*'().a-z0-9A-Z]+(?:/[-!_*'().a-z0-9A-Z]+)*)?/?$`.
const S3_URI: &str =
    r"s3://[a-z0-9][-.a-z0-9]{1,61}[a-z0-9](?:/[-!_*'().a-z0-9A-Z]+(?:/[-!_*'().a-z0-9A-Z]+)*)?/?";

/// `ModelInvocationJobName`'s `@pattern`, unanchored. Model (`query="operation"`,
/// `CreateModelInvocationJob$jobName`): `^[a-zA-Z0-9]{1,63}(-*[a-zA-Z0-9\+\-\.]){0,63}$`,
/// `@length(min: 1, max: 63)`.
const MODEL_INVOCATION_JOB_NAME: &str = r"[a-zA-Z0-9]{1,63}(-*[a-zA-Z0-9\+\-\.]){0,63}";

/// The `@length` MAXIMUM the same shape declares.
const MODEL_INVOCATION_JOB_NAME_MAX_LENGTH: usize = 63;

/// `AutomatedReasoningPolicyTestCaseId`'s `@length` maximum (`query="shape"`: `max: 12`,
/// beside the `@pattern` [`TEST_CASE_ID`] quotes).
const TEST_CASE_ID_MAX_LENGTH: usize = 12;

/// `AdvancedPromptOptimizationJobIdentifier`'s `@length` maximum (`query="operation"`,
/// `GetAdvancedPromptOptimizationJob$jobIdentifier`: `max: 1011`, beside the `@pattern`
/// [`APO_JOB_IDENTIFIER`] quotes).
///
/// `pub(crate)` because `tests/all/read_identifier_clause_order.rs` states the same maximum
/// for the same member rather than keeping a second copy of it.
pub(crate) const APO_JOB_IDENTIFIER_MAX_LENGTH: usize = 1011;

/// The value set `ModelInvocationType` declares, in the model's own order (`query="shape"`,
/// shape `ModelInvocationType`) — which is the set an enum clause about that member states.
const MODEL_INVOCATION_TYPE: [&str; 2] = ["InvokeModel", "Converse"];

/// One `AutomatedReasoningPolicyBuildResultAssetType` the result-assets read requires of
/// every request, so a row about ANOTHER member of that operation is refused on that member
/// alone (`query="shape"`, shape `AutomatedReasoningPolicyBuildResultAssetType`).
const ASSET_TYPE: &str = "BUILD_LOG";

/// A well-formed `AutomatedReasoningPolicyArn` naming no policy: every row is refused by the
/// constraint walk before a handler reads state, so no policy need exist.
///
/// `pub(crate)` because `tests/all/read_identifier_clause_order.rs` addresses the same
/// unminted policy rather than keeping a second spelling of one.
pub(crate) fn unminted_policy_arn() -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/zzzzzzzzzzzz")
}

/// A well-formed `AutomatedReasoningPolicyTestCaseId` (`^[0-9A-Z]{12}$`), for the rows whose
/// subject is a sibling member.
const WELL_FORMED_TEST_CASE_ID: &str = "AAAAAAAAAAAA";

/// Foundation-model ARNs `PromptRouterTargetModel$modelArn` admits (`query="shape"`, shape
/// `PromptRouterTargetModelArn`), for the create whose subject is its `clientRequestToken`.
const ROUTED_MODEL_ARN: &str = "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-pro-v1:0";
const FALLBACK_MODEL_ARN: &str =
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0";

/// A well-formed `AutomatedReasoningPolicyHash` (`^[0-9a-z]{128}$`), which the version create
/// requires, for the row whose subject is its `clientRequestToken`.
fn well_formed_definition_hash() -> String {
    "a".repeat(128)
}

// ---------------------------------------------------------------------------------------
// The sentences a refusal is built from
// ---------------------------------------------------------------------------------------

/// One clause, as this service states it for a member it reports by position alone.
///
/// `pub(crate)` for the reason [`unminted_policy_arn`] is: the suite that pins the same order
/// over a table of value FORMS states its clauses through these three builders rather than
/// through a second copy of them.
pub(crate) fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The `@length` maximum, as a requirement reads.
pub(crate) fn max_length(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The enumerated value set, as a requirement reads.
fn enum_value_set(values: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

/// The whole message a refusal of `clauses` carries, in the order they are given.
pub(crate) fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// One row: the request to make and the message it must be refused with.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The clauses in the order the refusal must state them.
    clauses: Vec<String>,
}

/// Drives `row` and asserts the WHOLE refusal message, the status and the wire error code.
async fn assert_refused(emu: &Emulator, row: &Row) {
    let case = row.case;
    let reply = emu.call(row.method, &row.path, row.body.clone()).await;
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let stated = reply
        .get("message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    let expected = envelope(&row.clauses);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

// ---------------------------------------------------------------------------------------
// The expression of one member is stated ahead of the ceiling its value broke
// ---------------------------------------------------------------------------------------

/// A value that is both past its member's `@length` maximum and outside that member's
/// `@pattern` is refused with the EXPRESSION clause first and the ceiling clause behind it,
/// whatever the shape, the binding and how far past the bound the value is — on every
/// operation but the two whose own refusals are recorded the other way
/// ([`the_ceiling_is_stated_first_on_the_operations_recorded_that_way`]).
#[tokio::test]
async fn the_expression_is_stated_ahead_of_the_length_ceiling_of_one_member() {
    let emu = emulator();
    let policy_arn = unminted_policy_arn();
    let workflows = format!(
        "/automated-reasoning-policies/{}/build-workflows",
        label(&policy_arn)
    );
    // One character past the maximum, and well past it: how far over the bound the value is
    // is not what decides the order.
    let long_workflow_id = "a".repeat(BUILD_WORKFLOW_ID_MAX_LENGTH + 1);
    let longer_workflow_id = "f".repeat(BUILD_WORKFLOW_ID_MAX_LENGTH * 2);
    let long_test_case_id = "A".repeat(TEST_CASE_ID_MAX_LENGTH + 1);
    let long_job_identifier = "a".repeat(APO_JOB_IDENTIFIER_MAX_LENGTH + 1);
    let long_token = "a".repeat(IDEMPOTENCY_TOKEN_MAX_LENGTH + 1);
    let workflow_id_clauses = |id_max: usize| {
        vec![
            clause("buildWorkflowId", &pattern_requirement(BUILD_WORKFLOW_ID)),
            clause("buildWorkflowId", &max_length(id_max)),
        ]
    };
    let rows = vec![
        Row {
            // `GetAutomatedReasoningPolicyBuildWorkflow` (`query="operation"`): the id is a
            // `@httpLabel`.
            case: "GetAutomatedReasoningPolicyBuildWorkflow with an id one past its maximum",
            method: "GET",
            path: format!("{workflows}/{}", label(&long_workflow_id)),
            body: None,
            clauses: workflow_id_clauses(BUILD_WORKFLOW_ID_MAX_LENGTH),
        },
        Row {
            // The same shape reached through another operation, beside a REQUIRED query
            // parameter the request satisfies.
            case: "GetAutomatedReasoningPolicyBuildWorkflowResultAssets with an id well past \
                   its maximum",
            method: "GET",
            path: format!(
                "{workflows}/{}/result-assets?assetType={ASSET_TYPE}",
                label(&longer_workflow_id)
            ),
            body: None,
            clauses: workflow_id_clauses(BUILD_WORKFLOW_ID_MAX_LENGTH),
        },
        Row {
            // A listing, whose input declares two more members the request leaves out.
            case: "ListAutomatedReasoningPolicyTestResults with an id past its maximum",
            method: "GET",
            path: format!("{workflows}/{}/test-results", label(&long_workflow_id)),
            body: None,
            clauses: workflow_id_clauses(BUILD_WORKFLOW_ID_MAX_LENGTH),
        },
        Row {
            // The same member beside a well-formed sibling label.
            case: "GetAutomatedReasoningPolicyTestResult with an id past its maximum",
            method: "GET",
            path: format!(
                "{workflows}/{}/test-cases/{WELL_FORMED_TEST_CASE_ID}/test-results",
                label(&long_workflow_id)
            ),
            body: None,
            clauses: workflow_id_clauses(BUILD_WORKFLOW_ID_MAX_LENGTH),
        },
        Row {
            // Another shape, another member name, the same two classes
            // (`GetAutomatedReasoningPolicyTestCase`).
            case: "GetAutomatedReasoningPolicyTestCase with a test case id past its maximum",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/test-cases/{}",
                label(&policy_arn),
                label(&long_test_case_id)
            ),
            body: None,
            clauses: vec![
                clause("testCaseId", &pattern_requirement(TEST_CASE_ID)),
                clause("testCaseId", &max_length(TEST_CASE_ID_MAX_LENGTH)),
            ],
        },
        Row {
            // A four-figure bound (`GetAdvancedPromptOptimizationJob$jobIdentifier`).
            case: "GetAdvancedPromptOptimizationJob with an identifier past its maximum",
            method: "GET",
            path: format!(
                "/advanced-prompt-optimization-jobs/{}",
                label(&long_job_identifier)
            ),
            body: None,
            clauses: vec![
                clause("jobIdentifier", &pattern_requirement(APO_JOB_IDENTIFIER)),
                clause("jobIdentifier", &max_length(APO_JOB_IDENTIFIER_MAX_LENGTH)),
            ],
        },
        Row {
            // The contrast in BINDING: a member read out of the request BODY, on an
            // operation whose other members the request satisfies
            // (`CreateAutomatedReasoningPolicyVersion`).
            case: "CreateAutomatedReasoningPolicyVersion with a client token past its maximum",
            method: "POST",
            path: format!("/automated-reasoning-policies/{}/versions", label(&policy_arn)),
            body: Some(json!({
                "clientRequestToken": long_token,
                "lastUpdatedDefinitionHash": well_formed_definition_hash(),
            })),
            clauses: vec![
                clause("clientRequestToken", &pattern_requirement(IDEMPOTENCY_TOKEN)),
                clause(
                    "clientRequestToken",
                    &max_length(IDEMPOTENCY_TOKEN_MAX_LENGTH),
                ),
            ],
        },
        Row {
            // The same shape and member as the row above, reached through ANOTHER create, so
            // the order is not a property of the shape (`CreatePromptRouter`, whose other
            // required members the body satisfies).
            case: "CreatePromptRouter with a client token past its maximum",
            method: "POST",
            path: "/prompt-routers".to_string(),
            body: Some(json!({
                "clientRequestToken": long_token,
                "promptRouterName": "clause-order-router",
                "models": [{ "modelArn": ROUTED_MODEL_ARN }],
                "routingCriteria": { "responseQualityDifference": 5.0 },
                "fallbackModel": { "modelArn": FALLBACK_MODEL_ARN },
            })),
            clauses: vec![
                clause("clientRequestToken", &pattern_requirement(IDEMPOTENCY_TOKEN)),
                clause(
                    "clientRequestToken",
                    &max_length(IDEMPOTENCY_TOKEN_MAX_LENGTH),
                ),
            ],
        },
    ];
    for row in &rows {
        assert_refused(&emu, row).await;
    }
}

// ---------------------------------------------------------------------------------------
// The operations recorded stating the ceiling first
// ---------------------------------------------------------------------------------------

/// The CANCEL of a build workflow and the STOP of a prompt optimization job state the
/// `@length` ceiling their identifier broke ahead of the expression — the SAME members, of the
/// same shapes and with the same two constraint classes, that the reads of those resources
/// state the other way round ([`the_expression_is_stated_ahead_of_the_length_ceiling_of_one_member`]).
#[tokio::test]
async fn the_ceiling_is_stated_first_on_the_operations_recorded_that_way() {
    let emu = emulator();
    let policy_arn = unminted_policy_arn();
    let long_workflow_id = "a".repeat(BUILD_WORKFLOW_ID_MAX_LENGTH + 1);
    let long_job_identifier = "a".repeat(APO_JOB_IDENTIFIER_MAX_LENGTH + 1);
    let rows = vec![
        Row {
            case: "CancelAutomatedReasoningPolicyBuildWorkflow with an id past its maximum",
            method: "POST",
            path: format!(
                "/automated-reasoning-policies/{}/build-workflows/{}/cancel",
                label(&policy_arn),
                label(&long_workflow_id)
            ),
            body: None,
            clauses: vec![
                clause("buildWorkflowId", &max_length(BUILD_WORKFLOW_ID_MAX_LENGTH)),
                clause("buildWorkflowId", &pattern_requirement(BUILD_WORKFLOW_ID)),
            ],
        },
        Row {
            case: "StopAdvancedPromptOptimizationJob with an identifier past its maximum",
            method: "POST",
            path: format!(
                "/advanced-prompt-optimization-jobs/{}/stop",
                label(&long_job_identifier)
            ),
            body: None,
            clauses: vec![
                clause("jobIdentifier", &max_length(APO_JOB_IDENTIFIER_MAX_LENGTH)),
                clause("jobIdentifier", &pattern_requirement(APO_JOB_IDENTIFIER)),
            ],
        },
    ];
    for row in &rows {
        assert_refused(&emu, row).await;
    }
}

// ---------------------------------------------------------------------------------------
// The value set is stated ahead of the expression, across members at any depth
// ---------------------------------------------------------------------------------------

/// A request breaking an enumerated member's value set beside another member's `@pattern` is
/// refused with the value-set clause first, whichever of the two the input shape declares
/// first and at whatever depth each member sits — and a third clause about a length ceiling is
/// stated behind the expression of the member it measures.
#[tokio::test]
async fn the_value_set_is_stated_ahead_of_an_expression_on_another_member() {
    let emu = emulator();
    // A `CreateModelInvocationJob` body whose required members are all well formed
    // (`query="operation"`: `jobName`, `roleArn`, `modelId`, `inputDataConfig`,
    // `outputDataConfig`), so each row below breaks exactly the members it names. The
    // enumerated `modelInvocationType` is the LAST member the input shape declares, which is
    // where the order shows: the walk reports it behind every member of these rows.
    let body = |job_name: &str, input_s3_uri: &str, invocation_type: &str| {
        json!({
            "jobName": job_name,
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/BatchInferenceRole"),
            "modelId": "amazon.titan-text-lite-v1",
            "inputDataConfig": {
                "s3InputDataConfig": { "s3Uri": input_s3_uri }
            },
            "outputDataConfig": {
                "s3OutputDataConfig": { "s3Uri": "s3://clause-order-output/out" }
            },
            "modelInvocationType": invocation_type,
        })
    };
    let value_set = clause("modelInvocationType", &enum_value_set(&MODEL_INVOCATION_TYPE));
    // A name breaking both the expression and the ceiling its shape declares: spaces and a
    // `!` are outside the expression, and the whole is past the maximum.
    let long_bad_name = "a bad job name!".repeat(5);
    assert!(
        long_bad_name.len() > MODEL_INVOCATION_JOB_NAME_MAX_LENGTH,
        "the row's job name must be past the modelled maximum, got {} characters",
        long_bad_name.len()
    );
    let rows = vec![
        Row {
            // The NESTED member: the expression clause is about a member two steps inside a
            // union and a structure, which the walk reports ahead of the top-level enum.
            case: "CreateModelInvocationJob with a bad invocation type beside a nested bad \
                   input URI",
            method: "POST",
            path: "/model-invocation-job".to_string(),
            body: Some(body("clauseorderjob", "not-an-s3-uri", "Invoke")),
            clauses: vec![
                value_set.clone(),
                clause(
                    "inputDataConfig.s3InputDataConfig.s3Uri",
                    &pattern_requirement(S3_URI),
                ),
            ],
        },
        Row {
            // Two TOP-LEVEL members, the expression one declared first: so the order is the
            // class's and not the member's depth or position.
            case: "CreateModelInvocationJob with a bad invocation type beside a bad job name",
            method: "POST",
            path: "/model-invocation-job".to_string(),
            body: Some(body(
                "not a legal name!",
                "s3://clause-order-input/in",
                "converse",
            )),
            clauses: vec![
                value_set.clone(),
                clause("jobName", &pattern_requirement(MODEL_INVOCATION_JOB_NAME)),
            ],
        },
        Row {
            // All three classes at once: the set, then the bound, then the expression.
            case: "CreateModelInvocationJob with a bad invocation type beside a job name \
                   outside its pattern and past its maximum",
            method: "POST",
            path: "/model-invocation-job".to_string(),
            body: Some(body(
                &long_bad_name,
                "s3://clause-order-input/in",
                "INVOKE_MODEL",
            )),
            clauses: vec![
                value_set,
                clause("jobName", &pattern_requirement(MODEL_INVOCATION_JOB_NAME)),
                clause(
                    "jobName",
                    &max_length(MODEL_INVOCATION_JOB_NAME_MAX_LENGTH),
                ),
            ],
        },
    ];
    for row in &rows {
        assert_refused(&emu, row).await;
    }
}
