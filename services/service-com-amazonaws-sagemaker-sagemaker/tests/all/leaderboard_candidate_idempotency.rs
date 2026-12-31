// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the two things an `AddCandidate` of a configuration the
//! leaderboard ALREADY holds does with the members that are not part of the candidate's
//! identity: the `ClientToken` the call presents, and the `Labels` it does or does not carry.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * `ClientToken` is "a unique, case-sensitive identifier for the request"
//!   (`@idempotencyToken`), so a token identifies one CALL: a call presenting a token the
//!   leaderboard has already seen answers the id that call derived and adds its evaluation
//!   metrics no second time, whichever call spent the token — the one that CREATED the
//!   candidate or one that added results to a candidate already there — while a fresh token
//!   is a fresh call and adds its results, and a token presented with another configuration
//!   asks for a candidate it was not spent on and is refused with the modelled
//!   `ConflictException`;
//! * "replaces the candidate's labels if you specify Labels. If you don't specify Labels, the
//!   existing labels are kept. To remove all labels, specify an empty map" — and either way
//!   the candidate "keeps the existing display name".
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`]. The identity rules of a candidate, its read-back
//! and its release live in [`crate::leaderboard_candidates`].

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

/// The `CandidateConfig` naming `model_ref`, as the wire shape.
fn candidate_config(model_ref: &str) -> Value {
    json!({
        "CustomerModelConfig": {
            "ModelRef": model_ref,
            "EvalCriteriaArn": criteria_arn("accuracy-suite"),
        }
    })
}

/// One evaluation result carrying one metric, recorded at `recorded_at` epoch seconds.
fn one_result(metric: &str, value: f64, recorded_at: f64) -> Vec<Value> {
    vec![json!({
        "CriterionName": "accuracy",
        "Metrics": { metric: value },
        "RecordedAt": recorded_at,
    })]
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

/// Read the candidate `candidate_id` of `leaderboard` back through `GetCandidate`.
async fn read_candidate(emulator: &Emulator, leaderboard: &str, candidate_id: &str) -> Value {
    ok(
        emulator,
        "GetCandidate",
        &json!({ "LeaderboardArn": leaderboard, "CandidateId": candidate_id }),
    )
    .await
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

/// The labels a read reports, as the wire map (the reader reports the EMPTY map for a
/// candidate holding none).
fn reported_labels(read: &Value) -> Value {
    read.get("Labels").cloned().unwrap_or_else(|| json!({}))
}

/// The wire map for `pairs`.
fn label_map(pairs: &[(&str, &str)]) -> Value {
    let map: serde_json::Map<String, Value> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), json!(value)))
        .collect();
    Value::Object(map)
}

/// Which call of a candidate's history spent the token a retry then presents.
struct TokenCase {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// How many adds of the configuration come BEFORE the one that carries the token, so the
    /// token belongs to the create (0) or to an add of results to a candidate already there.
    adds_before: usize,
}

/// The rows differ along WHICH call presented the token: a candidate's creating call, the
/// first call that added results to it, and a later such call.
const TOKEN_CASES: &[TokenCase] = &[
    TokenCase {
        case: "the call that created the candidate",
        adds_before: 0,
    },
    TokenCase {
        case: "the first call that added results to a candidate already there",
        adds_before: 1,
    },
    TokenCase {
        case: "a later call that added results to a candidate already there",
        adds_before: 3,
    },
];

/// RULE: a `ClientToken` identifies one CALL, so a call presenting a token the leaderboard has
/// already seen answers the id that call derived and adds its metrics no second time, whichever
/// call spent it; a fresh token is a fresh call and adds its results; and a token presented
/// with another configuration is refused with the modelled `ConflictException`, which stores
/// nothing.
#[tokio::test]
async fn a_spent_client_token_adds_its_evaluation_metrics_no_second_time() {
    let emulator = Emulator::new();
    let leaderboard = given_leaderboard(&emulator, "candidate-idempotency").await;

    for (row, token_case) in TOKEN_CASES.iter().enumerate() {
        let label = token_case.case;
        // Each row adds its own candidate, so the rows do not read each other's results.
        let config = candidate_config(&format!("s3://models/row-{row}/model.tar.gz"));

        // The calls that come BEFORE the one carrying the token, each presenting none.
        let mut candidate_id = String::new();
        for before in 0..token_case.adds_before {
            let recorded_at = 1_700_000_000.0 + before as f64;
            let added = ok(
                &emulator,
                "AddCandidate",
                &json!({
                    "LeaderboardArn": leaderboard,
                    "CandidateConfig": config,
                    "EvaluationResults": one_result("exact_match", 0.1, recorded_at),
                }),
            )
            .await;
            candidate_id = str_field(&added, "CandidateId");
        }

        let token = format!("token-row-{row}");
        let tokened = json!({
            "LeaderboardArn": leaderboard,
            "CandidateConfig": config,
            "ClientToken": token,
            "EvaluationResults": one_result("exact_match", 0.75, 1_700_000_100.0),
        });
        let added = ok(&emulator, "AddCandidate", &tokened).await;
        let id = str_field(&added, "CandidateId");
        if !candidate_id.is_empty() {
            assert_eq!(
                id, candidate_id,
                "case {label:?}: one configuration is one candidate, got {added}"
            );
        }
        let after_first = read_candidate(&emulator, &leaderboard, &id).await;
        let held = reported_metrics(&after_first);
        assert_eq!(
            held,
            token_case.adds_before + 1,
            "case {label:?}: every add so far must have contributed its metric, got \
             {after_first}"
        );

        // The retry: the same call, presented twice more. It answers the id the original
        // derived and the candidate holds exactly what it held.
        for attempt in 0..2 {
            let retried = ok(&emulator, "AddCandidate", &tokened).await;
            assert_eq!(
                str_field(&retried, "CandidateId"),
                id,
                "case {label:?}: retry {attempt} must answer the id the original call \
                 derived, got {retried}"
            );
            let after_retry = read_candidate(&emulator, &leaderboard, &id).await;
            assert_eq!(
                reported_metrics(&after_retry),
                held,
                "case {label:?}: retry {attempt} must add no second copy of its metrics, got \
                 {after_retry}"
            );
        }

        // A FRESH token is a fresh call, so its results are added.
        let fresh = ok(
            &emulator,
            "AddCandidate",
            &json!({
                "LeaderboardArn": leaderboard,
                "CandidateConfig": config,
                "ClientToken": format!("token-row-{row}-fresh"),
                "EvaluationResults": one_result("f1", 0.5, 1_700_000_200.0),
            }),
        )
        .await;
        assert_eq!(
            str_field(&fresh, "CandidateId"),
            id,
            "case {label:?}: a fresh token still addresses the same configuration, got {fresh}"
        );
        let after_fresh = read_candidate(&emulator, &leaderboard, &id).await;
        assert_eq!(
            reported_metrics(&after_fresh),
            held + 1,
            "case {label:?}: a call presenting a fresh token must add its metrics, got \
             {after_fresh}"
        );

        // The SAME token presented with another configuration asks for a candidate it was not
        // spent on: the modelled `ConflictException`, and nothing stored for it.
        let other_config = candidate_config(&format!("s3://models/row-{row}/other.tar.gz"));
        let (status, refused) = emulator
            .call_in(
                REGION,
                "AddCandidate",
                &json!({
                    "LeaderboardArn": leaderboard,
                    "CandidateConfig": other_config,
                    "ClientToken": token,
                    "EvaluationResults": one_result("exact_match", 0.9, 1_700_000_300.0),
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ConflictException".to_string()),
            "case {label:?}: a token spent on another candidate must be refused, got {refused}"
        );
        assert!(
            message(&refused).contains(&id),
            "case {label:?}: the refusal must name the candidate the token was spent on \
             ({id}), got {}",
            message(&refused)
        );
        let after_refusal = read_candidate(&emulator, &leaderboard, &id).await;
        assert_eq!(
            after_refusal, after_fresh,
            "case {label:?}: the refusal must store nothing"
        );
    }
}

/// What a second add of one configuration says about the candidate's labels.
struct LabelCase {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// The `Labels` member the second add carries, or `None` for a request that omits it.
    labels: Option<&'static [(&'static str, &'static str)]>,
    /// The labels the candidate must hold afterwards.
    expected: &'static [(&'static str, &'static str)],
}

/// The labels the creating call stores, which a later add replaces or keeps.
const CREATED_LABELS: &[(&str, &str)] = &[("owner", "alpha"), ("stage", "dev")];

/// The rows differ along WHAT the second add says about `Labels`: nothing at all, the empty
/// map, one pair, and more pairs than the create stored.
const LABEL_CASES: &[LabelCase] = &[
    LabelCase {
        case: "no Labels member at all",
        labels: None,
        expected: CREATED_LABELS,
    },
    LabelCase {
        case: "an empty map",
        labels: Some(&[]),
        expected: &[],
    },
    LabelCase {
        case: "one pair",
        labels: Some(&[("owner", "beta")]),
        expected: &[("owner", "beta")],
    },
    LabelCase {
        case: "three pairs",
        labels: Some(&[("owner", "beta"), ("stage", "prod"), ("team", "search")]),
        expected: &[("owner", "beta"), ("stage", "prod"), ("team", "search")],
    },
];

/// RULE: a later add "replaces the candidate's labels if you specify Labels", keeps the stored
/// ones when it does not, removes them all for the empty map, and "keeps the existing display
/// name" either way.
#[tokio::test]
async fn a_later_add_replaces_the_labels_it_names_and_keeps_the_ones_it_does_not() {
    let emulator = Emulator::new();
    let leaderboard = given_leaderboard(&emulator, "candidate-labels").await;
    /// The display name the creating call stores, which no later add may change.
    const DISPLAY_NAME: &str = "Alpha, release 1";

    for (row, label_case) in LABEL_CASES.iter().enumerate() {
        let label = label_case.case;
        let config = candidate_config(&format!("s3://models/labels-{row}/model.tar.gz"));
        let created = ok(
            &emulator,
            "AddCandidate",
            &json!({
                "LeaderboardArn": leaderboard,
                "CandidateConfig": config,
                "DisplayName": DISPLAY_NAME,
                "Labels": label_map(CREATED_LABELS),
                "EvaluationResults": one_result("exact_match", 0.25, 1_700_000_000.0),
            }),
        )
        .await;
        let id = str_field(&created, "CandidateId");
        assert_eq!(
            reported_labels(&read_candidate(&emulator, &leaderboard, &id).await),
            label_map(CREATED_LABELS),
            "case {label:?}: the create must store the labels it named"
        );

        let mut second = json!({
            "LeaderboardArn": leaderboard,
            "CandidateConfig": config,
            // The display name a later add asks for takes no effect.
            "DisplayName": "a display name the second add asked for",
            "EvaluationResults": one_result("exact_match", 0.5, 1_700_000_100.0),
        });
        if let Some(labels) = label_case.labels {
            second["Labels"] = label_map(labels);
        }
        let added = ok(&emulator, "AddCandidate", &second).await;
        assert_eq!(
            str_field(&added, "CandidateId"),
            id,
            "case {label:?}: the same configuration must address the same candidate, got \
             {added}"
        );

        let read = read_candidate(&emulator, &leaderboard, &id).await;
        assert_eq!(
            reported_labels(&read),
            label_map(label_case.expected),
            "case {label:?}: the labels after the second add are wrong, got {read}"
        );
        assert_eq!(
            read.get("DisplayName").and_then(Value::as_str),
            Some(DISPLAY_NAME),
            "case {label:?}: the display name must survive a later add, got {read}"
        );
        assert_eq!(
            reported_metrics(&read),
            2,
            "case {label:?}: the second add must ADD its metrics, got {read}"
        );
    }
}
