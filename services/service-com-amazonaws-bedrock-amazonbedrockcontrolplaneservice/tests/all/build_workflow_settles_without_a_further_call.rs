// SPDX-License-Identifier: CC0-1.0

//! A started Automated Reasoning policy build runs to a TERMINAL status on the clock alone,
//! driven end to end over the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **`StartAutomatedReasoningPolicyBuildWorkflow` "initiates the process of analyzing source
//! documents and generating policy rules, variables, and types"
//! (`smithy_query(query="operation",operation="StartAutomatedReasoningPolicyBuildWorkflow")`),
//! so the build it accepted runs WITHOUT any further call: a client that polls
//! `GetAutomatedReasoningPolicyBuildWorkflow` reads a terminal
//! `AutomatedReasoningPolicyBuildWorkflowStatus` inside the span the start owes the workflow
//! (`bedrock::state::BUILD_WORKFLOW_COMPLETE_AFTER`), and the assets of the build are
//! readable from then on.** Polling is what a client does with such a workflow and polling is
//! all this suite does: nothing here ages a stored record or writes to the store, so what it
//! pins is that the progression happens by itself rather than that its instants are armed.
//!
//! The statuses the progression passes through on the way there, and the instant each is owed
//! at, are `tests/all/automated_reasoning_policy_build_workflow_progression.rs`' rule; what a
//! completed build PUBLISHES is
//! `tests/all/automated_reasoning_policy_build_result_assets.rs`'.
//!
//! # What the table generalises over
//!
//! One row per `AutomatedReasoningPolicyBuildWorkflowType` the model admits, each started from
//! a source the type can be built from — so the progression covers every kind of build and
//! every form of `AutomatedReasoningPolicyBuildWorkflowSource` a start of one accepts: a single
//! document (with and without a `documentDescription`), the fidelity report's documents, the
//! iterative refinement's documents and feedback, repair annotations, and a source carrying a
//! policy definition alone. Every row's build is started BEFORE any of them is polled, because
//! a policy builds one workflow at a time and the builds of different policies run beside each
//! other: the suite therefore waits for the longest of them rather than for their sum.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate drives
//! the emulator with.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, Reply};

/// The definition format version every read of a definition states: the
/// `AutomatedReasoningPolicyDefinition$version` member's own modelled `@default`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`).
const DEFINITION_FORMAT_VERSION: &str = "1";

/// A source document's bytes on the wire: `AutomatedReasoningPolicyBuildDocumentBlob` is a
/// `blob`, which this protocol carries base64-encoded — this is `policy rules`.
const DOCUMENT_BLOB: &str = "cG9saWN5IHJ1bGVz";

/// The terminal `AutomatedReasoningPolicyBuildWorkflowStatus` a build that ran to its end
/// holds.
const COMPLETED: &str = "COMPLETED";

/// Every terminal value of `AutomatedReasoningPolicyBuildWorkflowStatus`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowStatus")`): a poll
/// stops at any of them, and the row then asserts WHICH one a successful build settled in.
const TERMINAL_STATUSES: [&str; 3] = [COMPLETED, "FAILED", "CANCELLED"];

/// How long a poll waits for a build to settle before the test fails: far more than the span
/// the start owes the workflow, so only a build that never settles at all runs it out.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll pauses between two reads of a workflow, as a client driving such a build
/// does — short enough that the wait is the build's and not the poll's.
const POLL_EVERY: Duration = Duration::from_millis(50);

/// A policy definition declaring one custom type, one variable over it and one rule over
/// that variable — logic a build whose work is DEFINED OVER the policy can run on.
fn definition_with_logic() -> Value {
    json!({
        "version": DEFINITION_FORMAT_VERSION,
        "types": [{
            "name": "RETURN_WINDOW",
            "description": "whether the return window is open",
            "values": [
                { "value": "Open", "description": "the window is open" },
                { "value": "Closed", "description": "the window has closed" },
            ],
        }],
        "variables": [{
            "name": "returnWindow",
            "type": "RETURN_WINDOW",
            "description": "the state of the return window",
        }],
        "rules": [{
            "id": "R00000000001",
            "expression": "returnWindow == Open",
            "alternateExpression": "returns close thirty days after receipt",
        }],
    })
}

