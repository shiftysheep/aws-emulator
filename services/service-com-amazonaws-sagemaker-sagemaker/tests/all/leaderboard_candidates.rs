// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's LEADERBOARD CANDIDATE slice: the `AddCandidate`
//! that puts a candidate on a leaderboard, the `GetCandidate` that replays it, the
//! `DeleteCandidate` that releases it, and what a leaderboard's own delete does while its
//! candidates are still there.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * "the candidate configuration (CandidateConfig) identifies the candidate. SageMaker
//!   derives the CandidateId from the configuration, so the same configuration always
//!   produces the same CandidateId on a leaderboard. The display name and labels aren't part
//!   of the identity" — so one configuration is one candidate however often it is added, and
//!   a configuration differing in any identifying member is another candidate;
//! * a second add of one configuration "adds the evaluation metrics in the request to the
//!   candidate's existing metrics", "replaces the candidate's labels if you specify Labels",
//!   keeps them when it does not, and "keeps the existing display name";
//! * "you can't delete a leaderboard that has candidates. Delete its candidates first with
//!   DeleteCandidate. If the leaderboard still has candidates, DeleteLeaderboard returns a
//!   ConflictException error" — and the leaderboard survives that refusal;
//! * a candidate is addressed by the leaderboard AND its id, so each half that resolves to
//!   nothing is refused with the sentence of the half that missed, and a released candidate
//!   is gone from the reader;
//! * the listing reports, "for each evaluation criterion, the metrics from the candidate's
//!   most recent evaluation run" (while `GetCandidate` reports all of them), ordered and
//!   filtered as the request asks and paged through exactly once.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`].

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::LEADERBOARD_TYPE_VALUES;

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The Region every case signs for, and so the Region every minted ARN names.
const REGION: &str = "us-west-2";

/// An `EvalCriteriaArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]+:([0-9]{12}|aws):hub-content/<hub>/JsonDoc/<name>$`.
fn criteria_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/evals/JsonDoc/{name}")
}

/// One candidate this suite adds: what the row varies.
struct Case {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// `CustomerModelConfig$ModelRef`, part of the candidate's identity.
    model_ref: &'static str,
    /// The criteria document the configuration names, also part of its identity.
    criteria: &'static str,
    /// `CustomerModelConfig$Dimensions` as `(Key, Value)` pairs, in request order.
    dimensions: &'static [(&'static str, &'static str)],
    display_name: Option<&'static str>,
    labels: &'static [(&'static str, &'static str)],
    /// The evaluation results the first add carries, as `(CriterionName, [(metric, value)])`.
    results: &'static [(&'static str, &'static [(&'static str, f64)])],
}

/// The table every case runs over. Rows differ along the members that IDENTIFY a candidate
/// (the model reference, the criteria document, the dimensions and their count) and along the
/// members that do not (the display name, the labels, how many criteria the results carry and
/// how many metrics each one holds).
const CASES: &[Case] = &[
    Case {
        case: "no dimensions, no display name and no labels",
        model_ref: "s3://models/alpha/model.tar.gz",
        criteria: "accuracy-suite",
        dimensions: &[],
        display_name: None,
        labels: &[],
        results: &[("accuracy", &[("exact_match", 0.75)])],
    },
    Case {
        case: "one dimension, a display name and one label",
        model_ref: "arn:aws:sagemaker:us-west-2:000000000000:model-package/alpha/1",
        criteria: "accuracy-suite",
        dimensions: &[(
            "PROMPT_TEMPLATE_ARN",
            "arn:aws:sagemaker:us-west-2:000000000000:hub-content/evals/PromptTemplate/alpha",
        )],
        display_name: Some("Alpha, release 1"),
        labels: &[("owner", "alpha")],
        results: &[("accuracy", &[("exact_match", 0.5), ("f1", 0.6)])],
    },
    Case {
        case: "several dimensions, several criteria and several labels",
        model_ref: "s3://models/beta/model.tar.gz",
        criteria: "safety-suite",
        dimensions: &[
            (
                "RAG_KNOWLEDGE_BASE_ARN",
                "arn:aws:bedrock:us-west-2:000000000000:knowledge-base/ABCDE12345",
            ),
            ("RAG_NUMBER_OF_RESULTS", "10"),
        ],
        display_name: Some("Beta"),
        labels: &[("owner", "beta"), ("stage", "prod")],
        results: &[
            ("safety", &[("toxicity", 0.01)]),
            ("quality", &[("bleu", 0.3), ("rouge", 0.4), ("meteor", 0.2)]),
        ],
    },
];

