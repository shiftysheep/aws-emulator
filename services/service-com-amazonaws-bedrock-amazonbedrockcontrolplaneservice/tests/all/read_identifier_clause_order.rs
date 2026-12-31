// SPDX-License-Identifier: CC0-1.0

//! An identifier a READ of a resource is addressed by that is BOTH past its `@length`
//! maximum AND outside its `@pattern` is refused with the EXPRESSION clause stated first and
//! the maximum clause behind it, in the aggregate envelope AWS words
//! (`2 validation errors detected: <clause>; <clause>`).
//!
//! The rule is a property of the OPERATION together with the MEMBER a clause names
//! (`src/service/clause_order.rs`): every pair but the ones whose own refusals are recorded
//! stating the ceiling first — the CANCEL of a build workflow and the STOP of a prompt
//! optimization job, which `tests/all/clause_order.rs` pins — states the expression ahead of
//! the ceiling. This suite pins the READS of the two resources addressed by a URI-bound
//! identifier that carries both classes, over a TABLE of the value FORMS such an identifier
//! arrives in rather than over the one value a report can cite: the rows differ in character
//! class (lower-case letters, upper-case letters, digits with hyphens, a well-formed prefix
//! grown past the bound), in how far past the maximum the value is (one character, twice the
//! maximum, and more), and in the sibling the request carries beside it (the required
//! `assetType`, a different admitted value on every row).
//!
//! Neither the clause prose nor the subject it opens with is this suite's subject — both are
//! `tests/all/validation_message_wording.rs`'s, whose constants are the expressions quoted
//! here, and the envelope, the clause and the maximum are composed by the builders
//! `tests/all/clause_order.rs` already owns rather than by a second copy of them. What is
//! asserted is the WHOLE message, so the count the envelope states, the two clauses and their
//! ORDER are pinned together, and the requests go through `crate::support`, the harness the
//! suites of this crate drive the emulator with.

use crate::clause_order::{
    clause, envelope, max_length, unminted_policy_arn, APO_JOB_IDENTIFIER_MAX_LENGTH,
};
use crate::support::{emulator, label, Emulator};
use crate::validation_message_wording::{
    pattern_requirement, APO_JOB_IDENTIFIER, BUILD_WORKFLOW_ID, BUILD_WORKFLOW_ID_MAX_LENGTH,
};

// ---------------------------------------------------------------------------------------
// What the model declares
// ---------------------------------------------------------------------------------------

/// One READ addressed by an identifier the model constrains by BOTH a `@length` maximum and
/// a `@pattern`: the operation, the member a clause names, the expression a clause quotes and
/// the maximum it states.
struct Read {
    operation: &'static str,
    member: &'static str,
    expression: &'static str,
    max_length: usize,
}

/// The reads this rule is asserted over. Model (`query="operation"`):
///
/// * `GetAutomatedReasoningPolicyBuildWorkflowResultAssets` (GET
///   `/automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/result-assets`)
///   binds `buildWorkflowId` as a `@httpLabel` targeting
///   `AutomatedReasoningPolicyBuildWorkflowId`, `@length(max: 36)` beside its `@pattern`;
/// * `GetAdvancedPromptOptimizationJob` (GET `/advanced-prompt-optimization-jobs/{jobIdentifier}`)
///   binds `jobIdentifier` as a `@httpLabel` targeting
///   `AdvancedPromptOptimizationJobIdentifier`, `@length(max: 1011)` beside its `@pattern`.
///
/// Both model `ValidationException` (HTTP 400), which is the refusal every row draws.
const READS: &[Read] = &[
    Read {
        operation: "GetAutomatedReasoningPolicyBuildWorkflowResultAssets",
        member: "buildWorkflowId",
        expression: BUILD_WORKFLOW_ID,
        max_length: BUILD_WORKFLOW_ID_MAX_LENGTH,
    },
    Read {
        operation: "GetAdvancedPromptOptimizationJob",
        member: "jobIdentifier",
        expression: APO_JOB_IDENTIFIER,
        max_length: APO_JOB_IDENTIFIER_MAX_LENGTH,
    },
];