/// One source document of a start's `sourceContent`, as
/// `AutomatedReasoningPolicyBuildWorkflowDocument` spells one.
fn document(name: &str, content_type: &str, description: Option<&str>) -> Value {
    let mut document = json!({
        "document": DOCUMENT_BLOB,
        "documentContentType": content_type,
        "documentName": name,
    });
    if let Some(description) = description {
        document["documentDescription"] = json!(description);
    }
    document
}

/// One row: a build workflow type and the `sourceContent` a start of it is accepted with.
struct Row {
    case: &'static str,
    workflow_type: &'static str,
    source: Value,
}

/// The rows: every `AutomatedReasoningPolicyBuildWorkflowType`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowType")`), each
/// with a source the type is built from
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyWorkflowTypeContent")`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an ingestion of a document carrying a description",
            workflow_type: "INGEST_CONTENT",
            source: json!({
                "workflowContent": {
                    "documents": [document("returns.txt", "txt", Some("the returns policy"))],
                },
            }),
        },
        Row {
            case: "an ingestion of a document carrying no description",
            workflow_type: "INGEST_CONTENT",
            source: json!({
                "workflowContent": { "documents": [document("returns.pdf", "pdf", None)] },
            }),
        },
        Row {
            case: "a repair carrying one annotation",
            workflow_type: "REFINE_POLICY",
            source: json!({
                "workflowContent": {
                    "policyRepairAssets": {
                        "annotations": [{ "deleteRule": { "ruleId": "R00000000001" } }],
                    },
                },
            }),
        },
        Row {
            case: "an import of the definition the request carries",
            workflow_type: "IMPORT_POLICY",
            source: json!({ "policyDefinition": definition_with_logic() }),
        },
        Row {
            case: "a fidelity report over the definition the request carries",
            workflow_type: "GENERATE_FIDELITY_REPORT",
            source: json!({
                "policyDefinition": definition_with_logic(),
                "workflowContent": {
                    "generateFidelityReportContent": {
                        "documents": [document("returns.txt", "txt", Some("the returns policy"))],
                    },
                },
            }),
        },
        Row {
            case: "a scenario generation over the policy itself",
            workflow_type: "GENERATE_POLICY_SCENARIOS",
            source: json!({ "policyDefinition": definition_with_logic() }),
        },
        Row {
            case: "an ambiguity resolution over the policy itself",
            workflow_type: "RESOLVE_POLICY_AMBIGUITIES",
            source: json!({}),
        },
        Row {
            case: "an iterative refinement of the definition the request carries",
            workflow_type: "ITERATIVELY_REFINE_POLICY",
            source: json!({
                "policyDefinition": definition_with_logic(),
                "workflowContent": {
                    "iterativeRefinementContent": {
                        "documents": [document("returns.txt", "txt", None)],
                        "feedback": "tighten the window",
                    },
                },
            }),
        },
    ]
}

/// `CreateAutomatedReasoningPolicy` with a draft definition that declares logic; hands back the
/// `policyArn` it minted.
async fn policy(emu: &Emulator, case: &str, name: &str) -> String {
    let created = emu
        .call(
            "POST",
            "/automated-reasoning-policies",
            Some(json!({ "name": name, "policyDefinition": definition_with_logic() })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// `StartAutomatedReasoningPolicyBuildWorkflow`: the `sourceContent` is the request's
/// `@httpPayload`, the policy ARN and the workflow type are path labels.
async fn start(emu: &Emulator, case: &str, policy_arn: &str, row: &Row) -> String {
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{}/start",
                label(policy_arn),
                row.workflow_type
            ),
            Some(row.source.clone()),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: the start must answer 200, got {} {:?}",
        started.status, started.body
    );
    started.text("buildWorkflowId")
}

async fn read_workflow(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}",
            label(policy_arn)
        ),
        None,
    )
    .await
}

