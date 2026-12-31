// SPDX-License-Identifier: CC0-1.0

//! What `CreateHyperParameterTuningJob` answers a training job definition that names no
//! algorithm for its training jobs to run.
//!
//! The RULE under test, over a TABLE of definitions rather than one recorded call:
//!
//! > `HyperParameterAlgorithmSpecification` "specifies which training algorithm to use for
//! > training jobs that a hyperparameter tuning job launches", naming it either by the registry
//! > path of a training image or by a registered `AlgorithmName` ("if you specify a value for
//! > this parameter, do not specify a value for `TrainingImage`"), so a definition supplying
//! > neither is refused with a 400 `ValidationException` before anything is stored — and the
//! > name it asked for is then held by nothing: `DescribeHyperParameterTuningJob` answers that
//! > no such job exists and `ListHyperParameterTuningJobs` does not list it.
//!
//! ```text
//! smithy_query(query="shape",shape="HyperParameterAlgorithmSpecification",model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")
//! ```
//!
//! The rows span what the rule generalises over: which member the definition supplies (neither,
//! a blank one, the image, a registered algorithm name), whether the definition arrives through
//! the singular `TrainingJobDefinition` or an entry of `TrainingJobDefinitions`, and which entry
//! of that list drops it.

use serde_json::{json, Value};

use crate::hyperparameter_tuning_job::valid_body;
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The sentence the service refuses a definition naming no algorithm with, in full.
const TRAINING_IMAGE_IS_NULL: &str = "TrainingImage can not be null.";

/// A `HyperParameterAlgorithmSpecification` naming no algorithm at all: the member the model
/// requires, and neither of the two that name what to run.
fn names_nothing() -> Value {
    json!({ "TrainingInputMode": "File" })
}

/// The definition `valid_body` carries, with its `AlgorithmSpecification` replaced.
fn definition_with(body: &Value, specification: Value) -> Value {
    let mut definition = body["TrainingJobDefinition"].clone();
    definition["AlgorithmSpecification"] = specification;
    definition
}

/// One row of the table: the request a case sends and whether the service accepts it.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The `AlgorithmSpecification` the definition carries.
    specification: Value,
    /// Whether the definition arrives as an entry of `TrainingJobDefinitions` instead of the
    /// singular member, and if so how many entries the list holds before it.
    in_list: Option<usize>,
    /// Whether the request names an algorithm, which is whether it is accepted.
    accepted: bool,
}

/// The rows the rule is asserted over (the module docs state what they span).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a definition naming neither a training image nor an algorithm",
            specification: names_nothing(),
            in_list: None,
            accepted: false,
        },
        Row {
            case: "a definition whose training image is blank",
            specification: json!({ "TrainingInputMode": "File", "TrainingImage": "   " }),
            in_list: None,
            accepted: false,
        },
        Row {
            case: "the first entry of a definition list names nothing",
            specification: names_nothing(),
            in_list: Some(0),
            accepted: false,
        },
        Row {
            case: "a later entry of a definition list names nothing",
            specification: names_nothing(),
            in_list: Some(2),
            accepted: false,
        },
        Row {
            case: "a definition naming the region's built-in training image",
            specification: json!({
                "TrainingInputMode": "File",
                "TrainingImage":
                    "246618743249.dkr.ecr.us-east-1.amazonaws.com/sagemaker-xgboost:1.7-1",
            }),
            in_list: None,
            accepted: true,
        },
        Row {
            case: "a definition naming a registered algorithm instead of an image",
            specification: json!({
                "TrainingInputMode": "File",
                "AlgorithmName": REGISTERED_ALGORITHM,
            }),
            in_list: None,
            accepted: true,
        },
    ]
}

/// The algorithm the "names a registered algorithm" row references, registered by the suite so
/// the row exercises a reference the account really holds rather than a bare string.
const REGISTERED_ALGORITHM: &str = "tabular-regressor";

