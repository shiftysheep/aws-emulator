// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH MEMBERS each answer of the data quality RUN lookup surface
//! carries, over every implemented operation that addresses one of this service's data
//! quality runs by id.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the document a client parses and not a direct call into a handler.
//!
//! The rule under test: an operation's answer carries exactly the members the service words
//! for it, so two answers of the same class are not interchangeable across operations. An id
//! carrying the spelling every minted run id carries is an ADDRESS, so a run nothing was minted
//! under is an absence, and the two surfaces word that absence their own way: the BATCH read of
//! ruleset evaluation runs answers 200 reporting the id in `RunsNotFound` with no error member
//! at all, while each operation that addresses ONE run answers 400 `EntityNotFoundException`
//! carrying the class and a `Message` naming the account and the id the request sent, and
//! nothing else. A `RunIds` list the batch will not read at all — one outside its published
//! bounds, or one holding an id written in no form a run id takes — is refused with the error
//! class ALONE: no detail message member in any casing.
//!
//! This is the document a caller branches on: a batch rejection that carried a single-run
//! read's wording would claim to diagnose WHICH element of a `RunIds` list was bad, a
//! per-element diagnosis the list-level refusal does not word.
//!
//! The sibling suite [`crate::data_quality_run_id_grammar`] pins the CLASS and the status of
//! each of those answers and the partitioning behind them; this one pins the member set of
//! the body, element for element.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::DATA_QUALITY_RUN_ID_PREFIX;

use crate::wire::{
    call, call_text, emulator, error_code, error_message, ok, string_list, ACCOUNT_ID,
};

/// The published ceiling on one `RunId`: `HashString`, `length 1..255`
/// (`smithy_query(query="shape",shape="DataQualityRulesetEvaluationRunIdList")`, whose member
/// targets it, and `GetDataQualityRulesetEvaluationRunRequest$RunId`).
const MAX_RUN_ID_LENGTH: usize = 255;

/// The published bounds on the batch's own list: `DataQualityRulesetEvaluationRunIdList`,
/// `length 1..100` (same source), so an empty list and one of 101 ids are each one past a
/// published bound.
const MAX_RUN_IDS: usize = 100;

/// How wide the token of a minted run id is: 40 lowercase hexadecimal characters.
const MINTED_TOKEN_WIDTH: usize = 40;

/// The operations that address ONE data quality run by id, over both kinds of run.
const SINGLE_RUN_OPERATIONS: &[&str] = &[
    "GetDataQualityRuleRecommendationRun",
    "CancelDataQualityRuleRecommendationRun",
    "GetDataQualityRulesetEvaluationRun",
    "CancelDataQualityRulesetEvaluationRun",
];

/// The members a response document carries, in a stable order — the whole member set, so an
/// extra member is a failure and not something an assertion on one member can miss.
fn document_members(body: &Value) -> Vec<String> {
    let mut members: Vec<String> = body
        .as_object()
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default();
    members.sort();
    members
}

/// Addresses no run of this account was minted under, each CARRYING the spelling every minted
/// id carries, so each row exercises the ABSENCE rather than the grammar the single-run
/// operations hold a `RunId` to (`tests/all/data_quality_run_id_grammar.rs` covers that).
///
/// The rows differ along the token behind the prefix: one nothing drew, one of capitals, one
/// of a single character, and one that fills the member's published `length` ceiling.
fn unminted_ids_of_the_minted_spelling() -> Vec<(&'static str, String)> {
    let token = "0123456789abcdef0123456789abcdef01234567";
    assert_eq!(token.len(), MINTED_TOKEN_WIDTH, "a token of the minted width");
    vec![
        (
            "a token nothing drew",
            format!("{DATA_QUALITY_RUN_ID_PREFIX}{token}"),
        ),
        (
            "a token of capitals",
            format!("{DATA_QUALITY_RUN_ID_PREFIX}{}", token.to_uppercase()),
        ),
        (
            "a single character of token",
            format!("{DATA_QUALITY_RUN_ID_PREFIX}x"),
        ),
        (
            "a token filling the published length ceiling",
            format!(
                "{DATA_QUALITY_RUN_ID_PREFIX}{}",
                "9".repeat(MAX_RUN_ID_LENGTH - DATA_QUALITY_RUN_ID_PREFIX.len())
            ),
        ),
    ]
}

/// An address spelled the way a mint spells one: the exported prefix and `length` further
/// characters of its token.
fn well_formed_id(length: usize) -> String {
    format!("{DATA_QUALITY_RUN_ID_PREFIX}{}", "a".repeat(length))
}

// ---------------------------------------------------------------------------
// The batch refusal document
// ---------------------------------------------------------------------------

