// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the members a SageMaker READ reports that the REQUEST never
//! carried: a member whose documentation states a default, a value the service resolves for
//! itself, a collection reported empty rather than left out, and the history of a status the
//! job passed through.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `tests/all/inference_deployment_lifecycle.rs` owns, so what these tests exercise
//! is what a real SDK client gets.
//!
//! The one rule under test, each case a row of a TABLE rather than a recorded call: a read
//! reports every member the service KNOWS the value of — the documented default of an
//! optional member the create omitted, a value the service itself resolved, an empty
//! collection for a resource that holds nothing, and every status the resource has been in —
//! rather than omitting the member because the request said nothing about it.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_sagemaker_sagemaker::state;

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::training_job_admission::{image_specification, training_body};

/// How long a poll below gives the clock to settle a job: far longer than the spans the
/// state gives one, so a loaded host still settles well inside it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How often such a poll looks again. Only the loop's condition decides when it stops.
const SETTLE_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// RULE: the secondary-status history of a job the caller STOPPED carries the transient
/// `Stopping` the job passed through, between the status it was in and the `Stopped` it
/// ended in, each entry carrying the fixed message the service words that status with — and
/// the measurements of a run that emitted none are reported as an EMPTY list rather than
/// left out.
#[tokio::test]
async fn a_stopped_job_reports_the_stopping_transition_and_an_empty_metric_list() {
    // Rows differ along what the rule generalises over: how the job was created (its output
    // location and whether it declares an environment), and the Region the caller signed
    // for — the history is the job's own either way.
    let rows: [(&str, &str, Value); 3] = [
        ("plain job", "us-east-1", json!({})),
        (
            "a job with an environment",
            "us-west-2",
            json!({ "Environment": { "MODE": "fast" } }),
        ),
        (
            "a job that isolates its container",
            "eu-west-1",
            json!({ "EnableNetworkIsolation": true }),
        ),
    ];

    for (index, (case, region, extra)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("stopped-history-{index}");
        let mut body = training_body(&name, image_specification(), "s3://demo/output/");
        for (member, value) in extra.as_object().into_iter().flatten() {
            body[member] = value.clone();
        }
        let (status, created) = emulator.call_in(region, "CreateTrainingJob", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to answer 200, got {status} with {created}"
        );
        let (status, stopped) = emulator
            .call_in(region, "StopTrainingJob", &json!({ "TrainingJobName": name }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the stop to answer 200, got {status} with {stopped}"
        );

        let settled = poll_until_stopped(&emulator, region, &name).await;
        // The statuses the job was in, in order, with the message each entry carries.
        let history: Vec<(String, String)> = settled
            .get("SecondaryStatusTransitions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a history in {settled}"))
            .iter()
            .map(|entry| (str_field(entry, "Status"), str_field(entry, "StatusMessage")))
            .collect();
        let expected: Vec<(String, String)> = ["Starting", "Stopping", "Stopped"]
            .into_iter()
            .map(|status| {
                (
                    status.to_string(),
                    state::training_status_message(status)
                        .unwrap_or_else(|| panic!("case {case:?}: {status} is worded"))
                        .to_string(),
                )
            })
            .collect();
        assert_eq!(
            history, expected,
            "case {case:?}: expected the statuses the job passed through with the service's \
             own wording, got {settled}"
        );
        assert_eq!(
            settled.get("FinalMetricDataList"),
            Some(&json!([])),
            "case {case:?}: a run that emitted no metric reports an empty list, got {settled}"
        );
    }
}