/// Poll the workflow until it holds a terminal status, and hand back the status it settled in.
///
/// The wait is for the CONDITION rather than for a span: the loop looks again until the
/// workflow is terminal or the generous deadline passes, and the status it reports is the one
/// the service answered with.
async fn settled_status(
    emu: &Emulator,
    case: &str,
    policy_arn: &str,
    build_workflow_id: &str,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    let mut status = String::new();
    while Instant::now() < deadline {
        let read = read_workflow(emu, policy_arn, build_workflow_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read of a started workflow must answer 200, got {} {:?}",
            read.status, read.body
        );
        status = read.text("status");
        if TERMINAL_STATUSES.contains(&status.as_str()) {
            return status;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
    panic!(
        "case {case:?}: a started build must reach a terminal status without a further call, \
         last read {status:?}"
    )
}

/// RULE: every kind of build a start accepts runs to a terminal status on the clock alone, and
/// the assets of the completed build are readable from then on.
#[tokio::test]
async fn a_started_build_workflow_settles_without_a_further_call() {
    let emu = emulator();

    // Every row's build is STARTED first: a policy builds one workflow at a time, so the
    // builds have to be on different policies to run beside each other, and starting them all
    // before polling any is what keeps the suite's wait the longest build's rather than the
    // sum of them.
    let rows = rows();
    let mut started: Vec<(&Row, String, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        // `AutomatedReasoningPolicyName` admits `[0-9a-zA-Z-_ ]+`, so the row's index names
        // its policy.
        let policy_arn = policy(&emu, row.case, &format!("settling policy {index}")).await;
        let id = start(&emu, row.case, &policy_arn, row).await;
        started.push((row, policy_arn, id));
    }

    for (row, policy_arn, id) in &started {
        let case = row.case;
        let status = settled_status(&emu, case, policy_arn, id).await;
        assert_eq!(
            status, COMPLETED,
            "case {case:?}: a build nothing cancelled settles {COMPLETED:?}, got {status:?}"
        );

        // What the build published is readable from then on: the manifest of its assets is
        // the read a client follows the completion with.
        let assets = emu
            .call(
                "GET",
                &format!(
                    "/automated-reasoning-policies/{}/build-workflows/{id}/result-assets\
                     ?assetType=ASSET_MANIFEST",
                    label(policy_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            assets.status, 200,
            "case {case:?}: a completed build's assets must read back, got {} {:?}",
            assets.status, assets.body
        );
        assert_eq!(
            assets.text("buildWorkflowId"),
            *id,
            "case {case:?}: the assets must be the ones of the workflow the request named, got \
             {:?}",
            assets.get("buildWorkflowId")
        );
    }
}

/// RULE (the span): the terminal status is owed at
/// `bedrock::state::BUILD_WORKFLOW_COMPLETE_AFTER` from the start, which is the whole
/// progression — one span per status the build passes through — so a client's wait is that one
/// span rather than four of them.
#[test]
fn the_whole_progression_is_owed_inside_the_span_the_start_begins() {
    let stage = bedrock::state::BUILD_WORKFLOW_STAGE_AFTER;
    let whole = bedrock::state::BUILD_WORKFLOW_COMPLETE_AFTER;
    assert_eq!(
        stage.saturating_mul(4),
        whole,
        "the four transitions of a build must fill the span it takes, got {stage:?} and \
         {whole:?}"
    );
    assert!(
        !stage.is_zero(),
        "a status the clock owes must dwell, so a caller reading straight after the start \
         still sees the one the start accepted, got {stage:?}"
    );
    assert!(
        whole <= Duration::from_secs(3),
        "a build must settle inside the span this emulator gives asynchronous work, got \
         {whole:?}"
    );
}