/// The ARN a leaderboard called `name` carries in [`REGION`].
fn leaderboard_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:leaderboard/{name}")
}

/// The `CandidateConfig` `case` sends, as the wire shape.
fn candidate_config(case: &Case) -> Value {
    let mut model = json!({
        "ModelRef": case.model_ref,
        "EvalCriteriaArn": criteria_arn(case.criteria),
    });
    if !case.dimensions.is_empty() {
        model["Dimensions"] = json!(case
            .dimensions
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect::<Vec<Value>>());
    }
    json!({ "CustomerModelConfig": model })
}

/// The `EvaluationResults` list for `results`, each recorded at `recorded_at` epoch seconds.
fn evaluation_results(
    results: &[(&str, &[(&str, f64)])],
    recorded_at: f64,
) -> Vec<Value> {
    results
        .iter()
        .map(|(criterion, metrics)| {
            let metric_map: serde_json::Map<String, Value> = metrics
                .iter()
                .map(|(name, value)| ((*name).to_string(), json!(value)))
                .collect();
            json!({
                "CriterionName": criterion,
                "Metrics": metric_map,
                "RecordedAt": recorded_at,
            })
        })
        .collect()
}

/// The `Labels` map `case` sends, as the wire shape.
fn labels(case: &Case) -> Value {
    let map: serde_json::Map<String, Value> = case
        .labels
        .iter()
        .map(|(key, value)| ((*key).to_string(), json!(value)))
        .collect();
    Value::Object(map)
}

/// The `AddCandidate` body for `case` on `leaderboard`, carrying ONLY the members the case
/// names so an absent member is really absent on the wire.
fn add_body(leaderboard: &str, case: &Case) -> Value {
    let mut body = json!({
        "LeaderboardArn": leaderboard,
        "CandidateConfig": candidate_config(case),
        "EvaluationResults": evaluation_results(case.results, 1_700_000_000.0),
    });
    if let Some(display_name) = case.display_name {
        body["DisplayName"] = json!(display_name);
    }
    if !case.labels.is_empty() {
        body["Labels"] = labels(case);
    }
    body
}