/// RULE: `ListTrainingJobs` retrieves its page BEFORE the status filter is applied, so it
/// reports a `NextToken` exactly when the retrieval FILLED the page the caller asked for —
/// and a client that walks the token reads every job exactly once.
#[tokio::test]
async fn the_listing_mints_a_token_whenever_the_page_it_retrieved_was_full() {
    // Rows differ along the number of jobs stored and the page size asked for: a page
    // smaller than, equal to and larger than the result set, and a request naming none.
    let rows: [(&str, usize, Option<i64>, bool); 6] = [
        ("one job, one per page", 1, Some(1), true),
        ("two jobs, one per page", 2, Some(1), true),
        ("two jobs, two per page", 2, Some(2), true),
        ("two jobs, three per page", 2, Some(3), false),
        ("one job, no page size", 1, None, false),
        ("no job at all, one per page", 0, Some(1), false),
    ];

    for (index, (case, jobs, max_results, token_expected)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let prefix = format!("listed{index}");
        for job in 0..jobs {
            let name = format!("{prefix}-{job}");
            emulator
                .ok(
                    "CreateTrainingJob",
                    &training_body(&name, image_specification(), "s3://demo/output/"),
                )
                .await;
        }

        let mut request = json!({ "NameContains": prefix });
        if let Some(max) = max_results {
            request["MaxResults"] = json!(max);
        }
        let page = emulator.ok("ListTrainingJobs", &request).await;
        assert_eq!(
            page.get("NextToken").is_some(),
            token_expected,
            "case {case:?}: a filled page carries a token and a short page carries none, \
             got {page}"
        );

        // Walking the token reports every stored job exactly once and then stops.
        let mut seen: Vec<String> = Vec::new();
        let mut token = page.get("NextToken").cloned();
        collect(&page, &mut seen);
        let mut pages = 1_usize;
        while let Some(next) = token {
            let mut request = json!({ "NameContains": prefix, "NextToken": next });
            if let Some(max) = max_results {
                request["MaxResults"] = json!(max);
            }
            let page = emulator.ok("ListTrainingJobs", &request).await;
            collect(&page, &mut seen);
            token = page.get("NextToken").cloned();
            pages += 1;
            assert!(
                pages <= jobs + 2,
                "case {case:?}: expected the walk to stop, got {pages} pages and {seen:?}"
            );
        }
        seen.sort();
        let expected: Vec<String> = (0..jobs).map(|job| format!("{prefix}-{job}")).collect();
        assert_eq!(
            seen, expected,
            "case {case:?}: expected every stored job exactly once, got {seen:?}"
        );
    }
}

/// Append the job names one page of `ListTrainingJobs` reports to `seen`.
fn collect(page: &Value, seen: &mut Vec<String>) {
    for summary in page
        .get("TrainingJobSummaries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        seen.push(str_field(summary, "TrainingJobName"));
    }
}

