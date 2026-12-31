// SPDX-License-Identifier: CC0-1.0

//! How many training jobs a hyperparameter tuning job LAUNCHES when its configuration declares
//! completion criteria.
//!
//! The RULE under test, over a TABLE of configurations rather than one recorded call:
//!
//! > "The job completion criteria" (`HyperParameterTuningJobConfig$TuningJobCompletionCriteria`)
//! > end the search before the budget `ResourceLimits$MaxNumberOfTrainingJobs` allows has been
//! > spent: after each wave of `MaxParallelTrainingJobs` trials is scored, a tuning job whose
//! > criteria the trials that have reported satisfy — a `TargetObjectiveMetricValue` reached in
//! > the direction `HyperParameterTuningJobObjective$Type` asks for, or as many trials failing to
//! > improve model performance as `MaxNumberOfTrainingJobsNotImproving` allows — launches no
//! > further training job, and settles `Completed` over the trials it has, with the best of them
//! > as `BestTrainingJob`.
//!
//! ```text
//! smithy_query(query="shape",shape="TuningJobCompletionCriteria,ResourceLimits",model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")
//! ```
//!
//! The rows span what the rule generalises over: whether criteria are declared at all, the
//! objective's direction, whether the target is one the trials reach or one they cannot, how many
//! trials the budget allows, and how many of them one wave holds — a target met inside a wave
//! stops the NEXT wave, not the trials launched beside it. They are split over two suites, by
//! whether the trials satisfy the criteria, so neither suite runs long enough for the host's
//! speed to decide what it sees.
//!
//! Driven end to end with the emulator's own Amazon S3 and IAM mounted beside SageMaker on ONE
//! shared engine (the harness of `crate::training_job_execution`), so each trial's run really
//! reads the channel objects the suite staged and is scored on what it measured.

use std::time::Duration;

use serde_json::{json, Value};

use crate::training_job_execution::{csv_records, read_and_write, str_field, Emulator, BUCKET};

/// The image every definition below trains with: the repository AWS publishes its built-in
/// gradient-boosted tree algorithm under, so each trial's run emits that algorithm's own
/// per-channel metric for the objective to read.
const TRAINING_IMAGE: &str = "246618743249.dkr.ecr.us-east-1.amazonaws.com/sagemaker-xgboost:1.7-1";

/// The objective metric every configuration below is tuned on.
const OBJECTIVE_METRIC: &str = "validation:rmse";

/// The channels every definition declares, and the records each is staged with.
const CHANNELS: [(&str, usize); 2] = [("train", 8), ("validation", 4)];

/// A target no trial can reach under `Minimize`: the metric is an error measured over a channel,
/// so it is never below zero.
const UNREACHABLE_TARGET: f64 = -1.0;

/// A target the FIRST trial reaches under `Minimize`: any error a run measures is under it.
const REACHABLE_TARGET: f64 = 1.0e9;

/// How long a poll for the tuning job's own terminal status keeps looking, and how often.
///
/// Far longer than the span this state lays a tuning job's work out over, so the deadline bounds
/// a job that never settles rather than the condition the case waits for.
const SETTLE_DEADLINE: Duration = Duration::from_secs(180);
/// See [`SETTLE_DEADLINE`].
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// One row of the table: a configuration and how many trials it must launch.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// `TuningJobCompletionCriteria`, where the row declares any.
    criteria: Option<Value>,
    /// `HyperParameterTuningJobObjective$Type`.
    direction: &'static str,
    /// `ResourceLimits$MaxNumberOfTrainingJobs`, the budget the search may spend.
    budget: i64,
    /// `ResourceLimits$MaxParallelTrainingJobs`, how many trials one wave holds.
    parallel: i64,
    /// How many trials the job must have launched once it is over.
    launched: usize,
    /// Whether the trials it launched had to satisfy the criteria it declared.
    criteria_met: bool,
}