/// Call `target` in [`REGION`] and require a 200, returning the parsed output.
async fn ok(emulator: &Emulator, target: &str, body: &Value) -> Value {
    let (status, parsed) = emulator.call_in(REGION, target, body).await;
    assert_eq!(
        status, 200,
        "case {target} {body}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
}

/// Create the leaderboard `name` in [`REGION`] and answer its ARN.
async fn given_leaderboard(emulator: &Emulator, name: &str) -> String {
    let created = ok(
        emulator,
        "CreateLeaderboard",
        &json!({ "Name": name, "Type": LEADERBOARD_TYPE_VALUES[0] }),
    )
    .await;
    str_field(&created, "Arn")
}

/// How many metrics a reported `EvaluationResults` list holds in total.
fn reported_metrics(read: &Value) -> usize {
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

/// RULE: the id is derived from the CONFIGURATION, so one configuration is one candidate
/// however often it is added and whatever display name or labels come with it, while a
/// configuration differing in any identifying member is another candidate — and
/// `GetCandidate` replays every member the add stored.
#[tokio::test]
async fn a_candidate_round_trips_through_get_and_is_identified_by_its_configuration() {
    let emulator = Emulator::new();
    let leaderboard = given_leaderboard(&emulator, "candidate-identity").await;

    let mut ids: Vec<String> = Vec::new();
    for case in CASES {
        let label = case.case;
        let added = ok(&emulator, "AddCandidate", &add_body(&leaderboard, case)).await;
        let candidate_id = str_field(&added, "CandidateId");
        assert!(
            !candidate_id.is_empty() && candidate_id.len() <= 64,
            "case {label:?}: the derived id must satisfy LeaderboardCandidateId, got \
             {candidate_id:?}"
        );

        let read = ok(
            &emulator,
            "GetCandidate",
            &json!({ "LeaderboardArn": leaderboard, "CandidateId": candidate_id }),
        )
        .await;
        assert_eq!(
            (
                str_field(&read, "CandidateId"),
                str_field(&read, "LeaderboardArn")
            ),
            (candidate_id.clone(), leaderboard.clone()),
            "case {label:?}: the read must name the candidate and its leaderboard, got {read}"
        );
        assert_eq!(
            read.get("CandidateConfig"),
            Some(&candidate_config(case)),
            "case {label:?}: the configuration must be replayed as sent, got {read}"
        );
        assert_eq!(
            read.get("DisplayName").and_then(Value::as_str),
            case.display_name,
            "case {label:?}: the display name must be replayed as sent, got {read}"
        );
        assert_eq!(
            read.get("Labels").cloned().unwrap_or_else(|| json!({})),
            labels(case),
            "case {label:?}: the labels must be replayed as sent, got {read}"
        );
        assert_eq!(
            reported_metrics(&read),
            case.results
                .iter()
                .map(|(_, metrics)| metrics.len())
                .sum::<usize>(),
            "case {label:?}: every metric the add carried must be reported, got {read}"
        );
        // SageMaker stamps the ingestion instant itself, whatever the request said.
        let reported_results = read
            .get("EvaluationResults")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for result in &reported_results {
            assert!(
                result.get("IngestedAt").and_then(Value::as_f64).is_some(),
                "case {label:?}: SageMaker sets IngestedAt on every result, got {result}"
            );
        }

        // A read changes nothing a later caller sees.
        let again = ok(
            &emulator,
            "GetCandidate",
            &json!({ "LeaderboardArn": leaderboard, "CandidateId": candidate_id }),
        )
        .await;
        assert_eq!(
            again, read,
            "case {label:?}: a second read must answer exactly what the first did"
        );

        // The SAME configuration under another display name and other labels is the same
        // candidate: the id is derived from the configuration alone.
        let mut again_body = add_body(&leaderboard, case);
        again_body["DisplayName"] = json!("a display name the second add asked for");
        again_body["Labels"] = json!({ "added": "on-the-second-add" });
        let re_added = ok(&emulator, "AddCandidate", &again_body).await;
        assert_eq!(
            str_field(&re_added, "CandidateId"),
            candidate_id,
            "case {label:?}: the same configuration must derive the same id, got {re_added}"
        );
        let merged = ok(
            &emulator,
            "GetCandidate",
            &json!({ "LeaderboardArn": leaderboard, "CandidateId": candidate_id }),
        )
        .await;
        // "Adds the evaluation metrics in the request to the candidate's existing metrics."
        assert_eq!(
            reported_metrics(&merged),
            reported_metrics(&read) * 2,
            "case {label:?}: the second add must ADD its metrics, got {merged}"
        );
        // "Keeps the existing display name. DisplayName takes effect only when the candidate
        // is created."
        assert_eq!(
            merged.get("DisplayName").and_then(Value::as_str),
            case.display_name,
            "case {label:?}: the display name must survive a later add, got {merged}"
        );
        // "Replaces the candidate's labels if you specify Labels."
        assert_eq!(
            merged.get("Labels").cloned().unwrap_or_else(|| json!({})),
            json!({ "added": "on-the-second-add" }),
            "case {label:?}: the labels the second add named must replace the stored ones, \
             got {merged}"
        );

        ids.push(candidate_id);
    }

    // Every row's configuration differs in an identifying member, so each derived a
    // candidate of its own.
    for (index, id) in ids.iter().enumerate() {
        assert!(
            ids.iter().enumerate().all(|(other, candidate)| other == index
                || candidate != id),
            "case {:?}: a configuration differing in an identifying member must derive its \
             own id, got {ids:?}",
            CASES[index].case
        );
    }
}

/// RULE: "you can't delete a leaderboard that has candidates. Delete its candidates first
/// with DeleteCandidate" — the delete is refused with the modelled `ConflictException`, the
/// leaderboard and its candidates survive the refusal, and the delete lands once the last
/// candidate has been released.
#[tokio::test]
async fn a_leaderboard_with_candidates_cannot_be_deleted_until_they_are_released() {
    let emulator = Emulator::new();
    let leaderboard = given_leaderboard(&emulator, "candidate-conflict").await;
    let mut ids: Vec<String> = Vec::new();
    for case in CASES {
        let added = ok(&emulator, "AddCandidate", &add_body(&leaderboard, case)).await;
        ids.push(str_field(&added, "CandidateId"));
    }

    // Rows: the delete is refused for EVERY count of candidates still on the leaderboard,
    // down to the last one, and lands only once there are none.
    for released in 0..ids.len() {
        let (status, refused) = emulator
            .call_in(REGION, "DeleteLeaderboard", &json!({ "Arn": leaderboard }))
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ConflictException"),
            "case {released} candidate(s) released: expected the modelled ConflictException, \
             got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "Leaderboard has candidates and cannot be deleted; delete its candidates \
                 first: {leaderboard}"
            ),
            "case {released} candidate(s) released: the refusal sentence, got {refused}"
        );
        // The refused delete left the leaderboard, and every candidate still on it, alone.
        ok(&emulator, "GetLeaderboard", &json!({ "Arn": leaderboard })).await;
        for id in &ids[released..] {
            ok(
                &emulator,
                "GetCandidate",
                &json!({ "LeaderboardArn": leaderboard, "CandidateId": id }),
            )
            .await;
        }

        let dropped = ok(
            &emulator,
            "DeleteCandidate",
            &json!({ "LeaderboardArn": leaderboard, "CandidateId": ids[released] }),
        )
        .await;
        assert!(
            dropped.as_object().is_none_or(|members| members.is_empty()),
            "case {released}: the modelled output carries no member, got {dropped}"
        );
        // The released candidate is gone from the reader, and a second delete of it finds
        // nothing: "deletes a candidate and all of its evaluation metrics".
        for target in ["GetCandidate", "DeleteCandidate"] {
            let (status, body) = emulator
                .call_in(
                    REGION,
                    target,
                    &json!({ "LeaderboardArn": leaderboard, "CandidateId": ids[released] }),
                )
                .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFound"),
                "case {released}/{target}: a released candidate must resolve to nothing, got \
                 {status} with {body}"
            );
            assert_eq!(
                message(&body),
                format!("Candidate not found: {}", ids[released]),
                "case {released}/{target}: the refusal must name the id the request carried"
            );
        }
    }

    // With the last candidate released, the delete lands and the leaderboard is gone.
    ok(&emulator, "DeleteLeaderboard", &json!({ "Arn": leaderboard })).await;
    let (status, read) = emulator
        .call_in(REGION, "GetLeaderboard", &json!({ "Arn": leaderboard }))
        .await;
    assert_eq!(
        (status, error_code(&read).as_str()),
        (400, "ResourceNotFound"),
        "case the released leaderboard: expected it gone, got {status} with {read}"
    );
}

