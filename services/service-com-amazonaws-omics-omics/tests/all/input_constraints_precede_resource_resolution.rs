// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests pinning WHEN a modelled input constraint is enforced: before the
//! handler resolves anything.
//!
//! The rule, which is about no one operation and no one member: a modelled member constraint
//! is a property of the REQUEST alone, so a request outside one is invalid input whatever its
//! identifiers name and whatever this account holds — it is answered with the modelled
//! `ValidationException` (HTTP 400) and the AWS constraint-violation sentence, and never with
//! the outcome of a lookup that never should have run. The constraints of a UNION member are
//! the hard case and the ones these rows drive: the centralized walk reads a member schema's
//! traits and a union member's schema carries none, so nothing in front of the handler can
//! enforce them and the handler enforces them itself, ahead of every store it reads
//! (`src/service/union_member_constraints.rs`).
//!
//! The rows therefore vary along everything the rule generalises over: which member of the
//! union the request set (a list and a string), which end of its `@length` the value broke,
//! and — the ordering itself — whether the resources the SAME request names exist. Both ends
//! of the rule are asserted: a request the model admits is resolved as before, so a valid
//! batch naming a workflow nothing holds is still the modelled 404 and one naming a workflow
//! this account holds is still taken.
//!
//! The envelope and the clause are written out here rather than read from the emulator's own
//! helpers, so what is pinned is the wording and not the code that produces it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{call, emulator, error_code, workflow_for_runs};
use crate::run_batches::{batch_body, start_batch};

/// A workflow id of the modelled form (`^[0-9]+$`, len 1..18) that nothing in this emulator
/// carries, so a request naming it resolves no workflow.
const UNHELD_WORKFLOW_ID: &str = "9999999999";

/// The published bounds of the modelled `InlineSettings` length.
/// Source: `smithy_query(query="shape",shape="BatchRunSettings")` — member `inlineSettings`
/// targets the list `InlineSettings`, declared `@length(min 1, max 100)`.
const INLINE_SETTINGS_LENGTH: (usize, usize) = (1, 100);

/// The one-violation envelope AWS states a constraint refusal in.
fn envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause of a member of this API's run and workflow plane whose value the refusal quotes.
fn quoted_clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause of such a member whose value has no rendering to quote — a collection of any
/// size but the empty one, which its size alone does not determine.
fn valueless_clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// `inlineSettings` holding `count` runs, each with the `runSettingId` its position names.
fn inline_settings(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "runSettingId": format!("run-{index}") }))
            .collect(),
    )
}

/// The `message` of an error body, or a marker naming what was there instead.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// `POST /runBatch` with `batchRunSettings` set to `settings` and the shared configuration
/// naming `workflow_id`.
async fn start_batch_with(
    router: &MultiServiceRouter,
    token: &str,
    workflow_id: &str,
    settings: &Value,
) -> (u16, Value) {
    let mut body = batch_body(workflow_id, token, &json!([]), &json!({}), &json!({}));
    body.as_object_mut()
        .expect("the batch body is an object")
        .insert("batchRunSettings".to_string(), settings.clone());
    start_batch(router, &body).await
}

/// RULE: a request breaking the modelled `@length` of a `batchRunSettings` member is refused
/// as invalid input, with AWS's constraint-violation sentence — whether or not the workflow it
/// names exists, because the constraint is a property of the request alone.
#[tokio::test]
async fn a_broken_union_member_constraint_is_refused_before_the_workflow_is_resolved() {
    let router = emulator();
    // A workflow this account DOES hold, so the rows below differ in nothing but that.
    let held = workflow_for_runs(&router, "constraint-ordering").await;
    let (min, max) = INLINE_SETTINGS_LENGTH;
    // (the case, the union the request carried, whether the workflow it names is held, the
    //  clause the refusal states)
    let rows: &[(&str, Value, bool, String)] = &[
        (
            "an empty inline list, naming a workflow nothing holds",
            json!({ "inlineSettings": [] }),
            false,
            quoted_clause(
                "[]",
                "batchRunSettings.inlineSettings",
                &format!("Member must have length greater than or equal to {min}"),
            ),
        ),
        (
            "the same empty inline list, naming a workflow this account holds",
            json!({ "inlineSettings": [] }),
            true,
            quoted_clause(
                "[]",
                "batchRunSettings.inlineSettings",
                &format!("Member must have length greater than or equal to {min}"),
            ),
        ),
        (
            "one inline setting past the bound, naming a workflow nothing holds",
            json!({ "inlineSettings": inline_settings(max + 1) }),
            false,
            valueless_clause(
                "batchRunSettings.inlineSettings",
                &format!("Member must have length less than or equal to {max}"),
            ),
        ),
        (
            "an empty settings file URI, naming a workflow nothing holds",
            json!({ "s3UriSettings": "" }),
            false,
            quoted_clause(
                "",
                "batchRunSettings.s3UriSettings",
                &format!("Member must have length greater than or equal to {min}"),
            ),
        ),
        (
            "the same empty settings file URI, naming a workflow this account holds",
            json!({ "s3UriSettings": "" }),
            true,
            quoted_clause(
                "",
                "batchRunSettings.s3UriSettings",
                &format!("Member must have length greater than or equal to {min}"),
            ),
        ),
    ];
    for (case, settings, held_workflow, clause) in rows {
        let workflow_id = if *held_workflow {
            held.as_str()
        } else {
            UNHELD_WORKFLOW_ID
        };
        let token = case.replace(' ', "-");
        let (status, body) = start_batch_with(&router, &token, workflow_id, settings).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
        let expected = envelope(clause);
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
    }
}

/// RULE, its other end: a request the model admits reaches the resolution it always did — a
/// valid batch naming a workflow nothing holds is the modelled 404, and one naming a workflow
/// this account holds is taken.
#[tokio::test]
async fn a_request_the_model_admits_is_resolved_as_before() {
    let router = emulator();
    let held = workflow_for_runs(&router, "admitted-batch").await;
    let settings = json!({ "inlineSettings": inline_settings(INLINE_SETTINGS_LENGTH.0) });

    let (status, body) = start_batch_with(&router, "unheld-workflow", UNHELD_WORKFLOW_ID, &settings)
        .await;
    assert_eq!(
        status, 404,
        "a valid batch naming no workflow: expected 404, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "a valid batch naming no workflow: expected ResourceNotFoundException, got {body:?}"
    );
    let expected = format!("Workflow {UNHELD_WORKFLOW_ID} not found");
    assert_eq!(
        message(&body),
        expected,
        "a valid batch naming no workflow: expected {expected:?}, got {body:?}"
    );

    let (status, body) = start_batch_with(&router, "held-workflow", &held, &settings).await;
    assert_eq!(
        status, 201,
        "a valid batch on a held workflow: expected 201, got {status} {body:?}"
    );
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a valid batch on a held workflow carried no id: {body:?}"));
    let (status, read) = call(&router, "GET", &format!("/runBatch/{id}"), None).await;
    assert_eq!(
        status, 200,
        "reading batch {id}: expected 200, got {status} {read:?}"
    );

    // The other member of the union, with a value every bound it declares admits: the request
    // is not refused as invalid input — it reaches the handler, which answers that this
    // emulator has no reader for a settings file yet.
    let (status, body) = start_batch_with(
        &router,
        "admitted-settings-file",
        &held,
        &json!({ "s3UriSettings": "s3://omics-emulator-bucket/batch/settings.json" }),
    )
    .await;
    assert_eq!(
        status, 501,
        "a batch naming a settings file: expected 501, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "NotImplemented",
        "a batch naming a settings file: expected NotImplemented, got {body:?}"
    );
}