/// The rows the rule is asserted over (the module docs state what they span).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a target the first trial reaches, one trial per wave",
            criteria: Some(json!({ "TargetObjectiveMetricValue": REACHABLE_TARGET })),
            direction: "Minimize",
            budget: 3,
            parallel: 1,
            launched: 1,
            criteria_met: true,
        },
        Row {
            case: "a target no trial can reach",
            criteria: Some(json!({ "TargetObjectiveMetricValue": UNREACHABLE_TARGET })),
            direction: "Minimize",
            budget: 3,
            parallel: 1,
            launched: 3,
            criteria_met: false,
        },
        Row {
            case: "no completion criteria at all",
            criteria: None,
            direction: "Minimize",
            budget: 2,
            parallel: 1,
            launched: 2,
            criteria_met: false,
        },
        Row {
            case: "a maximized objective reaches a target under every measurement",
            criteria: Some(json!({ "TargetObjectiveMetricValue": UNREACHABLE_TARGET })),
            direction: "Maximize",
            budget: 3,
            parallel: 1,
            launched: 1,
            criteria_met: true,
        },
        Row {
            case: "a target met inside a wave stops the next wave, not that wave",
            criteria: Some(json!({ "TargetObjectiveMetricValue": REACHABLE_TARGET })),
            direction: "Minimize",
            budget: 4,
            parallel: 2,
            launched: 2,
            criteria_met: true,
        },
    ]
}

/// The `CreateHyperParameterTuningJob` body a row sends under `name`.
fn tuning_body(name: &str, role: &str, row: &Row) -> Value {
    let channels: Vec<Value> = CHANNELS
        .iter()
        .map(|(channel, _)| {
            json!({
                "ChannelName": channel,
                "DataSource": {
                    "S3DataSource": {
                        "S3DataType": "S3Prefix",
                        "S3Uri": format!("s3://{BUCKET}/{name}/{channel}.csv"),
                    },
                },
                "ContentType": "text/csv",
            })
        })
        .collect();
    let mut config = json!({
        "Strategy": "Random",
        "HyperParameterTuningJobObjective": {
            "Type": row.direction,
            "MetricName": OBJECTIVE_METRIC,
        },
        "ResourceLimits": {
            "MaxNumberOfTrainingJobs": row.budget,
            "MaxParallelTrainingJobs": row.parallel,
        },
        "ParameterRanges": {
            "ContinuousParameterRanges": [{
                "Name": "eta",
                "MinValue": "0.2",
                "MaxValue": "0.6",
                "ScalingType": "Linear",
            }],
        },
        "TrainingJobEarlyStoppingType": "Off",
    });
    if let Some(criteria) = row.criteria.as_ref() {
        config["TuningJobCompletionCriteria"] = criteria.clone();
    }
    json!({
        "HyperParameterTuningJobName": name,
        "HyperParameterTuningJobConfig": config,
        "TrainingJobDefinition": {
            "AlgorithmSpecification": {
                "TrainingImage": TRAINING_IMAGE,
                "TrainingInputMode": "File",
            },
            "RoleArn": role,
            "InputDataConfig": channels,
            "OutputDataConfig": { "S3OutputPath": format!("s3://{BUCKET}/{name}/output/") },
            "ResourceConfig": {
                "InstanceType": "ml.m5.large",
                "InstanceCount": 1,
                "VolumeSizeInGB": 10,
            },
            "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
            "StaticHyperParameters": { "objective": "reg:squarederror" },
        },
    })
}

/// Describe the tuning job until it has left `InProgress`, and answer that read.
///
/// Waits for the CONDITION — the status the clock owes the job once its trials are over —
/// rather than for a fixed time, so a loaded host does not decide what the test sees.
async fn poll_until_terminal(emulator: &Emulator, name: &str, case: &str) -> Value {
    let describe = json!({ "HyperParameterTuningJobName": name });
    let deadline = ::std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .sagemaker_ok("DescribeHyperParameterTuningJob", &describe)
            .await;
        if str_field(&described, "HyperParameterTuningJobStatus") != "InProgress" {
            return described;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the tuning job never settled, last read {described}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// The names of the training jobs the tuning job `name` launched, as a client lists them.
async fn launched_trials(emulator: &Emulator, name: &str, case: &str) -> Vec<String> {
    let listed = emulator
        .sagemaker_ok(
            "ListTrainingJobsForHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": name }),
        )
        .await;
    listed
        .get("TrainingJobSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected TrainingJobSummaries, got {listed}"))
        .iter()
        .map(|summary| str_field(summary, "TrainingJobName"))
        .collect()
}