/// Values of `AutomatedReasoningPolicyBuildResultAssetType` the result-assets read requires of
/// every request, taken from the model's own value set (`query="shape"`, shape
/// `AutomatedReasoningPolicyBuildResultAssetType`: `ASSET_MANIFEST | BUILD_LOG |
/// FIDELITY_REPORT | GENERATED_TEST_CASES | POLICY_DEFINITION | POLICY_SCENARIOS |
/// QUALITY_REPORT | SOURCE_DOCUMENT`). A row carries a different one, so the order asserted
/// is not a property of the sibling member the request satisfies.
const ASSET_TYPES: [&str; 5] = [
    "BUILD_LOG",
    "QUALITY_REPORT",
    "POLICY_DEFINITION",
    "ASSET_MANIFEST",
    "GENERATED_TEST_CASES",
];

/// The request that addresses `operation` with `value` at the member under test; `form` picks
/// the sibling value a row varies beside it.
fn request_path(operation: &str, value: &str, form: usize) -> String {
    match operation {
        "GetAutomatedReasoningPolicyBuildWorkflowResultAssets" => format!(
            "/automated-reasoning-policies/{}/build-workflows/{}/result-assets?assetType={}",
            label(&unminted_policy_arn()),
            label(value),
            ASSET_TYPES[form % ASSET_TYPES.len()],
        ),
        "GetAdvancedPromptOptimizationJob" => {
            format!("/advanced-prompt-optimization-jobs/{}", label(value))
        }
        other => panic!("this suite writes no request for {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------
// The forms an identifier past its maximum arrives in
// ---------------------------------------------------------------------------------------

/// The value FORMS this rule is asserted over for a member whose maximum is `max_length`:
/// each is past that maximum and outside both members' expressions, and they differ in
/// character class, in hyphenation and in how far past the maximum they run.
///
/// Every form is built from `max_length` alone, so one table covers a two-figure bound and a
/// four-figure one; each is checked to be past the bound before it is sent, because a value
/// inside it would draw one clause rather than the two the order is about.
fn value_forms(max_length: usize) -> Vec<(String, String)> {
    let forms = vec![
        (
            "lower-case letters one character past the maximum".to_string(),
            "a".repeat(max_length + 1),
        ),
        (
            "lower-case letters twice the maximum".to_string(),
            "a".repeat(max_length * 2),
        ),
        (
            "upper-case letters one character past the maximum".to_string(),
            "Z".repeat(max_length + 1),
        ),
        (
            "digits and hyphens past the maximum".to_string(),
            "0-".repeat(max_length),
        ),
        (
            "a well-formed identifier grown past the maximum".to_string(),
            format!("0123abcd-1234-4abc-89ab-0123456789ab{}", "0".repeat(max_length)),
        ),
    ];
    for (case, value) in &forms {
        assert!(
            value.len() > max_length,
            "case {case:?}: the form must be past the maximum {max_length}, got {} characters",
            value.len()
        );
    }
    forms
}

/// The whole message a refusal of `read` carries: the aggregate envelope over the expression
/// clause and the maximum clause, in that order.
fn expected_message(read: &Read) -> String {
    envelope(&[
        clause(read.member, &pattern_requirement(read.expression)),
        clause(read.member, &max_length(read.max_length)),
    ])
}

/// Drives one row and asserts the status, the wire error code and the WHOLE message.
async fn assert_refused(emu: &Emulator, case: &str, read: &Read, value: &str, form: usize) {
    let path = request_path(read.operation, value, form);
    let reply = emu.call("GET", &path, None).await;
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
    let expected = expected_message(read);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

// ---------------------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------------------

/// Every form of an identifier that is both past its `@length` maximum and outside its
/// `@pattern`, on each read addressed by one, is refused with the expression clause stated
/// first and the maximum clause second — whatever the value's character class, however far
/// past the maximum it runs and whichever admitted value the request carries at the sibling
/// member the operation requires.
#[tokio::test]
async fn the_expression_leads_the_maximum_on_a_read_addressed_by_an_identifier() {
    let emu = emulator();
    for read in READS {
        for (form, (case, value)) in value_forms(read.max_length).into_iter().enumerate() {
            let case = format!("{} refusing {case}", read.operation);
            assert_refused(&emu, &case, read, &value, form).await;
        }
    }
}