/// Register [`REGISTERED_ALGORITHM`] through the service's own `CreateAlgorithm`, so a
/// definition may name it instead of a training image.
async fn given_algorithm(emulator: &Emulator) {
    emulator
        .ok(
            "CreateAlgorithm",
            &json!({
                "AlgorithmName": REGISTERED_ALGORITHM,
                "TrainingSpecification": {
                    "TrainingImage":
                        format!("{ACCOUNT}.dkr.ecr.us-east-1.amazonaws.com/trainer:1"),
                    "SupportedTrainingInstanceTypes": ["ml.m5.large"],
                    "TrainingChannels": [{
                        "Name": "train",
                        "SupportedContentTypes": ["text/csv"],
                        "SupportedInputModes": ["File"],
                    }],
                },
            }),
        )
        .await;
}

/// The `CreateHyperParameterTuningJob` body a row sends under `name`.
fn body_for(name: &str, row: &Row) -> Value {
    let mut body = valid_body(name);
    let definition = definition_with(&body, row.specification.clone());
    match row.in_list {
        None => body["TrainingJobDefinition"] = definition,
        Some(position) => {
            body.as_object_mut()
                .expect("an object body")
                .remove("TrainingJobDefinition");
            // The entries before the row's own name an algorithm, so what the refusal is about
            // is the entry the row varies rather than the first one the service looks at.
            let mut definitions: Vec<Value> = Vec::new();
            for index in 0..position {
                let mut complete = definition_with(&valid_body(name), json!({
                    "TrainingInputMode": "File",
                    "TrainingImage":
                        "246618743249.dkr.ecr.us-east-1.amazonaws.com/sagemaker-xgboost:1.7-1",
                }));
                complete["DefinitionName"] = json!(format!("complete-{index}"));
                definitions.push(complete);
            }
            let mut varied = definition;
            varied["DefinitionName"] = json!("varied");
            definitions.push(varied);
            body["TrainingJobDefinitions"] = json!(definitions);
        }
    }
    body
}

/// RULE: a training job definition naming neither a training image nor a registered algorithm
/// is refused, in the service's own fixed sentence, and nothing is stored for it; a definition
/// naming either one is accepted.
#[tokio::test]
async fn a_definition_naming_no_algorithm_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    given_algorithm(&emulator).await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let name = format!("algorithm-spec-{index}");
        let (status, answered) = emulator
            .call("CreateHyperParameterTuningJob", &body_for(&name, row))
            .await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: a definition that names an algorithm is accepted, got {status} \
                 with {answered}"
            );
            let described = emulator
                .ok(
                    "DescribeHyperParameterTuningJob",
                    &json!({ "HyperParameterTuningJobName": name }),
                )
                .await;
            assert_eq!(
                str_field(&described, "HyperParameterTuningJobName"),
                name,
                "case {case:?}: the accepted job is stored under the name it asked for, got \
                 {described}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: a definition that names no algorithm is refused, got {status} with \
             {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {answered}"
        );
        assert_eq!(
            message(&answered),
            TRAINING_IMAGE_IS_NULL,
            "case {case:?}: expected {TRAINING_IMAGE_IS_NULL:?}, got {answered}"
        );

        // Nothing was stored for the refused name: it is held by no job at all.
        let (status, described) = emulator
            .call(
                "DescribeHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": name }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the refused name names no job, got {status} with {described}"
        );
        assert_eq!(
            error_code(&described),
            "ResourceNotFound",
            "case {case:?}: expected the refused name to be unknown, got {described}"
        );
        let listed = emulator
            .ok(
                "ListHyperParameterTuningJobs",
                &json!({ "NameContains": name }),
            )
            .await;
        let summaries = listed
            .get("HyperParameterTuningJobSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected HyperParameterTuningJobSummaries, got {listed}")
            });
        assert!(
            summaries.is_empty(),
            "case {case:?}: the refused name is listed by nothing, got {listed}"
        );
    }
}
