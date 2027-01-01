// SPDX-License-Identifier: CC0-1.0

//! WHICH operations of this service state a constraint refusal by the member's POSITION
//! ALONE, driven end-to-end over the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **Whether a `ValidationException` clause quotes the value a member held is decided first
//! by the OPERATION whose input carried it: an operation this service is recorded stating by
//! position alone (`1 validation error detected: Value at '<member>' failed to satisfy
//! constraint: <requirement>`) states EVERY member of its input that way, whatever shape the
//! member reaches, whatever binding carried it and whatever constraint class failed.** Amazon
//! Bedrock's control plane answers one endpoint out of several request validators, and which
//! one words an operation's refusals is a property of that operation — the model declares the
//! members on both sides identically, so nothing in it marks the difference and the catalogue
//! (`src/service/validation.rs`, `VALUE_FREE_OPERATIONS`) is recorded service metadata.
//!
//! An operation OUTSIDE that catalogue keeps the shape and binding rules
//! (`tests/all/refused_subject_follows_the_member_shape.rs` and
//! `tests/all/refused_value_is_quoted_by_binding.rs` are their suites), which is what
//! [`an_operation_outside_the_catalogue_quotes_what_it_refused`] pins: the decision is the
//! operation's, not a sentence that quotes nothing anywhere.
//!
//! # What the table below generalises over
//!
//! One row per independent input along the axes the rule spans: the OPERATION (all the
//! catalogue names, over GET, POST, PUT and DELETE), the MEMBER reaching it (`nextToken`,
//! `policyArn`, `promptRouterArn`, `nameContains`, `sortBy`, `statusEquals`, `jobName`,
//! `storageDestination`, `lastUpdatedDefinitionHash`), the BINDING carrying it (a URI path
//! label, a query parameter and a
//! top-level body member), and the CONSTRAINT CLASS the value breaks (a `@length` maximum, a
//! `@pattern` and an enum's value set) — several operations crossed against more than one of
//! them, so no row's answer can be read off its member or its class alone.
//!
//! Every requirement is derived from the model, cited per row
//! (`smithy_query(query="operation")` / `query="shape"`); what the enum SET states is
//! `tests/all/enum_value_set_listing.rs`' rule. The requests go through `crate::support` —
//! the ONE harness every suite in this crate drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, ACCOUNT, REGION};

/// The `@length` maximum `PaginationToken` declares, the shape every `nextToken` of this
/// service reaches (`smithy_query(query="shape",shape="PaginationToken")`:
/// `@length(min: 1, max: 2048)`, `@pattern ^\S*$`).
const PAGINATION_TOKEN_MAX_LENGTH: usize = 2048;

/// The `@length` maximum `PromptRouterArn` declares
/// (`smithy_query(query="shape",shape="PromptRouterArn")`: `@length(min: 1, max: 2048)`).
const PROMPT_ROUTER_ARN_MAX_LENGTH: usize = 2048;

/// The `@length` maximum `ModelInvocationJobName` declares, the shape
/// `ListModelInvocationJobs$nameContains` reaches
/// (`smithy_query(query="shape",shape="ModelInvocationJobName")`: `@length(min: 1, max: 63)`).
const JOB_NAME_MAX_LENGTH: usize = 63;

/// `AutomatedReasoningPolicyArn`'s `@pattern` as a requirement QUOTES it: the model anchors
/// both ends, so the expression the whole value must match is the model's own without them
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`).
const POLICY_ARN_EXPRESSION: &str = r"arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?";

/// `AutomatedReasoningPolicyHash`'s `@pattern` as a requirement QUOTES it, the shape
/// `CreateAutomatedReasoningPolicyVersion$lastUpdatedDefinitionHash` reaches
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyHash")`: `@length(min: 128,
/// max: 128)`, `@pattern ^[0-9a-z]{128}$`).
const DEFINITION_HASH_EXPRESSION: &str = r"[0-9a-z]{128}";

/// The length that shape declares, both as its minimum and as its maximum.
const DEFINITION_HASH_LENGTH: usize = 128;

/// A `lastUpdatedDefinitionHash` the shape's own form admits, for the row whose subject is
/// another member of the same operation.
fn definition_hash() -> String {
    "a".repeat(DEFINITION_HASH_LENGTH)
}

