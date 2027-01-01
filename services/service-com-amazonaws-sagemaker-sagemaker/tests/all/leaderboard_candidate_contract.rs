// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the REFUSALS of SageMaker's leaderboard candidate surface: the
//! `Dimensions` contract `AddCandidate` holds a configuration against before it writes
//! anything, and the sort and pagination rules `ListCandidates` holds a request against.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * "`Dimensions` supports the following keys. If you specify another key, `AddCandidate`
//!   returns a `ValidationException` error", each supported key's own documented value form,
//!   "you must specify `RAG_KNOWLEDGE_BASE_ARN` and `RAG_NUMBER_OF_RESULTS` together" and
//!   "each key can appear only once" (`LeaderboardCustomerModelConfig`) — and because
//!   dimensions are part of a candidate's identity, a refused call writes NOTHING: the
//!   candidate its configuration would have named holds only what the accepted calls added;
//! * `SortMetric` is "required when `SortBy` is `METRIC`" with both of its members;
//! * "use the same `Filters`, `SortBy`, `SortMetric`, and `SortOrder` as in the previous
//!   request. Otherwise, `ListCandidates` returns a `ValidationException` error"
//!   (`ListCandidates$NextToken`) — a token presented under another ranking is refused and the
//!   caller told to restart, a token the listing never issued is refused as one whose version
//!   it cannot read, and the same token under the same ranking continues the walk with no
//!   repeat.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`].

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::LEADERBOARD_TYPE_VALUES;

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The Region every case signs for, and so the Region every minted ARN names.
const REGION: &str = "us-west-2";

/// A knowledge base ARN of the form `RAG_KNOWLEDGE_BASE_ARN` documents:
/// `arn:partition:bedrock:region:account-id:knowledge-base/knowledge-base-id`, the id ten
/// letters or digits.
const KNOWLEDGE_BASE: &str = "arn:aws:bedrock:us-west-2:000000000000:knowledge-base/ABCDE12345";

/// The criterion and the metric every candidate of these suites is measured by.
const CRITERION: &str = "accuracy";
const METRIC: &str = "exact_match";

/// An `EvalCriteriaArn` satisfying the modelled pattern for a hub-content `JsonDoc`.
fn criteria_arn() -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/evals/JsonDoc/accuracy-suite")
}