/// RULE: the listing reports the candidates of the leaderboard it names — every one of them,
/// a page at a time — carrying for each evaluation criterion the metrics of that candidate's
/// MOST RECENT evaluation run (while `GetCandidate` carries them all); it orders them by
/// `CandidateId` when the request names no `SortBy`, by the instant they were added for
/// `CREATION_TIME` and by the named metric for `METRIC`, descending unless the request says
/// otherwise; it filters on the configuration members `Filters` names; and `METRIC` without a
/// `SortMetric` is refused.
#[tokio::test]
async fn the_listing_reports_each_candidates_most_recent_run_filtered_and_ordered() {
    let emulator = Emulator::new();
    let leaderboard = given_leaderboard(&emulator, "candidate-listing").await;
    let mut ids: Vec<String> = Vec::new();
    for case in CASES {
        let added = ok(&emulator, "AddCandidate", &add_body(&leaderboard, case)).await;
        ids.push(str_field(&added, "CandidateId"));
    }

    // A LATER run of the first row's criterion: the listing reports this run's metrics for
    // that criterion, and `GetCandidate` still reports both runs.
    let later = json!({
        "LeaderboardArn": leaderboard,
        "CandidateConfig": candidate_config(&CASES[0]),
        "EvaluationResults": evaluation_results(
            &[("accuracy", &[("exact_match", 0.99)])],
            1_700_000_900.0,
        ),
    });
    ok(&emulator, "AddCandidate", &later).await;

    let listed = ok(
        &emulator,
        "ListCandidates",
        &json!({ "LeaderboardArn": leaderboard, "MaxResults": 100 }),
    )
    .await;
    let items = listed
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        items.len(),
        ids.len(),
        "case every candidate: expected one row per candidate, got {listed}"
    );
    let first = items
        .iter()
        .find(|item| str_field(item, "CandidateId") == ids[0])
        .unwrap_or_else(|| panic!("case the first candidate: expected a row in {listed}"));
    let reported = first
        .get("EvaluationResults")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        reported.len(),
        1,
        "case the first candidate: one result per criterion, got {first}"
    );
    assert_eq!(
        reported[0]
            .get("Metrics")
            .and_then(|metrics| metrics.get("exact_match"))
            .and_then(Value::as_f64),
        Some(0.99),
        "case the first candidate: the listing reports the MOST RECENT run, got {first}"
    );
    // "To get all of a candidate's evaluation metrics, use GetCandidate."
    let read = ok(
        &emulator,
        "GetCandidate",
        &json!({ "LeaderboardArn": leaderboard, "CandidateId": ids[0] }),
    )
    .await;
    assert!(
        reported_metrics(&read) > 1,
        "case the first candidate: GetCandidate reports every run's metrics, got {read}"
    );

    // Rows differ along the order asked for: the default (by id, descending), each documented
    // `SortBy` in both directions. Every one of them reports the whole set.
    let by_id_descending: Vec<String> = {
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.reverse();
        sorted
    };
    for (case, request, expected) in [
        (
            "no SortBy, so by CandidateId descending",
            json!({ "LeaderboardArn": leaderboard, "MaxResults": 100 }),
            by_id_descending.clone(),
        ),
        (
            "by CandidateId ascending",
            json!({
                "LeaderboardArn": leaderboard,
                "SortOrder": "ASCENDING",
                "MaxResults": 100,
            }),
            by_id_descending.iter().rev().cloned().collect(),
        ),
        (
            "by creation time ascending, which is the order they were added",
            json!({
                "LeaderboardArn": leaderboard,
                "SortBy": "CREATION_TIME",
                "SortOrder": "ASCENDING",
                "MaxResults": 100,
            }),
            ids.clone(),
        ),
        (
            "by creation time descending",
            json!({
                "LeaderboardArn": leaderboard,
                "SortBy": "CREATION_TIME",
                "MaxResults": 100,
            }),
            ids.iter().rev().cloned().collect(),
        ),
    ] {
        let page = ok(&emulator, "ListCandidates", &request).await;
        let order: Vec<String> = page
            .get("Items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|item| str_field(item, "CandidateId"))
            .collect();
        assert_eq!(
            order, expected,
            "case {case:?}: expected that order, got {page}"
        );
    }

    // "METRIC" order reports only the candidates whose most recent run reports the metric,
    // greatest first.
    let by_metric = ok(
        &emulator,
        "ListCandidates",
        &json!({
            "LeaderboardArn": leaderboard,
            "SortBy": "METRIC",
            "SortMetric": { "CriterionName": "accuracy", "MetricName": "exact_match" },
            "MaxResults": 100,
        }),
    )
    .await;
    let ranked: Vec<String> = by_metric
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| str_field(item, "CandidateId"))
        .collect();
    assert_eq!(
        ranked,
        vec![ids[0].clone(), ids[1].clone()],
        "case by metric: only the candidates reporting it, greatest first, got {by_metric}"
    );
    // Without the metric it sorts by, the request is refused.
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

    // `SortMetric` states what the RESULT SET holds, not only the order, so naming it under
    // the default order selects the same candidates.
    let selected_by_metric = ok(
        &emulator,
        "ListCandidates",
        &json!({
            "LeaderboardArn": leaderboard,
            "SortMetric": { "CriterionName": "accuracy", "MetricName": "exact_match" },
            "MaxResults": 100,
        }),
    )
    .await;
    let mut reporting: Vec<String> = selected_by_metric
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| str_field(item, "CandidateId"))
        .collect();
    reporting.sort();
    let mut expected_reporting = vec![ids[0].clone(), ids[1].clone()];
    expected_reporting.sort();
    assert_eq!(
        reporting, expected_reporting,
        "case SortMetric without SortBy: only the candidates reporting it, got \
         {selected_by_metric}"
    );

    // `Filters` select on the configuration: only the candidates naming that criteria
    // document are reported.
    let filtered = ok(
        &emulator,
        "ListCandidates",
        &json!({
            "LeaderboardArn": leaderboard,
            "Filters": { "EvalCriteriaArn": criteria_arn(CASES[2].criteria) },
            "MaxResults": 100,
        }),
    )
    .await;
    let selected: Vec<String> = filtered
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| str_field(item, "CandidateId"))
        .collect();
    assert_eq!(
        selected,
        vec![ids[2].clone()],
        "case filtered by criteria: expected only the candidate naming it, got {filtered}"
    );

    // A page the request bounds walks the whole set exactly once.
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({ "LeaderboardArn": leaderboard, "MaxResults": 1 });
        if let Some(resume) = token.clone() {
            request["NextToken"] = json!(resume);
        }
        let page = ok(&emulator, "ListCandidates", &request).await;
        let items = page
            .get("Items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            items.len() <= 1,
            "case one at a time: a page must not exceed the MaxResults asked for, got {page}"
        );
        walked.extend(items.iter().map(|item| str_field(item, "CandidateId")));
        match page.get("NextToken").and_then(Value::as_str) {
            None => break,
            Some(next) => token = Some(next.to_string()),
        }
    }
    assert_eq!(
        walked, by_id_descending,
        "case one at a time: walking the token must report every candidate once, in the same \
         order"
    );
}

