// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the documented cleanup of the trial component SageMaker
//! records for a JOB it runs: `Create<Kind>Job` -> `ListTrialComponents(SourceArn=…)` ->
//! `DeleteTrialComponent`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets. The harness and the tracked-job
//! bodies are the ones `inference_deployment_lifecycle` and `job_experiment_tracking`
//! declare, not second copies of them.
//!
//! RULE — `DeleteTrialComponent`'s only precondition is the one it documents: "A trial
//! component must be disassociated from all trials before the trial component can be
//! deleted" (smithy_query operation=DeleteTrialComponent). So a stored component NO trial
//! holds is released and answered with HTTP 200 and the ARN its record carries, whatever
//! else the component is — a component the service created for a job, with a source, a
//! status read off that job's run and the lineage edges the run auto-tracked, exactly like
//! one `CreateTrialComponent` made — and only a component some trial still holds is
//! refused. `ExperimentConfig` is what attaches a job's component to a trial, so a job
//! submitted without one has a component no trial holds and its delete is served.
//!
//! The rows differ along what the rule generalises over: the job KIND whose component is
//! being reclaimed (each create that records one), the Region the run signed for, and
//! whether an `ExperimentConfig` named a trial for the component.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::job_experiment_tracking::{
    listed, processing_body, seed_model, seed_trial, transform_body, EXPERIMENT, TRIAL,
};
use crate::training_job_admission::{image_specification, training_body};

