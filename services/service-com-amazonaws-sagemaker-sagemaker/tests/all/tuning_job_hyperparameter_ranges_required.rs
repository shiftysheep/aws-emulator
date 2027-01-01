// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for what `CreateHyperParameterTuningJob` answers a request that
//! names no hyperparameter range to search.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same router the production binary builds, reusing the harness
//! in `inference_deployment_lifecycle` (`Emulator`, `error_code`, `message`) and the one
//! valid body `hyperparameter_tuning_job` defines, so what these tests exercise is what a
//! real SDK client gets.
//!
//! The rule under test: a tuning job's work IS the search over hyperparameter ranges, so a
//! request that declares none — neither on the tuning job configuration nor on any
//! training job definition it carries, and without asking the service to determine them —
//! is refused with a 400 `ValidationException` before anything is stored, while a request
//! that declares them anywhere is accepted.

use serde_json::{json, Value};

use crate::hyperparameter_tuning_job::valid_body;
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

/// The sentence SageMaker refuses a tuning job with nothing to tune with. Spelled out here
/// rather than taken from the implementation, so this suite pins the wording a client
/// matches on.
const RANGES_REQUIRED: &str =
    "Hyperparameter ranges are required. Provide them in the tuning job configuration.";

/// The ranges `valid_body` searches over, lifted off it so a row can move them from the
/// tuning job configuration onto a training job definition.
fn declared_ranges(body: &Value) -> Value {
    body["HyperParameterTuningJobConfig"]["ParameterRanges"].clone()
}

/// A body whose tuning job configuration carries no `ParameterRanges` at all.
fn without_config_ranges(name: &str) -> Value {
    let mut body = valid_body(name);
    body["HyperParameterTuningJobConfig"]
        .as_object_mut()
        .expect("the tuning job configuration is an object")
        .remove("ParameterRanges");
    body
}

/// RULE: a request declaring no hyperparameter range anywhere is refused with HTTP 400
/// `ValidationException` and AWS's sentence, and nothing is stored for it — the name it
/// asked for is still free and resolves to no tuning job.
#[tokio::test]
async fn a_tuning_job_with_no_hyperparameter_range_is_refused() {
    let emulator = Emulator::new();

    // The rows differ along the FORM the missing ranges take: the member absent, present
    // but empty, present with every list it declares empty, and a request carrying several
    // training job definitions none of which declares a range of its own.
    let mut both_definitions = without_config_ranges("ranges-none-definitions");
    let definition = both_definitions["TrainingJobDefinition"].clone();
    both_definitions
        .as_object_mut()
        .expect("the request is an object")
        .remove("TrainingJobDefinition");
    let mut second = definition.clone();
    second["DefinitionName"] = json!("second");
    let mut first = definition;
    first["DefinitionName"] = json!("first");
    both_definitions["TrainingJobDefinitions"] = json!([first, second]);

    let mut empty_object = without_config_ranges("ranges-empty-object");
    empty_object["HyperParameterTuningJobConfig"]["ParameterRanges"] = json!({});

    let mut empty_lists = without_config_ranges("ranges-empty-lists");
    empty_lists["HyperParameterTuningJobConfig"]["ParameterRanges"] = json!({
        "IntegerParameterRanges": [],
        "ContinuousParameterRanges": [],
        "CategoricalParameterRanges": [],
        "AutoParameters": []
    });

    let mut definition_empty = without_config_ranges("ranges-empty-on-the-definition");
    definition_empty["TrainingJobDefinition"]["HyperParameterRanges"] = json!({
        "IntegerParameterRanges": []
    });

    let rows: Vec<(&str, Value)> = vec![
        (
            "no-ParameterRanges-member",
            without_config_ranges("ranges-absent"),
        ),
        ("empty-ParameterRanges", empty_object),
        ("every-range-list-empty", empty_lists),
        ("empty-ranges-on-the-definition", definition_empty),
        ("several-definitions-none-with-ranges", both_definitions),
    ];

    for (case, body) in &rows {
        let name = str_field(body, "HyperParameterTuningJobName");
        let (status, parsed) = emulator
            .call("CreateHyperParameterTuningJob", body)
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the create must be refused, got {status} with {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case:?}: error code, got {parsed}"
        );
        assert_eq!(
            message(&parsed),
            RANGES_REQUIRED,
            "case {case:?}: refusal message, got {parsed}"
        );

        // Nothing was written for the refused request: the name resolves to no job.
        let (describe_status, described) = emulator
            .call(
                "DescribeHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": name }),
            )
            .await;
        assert_eq!(
            describe_status, 400,
            "case {case:?}: the refused name must resolve to no job, got {describe_status} \
             with {described}"
        );
        assert_eq!(
            error_code(&described),
            "ResourceNotFound",
            "case {case:?}: the reader's error code, got {described}"
        );
        assert_eq!(
            message(&described),
            format!("Amazon SageMaker can't find a tuning job called {name}. Type another name."),
            "case {case:?}: the reader's sentence, got {described}"
        );
    }

    // And the listing holds none of them, so no refused request left a record behind.
    let listed = emulator
        .ok("ListHyperParameterTuningJobs", &json!({}))
        .await;
    let summaries = listed["HyperParameterTuningJobSummaries"]
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(
        summaries, 0,
        "a refused create stores nothing: expected no tuning job, got {listed}"
    );
}

