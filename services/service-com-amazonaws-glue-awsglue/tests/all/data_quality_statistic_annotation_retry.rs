// SPDX-License-Identifier: CC0-1.0

//! What a RETRY of `BatchPutDataQualityStatisticAnnotation` leaves behind, over the wire
//! through the shared [`crate::wire`] harness.
//!
//! RULE under test: an inclusion annotation is keyed by the datapoint its entry addresses in
//! full — one profile's datapoint of one statistic — and REPLACES whatever annotation that
//! datapoint carried, so sending a batch again leaves the account holding exactly the
//! annotations the batch it retries left: the same annotated datapoints carrying the same
//! values, no second record beside them, and the same per-entry failures reported for the
//! entries that address no datapoint this account holds. That holds whatever `ClientToken` the
//! retry carries, because the token is the request's idempotency token
//! (`ClientToken`, `HashString` len 1..255, `smithy_query
//! operation=BatchPutDataQualityStatisticAnnotation`) and a write keyed by the datapoint it
//! addresses needs no record of a token to be idempotent.
//!
//! The rows differ along the token the two sends carry — the same one, none at all, a fresh one
//! on the retry, and the longest the model accepts — and along how many datapoints one batch
//! addresses.
//!
//! That one annotation REPLACES another on the same datapoint is read by
//! [`crate::data_quality_statistic_annotations`], which owns the replacement rule and the reads
//! it is visible through; this suite reads what re-sending the SAME batch leaves.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{messages, DATA_QUALITY_PROFILE_ID_PREFIX};
use smithy_server_runtime::MultiServiceRouter;

use crate::data_quality_profiles::{
    emulator_with_s3, given_profile, make_owed_transitions_due, store_ruleset, store_table,
};
use crate::wire::ok;

/// The rows the tables of this suite point their data at.
const ROWS: &str = "1,ACTIVE\n2,ACTIVE\n3,INACTIVE\n";

/// A rule whose type MEASURES something, so a run of it records a datapoint to annotate.
const MEASURING_RULES: [&str; 1] = ["RowCount > 0"];

/// The longest `ClientToken` the model accepts: "len 1..255" on `HashString`
/// (`smithy_query operation=BatchPutDataQualityStatisticAnnotation`).
const MAX_CLIENT_TOKEN_LENGTH: usize = 255;

/// One entry of a batch, naming in full the datapoint it annotates.
fn entry(profile_id: &str, statistic_id: &str, annotation: &str) -> Value {
    json!({
        "ProfileId": profile_id,
        "StatisticId": statistic_id,
        "InclusionAnnotation": annotation,
    })
}

/// Send `entries` through the batch under `token` — a request carrying no `ClientToken` at all
/// when it is `None` — and answer the `FailedInclusionAnnotations` it reports.
async fn batch_put(
    router: &MultiServiceRouter,
    entries: &[Value],
    token: Option<&str>,
) -> Vec<Value> {
    let mut body = json!({ "InclusionAnnotations": entries });
    if let Some(token) = token {
        body["ClientToken"] = json!(token);
    }
    let answer = ok(router, "BatchPutDataQualityStatisticAnnotation", &body).await;
    answer
        .get("FailedInclusionAnnotations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("the batch must report a FailedInclusionAnnotations list, got {answer}")
        })
        .clone()
}

/// The datapoints of `statistic_id` this account holds an annotation on, as
/// `(ProfileId, InclusionAnnotation.Value)` pairs sorted by profile — the whole of what a
/// retried batch must leave unchanged.
async fn annotated_datapoints(
    router: &MultiServiceRouter,
    statistic_id: &str,
) -> Vec<(String, String)> {
    let answer = ok(
        router,
        "ListDataQualityStatisticAnnotations",
        &json!({ "StatisticId": statistic_id }),
    )
    .await;
    let mut reported: Vec<(String, String)> = answer
        .get("Annotations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing must report an Annotations list, got {answer}"))
        .iter()
        .map(|annotation| {
            let profile = annotation
                .get("ProfileId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("every annotation names its profile, got {annotation}"));
            let value = annotation
                .pointer("/InclusionAnnotation/Value")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("every annotation carries its value, got {annotation}"));
            (profile.to_string(), value.to_string())
        })
        .collect();
    reported.sort();
    reported
}

/// The `StatisticId` the profile `profile_id` holds its first datapoint of — the id a client
/// annotates by.
async fn first_statistic_of(router: &MultiServiceRouter, profile_id: &str) -> String {
    let page = ok(
        router,
        "ListDataQualityStatistics",
        &json!({ "ProfileId": profile_id }),
    )
    .await;
    page.get("Statistics")
        .and_then(Value::as_array)
        .and_then(|statistics| statistics.first())
        .and_then(|summary| summary.get("StatisticId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a recorded profile holds a datapoint to annotate, got {page}"))
        .to_string()
}