/// RULE: a version of a custom image reports the reference the service RESOLVED its base
/// image to — the same repository at the content digest the registry holding it reports, in
/// the `registry/repository[@digest]` form — whatever form the base image was named in, and
/// reports the compatibility flag a create that declared none leaves `false`.
#[tokio::test]
async fn an_image_version_reports_the_base_image_resolved_to_its_digest() {
    // Rows differ along the form the base image is named in: a tag, no tag at all, a digest
    // the reference itself pins, a registry of another account, and a registry that is no
    // Amazon ECR registry — plus whether the create declared Horovod compatibility.
    let rows: [(&str, &str, Option<bool>); 5] = [
        (
            "a tagged repository of this account",
            "123456789012.dkr.ecr.us-east-1.amazonaws.com/studio-base:1.2",
            None,
        ),
        (
            "a repository named with no tag",
            "123456789012.dkr.ecr.us-east-1.amazonaws.com/studio-base",
            Some(true),
        ),
        (
            "a reference that pins its own digest",
            "123456789012.dkr.ecr.us-east-1.amazonaws.com/studio-base@sha256:\
             1111111111111111111111111111111111111111111111111111111111111111",
            Some(false),
        ),
        (
            "a registry of another account",
            "210987654321.dkr.ecr.eu-west-1.amazonaws.com/team/base:latest",
            None,
        ),
        (
            "a registry that is no Amazon ECR registry",
            "registry.example.com:5000/base:3",
            None,
        ),
    ];

    for (index, (case, base_image, horovod)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let image = format!("resolved{index}");
        emulator
            .ok(
                "CreateImage",
                &json!({ "ImageName": image, "RoleArn": ROLE_ARN }),
            )
            .await;
        let mut body = json!({
            "ImageName": image,
            "ClientToken": format!("token-{index}"),
            "BaseImage": base_image,
        });
        if let Some(declared) = horovod {
            body["Horovod"] = json!(declared);
        }
        emulator.ok("CreateImageVersion", &body).await;

        let described = emulator
            .ok("DescribeImageVersion", &json!({ "ImageName": image }))
            .await;
        assert_eq!(
            str_field(&described, "BaseImage"),
            base_image,
            "case {case:?}: the base image is reported as named, got {described}"
        );
        // The digest is the one the registry holding the image reports, which for a
        // reference that pins one is that digest and for a reference nothing here holds an
        // image for is this emulator's own identifier for the reference.
        let expected = state::image_at_digest(
            base_image,
            state::pinned_image_digest(base_image)
                .map(str::to_string)
                .unwrap_or_else(|| state::derived_image_digest(base_image))
                .as_str(),
        );
        assert_eq!(
            str_field(&described, "ContainerImage"),
            expected,
            "case {case:?}: the resolved reference pins the repository at its digest, \
             got {described}"
        );
        assert_eq!(
            described.get("Horovod").and_then(Value::as_bool),
            Some(horovod.unwrap_or(false)),
            "case {case:?}: a create that declares no Horovod compatibility declares none, \
             got {described}"
        );
        // Neither flag is a capability this emulator gives a version: a create that would
        // take an alias another version holds is refused rather than overriding it, and
        // nothing builds a SOCI index.
        for flag in ["OverrideAliasImageVersion", "SociImage"] {
            assert_eq!(
                described.get(flag).and_then(Value::as_bool),
                Some(false),
                "case {case:?}: {flag} is reported, got {described}"
            );
        }
    }
}