/// Create the leaderboard `name` in [`REGION`] and answer its ARN.
async fn given_leaderboard(emulator: &Emulator, name: &str) -> String {
    let (status, created) = emulator
        .call_in(
            REGION,
            "CreateLeaderboard",
            &json!({ "Name": name, "Type": LEADERBOARD_TYPE_VALUES[0] }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case the leaderboard {name:?}: expected HTTP 200, got {status} with {created}"
    );
    str_field(&created, "Arn")
}

/// The `AddCandidate` body for the candidate `model_ref` identifies, carrying `dimensions` and
/// one evaluation result measuring [`METRIC`] at `score`.
fn add_body(leaderboard: &str, model_ref: &str, dimensions: &[(&str, &str)], score: f64) -> Value {
    let mut model = json!({
        "ModelRef": model_ref,
        "EvalCriteriaArn": criteria_arn(),
    });
    if !dimensions.is_empty() {
        model["Dimensions"] = json!(dimensions
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect::<Vec<Value>>());
    }
    json!({
        "LeaderboardArn": leaderboard,
        "CandidateConfig": { "CustomerModelConfig": model },
        "EvaluationResults": [{
            "CriterionName": CRITERION,
            "Metrics": { METRIC: score },
            "RecordedAt": 1_700_000_000.0,
        }],
    })
}

/// How many metrics the candidate `candidate_id` holds in total, as `GetCandidate` reports
/// them ("all of the evaluation metrics that were added to the candidate").
async fn held_metrics(emulator: &Emulator, leaderboard: &str, candidate_id: &str) -> usize {
    let (status, read) = emulator
        .call_in(
            REGION,
            "GetCandidate",
            &json!({ "LeaderboardArn": leaderboard, "CandidateId": candidate_id }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case the stored candidate: expected HTTP 200, got {status} with {read}"
    );
    read.get("EvaluationResults")
        .and_then(Value::as_array)
        .map(|results| {
            results
                .iter()
                .map(|result| {
                    result
                        .get("Metrics")
                        .and_then(Value::as_object)
                        .map_or(0, serde_json::Map::len)
                })
                .sum()
        })
        .unwrap_or_default()
}

/// The `CandidateId`s one `ListCandidates` answer carries, in the order it reported them.
fn listed_ids(page: &Value) -> Vec<String> {
    page.get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| str_field(item, "CandidateId"))
        .collect()
}

/// One refused row of the dimension table: what it varies, the `(Key, Value)` pairs it sends
/// as `Dimensions` in request order, and the sentence AWS refuses that set with.
type RefusedCase = (&'static str, Vec<(&'static str, &'static str)>, String);

/// RULE: `AddCandidate` holds `CandidateConfig.CustomerModelConfig.Dimensions` against the
/// contract its shape documents — the supported key set, each key at most once, each value in
/// the form its key documents, and the keys that depend on one another given together —
/// refusing HTTP 400 `ValidationException` with that rule's own sentence BEFORE anything is
/// written, so the candidate the refused configuration would have named is untouched.
#[tokio::test]
async fn add_candidate_refuses_a_dimension_set_outside_the_documented_contract() {
    let emulator = Emulator::new();
    let leaderboard = given_leaderboard(&emulator, "candidate-dimensions").await;

    // The accepted call every refusal below is weighed against: the documented pair, with the
    // count of results the refused sets repeat or re-state.
    let accepted_dimensions = [
        ("RAG_KNOWLEDGE_BASE_ARN", KNOWLEDGE_BASE),
        ("RAG_NUMBER_OF_RESULTS", "4"),
    ];
    let (status, added) = emulator
        .call_in(
            REGION,
            "AddCandidate",
            &add_body(&leaderboard, "paired-model", &accepted_dimensions, 0.5),
        )
        .await;
    assert_eq!(
        status, 200,
        "case the documented pair: expected HTTP 200, got {status} with {added}"
    );
    let candidate_id = str_field(&added, "CandidateId");
    let held_before = held_metrics(&emulator, &leaderboard, &candidate_id).await;

    let supported = "RAG_KNOWLEDGE_BASE_ARN, RAG_PROMPT_TEMPLATE_ARN, RAG_NUMBER_OF_RESULTS, \
                     RAG_KNOWLEDGE_BASE_LAST_MODIFIED_TIME, PROMPT_TEMPLATE_ARN";
    // Rows differ along WHICH documented rule the set breaks and, within a rule, along the
    // form the breakage takes: a key outside the supported set, a key twice, the count of
    // results below and past its published bounds and with a leading zero, and each half of
    // the pair on its own.
    let cases: Vec<RefusedCase> = vec![
        (
            "a key the supported set does not hold",
            vec![("RAG_TOP_K", "8")],
            format!("Unsupported dimension key: RAG_TOP_K. Supported keys: {supported}."),
        ),
        (
            "the count of results twice",
            vec![
                ("RAG_KNOWLEDGE_BASE_ARN", KNOWLEDGE_BASE),
                ("RAG_NUMBER_OF_RESULTS", "4"),
                ("RAG_NUMBER_OF_RESULTS", "9"),
            ],
            "Dimension key RAG_NUMBER_OF_RESULTS appears more than once.".to_string(),
        ),
        (
            "a count of results below the first",
            vec![
                ("RAG_KNOWLEDGE_BASE_ARN", KNOWLEDGE_BASE),
                ("RAG_NUMBER_OF_RESULTS", "0"),
            ],
            "Dimension RAG_NUMBER_OF_RESULTS has an invalid value.".to_string(),
        ),
        (
            "a count of results past the last",
            vec![
                ("RAG_KNOWLEDGE_BASE_ARN", KNOWLEDGE_BASE),
                ("RAG_NUMBER_OF_RESULTS", "101"),
            ],
            "Dimension RAG_NUMBER_OF_RESULTS has an invalid value.".to_string(),
        ),
        (
            "a count of results with a leading zero",
            vec![
                ("RAG_KNOWLEDGE_BASE_ARN", KNOWLEDGE_BASE),
                ("RAG_NUMBER_OF_RESULTS", "05"),
            ],
            "Dimension RAG_NUMBER_OF_RESULTS has an invalid value.".to_string(),
        ),
        (
            "the knowledge base without the count of results",
            vec![("RAG_KNOWLEDGE_BASE_ARN", KNOWLEDGE_BASE)],
            "Dimension RAG_NUMBER_OF_RESULTS is required when RAG_KNOWLEDGE_BASE_ARN is set."
                .to_string(),
        ),
        (
            "the count of results without the knowledge base",
            vec![("RAG_NUMBER_OF_RESULTS", "4")],
            "Dimension RAG_KNOWLEDGE_BASE_ARN is required when RAG_NUMBER_OF_RESULTS is set."
                .to_string(),
        ),
        (
            "the RAG prompt template without the knowledge base",
            vec![(
                "RAG_PROMPT_TEMPLATE_ARN",
                "arn:aws:bedrock:us-west-2:000000000000:prompt/PROMPT1234:7",
            )],
            "Dimension RAG_KNOWLEDGE_BASE_ARN is required when RAG_PROMPT_TEMPLATE_ARN is set."
                .to_string(),
        ),
    ];
    for (case, dimensions, expected) in &cases {
        let (status, refused) = emulator
            .call_in(
                REGION,
                "AddCandidate",
                &add_body(&leaderboard, "paired-model", dimensions, 0.9),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {refused}"
        );
        assert_eq!(
            &message(&refused),
            expected,
            "case {case:?}: expected that refusal sentence, got {refused}"
        );
    }

    // Nothing the refusals carried was written: the candidate the repeated-key set's FIRST
    // occurrence names still holds only the accepted call's result, and the leaderboard holds
    // only the candidate that call created.
    assert_eq!(
        held_metrics(&emulator, &leaderboard, &candidate_id).await,
        held_before,
        "case the stored candidate: a refused add must leave its results alone"
    );
    let (status, listed) = emulator
        .call_in(
            REGION,
            "ListCandidates",
            &json!({ "LeaderboardArn": leaderboard, "MaxResults": 50 }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case the leaderboard after the refusals: expected HTTP 200, got {status} with {listed}"
    );
    assert_eq!(
        listed_ids(&listed),
        vec![candidate_id.clone()],
        "case the leaderboard after the refusals: only the accepted candidate is on it, got \
         {listed}"
    );
}

/// RULE: a `ListCandidates` token is bound to the ranking that issued it — the leaderboard,
/// the sort and the filters — so presenting it under another ranking is refused and the caller
/// told to restart, a token the listing never issued is refused as one whose version it cannot
/// read, and the same token under the same ranking continues the ranking with no repeat; and
/// `METRIC` order without a `SortMetric` is refused in the service's own sentence.
#[tokio::test]
async fn the_listing_refuses_a_token_from_another_ranking_and_one_it_never_issued() {
    let emulator = Emulator::new();
    let leaderboard = given_leaderboard(&emulator, "candidate-pagination").await;
    let elsewhere = given_leaderboard(&emulator, "candidate-pagination-other").await;

    // Three candidates with distinct metric values, so the ranking is a strict order.
    let mut ranked_by_score: Vec<(f64, String)> = Vec::new();
    for (model_ref, score) in [("model-a", 0.9), ("model-b", 0.5), ("model-c", 0.1)] {
        let (status, added) = emulator
            .call_in(
                REGION,
                "AddCandidate",
                &add_body(&leaderboard, model_ref, &[], score),
            )
            .await;
        assert_eq!(
            status, 200,
            "case the candidate {model_ref:?}: expected HTTP 200, got {status} with {added}"
        );
        ranked_by_score.push((score, str_field(&added, "CandidateId")));
    }
    ranked_by_score.sort_by(|(left, _), (right, _)| right.total_cmp(left));

    // "Required when SortBy is METRIC", with both of its members.
    let (status, refused) = emulator
        .call_in(
            REGION,
            "ListCandidates",
            &json!({ "LeaderboardArn": leaderboard, "SortBy": "METRIC" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case METRIC without SortMetric: expected a 400 ValidationException, got {status} with \
         {refused}"
    );
    assert_eq!(
        message(&refused),
        "SortMetric with CriterionName and MetricName is required when SortBy is METRIC.",
        "case METRIC without SortMetric: expected the service's sentence, got {refused}"
    );

    // The first page of the ranking, one candidate at a time, descending.
    let by_metric = |extra: Value| {
        let mut request = json!({
            "LeaderboardArn": leaderboard,
            "SortBy": "METRIC",
            "SortMetric": { "CriterionName": CRITERION, "MetricName": METRIC },
            "SortOrder": "DESCENDING",
            "MaxResults": 1,
        });
        if let Some(members) = extra.as_object() {
            for (member, value) in members {
                request[member.as_str()] = value.clone();
            }
        }
        request
    };
    let (status, first) = emulator
        .call_in(REGION, "ListCandidates", &by_metric(json!({})))
        .await;
    assert_eq!(
        status, 200,
        "case the first page: expected HTTP 200, got {status} with {first}"
    );
    assert_eq!(
        listed_ids(&first),
        vec![ranked_by_score[0].1.clone()],
        "case the first page: expected the top-ranked candidate, got {first}"
    );
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !token.is_empty() && token.len() <= 8192,
        "case the first page: expected a NextToken inside its modelled length, got {first}"
    );

    // Rows differ along WHICH member of the ranking the second request changed: the sort
    // order, the sort key, the metric sorted by, the filters, and the leaderboard itself.
    let restart =
        "NextToken does not match the request's leaderboard, sort or filters; restart listing \
         without a token.";
    let changed: Vec<(&str, Value)> = vec![
        ("the other sort order", json!({ "SortOrder": "ASCENDING" })),
        (
            "another SortBy",
            json!({ "SortBy": "CREATION_TIME", "SortMetric": Value::Null }),
        ),
        (
            "another SortMetric",
            json!({ "SortMetric": { "CriterionName": CRITERION, "MetricName": "f1" } }),
        ),
        (
            "a filter the first page did not carry",
            json!({ "Filters": { "EvalCriteriaArn": criteria_arn() } }),
        ),
        ("another leaderboard", json!({ "LeaderboardArn": elsewhere })),
    ];
    for (case, mut extra) in changed {
        extra["NextToken"] = json!(token);
        let mut request = by_metric(extra);
        // A `SortMetric` removed rather than replaced is really absent on the wire.
        if request.get("SortMetric") == Some(&Value::Null) {
            request
                .as_object_mut()
                .expect("the request is an object")
                .remove("SortMetric");
        }
        let (status, refused) = emulator.call_in(REGION, "ListCandidates", &request).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            restart,
            "case {case:?}: expected the restart sentence, got {refused}"
        );
    }

    // Rows differ along the form a token this listing never issued arrives in.
    let never_issued = [
        ("a token of no format of this service's", "not-a-token".to_string()),
        ("an empty token", String::new()),
        (
            "the bare boundary the other listings page by",
            hex::encode(ranked_by_score[0].1.as_bytes()),
        ),
        (
            "a token of this listing's with a character changed",
            {
                let mut digits: Vec<char> = token.chars().collect();
                let last = digits.len() - 1;
                digits[last] = if digits[last] == 'a' { 'b' } else { 'a' };
                digits.into_iter().collect()
            },
        ),
    ];
    for (case, fabricated) in never_issued {
        let (status, refused) = emulator
            .call_in(
                REGION,
                "ListCandidates",
                &by_metric(json!({ "NextToken": fabricated })),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            "Unsupported NextToken version.",
            "case {case:?}: expected the unsupported-token sentence, got {refused}"
        );
    }

    // The same token under the SAME ranking continues the walk, reporting every remaining
    // candidate once and in rank order.
    let mut walked: Vec<String> = vec![ranked_by_score[0].1.clone()];
    let mut resume = Some(token);
    while let Some(next) = resume.take() {
        let (status, page) = emulator
            .call_in(
                REGION,
                "ListCandidates",
                &by_metric(json!({ "NextToken": next })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case the continued walk: expected HTTP 200, got {status} with {page}"
        );
        walked.extend(listed_ids(&page));
        resume = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
    }
    assert_eq!(
        walked,
        ranked_by_score
            .iter()
            .map(|(_, id)| id.clone())
            .collect::<Vec<String>>(),
        "case the continued walk: expected the whole ranking once, in order, got {walked:?}"
    );
}