/// A retried batch leaves exactly the annotations the batch it retries left.
///
/// Each row sends one batch twice and compares what the account holds after the retry with what
/// it held after the first send. The rows differ along the `ClientToken` the two sends carry and
/// along how many of the staged profiles the batch addresses; each row addresses a PREFIX of the
/// staged profiles and the prefixes only ever grow (asserted below), so the datapoints of the
/// statistic that carry an annotation are the row's own entries however many rows ran before it.
#[tokio::test]
async fn a_retried_batch_leaves_the_annotations_the_batch_it_retries_left() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "retry-ruleset", &MEASURING_RULES).await;
    store_table(&router, "retry", ROWS).await;
    let mut profiles = Vec::new();
    for _ in 0..3 {
        profiles.push(given_profile(&router, &engine, "retry", &["retry-ruleset"]).await);
    }
    make_owed_transitions_due(&engine);
    let statistic = first_statistic_of(&router, &profiles[0]).await;

    let longest_token = "t".repeat(MAX_CLIENT_TOKEN_LENGTH);
    let cases: [(&str, Option<&str>, Option<&str>, usize); 4] = [
        ("the same token on both sends", Some("a-retry-token"), Some("a-retry-token"), 1),
        ("no token at all", None, None, 2),
        ("a fresh token on the retry", Some("first-token"), Some("second-token"), 3),
        (
            "the longest token the model accepts",
            Some(longest_token.as_str()),
            Some(longest_token.as_str()),
            3,
        ),
    ];

    // Each row's expectation is the WHOLE set of annotated datapoints of the statistic, and a
    // row absorbs what the rows before it wrote only because every later row addresses a
    // superset of the profiles an earlier one did. A row inserted out of that order would read
    // as a mysterious mismatch, so the ordering the table relies on is stated here.
    let widths: Vec<usize> = cases.iter().map(|(_, _, _, width)| *width).collect();
    assert!(
        widths.windows(2).all(|pair| pair[0] <= pair[1]),
        "the rows must address profile prefixes that only grow, got {widths:?}"
    );

    for (case, first_token, retry_token, width) in cases {
        // The value each entry states alternates, so a batch is a set of per-datapoint writes
        // rather than one value applied to everything the row names.
        let entries: Vec<Value> = profiles[..width]
            .iter()
            .enumerate()
            .map(|(index, profile)| {
                let value = if index % 2 == 0 { "EXCLUDE" } else { "INCLUDE" };
                entry(profile, &statistic, value)
            })
            .collect();
        let expected: Vec<(String, String)> = {
            let mut pairs: Vec<(String, String)> = entries
                .iter()
                .map(|entry| {
                    (
                        entry["ProfileId"].as_str().expect("the entry names a profile").to_string(),
                        entry["InclusionAnnotation"]
                            .as_str()
                            .expect("the entry states a value")
                            .to_string(),
                    )
                })
                .collect();
            pairs.sort();
            pairs
        };

        let failed = batch_put(&router, &entries, first_token).await;
        assert!(
            failed.is_empty(),
            "case {case:?}: every datapoint this batch names is one this account holds, got \
             {failed:?}"
        );
        let after_first = annotated_datapoints(&router, &statistic).await;
        assert_eq!(
            after_first, expected,
            "case {case:?}: expected {expected:?} annotated, got {after_first:?}"
        );

        let failed = batch_put(&router, &entries, retry_token).await;
        assert!(
            failed.is_empty(),
            "case {case:?}: a retry resolves the datapoints the batch it retries did, got \
             {failed:?}"
        );
        let after_retry = annotated_datapoints(&router, &statistic).await;
        assert_eq!(
            after_retry, after_first,
            "case {case:?}: expected the retry to leave {after_first:?}, got {after_retry:?}"
        );
    }
}

/// A retry of a batch one entry of which addresses no datapoint this account holds reports that
/// same per-entry failure again, and leaves the entry beside it annotated once.
///
/// The rows are the two sends of one batch under one token: the failure is a property of the
/// address the entry states, so it does not become a success on a retry, and the entry that did
/// resolve is not written a second time.
#[tokio::test]
async fn a_retried_batch_reports_the_same_per_entry_failure() {
    let (router, engine) = emulator_with_s3();
    store_ruleset(&router, "retry-failure-ruleset", &MEASURING_RULES).await;
    store_table(&router, "retry_failure", ROWS).await;
    let held = given_profile(&router, &engine, "retry_failure", &["retry-failure-ruleset"]).await;
    make_owed_transitions_due(&engine);
    let statistic = first_statistic_of(&router, &held).await;
    // A well-formed `ProfileId` no run of this account minted: the address resolves to no
    // datapoint, which is the entry's own failure rather than the batch's.
    let unheld = format!("{DATA_QUALITY_PROFILE_ID_PREFIX}0123456789abcdef");
    // The sentence the service words this failure with, spelled out here rather than taken from
    // the builder the handler calls, so a change of WORDING fails this assertion: its fixed text
    // verbatim, and its two variable parts — the statistic and the profile — taken from the
    // entry that was sent and from the statistic this account recorded.
    let expected_reason =
        format!("No datapoint found for statisticId {statistic} and profileId {unheld}");
    let entries = [
        entry(&held, &statistic, "EXCLUDE"),
        entry(&unheld, &statistic, "EXCLUDE"),
    ];

    for case in ["the first send", "the retry under the same token"] {
        let failed = batch_put(&router, &entries, Some("a-reused-token")).await;
        assert_eq!(
            failed.len(),
            1,
            "case {case:?}: only the entry naming no datapoint fails, got {failed:?}"
        );
        assert_eq!(
            failed[0].get("ProfileId").and_then(Value::as_str),
            Some(unheld.as_str()),
            "case {case:?}: the failure names the profile its entry sent, got {:?}",
            failed[0]
        );
        assert_eq!(
            failed[0].get("FailureReason").and_then(Value::as_str),
            Some(expected_reason.as_str()),
            "case {case:?}: expected {expected_reason:?}, got {:?}",
            failed[0]
        );
        // ...and the builder the handler words it with states that same sentence, so the two
        // readings of one wording cannot drift apart.
        assert_eq!(
            messages::data_quality_statistic_datapoint_not_found(&statistic, &unheld),
            expected_reason,
            "case {case:?}: the service's own wording must be the sentence asserted above"
        );
        let annotated = annotated_datapoints(&router, &statistic).await;
        assert_eq!(
            annotated,
            vec![(held.clone(), "EXCLUDE".to_string())],
            "case {case:?}: the entry this account holds a datapoint for is annotated once, got \
             {annotated:?}"
        );
    }
}