/// RULE: a hyperparameter tuning job's training-job definition is reported MATERIALISED —
/// the Boolean switches it either asks for or does not are reported as `false` where the
/// create named none, the objective metric SageMaker hands the training container is
/// injected into the static hyperparameters, and the resources the job's own work consumed
/// are reported beside them.
#[tokio::test]
async fn a_tuning_job_reports_the_definition_the_service_materialised() {
    // Rows differ along what the rule generalises over: which switches the create declared,
    // whether the objective is the definition's own or the tuning configuration's, and
    // whether the definition already carries the injected hyperparameter.
    let rows: [(&str, Value, &str); 4] = [
        ("no switch declared", json!({}), "validation:rmse"),
        (
            "every switch declared",
            json!({
                "EnableNetworkIsolation": true,
                "EnableInterContainerTrafficEncryption": true,
                "EnableManagedSpotTraining": true,
            }),
            "validation:rmse",
        ),
        (
            "an objective of the definition's own",
            json!({ "TuningObjective": { "Type": "Maximize", "MetricName": "validation:auc" } }),
            "validation:auc",
        ),
        (
            "the injected hyperparameter already named",
            json!({
                "StaticHyperParameters": { "_tuning_objective_metric": "train:rmse" },
                "EnableManagedSpotTraining": false,
            }),
            "train:rmse",
        ),
    ];

    for (index, (case, extra, objective_metric)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("materialised-{index}");
        let mut definition = json!({
            "AlgorithmSpecification": {
                "TrainingImage": "123456789012.dkr.ecr.us-east-1.amazonaws.com/trainer:1",
                "TrainingInputMode": "File",
            },
            "RoleArn": ROLE_ARN,
            "InputDataConfig": [{
                "ChannelName": "train",
                "DataSource": {
                    "S3DataSource": { "S3DataType": "S3Prefix", "S3Uri": "s3://tuning/train/" },
                },
            }],
            "OutputDataConfig": { "S3OutputPath": "s3://tuning/output/" },
            "ResourceConfig": {
                "InstanceType": "ml.m5.large",
                "InstanceCount": 1,
                "VolumeSizeInGB": 10,
            },
            "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
        });
        for (member, value) in extra.as_object().into_iter().flatten() {
            definition[member] = value.clone();
        }
        emulator
            .ok(
                "CreateHyperParameterTuningJob",
                &json!({
                    "HyperParameterTuningJobName": name,
                    "HyperParameterTuningJobConfig": {
                        "Strategy": "Bayesian",
                        "HyperParameterTuningJobObjective": {
                            "Type": "Minimize",
                            "MetricName": "validation:rmse",
                        },
                        "ResourceLimits": {
                            "MaxNumberOfTrainingJobs": 1,
                            "MaxParallelTrainingJobs": 1,
                        },
                        // One range, so the job has a hyperparameter to search: a tuning
                        // job that searches over none is refused
                        // (`tests/all/tuning_job_hyperparameter_ranges_required`).
                        "ParameterRanges": {
                            "IntegerParameterRanges": [{
                                "Name": "max_depth",
                                "MinValue": "3",
                                "MaxValue": "10",
                            }],
                        },
                    },
                    "TrainingJobDefinition": definition,
                }),
            )
            .await;

        let described = emulator
            .ok(
                "DescribeHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": name }),
            )
            .await;
        let reported = described
            .get("TrainingJobDefinition")
            .unwrap_or_else(|| panic!("case {case:?}: expected a definition in {described}"));
        for switch in [
            "EnableNetworkIsolation",
            "EnableInterContainerTrafficEncryption",
            "EnableManagedSpotTraining",
        ] {
            let declared = definition.get(switch).and_then(Value::as_bool);
            assert_eq!(
                reported.get(switch).and_then(Value::as_bool),
                Some(declared.unwrap_or(false)),
                "case {case:?}: {switch} is reported as asked for, or as false, got {reported}"
            );
        }
        assert_eq!(
            reported
                .pointer("/StaticHyperParameters/_tuning_objective_metric")
                .and_then(Value::as_str),
            Some(objective_metric),
            "case {case:?}: the objective metric is handed to the container through the \
             static hyperparameters, got {reported}"
        );
        // The members the launched jobs' own configuration carries, each the same fact a
        // training job of this service reports for itself.
        assert_eq!(
            reported.pointer("/InputDataConfig/0/EnableFFM"),
            Some(&json!(false)),
            "case {case:?}: a channel reading in File mode reads no fast file, got {reported}"
        );
        for (member, expected) in [
            ("/OutputDataConfig/DisableModelUpload", false),
            ("/OutputDataConfig/RemoveJobNameFromS3OutputPath", false),
            ("/ResourceConfig/UseReservedCapacity", false),
        ] {
            assert_eq!(
                reported.pointer(member),
                Some(&json!(expected)),
                "case {case:?}: {member} is reported, got {reported}"
            );
        }
        let consumed = described
            .get("ConsumedResources")
            .unwrap_or_else(|| panic!("case {case:?}: expected ConsumedResources in {described}"));
        for member in ["RuntimeInSeconds", "BillableTimeInSeconds"] {
            assert!(
                consumed
                    .get(member)
                    .and_then(Value::as_i64)
                    .is_some_and(|seconds| seconds >= 0),
                "case {case:?}: {member} counts the job's own work, got {consumed}"
            );
        }
    }
}

/// Poll `DescribeTrainingJob` until the job the caller stopped reports `Stopped`, answering
/// that last read.
///
/// The wait is on the CONDITION rather than on a span: the loop looks again until the clock
/// has settled the stop, or until a deadline far longer than the span the state gives it.
pub(crate) async fn poll_until_stopped(emulator: &Emulator, region: &str, name: &str) -> Value {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) = emulator
            .call_in(region, "DescribeTrainingJob", &json!({ "TrainingJobName": name }))
            .await;
        assert_eq!(
            status, 200,
            "the read of {name} must answer 200, got {status} with {described}"
        );
        if str_field(&described, "TrainingJobStatus") == "Stopped" {
            return described;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the stopped job {name} must reach Stopped, last read {described}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}