/// The batch read's refusal of a `RunIds` list it will not read carries the error class ALONE:
/// the document's only member is the class discriminator, and the serialised body mentions no
/// message member in either casing — not the lowercase one a constraint refusal is carried in,
/// and not the `Message` a single-run miss is worded in.
///
/// The rows are the published bounds of the list the refusal is about — one below the minimum
/// and one past the maximum — and a list holding an id written in no form a run id of this
/// service takes, because the member set of these two refusals is the operation's own and
/// cannot depend on which of them the list broke. (A refusal of one ELEMENT's own `@pattern`
/// is a different answer: it states the clause that fired, which
/// `tests/all/data_quality_run_id_grammar.rs` pins.)
#[tokio::test]
async fn the_batch_refusal_carries_the_error_class_alone() {
    let router = emulator();
    let over_ceiling: Vec<String> = (0..=MAX_RUN_IDS)
        .map(|index| well_formed_id(MINTED_TOKEN_WIDTH - 3) + &format!("{index:03}"))
        .collect();

    let rows: Vec<(&str, Value)> = vec![
        ("an empty list, one below the minimum", json!([])),
        ("one id past the maximum", json!(over_ceiling)),
        (
            "an id written in no form a run id takes",
            json!(["not-a-run-id"]),
        ),
        (
            "such an id beside one the store could hold",
            json!([well_formed_id(MINTED_TOKEN_WIDTH), "dqprofile-abcdef"]),
        ),
    ];

    for (case, requested) in rows {
        let body = json!({ "RunIds": requested });
        let (status, parsed) = call(&router, "BatchGetDataQualityRulesetEvaluationRun", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400 for {body}, got {status} with {parsed}"
        );
        assert!(
            error_code(&parsed).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {parsed}",
            error_code(&parsed)
        );
        assert_eq!(
            document_members(&parsed),
            vec!["__type".to_string()],
            "case {case}: the batch refusal carries the class alone, got {parsed}"
        );

        // The SERIALISED document, because an omitted member and a member carried under
        // another casing parse to the same thing when only `Message` is read back.
        let (text_status, text) =
            call_text(&router, "BatchGetDataQualityRulesetEvaluationRun", &body).await;
        assert_eq!(
            text_status, 400,
            "case {case}: the serialised answer is the same refusal, got {text}"
        );
        assert!(
            !text.to_lowercase().contains("message"),
            "case {case}: the batch refusal words no message, got {text}"
        );
    }
}

// ---------------------------------------------------------------------------
// The single-run miss document
// ---------------------------------------------------------------------------

/// Each operation that addresses ONE run answers an id nothing was minted under with the class
/// AND a `Message` naming the account and the requested id, and nothing else — for every id
/// carrying the spelling a mint uses, whatever its token.
#[tokio::test]
async fn every_single_run_miss_names_the_account_and_the_id() {
    let router = emulator();

    for operation in SINGLE_RUN_OPERATIONS {
        for (case, run_id) in unminted_ids_of_the_minted_spelling() {
            let (status, parsed) = call(&router, operation, &json!({ "RunId": &run_id })).await;
            assert_eq!(
                status, 400,
                "case {operation}/{case}: expected 400 for {run_id:?}, got {status} with {parsed}"
            );
            assert!(
                error_code(&parsed).ends_with("EntityNotFoundException"),
                "case {operation}/{case}: expected EntityNotFoundException, got {} in {parsed}",
                error_code(&parsed)
            );
            assert_eq!(
                error_message(&parsed),
                format!("Cannot find Data Quality Run in account {ACCOUNT_ID} with id {run_id}"),
                "case {operation}/{case}: expected the miss to name the account and the id, got \
                 {:?}",
                error_message(&parsed)
            );
            assert_eq!(
                document_members(&parsed),
                vec!["Message".to_string(), "__type".to_string()],
                "case {operation}/{case}: the miss carries the class and its wording, got \
                 {parsed}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// An absence, not a malformed request
// ---------------------------------------------------------------------------

/// An id that addresses no run is answered as an ABSENCE, and the two surfaces word that
/// absence their own way: the batch answers 200 reporting the id in `RunsNotFound` with no
/// error member at all, while each single-run operation answers 400
/// `EntityNotFoundException` naming the account and the id the request sent.
///
/// The rows are the length of the id — one character of token, the minted width,
/// and the published `length` ceiling of the member.
#[tokio::test]
async fn an_id_nothing_minted_is_reported_as_an_absence() {
    let router = emulator();

    for width in [
        1,
        MINTED_TOKEN_WIDTH,
        MAX_RUN_ID_LENGTH - DATA_QUALITY_RUN_ID_PREFIX.len(),
    ] {
        let run_id = well_formed_id(width);
        assert!(
            run_id.len() <= MAX_RUN_ID_LENGTH,
            "case token of {width}: the id must stay inside the published ceiling, got {}",
            run_id.len()
        );

        let batched = ok(
            &router,
            "BatchGetDataQualityRulesetEvaluationRun",
            &json!({ "RunIds": [&run_id] }),
        )
        .await;
        assert_eq!(
            document_members(&batched),
            vec!["Runs".to_string(), "RunsNotFound".to_string()],
            "case token of {width}: the batch reports both lists and no error, got {batched}"
        );
        assert_eq!(
            string_list(&batched, "RunsNotFound"),
            vec![run_id.clone()],
            "case token of {width}: the batch reports the absence, got {batched}"
        );
        assert_eq!(
            batched["Runs"].as_array().map(Vec::len),
            Some(0),
            "case token of {width}: no run is stored under it, got {batched}"
        );

        for operation in SINGLE_RUN_OPERATIONS {
            let (status, parsed) = call(&router, operation, &json!({ "RunId": &run_id })).await;
            assert_eq!(
                status, 400,
                "case {operation}/token of {width}: an id nothing minted misses, got \
                 {status} with {parsed}"
            );
            assert!(
                error_code(&parsed).ends_with("EntityNotFoundException"),
                "case {operation}/token of {width}: an admitted id must reach the lookup, got \
                 {} in {parsed}",
                error_code(&parsed)
            );
            assert_eq!(
                error_message(&parsed),
                format!("Cannot find Data Quality Run in account {ACCOUNT_ID} with id {run_id}"),
                "case {operation}/token of {width}: the miss must name the account and the id, \
                 got {:?}",
                error_message(&parsed)
            );
            assert_eq!(
                document_members(&parsed),
                vec!["Message".to_string(), "__type".to_string()],
                "case {operation}/token of {width}: the miss carries the class and its wording, \
                 got {parsed}"
            );
        }
    }
}