/// RULE: a request that declares hyperparameter ranges — wherever the model lets it put
/// them, including leaving them to the service to determine — is accepted and the job is
/// stored under the name it asked for.
#[tokio::test]
async fn a_tuning_job_declaring_ranges_anywhere_is_accepted() {
    let emulator = Emulator::new();

    // Case 1: the ranges on the tuning job configuration, as `valid_body` sends them.
    let on_config = valid_body("ranges-on-the-config");

    // Case 2: the same ranges on the training job definition instead, with none on the
    // configuration.
    let ranges = declared_ranges(&on_config);
    let mut on_definition = without_config_ranges("ranges-on-the-definition");
    on_definition["TrainingJobDefinition"]["HyperParameterRanges"] = ranges;

    // Case 3: one categorical range and nothing else — a range is a range whichever of the
    // three kinds `ParameterRanges` declares it as.
    let mut categorical_only = without_config_ranges("ranges-categorical-only");
    categorical_only["HyperParameterTuningJobConfig"]["ParameterRanges"] = json!({
        "CategoricalParameterRanges": [{ "Name": "booster", "Values": ["gbtree", "dart"] }]
    });

    // Case 4: hyperparameters named for the service to determine a range for
    // (`AutoParameters`, "to be used by Autotune to determine optimal ranges").
    let mut auto_parameters = without_config_ranges("ranges-auto-parameters");
    auto_parameters["HyperParameterTuningJobConfig"]["ParameterRanges"] = json!({
        "AutoParameters": [{ "Name": "eta", "ValueHint": "0.1" }]
    });

    // Case 5: no range named at all, with Autotune asked to find them — "set Mode to
    // Enabled if you want to use Autotune", which is what leaves the ranges to SageMaker.
    let mut autotune = without_config_ranges("ranges-left-to-autotune");
    autotune["Autotune"] = json!({ "Mode": "Enabled" });

    let rows: Vec<(&str, Value)> = vec![
        ("ranges-on-the-config", on_config),
        ("ranges-on-the-definition", on_definition),
        ("one-categorical-range", categorical_only),
        ("auto-parameters-on-the-config", auto_parameters),
        ("ranges-left-to-autotune", autotune),
    ];

    for (case, body) in &rows {
        let name = str_field(body, "HyperParameterTuningJobName");
        let (status, created) = emulator
            .call("CreateHyperParameterTuningJob", body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must be served, got {status} with {created}"
        );
        assert!(
            str_field(&created, "HyperParameterTuningJobArn").ends_with(&name),
            "case {case:?}: the answer names the job's ARN, got {created}"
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
            "case {case:?}: the stored job reads back under its own name, got {described}"
        );
    }
}
