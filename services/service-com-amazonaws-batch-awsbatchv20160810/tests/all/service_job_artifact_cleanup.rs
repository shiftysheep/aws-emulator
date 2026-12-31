// SPDX-License-Identifier: CC0-1.0

//! What a client RECLAIMS once a `SAGEMAKER_TRAINING` service job's work is done: the trial
//! component the downstream service recorded for the training job the dispatch created.
//!
//! Driven against Batch, SageMaker AI and Amazon S3 on ONE shared engine — what `core/router`
//! assembles — so every call travels the real wire and what is asserted is what an SDK client
//! sees. The harness, the estate and the dispatch payload are the ones `service_job_dispatch`
//! declares, not second copies of them.
//!
//! RULE under test: the trial component SageMaker AI records for a job it runs exists because
//! the job does, and `ExperimentConfig` — "associates a SageMaker job as a trial component
//! with an experiment and trial" — is what decides which TRIAL holds it, so work submitted
//! with no such configuration leaves a component no trial holds. `DeleteTrialComponent`'s only
//! precondition is the one it documents, "A trial component must be disassociated from all
//! trials before the trial component can be deleted" (`smithy_query(query="operation",
//! operation="DeleteTrialComponent")` of that service), so such a component's delete is SERVED
//! — HTTP 200 carrying the component's own `TrialComponentArn` — and only a component some
//! trial still holds is refused, until the caller clears that condition itself with
//! `DisassociateTrialComponent`. A component the account no longer holds is the one error the
//! operation models, `ResourceNotFound` at HTTP 400.
//!
//! The rows differ along what the rule generalises over: whether an `ExperimentConfig` in the
//! `serviceRequestPayload` put the run's component in a trial (the documented precondition),
//! and who named the training job the component is sourced at — the payload itself, or the
//! service job whose name is then the only name there is.
//!
//! Nothing here sleeps for a transition outside a poll loop and nothing asserts on elapsed
//! wall clock: the one wait looks again for the CONDITION under the shared deadline.

use serde_json::{json, Value};

use crate::job_lifecycle::{error_code, error_message, REGION};
use crate::service_job_dispatch::{
    environment_and_queue, payload, polled_until_status, submit, Emulator, BUCKET,
};