/// A value of that shape's LENGTH whose characters its expression does not admit, so a
/// request carrying it breaks the `@pattern` alone.
fn definition_hash_outside_its_pattern() -> String {
    "A".repeat(DEFINITION_HASH_LENGTH)
}

/// A well-formed `AutomatedReasoningPolicyArn` of this endpoint, for the rows whose subject is
/// another member of the same operation.
fn policy_arn() -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/abcdef123456")
}

/// The `@length` maximum `AutomatedReasoningPolicyArn` declares
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`: `@length(min: 1,
/// max: 2048)`).
const POLICY_ARN_MAX_LENGTH: usize = 2048;

/// A policy ARN of this endpoint `length` characters long, its RESOURCE FIELD padded: a value
/// whose resource field holds far more than a policy id with a cut version's version behind it,
/// so it names no policy revision at any endpoint — which this service reads ahead of the
/// member's own expression and its `@length` alike.
fn padded_policy_arn(length: usize) -> String {
    let prefix = format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/");
    let padding = length.saturating_sub(prefix.len());
    format!("{prefix}{}", "a".repeat(padding))
}

/// The same ARN carrying a version suffix the shape does not admit (`([1-9][0-9]{0,11})`
/// admits no leading zero): a value this service READS as the policy's ARN, so what the
/// member's form refused is the version behind it and the modelled constraint states it.
fn policy_arn_with_an_unadmitted_version() -> String {
    format!("{}:0", policy_arn())
}

/// A `PromptRouterArn` inside the shape's `@pattern` and `length` characters long, so the
/// member's `@length` is the only thing a request carrying it breaks: the resource id is
/// padded, which is the one field the expression leaves unbounded
/// (`…:default-prompt-router/[a-zA-Z0-9-:.]+$`).
fn padded_prompt_router_arn(length: usize) -> String {
    let prefix = format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:default-prompt-router/");
    let padding = length.saturating_sub(prefix.len());
    format!("{prefix}{}", "a".repeat(padding))
}

/// `AdvancedPromptOptimizationJobName`'s `@pattern` as a requirement QUOTES it: the model
/// anchors both ends, so the expression the whole value must match is the model's own without
/// them (`smithy_query(query="shape",shape="AdvancedPromptOptimizationJobName")`).
const OPTIMIZATION_JOB_NAME_EXPRESSION: &str = r"[a-zA-Z0-9][a-zA-Z0-9.+-]*";

/// A pagination token inside `PaginationToken`'s `@pattern` (`^\S*$`, no whitespace) and
/// `length` characters long, so the member's `@length` is the only thing it breaks.
fn token(length: usize) -> String {
    "t".repeat(length)
}

/// The `@length` clause, as a requirement reads.
fn max_length(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The `@pattern` clause, as a requirement reads.
fn pattern(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The enum clause, as a requirement reads.
fn value_set(values: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

/// One row: a request breaking exactly one constraint of one member of one operation, and
/// the requirement its clause must state.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The member path the clause is reported at.
    member: &'static str,
    requirement: String,
    /// The value the request carried at that member: what the clause must NOT carry.
    carried: String,
}

/// The rows: the catalogued operations, crossed against the members, bindings and
/// constraint classes they reach.
fn rows() -> Vec<Row> {
    let versioned = policy_arn_with_an_unadmitted_version();
    vec![
        // ---- CreateAdvancedPromptOptimizationJob --------------------------------------
        Row {
            // `query="operation"`, `CreateAdvancedPromptOptimizationJob`: `jobName` is a
            // top-level BODY member over `AdvancedPromptOptimizationJobName`
            // (`@pattern ^[a-zA-Z0-9][a-zA-Z0-9.+-]*$`, `@length(min: 1, max: 100)`), and the
            // value below is inside that length, so the expression is all it breaks.
            case: "CreateAdvancedPromptOptimizationJob jobName outside its pattern",
            method: "POST",
            path: "/advanced-prompt-optimization-jobs".to_string(),
            body: Some(json!({
                "jobName": "_not-an-admitted-name",
                "inputConfig": { "s3Uri": "s3://prompts/input.jsonl" },
                "outputConfig": { "s3Uri": "s3://prompts/output/" },
                "modelConfigurations": [{ "modelId": "amazon.nova-lite-v1:0" }],
            })),
            member: "jobName",
            requirement: pattern(OPTIMIZATION_JOB_NAME_EXPRESSION),
            carried: "_not-an-admitted-name".to_string(),
        },
        // ---- ListAdvancedPromptOptimizationJobs ---------------------------------------
        Row {
            // `query="operation"`, `ListAdvancedPromptOptimizationJobs`: `nextToken` is a
            // `@httpQuery` over `PaginationToken`.
            case: "ListAdvancedPromptOptimizationJobs nextToken past its length",
            method: "GET",
            path: format!(
                "/advanced-prompt-optimization-jobs?nextToken={}",
                token(PAGINATION_TOKEN_MAX_LENGTH + 1)
            ),
            body: None,
            member: "nextToken",
            requirement: max_length(PAGINATION_TOKEN_MAX_LENGTH),
            carried: token(PAGINATION_TOKEN_MAX_LENGTH + 1),
        },
        Row {
            // The same operation over ANOTHER member and ANOTHER constraint class: `sortBy`
            // is a `@httpQuery` over the enum `SortJobsBy` (`query="shape"`: `CreationTime`).
            case: "ListAdvancedPromptOptimizationJobs sortBy outside its value set",
            method: "GET",
            path: "/advanced-prompt-optimization-jobs?sortBy=JobName".to_string(),
            body: None,
            member: "sortBy",
            requirement: value_set(&["CreationTime"]),
            carried: "JobName".to_string(),
        },
        // ---- GetAutomatedReasoningPolicy ---------------------------------------------
        Row {
            // `query="operation"`, `GetAutomatedReasoningPolicy`: `policyArn` is the
            // `@httpLabel` over `AutomatedReasoningPolicyArn`.
            case: "GetAutomatedReasoningPolicy policyArn outside its pattern",
            method: "GET",
            path: format!("/automated-reasoning-policies/{}", label(&versioned)),
            body: None,
            member: "policyArn",
            requirement: pattern(POLICY_ARN_EXPRESSION),
            carried: versioned.clone(),
        },
        // ---- ListAutomatedReasoningPolicyBuildWorkflows ------------------------------
        Row {
            case: "ListAutomatedReasoningPolicyBuildWorkflows policyArn outside its pattern",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/build-workflows",
                label(&versioned)
            ),
            body: None,
            member: "policyArn",
            requirement: pattern(POLICY_ARN_EXPRESSION),
            carried: versioned.clone(),
        },
        Row {
            // The same operation over a QUERY member and the `@length` class, on a policy
            // ARN the member's own form admits.
            case: "ListAutomatedReasoningPolicyBuildWorkflows nextToken past its length",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/build-workflows?nextToken={}",
                label(&policy_arn()),
                token(PAGINATION_TOKEN_MAX_LENGTH + 1)
            ),
            body: None,
            member: "nextToken",
            requirement: max_length(PAGINATION_TOKEN_MAX_LENGTH),
            carried: token(PAGINATION_TOKEN_MAX_LENGTH + 1),
        },
        // ---- ListAutomatedReasoningPolicyTestCases -----------------------------------
        Row {
            case: "ListAutomatedReasoningPolicyTestCases policyArn outside its pattern",
            method: "GET",
            path: format!(
                "/automated-reasoning-policies/{}/test-cases",
                label(&versioned)
            ),
            body: None,
            member: "policyArn",
            requirement: pattern(POLICY_ARN_EXPRESSION),
            carried: versioned.clone(),
        },
        // ---- DeleteAutomatedReasoningPolicyTestCase ----------------------------------
        Row {
            // `query="operation"`: the delete takes the policy ARN and the test case id as
            // labels and the concurrency token as a required `@httpQuery`, so both of those
            // are well formed here and the policy ARN is the only fault.
            case: "DeleteAutomatedReasoningPolicyTestCase policyArn outside its pattern",
            method: "DELETE",
            path: format!(
                "/automated-reasoning-policies/{}/test-cases/ABCDEF123456?updatedAt={}",
                label(&versioned),
                label("2026-01-01T00:00:00Z")
            ),
            body: None,
            member: "policyArn",
            requirement: pattern(POLICY_ARN_EXPRESSION),
            carried: versioned.clone(),
        },
        // ---- ListModelInvocationJobs -------------------------------------------------
        Row {
            // `query="operation"`, `ListModelInvocationJobs`: `nameContains` is a
            // `@httpQuery` over `ModelInvocationJobName`. The value is alphanumeric, which
            // the shape's `@pattern` admits at this length, so the bound is the only fault.
            case: "ListModelInvocationJobs nameContains past its length",
            method: "GET",
            path: format!(
                "/model-invocation-jobs?nameContains={}",
                "n".repeat(JOB_NAME_MAX_LENGTH + 1)
            ),
            body: None,
            member: "nameContains",
            requirement: max_length(JOB_NAME_MAX_LENGTH),
            carried: "n".repeat(JOB_NAME_MAX_LENGTH + 1),
        },
        Row {
            // The same operation over the enum class: `statusEquals` is a `@httpQuery` over
            // `ModelInvocationJobStatus` (`query="shape"`, in the model's own order).
            case: "ListModelInvocationJobs statusEquals outside its value set",
            method: "GET",
            path: "/model-invocation-jobs?statusEquals=completed".to_string(),
            body: None,
            member: "statusEquals",
            requirement: value_set(&[
                "Submitted",
                "InProgress",
                "Completed",
                "Failed",
                "Stopping",
                "Stopped",
                "PartiallyCompleted",
                "Expired",
                "Validating",
                "Scheduled",
            ]),
            carried: "completed".to_string(),
        },
        // ---- ListProvisionedModelThroughputs -----------------------------------------
        Row {
            // `query="operation"`, `ListProvisionedModelThroughputs`: `sortBy` is a
            // `@httpQuery` over `SortByProvisionedModels` (`query="shape"`: `CreationTime`).
            case: "ListProvisionedModelThroughputs sortBy outside its value set",
            method: "GET",
            path: "/provisioned-model-throughputs?sortBy=ProvisionedModelName".to_string(),
            body: None,
            member: "sortBy",
            requirement: value_set(&["CreationTime"]),
            carried: "ProvisionedModelName".to_string(),
        },
        // ---- GetPromptRouter / DeletePromptRouter ------------------------------------
        Row {
            // `query="operation"`, `GetPromptRouter`: `promptRouterArn` is the `@httpLabel`
            // over `PromptRouterArn`.
            case: "GetPromptRouter promptRouterArn past its length",
            method: "GET",
            path: format!(
                "/prompt-routers/{}",
                label(&padded_prompt_router_arn(PROMPT_ROUTER_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            member: "promptRouterArn",
            requirement: max_length(PROMPT_ROUTER_ARN_MAX_LENGTH),
            carried: padded_prompt_router_arn(PROMPT_ROUTER_ARN_MAX_LENGTH + 1),
        },
        Row {
            case: "DeletePromptRouter promptRouterArn past its length",
            method: "DELETE",
            path: format!(
                "/prompt-routers/{}",
                label(&padded_prompt_router_arn(PROMPT_ROUTER_ARN_MAX_LENGTH + 1))
            ),
            body: None,
            member: "promptRouterArn",
            requirement: max_length(PROMPT_ROUTER_ARN_MAX_LENGTH),
            carried: padded_prompt_router_arn(PROMPT_ROUTER_ARN_MAX_LENGTH + 1),
        },
        // ---- CreateAutomatedReasoningPolicyVersion -----------------------------------
        Row {
            // `query="operation"`, `CreateAutomatedReasoningPolicyVersion`: `policyArn` is the
            // `@httpLabel` over `AutomatedReasoningPolicyArn`, and the required body member
            // `lastUpdatedDefinitionHash` is well formed here, so the label is the only fault.
            case: "CreateAutomatedReasoningPolicyVersion policyArn outside its pattern",
            method: "POST",
            path: format!(
                "/automated-reasoning-policies/{}/versions",
                label(&versioned)
            ),
            body: Some(json!({ "lastUpdatedDefinitionHash": definition_hash() })),
            member: "policyArn",
            requirement: pattern(POLICY_ARN_EXPRESSION),
            carried: versioned.clone(),
        },
        Row {
            // The same operation over a BODY member: the hash is of the shape's own length and
            // outside its expression, on a policy ARN the label's form admits.
            case: "CreateAutomatedReasoningPolicyVersion definition hash outside its pattern",
            method: "POST",
            path: format!(
                "/automated-reasoning-policies/{}/versions",
                label(&policy_arn())
            ),
            body: Some(json!({
                "lastUpdatedDefinitionHash": definition_hash_outside_its_pattern(),
            })),
            member: "lastUpdatedDefinitionHash",
            requirement: pattern(DEFINITION_HASH_EXPRESSION),
            carried: definition_hash_outside_its_pattern(),
        },
        // ---- PutProjectDataRetentionStorage ------------------------------------------
        Row {
            // `query="operation"`, `PutProjectDataRetentionStorage`: `storageDestination` is
            // a required BODY member over the enum `DataRetentionStorageDestination`, and
            // `modelProvider` is a label over `DataRetentionStorageModelProvider`
            // (`query="shape"`: `anthropic`, `openai`), well formed here. The SET the clause
            // states is the one this service publishes for that enum.
            case: "PutProjectDataRetentionStorage storageDestination outside its value set",
            method: "PUT",
            path: "/v1/projects/probe-project/data_retention/storage/anthropic".to_string(),
            body: Some(json!({ "storageDestination": "managed_by_nobody" })),
            member: "storageDestination",
            requirement: value_set(&["amazon_managed", "customer_managed"]),
            carried: "managed_by_nobody".to_string(),
        },
    ]
}

/// RULE: every operation the catalogue names states its refusal by the member's position
/// alone — one clause naming the member and the requirement the model declares, carrying no
/// part of the value the request submitted.
#[tokio::test]
async fn a_catalogued_operation_states_the_member_by_position_alone() {
    let emulator: Emulator = emulator();
    for row in rows() {
        let case = row.case;
        let reply = emulator.call(row.method, &row.path, row.body.clone()).await;
        let stated = reply.get("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
        let expected = format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: {}",
            row.member, row.requirement
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        // The invariant the whole-message assertion rests on, stated on its own so a failure
        // names it: nothing the request carried at that member reaches the sentence.
        assert!(
            !stated.contains(&row.carried) && !stated.contains("Value '"),
            "case {case:?}: a catalogued operation quotes no value, got {stated:?}"
        );
    }
}

/// The contrast: an operation the catalogue does NOT name keeps the rule its member's shape
/// and binding decide, so what the rows above pin is the operation and not a sentence that
/// quotes nothing anywhere. Both rows reach a member the model binds to the request URI, one
/// over the same `PaginationToken` and the same `@length` maximum a catalogued row above
/// reaches.
#[tokio::test]
async fn an_operation_outside_the_catalogue_quotes_what_it_refused() {
    let emulator: Emulator = emulator();
    // (case, method, path, the member, the requirement, the value quoted back)
    let rows: Vec<(&str, &str, String, &str, String, String)> = vec![
        (
            "ListEvaluationJobs nextToken past its length",
            "GET",
            format!(
                "/evaluation-jobs?nextToken={}",
                token(PAGINATION_TOKEN_MAX_LENGTH + 1)
            ),
            "nextToken",
            max_length(PAGINATION_TOKEN_MAX_LENGTH),
            token(PAGINATION_TOKEN_MAX_LENGTH + 1),
        ),
        (
            // `query="operation"`, `ListCustomModels`: `modelStatus` is a `@httpQuery` over
            // the enum `ModelStatus` (`query="shape"`: `Active`, `Creating`, `Failed`).
            "ListCustomModels modelStatus outside its value set",
            "GET",
            "/custom-models?modelStatus=not-a-real-status".to_string(),
            "modelStatus",
            value_set(&["Active", "Creating", "Failed"]),
            "not-a-real-status".to_string(),
        ),
    ];
    for (case, method, path, member, requirement, carried) in rows {
        let reply = emulator.call(method, &path, None).await;
        let stated = reply.get("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
        let expected = format!(
            "1 validation error detected: Value '{carried}' at '{member}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// RULE: a value submitted to a member whose modelled form admits NOTHING BUT an Automated
/// Reasoning policy's ARN is read as the ARN of one policy REVISION ahead of the member's own
/// modelled constraints — a value this service does not read as one (an ARN of another family,
/// one naming the policy's type with nothing or with more than a policy id and a version behind
/// it) and a value outside the member's own `@length` whatever it spells draw this service's own
/// fixed sentence, while an ARN that DOES name a revision keeps the clause the model's own
/// constraint words for whatever its policy id or the version behind it then fails.
///
/// The rows span the operations reaching that shape and the forms of the value: a filler
/// string, a bare policy id, an ARN of another service, an ARN of another resource of this
/// service, an ARN naming the policy type with no id behind it, policy ARNs whose id and
/// whose version suffix are outside the member's form, and one padded to the member's length
/// and past it.
#[tokio::test]
async fn a_policy_arn_is_read_as_an_arn_before_the_members_own_constraints() {
    let emulator: Emulator = emulator();
    /// What this service answers for a value it does not read as a policy ARN
    /// (`crate::state::PROVIDED_ARN_INVALID`), written out here so the recorded sentence is
    /// pinned independently of the constant that produces it.
    const PROVIDED_ARN_INVALID: &str = "The provided ARN is invalid.";
    // (case, the value the policyArn label carries, the message it draws)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a filler string inside the member's length",
            "a".repeat(64),
            PROVIDED_ARN_INVALID.to_string(),
        ),
        (
            "a policy named by a bare id rather than by an ARN",
            "abcdef123456".to_string(),
            PROVIDED_ARN_INVALID.to_string(),
        ),
        (
            "an ARN of another service",
            format!("arn:aws:iam::{ACCOUNT}:role/not-a-policy"),
            PROVIDED_ARN_INVALID.to_string(),
        ),
        (
            "an ARN of another resource of this service",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:model-invocation-job/abcdef123456"),
            PROVIDED_ARN_INVALID.to_string(),
        ),
        (
            "a policy ARN whose version suffix is not one",
            policy_arn_with_an_unadmitted_version(),
            format!(
                "1 validation error detected: Value at 'policyArn' failed to satisfy \
                 constraint: {}",
                pattern(POLICY_ARN_EXPRESSION)
            ),
        ),
        (
            "a policy ARN whose policy id is not one",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/NOT-AN-ID"),
            format!(
                "1 validation error detected: Value at 'policyArn' failed to satisfy \
                 constraint: {}",
                pattern(POLICY_ARN_EXPRESSION)
            ),
        ),
        (
            // The same ARN with its resource field padded to the member's `@length` bound: a
            // field no policy id and version could fill, so the value names no policy revision
            // and this service's own sentence stands in for the member's clause.
            "a policy ARN whose resource field is padded to the member's length bound",
            padded_policy_arn(POLICY_ARN_MAX_LENGTH),
            PROVIDED_ARN_INVALID.to_string(),
        ),
        (
            // One character past it: the same answer, reached through the member's own bound as
            // well, which this service reads ahead of.
            "a policy ARN padded one character past the member's length bound",
            padded_policy_arn(POLICY_ARN_MAX_LENGTH + 1),
            PROVIDED_ARN_INVALID.to_string(),
        ),
        (
            "an ARN naming the policy type with no policy id behind it",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/"),
            PROVIDED_ARN_INVALID.to_string(),
        ),
    ];
    // The operations reaching the shape: a read, a listing of a policy's build workflows and
    // a listing of its test cases, each addressing the policy by the same label.
    let operations: &[(&str, &str, &str)] = &[
        ("the policy's read", "GET", ""),
        ("its build workflows listed", "GET", "/build-workflows"),
        ("its test cases listed", "GET", "/test-cases"),
    ];
    for (case, value, expected) in rows {
        for (operation, method, suffix) in operations {
            let path = format!("/automated-reasoning-policies/{}{suffix}", label(&value));
            let reply = emulator.call(method, &path, None).await;
            let stated = reply.get("message").as_str().unwrap_or_default().to_string();
            assert_eq!(
                (reply.status, reply.error.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?} on {operation:?}: expected 400 ValidationException, got {} {:?}",
                reply.status,
                reply.body
            );
            assert_eq!(
                stated, expected,
                "case {case:?} on {operation:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