/// RULE: a candidate is addressed by the LEADERBOARD and its own id, so a request whose
/// leaderboard resolves to nothing — never created, or held in another Region — is refused
/// with the leaderboard's own sentence, and nothing is stored for it.
#[tokio::test]
async fn a_candidate_call_naming_no_leaderboard_is_refused_with_the_leaderboards_sentence() {
    let emulator = Emulator::new();
    let leaderboard = given_leaderboard(&emulator, "candidate-scope").await;
    let added = ok(&emulator, "AddCandidate", &add_body(&leaderboard, &CASES[0])).await;
    let candidate_id = str_field(&added, "CandidateId");

    // Rows differ along WHY the leaderboard resolves to nothing: it was never created, or
    // the ARN names another Region than the one the caller signs for.
    let absent = leaderboard_arn("never-created-leaderboard");
    let elsewhere = format!("arn:aws:sagemaker:eu-west-1:{ACCOUNT}:leaderboard/candidate-scope");
    for (case, arn) in [("never created", &absent), ("another region", &elsewhere)] {
        for (target, body) in [
            ("AddCandidate", add_body(arn, &CASES[0])),
            (
                "GetCandidate",
                json!({ "LeaderboardArn": arn, "CandidateId": candidate_id }),
            ),
            (
                "DeleteCandidate",
                json!({ "LeaderboardArn": arn, "CandidateId": candidate_id }),
            ),
        ] {
            let (status, refused) = emulator.call_in(REGION, target, &body).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ResourceNotFound"),
                "case {case}/{target}: expected the modelled ResourceNotFound, got {status} \
                 with {refused}"
            );
            assert_eq!(
                message(&refused),
                format!("Leaderboard not found: {arn}"),
                "case {case}/{target}: the refusal must name the leaderboard the request \
                 carried"
            );
        }
    }

    // The candidate the refusals could not reach is still exactly where it was.
    let read = ok(
        &emulator,
        "GetCandidate",
        &json!({ "LeaderboardArn": leaderboard, "CandidateId": candidate_id }),
    )
    .await;
    assert_eq!(
        str_field(&read, "CandidateId"),
        candidate_id,
        "case the stored candidate: the refusals must have changed nothing, got {read}"
    );
}