/// The account the emulator mints its ARNs under.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The ARN resource kind a `TrialComponentArn` names a component by
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:experiment-trial-component/`,
/// `smithy_query(query="operation", operation="DeleteTrialComponent")`), spelled out here so
/// the suite pins the wire form rather than echoing what it reads back.
const COMPONENT_KIND: &str = "experiment-trial-component";

/// The experiment the trial below belongs to.
const EXPERIMENT: &str = "batch-cleanup-experiment";

/// The existing trial an `ExperimentConfig` names, i.e. the one that HOLDS the component of
/// the row that carries that configuration.
const TRIAL: &str = "batch-cleanup-trial";

/// The condition `DeleteTrialComponent` documents as its only precondition, as the refusal of
/// a component a trial still holds has to state it.
const MUST_BE_DISASSOCIATED: &str = "must be disassociated from all trials";

/// One row: how the service job's payload was submitted, and therefore whether a trial holds
/// the component the run is tracked as.
struct Row {
    case: &'static str,
    /// The suffix this row's job names are built from.
    suffix: &'static str,
    /// Whether the payload names the training job itself.
    names_the_training_job: bool,
    /// Whether the payload's `ExperimentConfig` names the existing trial.
    held_by_a_trial: bool,
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a payload with no ExperimentConfig, naming its own training job",
            suffix: "plain",
            names_the_training_job: true,
            held_by_a_trial: false,
        },
        Row {
            case: "a payload with no ExperimentConfig, leaving the service job to name the work",
            suffix: "unnamed",
            names_the_training_job: false,
            held_by_a_trial: false,
        },
        Row {
            case: "a payload whose ExperimentConfig names an existing trial",
            suffix: "intrial",
            names_the_training_job: true,
            held_by_a_trial: true,
        },
    ]
}

/// The `serviceRequestPayload` `row` is submitted with.
fn request_for(row: &Row) -> String {
    let named = row
        .names_the_training_job
        .then(|| format!("t-{}", row.suffix));
    let mut request: Value = serde_json::from_str(&payload(named.as_deref(), BUCKET, true))
        .expect("the dispatch payload is a JSON document");
    if row.held_by_a_trial {
        request["ExperimentConfig"] = json!({
            "ExperimentName": EXPERIMENT,
            "TrialName": TRIAL,
        });
    }
    request.to_string()
}

/// One SageMaker AI call that must be served; answers its body.
async fn sagemaker_ok(emulator: &Emulator, case: &str, operation: &str, body: Value) -> Value {
    let (status, answered) = emulator.sagemaker(operation, body).await;
    assert_eq!(
        status, 200,
        "case {case}: expected HTTP 200 from {operation}, got {status} with {answered}"
    );
    answered
}

/// An experiment and a trial of it, so the row whose payload names that trial has one to be
/// held by.
async fn given_trial(emulator: &Emulator) {
    sagemaker_ok(
        emulator,
        "the estate",
        "CreateExperiment",
        json!({ "ExperimentName": EXPERIMENT }),
    )
    .await;
    sagemaker_ok(
        emulator,
        "the estate",
        "CreateTrial",
        json!({ "TrialName": TRIAL, "ExperimentName": EXPERIMENT }),
    )
    .await;
}

/// The `TrialComponentSummary` list `ListTrialComponents` answers for `filter`.
async fn components_for(emulator: &Emulator, case: &str, filter: Value) -> Vec<Value> {
    let listed = sagemaker_ok(emulator, case, "ListTrialComponents", filter).await;
    listed["TrialComponentSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `TrialComponentName`s of a summary list.
fn names_of(summaries: &[Value]) -> Vec<String> {
    summaries
        .iter()
        .map(|summary| {
            summary["TrialComponentName"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// RULE: the documented cleanup loop for a dispatched run — list the components of the
/// training job the service job reports, then delete each one — is SERVED for a component no
/// trial holds, and only a component a trial still holds is refused, until the caller
/// disassociates it.
#[tokio::test]
async fn a_dispatched_runs_component_is_reclaimed_unless_a_trial_holds_it() {
    let emulator = Emulator::new();
    emulator.given_bucket(BUCKET).await;
    given_trial(&emulator).await;
    let queue = environment_and_queue(&emulator, "cleanup").await;

    // Every row is submitted first, so their work is done side by side rather than one row
    // after another.
    let rows = rows();
    let mut submitted: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let job_id = submit(
            &emulator,
            &queue,
            &format!("sj-{}", row.suffix),
            &request_for(row),
        )
        .await;
        submitted.push((row, job_id));
    }

    for (row, job_id) in &submitted {
        let case = row.case;
        let done = polled_until_status(&emulator, case, job_id, "SUCCEEDED").await;
        assert_eq!(
            done.pointer("/latestAttempt/serviceResourceId/name")
                .and_then(Value::as_str),
            Some("TrainingJobArn"),
            "case {case}: the attempt names the training job the dispatch created, got {done}"
        );
        let training_job_arn = done
            .pointer("/latestAttempt/serviceResourceId/value")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case}: expected the attempt to name the work, got {done}")
            })
            .to_string();

        // The cleanup loop's first step: the components of the job that ran.
        let summaries = components_for(
            &emulator,
            case,
            json!({ "SourceArn": training_job_arn.clone() }),
        )
        .await;
        assert_eq!(
            summaries.len(),
            1,
            "case {case}: expected the one component the run is tracked as, got {summaries:?}"
        );
        let component = names_of(&summaries)
            .pop()
            .unwrap_or_else(|| panic!("case {case}: expected a named component"));
        let component_arn = summaries[0]["TrialComponentArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            component_arn,
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:{COMPONENT_KIND}/{component}"),
            "case {case}: the component's ARN is the modelled form for its name, got \
             {summaries:?}"
        );
        assert_eq!(
            summaries[0]
                .pointer("/TrialComponentSource/SourceArn")
                .and_then(Value::as_str),
            Some(training_job_arn.as_str()),
            "case {case}: the component is sourced at the work it tracks, got {summaries:?}"
        );

        if row.held_by_a_trial {
            // The configuration put the component in that trial, which is the condition the
            // delete is refused for and the caller clears.
            let in_trial = components_for(&emulator, case, json!({ "TrialName": TRIAL })).await;
            let held = names_of(&in_trial);
            assert!(
                held.contains(&component),
                "case {case}: the named trial must hold the run's component, got {held:?}"
            );
            let (refused_status, refused) = emulator
                .sagemaker(
                    "DeleteTrialComponent",
                    json!({ "TrialComponentName": component.clone() }),
                )
                .await;
            assert_eq!(
                refused_status, 400,
                "case {case}: a component a trial still holds must be refused, got \
                 {refused_status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case}: the refusal's error code, got {refused}"
            );
            let said = error_message(&refused);
            assert!(
                said.contains(MUST_BE_DISASSOCIATED),
                "case {case}: expected the refusal to state the condition to clear, got {said:?}"
            );
            // The refusal released nothing.
            let (read_status, read) = emulator
                .sagemaker(
                    "DescribeTrialComponent",
                    json!({ "TrialComponentName": component.clone() }),
                )
                .await;
            assert_eq!(
                read_status, 200,
                "case {case}: the component must survive the refused delete, got {read_status} \
                 with {read}"
            );
            sagemaker_ok(
                &emulator,
                case,
                "DisassociateTrialComponent",
                json!({ "TrialName": TRIAL, "TrialComponentName": component.clone() }),
            )
            .await;
        }

        // No trial holds it now, so the delete is served and answers the component's own ARN.
        let (status, deleted) = emulator
            .sagemaker(
                "DeleteTrialComponent",
                json!({ "TrialComponentName": component.clone() }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: a component no trial holds must be deleted, got {status} with \
             {deleted}"
        );
        assert_eq!(
            deleted["TrialComponentArn"].as_str(),
            Some(component_arn.as_str()),
            "case {case}: TrialComponentArn must be the component's stored ARN, got {deleted}"
        );

        // The release is total: no reader finds it and the job's listing reports it no more.
        let (read_status, read) = emulator
            .sagemaker(
                "DescribeTrialComponent",
                json!({ "TrialComponentName": component.clone() }),
            )
            .await;
        assert_eq!(
            read_status, 400,
            "case {case}: the released component is described by nothing, got {read_status} \
             with {read}"
        );
        assert_eq!(
            error_code(&read),
            "ResourceNotFound",
            "case {case}: the reader's error code after the delete, got {read}"
        );
        assert!(
            components_for(
                &emulator,
                case,
                json!({ "SourceArn": training_job_arn.clone() })
            )
            .await
            .is_empty(),
            "case {case}: the released component is reported by no source-keyed listing"
        );

        // A repeated delete has nothing left to release: the one modelled error, naming the
        // component the request addressed.
        let (again_status, again) = emulator
            .sagemaker(
                "DeleteTrialComponent",
                json!({ "TrialComponentName": component.clone() }),
            )
            .await;
        assert_eq!(
            again_status, 400,
            "case {case}: a repeated delete, got {again_status} with {again}"
        );
        assert_eq!(
            error_code(&again),
            "ResourceNotFound",
            "case {case}: a repeated delete's error code, got {again}"
        );
        let said = error_message(&again);
        assert!(
            said.contains(&component_arn),
            "case {case}: expected the refusal to name {component_arn}, got {said:?}"
        );

        // Only the component goes: the training job it tracked, and any trial it was part of,
        // are still there.
        sagemaker_ok(
            &emulator,
            case,
            "DescribeTrainingJob",
            json!({ "TrainingJobName": training_job_name(&training_job_arn) }),
        )
        .await;
        if row.held_by_a_trial {
            sagemaker_ok(&emulator, case, "DescribeTrial", json!({ "TrialName": TRIAL })).await;
        }
    }
}

/// The training job's own name, i.e. the resource segment of the ARN the attempt reported.
fn training_job_name(training_job_arn: &str) -> String {
    training_job_arn
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string()
}