/// Drive one row end to end and assert the rule over it: the job launches exactly the trials
/// the row expects, settles over those and over none it never launched, and names the best of
/// them.
///
/// Shared by the two suites below, which split the rows so neither spends long enough to
/// depend on how fast the host runs.
async fn assert_row(emulator: &Emulator, role: &str, index: usize, row: &Row) {
    {
        let case = row.case;
        let name = format!("completion-criteria-{index}");
        for (channel, records) in CHANNELS {
            emulator
                .given_object(
                    BUCKET,
                    &format!("{name}/{channel}.csv"),
                    &csv_records(records, 2),
                )
                .await;
        }
        emulator
            .sagemaker_ok(
                "CreateHyperParameterTuningJob",
                &tuning_body(&name, role, row),
            )
            .await;

        let trials = launched_trials(emulator, &name, case).await;
        assert_eq!(
            trials.len(),
            row.launched,
            "case {case:?}: expected {} launched trials of a budget of {}, got {trials:?}",
            row.launched,
            row.budget
        );

        let settled = poll_until_terminal(emulator, &name, case).await;
        assert_eq!(
            str_field(&settled, "HyperParameterTuningJobStatus"),
            "Completed",
            "case {case:?}: the trials it launched completed, so the job completes, got {settled}"
        );
        // The trials it launched are the ones it is settled over: every counter counts those,
        // and none of the trials the budget allowed but the criteria cut short.
        assert_eq!(
            settled
                .pointer("/TrainingJobStatusCounters/Completed")
                .and_then(Value::as_i64),
            i64::try_from(row.launched).ok(),
            "case {case:?}: expected {} completed trials counted, got {settled}",
            row.launched
        );
        let best = settled
            .get("BestTrainingJob")
            .unwrap_or_else(|| panic!("case {case:?}: expected a BestTrainingJob, got {settled}"));
        let best_name = str_field(best, "TrainingJobName");
        assert!(
            trials.contains(&best_name),
            "case {case:?}: the best trial is one the job launched, got {best_name:?} of \
             {trials:?}"
        );
        let best_value = best
            .pointer("/FinalHyperParameterTuningJobObjectiveMetric/Value")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the best trial's objective value, got {best}")
            });
        if row.criteria_met {
            // The criteria were met by a trial the job launched, so the best of them is at
            // least as good as the target in the direction the objective asks for.
            let target = row.criteria.as_ref().and_then(|criteria| {
                criteria.get("TargetObjectiveMetricValue").and_then(Value::as_f64)
            });
            let target = target
                .unwrap_or_else(|| panic!("case {case:?}: the row declares a target objective"));
            let reached = if row.direction == "Maximize" {
                best_value >= target
            } else {
                best_value <= target
            };
            assert!(
                reached,
                "case {case:?}: expected the best trial's {best_value} to reach the \
                 {} target {target}, got {best}",
                row.direction
            );
        }

        // Every trial the job launched is a training job this account holds; a trial it never
        // launched is held by nothing, which is what the listing above already shows.
        for trial in &trials {
            let described = emulator
                .sagemaker_ok("DescribeTrainingJob", &json!({ "TrainingJobName": trial }))
                .await;
            assert_eq!(
                str_field(&described, "TuningJobArn"),
                str_field(&settled, "HyperParameterTuningJobArn"),
                "case {case:?}: trial {trial:?} is carried by the tuning job that launched it, \
                 got {described}"
            );
        }
    }
}

/// SageMaker with the Amazon S3 bucket and the execution role every row's trials need.
async fn given_emulator(role_name: &str) -> (Emulator, String) {
    let emulator = Emulator::new();
    emulator.given_bucket(BUCKET).await;
    let role = emulator
        .given_role(role_name, Some(&read_and_write()))
        .await;
    (emulator, role)
}

/// RULE: a tuning job whose completion criteria the trials it has already scored satisfy
/// launches no further training job, whatever budget `MaxNumberOfTrainingJobs` left — and a
/// trial it never launched is a training job of nobody's account.
#[tokio::test]
async fn met_completion_criteria_stop_a_tuning_job_launching_further_trials() {
    let (emulator, role) = given_emulator("sagemaker-criteria-met").await;
    for (index, row) in rows().iter().enumerate().filter(|(_, row)| row.criteria_met) {
        assert_row(&emulator, &role, index, row).await;
    }
}

/// RULE: a tuning job whose criteria no trial satisfies — and one that declares none at all —
/// spends the whole budget `MaxNumberOfTrainingJobs` allows.
#[tokio::test]
async fn unmet_completion_criteria_leave_the_whole_budget_to_be_spent() {
    let (emulator, role) = given_emulator("sagemaker-criteria-unmet").await;
    for (index, row) in rows().iter().enumerate().filter(|(_, row)| !row.criteria_met) {
        assert_row(&emulator, &role, index, row).await;
    }
}