/// The ARN resource kind `TrialComponentArn` is modelled with
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:experiment-trial-component/`,
/// smithy_query operation=DeleteTrialComponent), spelled out here so the suite pins the wire
/// form rather than echoing the constant under test.
const COMPONENT_KIND: &str = "experiment-trial-component";

/// The model every transform row names.
const MODEL: &str = "cleanup-model";

/// One row: a job kind that has a trial component of its own, and how the job is submitted.
struct Row {
    case: &'static str,
    region: &'static str,
    /// The create, and the member its answer carries the job's ARN in.
    target: &'static str,
    arn_member: &'static str,
    job_name: &'static str,
    /// The component's generated name, i.e. the job's name plus its kind's suffix.
    component: &'static str,
}

/// The rows: every create this service records a trial component for (smithy_query
/// shape=ExperimentConfig names the job kinds that carry one), each in its own Region.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a training run",
            region: "us-east-1",
            target: "CreateTrainingJob",
            arn_member: "TrainingJobArn",
            job_name: "cleanup-training-job",
            component: "cleanup-training-job-aws-training-job",
        },
        Row {
            case: "a processing run",
            region: "eu-west-1",
            target: "CreateProcessingJob",
            arn_member: "ProcessingJobArn",
            job_name: "cleanup-processing-job",
            component: "cleanup-processing-job-aws-processing-job",
        },
        Row {
            case: "a batch transform run",
            region: "ap-southeast-2",
            target: "CreateTransformJob",
            arn_member: "TransformJobArn",
            job_name: "cleanup-transform-job",
            component: "cleanup-transform-job-aws-transform-job",
        },
    ]
}

/// The body `row`'s create is submitted with, carrying `extra`'s members as well (an
/// `ExperimentConfig`, or nothing at all).
fn body_for(row: &Row, extra: &Value) -> Value {
    match row.target {
        "CreateTrainingJob" => {
            let mut body = training_body(row.job_name, image_specification(), "s3://demo/output/");
            for (member, value) in extra.as_object().expect("a JSON object of extra members") {
                body[member] = value.clone();
            }
            body
        }
        "CreateProcessingJob" => processing_body(row.job_name, extra),
        _ => transform_body(row.job_name, MODEL, extra),
    }
}

/// The ARN a component created in `region` under `name` carries.
fn component_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:{COMPONENT_KIND}/{name}")
}

/// Submit `row`'s job with `extra` and answer the job's ARN.
async fn run_job(emulator: &Emulator, row: &Row, extra: &Value) -> String {
    let (status, created) = emulator
        .call_in(row.region, row.target, &body_for(row, extra))
        .await;
    assert_eq!(
        status, 200,
        "case {}: {} expected HTTP 200, got {status} with {created}",
        row.case, row.target
    );
    str_field(&created, row.arn_member)
}

/// RULE: a job's component belongs to no trial unless an `ExperimentConfig` named one, so
/// the documented cleanup loop — list the components of a job, delete each one — is SERVED:
/// the delete answers HTTP 200 with the component's stored ARN, the component is gone from
/// every reader afterwards, and a repeated delete is the modelled `ResourceNotFound`.
#[tokio::test]
async fn an_unassociated_job_component_is_reclaimed_by_its_delete() {
    for row in &rows() {
        let emulator = Emulator::new();
        // A trial exists in this account, so the row shows that a component is refused for
        // being HELD by a trial, never for a trial merely existing.
        seed_trial(&emulator, row.region).await;
        seed_model(&emulator, row.region, MODEL).await;

        let job_arn = run_job(&emulator, row, &json!({})).await;
        assert_eq!(
            listed(&emulator, row.region, &json!({ "SourceArn": job_arn })).await,
            vec![row.component.to_string()],
            "case {}: the run's own component must be reported for its source ARN",
            row.case
        );

        let (status, deleted) = emulator
            .call_in(
                row.region,
                "DeleteTrialComponent",
                &json!({ "TrialComponentName": row.component }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {}: a component no trial holds must be deleted, got {status} with {deleted}",
            row.case
        );
        assert_eq!(
            str_field(&deleted, "TrialComponentArn"),
            component_arn(row.region, row.component),
            "case {}: TrialComponentArn must be the component's stored ARN, got {deleted}",
            row.case
        );

        // The release is total: no reader finds it and no source-keyed listing reports it.
        let (read_status, read) = emulator
            .call_in(
                row.region,
                "DescribeTrialComponent",
                &json!({ "TrialComponentName": row.component }),
            )
            .await;
        assert_eq!(
            read_status, 400,
            "case {}: the released component is described by nothing, got {read_status} with \
             {read}",
            row.case
        );
        assert_eq!(
            error_code(&read),
            "ResourceNotFound",
            "case {}: the reader's error code after the delete, got {read}",
            row.case
        );
        assert_eq!(
            listed(&emulator, row.region, &json!({ "SourceArn": job_arn })).await,
            Vec::<String>::new(),
            "case {}: the released component is reported by no source-keyed listing",
            row.case
        );

        // A second delete has nothing left to release: the one modelled error, naming the
        // component the request addressed.
        let (again_status, again) = emulator
            .call_in(
                row.region,
                "DeleteTrialComponent",
                &json!({ "TrialComponentName": row.component }),
            )
            .await;
        assert_eq!(
            again_status, 400,
            "case {}: a repeated delete, got {again_status} with {again}",
            row.case
        );
        assert_eq!(
            error_code(&again),
            "ResourceNotFound",
            "case {}: a repeated delete's error code, got {again}",
            row.case
        );
        let said = message(&again);
        let named = component_arn(row.region, row.component);
        assert!(
            said.contains(&named),
            "case {}: expected the refusal to name {named}, got {said:?}",
            row.case
        );
    }
}

/// RULE: the documented precondition is membership of a TRIAL, so the same job's component
/// IS refused while the trial an `ExperimentConfig` named still holds it — and the same
/// delete is served, with the component's ARN, once `DisassociateTrialComponent` has dropped
/// that membership.
#[tokio::test]
async fn a_job_component_a_trial_holds_is_refused_until_it_is_disassociated() {
    for row in &rows() {
        let emulator = Emulator::new();
        seed_trial(&emulator, row.region).await;
        seed_model(&emulator, row.region, MODEL).await;

        run_job(
            &emulator,
            row,
            &json!({
                "ExperimentConfig": { "ExperimentName": EXPERIMENT, "TrialName": TRIAL },
            }),
        )
        .await;
        assert_eq!(
            listed(&emulator, row.region, &json!({ "TrialName": TRIAL })).await,
            vec![row.component.to_string()],
            "case {}: the named trial must hold the job's component",
            row.case
        );

        let (status, refused) = emulator
            .call_in(
                row.region,
                "DeleteTrialComponent",
                &json!({ "TrialComponentName": row.component }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {}: a component a trial still holds must be refused, got {status} with \
             {refused}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {}: the refusal's error code, got {refused}",
            row.case
        );
        let said = message(&refused);
        assert!(
            said.contains("must be disassociated from all trials"),
            "case {}: expected the refusal to state the condition to clear, got {said:?}",
            row.case
        );
        // The refusal released nothing.
        let (read_status, read) = emulator
            .call_in(
                row.region,
                "DescribeTrialComponent",
                &json!({ "TrialComponentName": row.component }),
            )
            .await;
        assert_eq!(
            read_status, 200,
            "case {}: the component must survive the refused delete, got {read_status} with \
             {read}",
            row.case
        );

        // Once the membership is dropped the component is no longer held, so the SAME delete
        // is served and answers that component's ARN.
        let (dropped_status, dropped) = emulator
            .call_in(
                row.region,
                "DisassociateTrialComponent",
                &json!({ "TrialName": TRIAL, "TrialComponentName": row.component }),
            )
            .await;
        assert_eq!(
            dropped_status, 200,
            "case {}: DisassociateTrialComponent, got {dropped_status} with {dropped}",
            row.case
        );
        let (status, deleted) = emulator
            .call_in(
                row.region,
                "DeleteTrialComponent",
                &json!({ "TrialComponentName": row.component }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {}: the delete after the disassociate, got {status} with {deleted}",
            row.case
        );
        assert_eq!(
            str_field(&deleted, "TrialComponentArn"),
            component_arn(row.region, row.component),
            "case {}: TrialComponentArn, got {deleted}",
            row.case
        );
        // Only the component goes: the trial it was part of is still there.
        let (trial_status, trial) = emulator
            .call_in(row.region, "DescribeTrial", &json!({ "TrialName": TRIAL }))
            .await;
        assert_eq!(
            trial_status, 200,
            "case {}: the trial must survive the component's delete, got {trial_status} with \
             {trial}",
            row.case
        );
    }
}
