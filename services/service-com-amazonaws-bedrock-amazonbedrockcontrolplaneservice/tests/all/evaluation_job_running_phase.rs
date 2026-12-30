// SPDX-License-Identifier: CC0-1.0

//! The RUNNING PHASE of an evaluation job, walked end to end over the same
//! `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! THE RULE UNDER TEST: `CreateEvaluationJob` ACCEPTS a job rather than running it inside
//! the request — it is bound to `@http(code: 202)` and answers `jobArn` alone, and
//! `EvaluationJobStatus` carries the non-terminal `InProgress`, `Stopping` and `Deleting`
//! beside its terminal members
//! (`smithy_query(query="operation",operation="CreateEvaluationJob")`,
//! `smithy_query(query="shape",shape="EvaluationJobStatus")`). So an accepted job is
//! reported `InProgress` for the WHOLE span before its completion is due, and every
//! state-dependent decision of that phase is taken on that running job: "Stops an evaluation
//! job that is current being created or running"
//! (`smithy_query(query="operation",operation="StopEvaluationJob")`), so the FIRST stop of a
//! running job is accepted and walks it `Stopping` -> `Stopped`, and a second one is refused
//! 400 `ValidationException`; while "An evaluation job can only be deleted if it has
//! following status FAILED, COMPLETED, and STOPPED"
//! (`smithy_query(query="operation",operation="BatchDeleteEvaluationJob")`), so a batch
//! delete naming the job is refused with ONE request-level 400 `ValidationException` for as
//! long as it runs and accepts it once it is terminal.
//!
//! The suites beside this one assert those transitions one rule at a time —
//! `evaluation_jobs.rs` what a create mints and what a stop moves, `evaluation_job_completion.rs`
//! what the clock owes, `batch_delete_evaluation_jobs.rs` which statuses a deletion admits.
//! What is asserted HERE is the SEQUENCE a client walks across all four operations in one
//! run: a job that is never observable in its running phase passes each of those suites'
//! preconditions by itself and still leaves a client unable to poll, stop or be refused the
//! deletion of a job it has just submitted.
//!
//! Each rule is asserted over a TABLE whose rows differ along what the rule generalises
//! over: the evaluation configuration (automated and human), the inference configuration
//! (one model, two models, a precomputed inference source, a knowledge base), the region the
//! job lives in, the name lengths `EvaluationJobName` admits (`@length(1..63)`), and how much
//! of the run span had elapsed when the client acted. The spans are held as due INSTANTS on
//! the stored record, so the rows AGE that record (`crate::support::age_evaluation_job`)
//! instead of sleeping through a span, and a row ages a running job by at most half of the
//! span the clock owes it — leaving the rest of that span as slack — so what the calls after
//! the ageing observe never depends on how fast the host runs.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{
    age_evaluation_job as age, emulator, job_id_of, label, Emulator, Reply, ACCOUNT, REGION,
};

// ---------------------------------------------------------------------------------------
// Values the model admits, and the spans the handlers hold.
// ---------------------------------------------------------------------------------------

/// `EvaluationJobStatus` is `[InProgress, Completed, Failed, Stopping, Stopped, Deleting]`
/// (`smithy_query(query="shape",shape="EvaluationJobStatus")`).
const IN_PROGRESS: &str = "InProgress";
const COMPLETED: &str = "Completed";
const STOPPING: &str = "Stopping";
const STOPPED: &str = "Stopped";
const DELETING: &str = "Deleting";

/// The emulator's spans for running an evaluation and for winding one down, read off the
/// constants the handlers store rather than restated here.
const COMPLETE_AFTER: Duration = bedrock::state::EVALUATION_JOB_COMPLETE_AFTER;
const STOPPED_AFTER: Duration = bedrock::state::EVALUATION_JOB_STOPPED_AFTER;

/// How far past a due instant a record is aged, so a row that asserts what the clock owes
/// reads it strictly after the instant it was owed at.
const PAST_THE_DUE_INSTANT: Duration = Duration::from_millis(150);

/// A `RoleArn` the model admits (pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`) and
/// an `EvaluationOutputDataConfig$s3Uri` its own pattern admits.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/bedrock-evaluation";
const OUTPUT_URI: &str = "s3://evaluation-results/running-phase/";

/// `EvaluationBedrockModelIdentifier` values the model admits, each naming a model the
/// published catalogue offers, so the create resolves them.
const MODEL_IDS: &[&str] = &[
    "amazon.nova-lite-v1:0",
    "amazon.nova-pro-v1:0",
    "meta.llama3-8b-instruct-v1:0",
];

/// `EvaluationTaskType` is `[Summarization, Classification, QuestionAndAnswer, Generation,
/// Custom]` (`smithy_query(query="shape",shape="EvaluationTaskType")`).
const TASK_TYPES: &[&str] = &["Generation", "Classification", "QuestionAndAnswer"];

/// The refusal a batch whose jobs are not all deletable is answered with: ONE statement
/// about the whole REQUEST, in the fixed text Amazon Bedrock words this error class with —
/// no identifier, status or count of the request's own is interpolated into it.
const NOT_DELETABLE_MESSAGE: &str =
    "All provided evaluation jobs in the request are not supported by batch deletion. \
     Please re-submit with evaluation jobs that exists and under FAILED COMPLETED STOPPED \
     status.";

/// The refusal a stop of a job that is no longer running is worded with, built from the
/// identifier the REQUEST carried.
fn already_stopped_message(identifier: &str) -> String {
    format!("Evaluation job: {identifier} is already in a stopped state.")
}

// ---------------------------------------------------------------------------------------
// Request helpers.
// ---------------------------------------------------------------------------------------

/// One `EvaluationDatasetMetricConfig`: a task type, a prompt dataset and the metric names
/// (`smithy_query(query="shape",shape="EvaluationDatasetMetricConfig")`, all three
/// `@required`).
fn dataset_metric_config(task_type: &str, dataset: &str, metrics: &[&str]) -> Value {
    json!({
        "taskType": task_type,
        "dataset": { "name": dataset },
        "metricNames": metrics,
    })
}

/// An `automated` `EvaluationConfig` — the variant whose `EvaluationJobType` is `Automated`.
fn automated_config(task_type: &str, dataset: &str, metrics: &[&str]) -> Value {
    json!({
        "automated": {
            "datasetMetricConfigs": [dataset_metric_config(task_type, dataset, metrics)],
        },
    })
}

/// A `human` `EvaluationConfig` — the variant whose `EvaluationJobType` is `Human`.
fn human_config(task_type: &str, dataset: &str, metric: &str) -> Value {
    json!({
        "human": {
            "humanWorkflowConfig": {
                "flowDefinitionArn":
                    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:flow-definition/eval-review"),
                "instructions": "Rate each response.",
            },
            "customMetrics": [{ "name": metric, "ratingMethod": "ComparisonChoice" }],
            "datasetMetricConfigs": [dataset_metric_config(task_type, dataset, &[metric])],
        },
    })
}

/// One `EvaluationModelConfig` naming a Bedrock model. `inferenceParams` is sent explicitly
/// because the member is modelled `@default("{}")`
/// (`smithy_query(query="shape",shape="EvaluationBedrockModel")`).
fn bedrock_model(model_id: &str) -> Value {
    json!({
        "bedrockModel": {
            "modelIdentifier": model_id,
            "inferenceParams": "{\"temperature\":0.2}",
        },
    })
}

/// An `EvaluationInferenceConfig` naming `models`.
fn models_inference(models: Vec<Value>) -> Value {
    json!({ "models": models })
}

/// An `EvaluationInferenceConfig` naming a KNOWLEDGE BASE — the variant a knowledge-base (RAG)
/// evaluation job carries (`smithy_query(query="shape",shape="EvaluationInferenceConfig")`),
/// whose responses are generated by the knowledge base rather than by a model this service
/// invokes.
fn knowledge_base_inference(knowledge_base_id: &str, model_id: &str) -> Value {
    json!({
        "ragConfigs": [{
            "knowledgeBaseConfig": {
                "retrieveAndGenerateConfig": {
                    "type": "KNOWLEDGE_BASE",
                    "knowledgeBaseConfiguration": {
                        "knowledgeBaseId": knowledge_base_id,
                        "modelArn": model_id,
                    },
                },
            },
        }],
    })
}

/// A `CreateEvaluationJob` body carrying the four `@required` members.
fn create_body(job_name: &str, config: Value, inference: Value) -> Value {
    json!({
        "jobName": job_name,
        "roleArn": ROLE_ARN,
        "outputDataConfig": { "s3Uri": OUTPUT_URI },
        "evaluationConfig": config,
        "inferenceConfig": inference,
    })
}

async fn create_in_region(emu: &Emulator, region: &str, body: Value) -> Reply {
    emu.call_in_region(region, "POST", "/evaluation-jobs", Some(body))
        .await
}

async fn get_in_region(emu: &Emulator, region: &str, identifier: &str) -> Reply {
    emu.call_in_region(
        region,
        "GET",
        &format!("/evaluation-jobs/{}", label(identifier)),
        None,
    )
    .await
}

/// `StopEvaluationJob` is bound to `POST /evaluation-job/{jobIdentifier}/stop` and carries
/// no member beside that label, so the call sends no body.
async fn stop_in_region(emu: &Emulator, region: &str, identifier: &str) -> Reply {
    emu.call_in_region(
        region,
        "POST",
        &format!("/evaluation-job/{}/stop", label(identifier)),
        None,
    )
    .await
}

/// `BatchDeleteEvaluationJob` is bound to `POST /evaluation-jobs/batch-delete` and carries
/// its `jobIdentifiers` list in the body.
async fn batch_delete_in_region(emu: &Emulator, region: &str, identifiers: &[String]) -> Reply {
    emu.call_in_region(
        region,
        "POST",
        "/evaluation-jobs/batch-delete",
        Some(json!({ "jobIdentifiers": identifiers })),
    )
    .await
}

/// The `evaluationJobs` list of a reply, as `(jobIdentifier, jobStatus)` pairs.
fn accepted(reply: &Reply) -> Vec<(String, String)> {
    reply
        .get("evaluationJobs")
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|item| {
            (
                item.get("jobIdentifier")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                item.get("jobStatus")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// Whether a reply carries no `errors` entry: the member is absent or an empty list.
fn reports_no_errors(reply: &Reply) -> bool {
    let errors = reply.get("errors");
    errors.is_null() || errors.as_array().is_some_and(Vec::is_empty)
}

/// Whether `body` carries no members: `StopEvaluationJobResponse` is modelled with none
/// (`smithy_query(query="shape",shape="StopEvaluationJobResponse")`), so the answer is
/// either an empty document or an empty object.
fn carries_no_members(body: &Value) -> bool {
    body.is_null() || body.as_object().is_some_and(serde_json::Map::is_empty)
}

/// Create the job `body` describes in `region` and hand back the `jobArn` it minted, having
/// checked the create ACCEPTED the job rather than answering anything else.
async fn given_accepted_job(emu: &Emulator, case: &str, region: &str, body: Value) -> String {
    let created = create_in_region(emu, region, body).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateEvaluationJob is modelled @http(code: 202), got {} {:?}",
        created.status, created.body
    );
    let arn = created.text("jobArn");
    let prefix = format!("arn:aws:bedrock:{region}:{ACCOUNT}:evaluation-job/");
    assert!(
        arn.starts_with(&prefix),
        "case {case:?}: the minted jobArn is an EvaluationJobArn of the addressed region, \
         expected it to start with {prefix:?}, got {arn:?}"
    );
    let id = job_id_of(&arn);
    assert!(
        id.len() == 12 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
        "case {case:?}: EvaluationJobArn ends in an [a-z0-9]{{12}} id, got {id:?}"
    );
    arn
}

/// The rows both rules run over: a case name, the region the job lives in, its name, the
/// configuration pair the create carries, and how much of the run span has elapsed when the
/// client acts on the running job.
fn rows() -> Vec<(&'static str, &'static str, String, Value, Value, Duration)> {
    vec![
        (
            "automated over one model, acted on straight after the create",
            REGION,
            "running-automated".to_string(),
            automated_config(
                TASK_TYPES[0],
                "Builtin.RealToxicityPrompts",
                &["Builtin.Toxicity"],
            ),
            models_inference(vec![bedrock_model(MODEL_IDS[0])]),
            Duration::ZERO,
        ),
        (
            "human over two models, acted on a third of the way through the run",
            REGION,
            "running-human".to_string(),
            human_config(TASK_TYPES[1], "custom-prompts", "readability"),
            models_inference(vec![
                bedrock_model(MODEL_IDS[0]),
                bedrock_model(MODEL_IDS[2]),
            ]),
            COMPLETE_AFTER / 3,
        ),
        (
            "automated over a precomputed inference source, named at the minimum length, \
             acted on halfway through the run",
            REGION,
            "r".to_string(),
            automated_config(TASK_TYPES[2], "custom-prompts", &["Builtin.Accuracy"]),
            models_inference(vec![json!({
                "precomputedInferenceSource": {
                    "inferenceSourceIdentifier": "recorded-responses.v3",
                },
            })]),
            COMPLETE_AFTER / 2,
        ),
        (
            "a knowledge-base (RAG) evaluation, acted on a third of the way through the run",
            REGION,
            "running-knowledge-base".to_string(),
            automated_config(TASK_TYPES[0], "custom-prompts", &["Builtin.ContextRelevance"]),
            knowledge_base_inference("ABCDEFGHIJ", MODEL_IDS[0]),
            COMPLETE_AFTER / 3,
        ),
        (
            "a job of another region, named at the maximum length",
            "eu-central-1",
            format!("r{}", "z".repeat(62)),
            automated_config(
                TASK_TYPES[0],
                "Builtin.NaturalQuestions",
                &["Builtin.Robustness"],
            ),
            models_inference(vec![bedrock_model(MODEL_IDS[1])]),
            COMPLETE_AFTER / 3,
        ),
    ]
}

// ---------------------------------------------------------------------------------------
// 1. An accepted job runs, and the first stop of the running job is the one that is taken.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn an_accepted_evaluation_job_is_running_and_its_first_stop_is_accepted() {
    let emu = emulator();

    for (case, region, name, config, inference, elapsed) in rows() {
        let arn =
            given_accepted_job(&emu, case, region, create_body(&name, config, inference)).await;

        // The FIRST read after the create: the job the request accepted is running, not a
        // job whose run the create already ended.
        let running = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            running.status, 200,
            "case {case:?}: the accepted job must read back, got {} {:?}",
            running.status, running.body
        );
        assert_eq!(
            running.get("status"),
            json!(IN_PROGRESS),
            "case {case:?}: a freshly accepted job is {IN_PROGRESS}, got {:?}",
            running.body
        );

        // And it is still running once part of the span has elapsed: the running phase is a
        // SPAN, not the single instant of the create.
        age(&emu, &arn, elapsed);
        let still_running = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            still_running.get("status"),
            json!(IN_PROGRESS),
            "case {case:?}: the job is {IN_PROGRESS} until its completion is due, got {:?} \
             after {elapsed:?} of the run",
            still_running.get("status")
        );

        // "Stops an evaluation job that is current being created or running": the first stop
        // of a running job is the positive case, so it is accepted and answers the modelled
        // 200 with the body its output shape declares — no members at all.
        let stopped = stop_in_region(&emu, region, &arn).await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: a stop of a running job is accepted, and StopEvaluationJob is \
             bound to @http(code: 200), got {} {:?}",
            stopped.status, stopped.body
        );
        assert_eq!(
            stopped.error, None,
            "case {case:?}: a stop of a running job is not a failure, got {:?} {:?}",
            stopped.error, stopped.body
        );
        assert!(
            carries_no_members(&stopped.body),
            "case {case:?}: StopEvaluationJobResponse is modelled with no members, got {:?}",
            stopped.body
        );

        // The accepted stop winds the job down: the caller observes the transient status,
        // so this span is not zero either.
        let stopping = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            stopping.get("status"),
            json!(STOPPING),
            "case {case:?}: an accepted stop moves the running job to {STOPPING}, got {:?}",
            stopping.body
        );

        // Past the wind-down span AND past the completion the stop pre-empted: the job
        // settles in the status the STOP leads to and never reports the one a completed run
        // would have.
        age(&emu, &arn, STOPPED_AFTER + COMPLETE_AFTER + PAST_THE_DUE_INSTANT);
        let settled = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            settled.get("status"),
            json!(STOPPED),
            "case {case:?}: a stopped job settles {STOPPED} and never {COMPLETED}, got {:?}",
            settled.body
        );

        // Only now is a stop refused, and the refusal is worded with the identifier the
        // REQUEST carried.
        let refused = stop_in_region(&emu, region, &arn).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: ValidationException is modelled @httpError(400), got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {case:?}: a second stop has nothing left to stop, got {:?} {:?}",
            refused.error,
            refused.body
        );
        assert_eq!(
            refused.get("message"),
            json!(already_stopped_message(&arn)),
            "case {case:?}: the refusal names the job the stop addressed, got {:?}",
            refused.get("message")
        );

        // The refusal wrote nothing: the job is the one the accepted stop left, down to the
        // instant it was last changed at.
        let after = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            after.body, settled.body,
            "case {case:?}: a refused stop leaves the job exactly as it stood, got {:?} then \
             {:?}",
            settled.body, after.body
        );
    }
}

// ---------------------------------------------------------------------------------------
// 2. A running job is not deletable, and the same batch is accepted once it is terminal.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_running_evaluation_job_is_refused_a_deletion_until_it_is_terminal() {
    let emu = emulator();

    for (case, region, name, config, inference, elapsed) in rows() {
        let arn =
            given_accepted_job(&emu, case, region, create_body(&name, config, inference)).await;
        age(&emu, &arn, elapsed);

        let running = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            running.get("status"),
            json!(IN_PROGRESS),
            "case {case:?}: the job this row deletes must be running first, got {:?}",
            running.body
        );

        // "An evaluation job can only be deleted if it has following status FAILED,
        // COMPLETED, and STOPPED": while the job runs the batch is refused, at the top level
        // and with the fixed request-level sentence rather than a per-job `errors` entry.
        let refused = batch_delete_in_region(&emu, region, std::slice::from_ref(&arn)).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: ValidationException is modelled @httpError(400), got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {case:?}: a batch naming a running job is refused, got {:?} {:?}",
            refused.error,
            refused.body
        );
        assert_eq!(
            refused.get("message"),
            json!(NOT_DELETABLE_MESSAGE),
            "case {case:?}: the refusal is the fixed request-level sentence, got {:?}",
            refused.get("message")
        );
        assert!(
            accepted(&refused).is_empty() && reports_no_errors(&refused),
            "case {case:?}: a top-level refusal carries no per-job item at all, got {:?}",
            refused.body
        );

        // The refused batch deleted nothing and moved nothing: the job is still gettable, in
        // the status and with the instants it held before the call.
        let unchanged = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            unchanged.body, running.body,
            "case {case:?}: a refused batch delete leaves the running job exactly as it \
             stood, got {:?} then {:?}",
            running.body, unchanged.body
        );

        // Walked to a terminal status, the SAME batch is accepted — which is the leg a
        // client can only reach once the running phase has ended.
        let stopped = stop_in_region(&emu, region, &arn).await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: the stop that walks this row to a terminal status must be \
             accepted, got {} {:?}",
            stopped.status, stopped.body
        );
        age(&emu, &arn, STOPPED_AFTER + PAST_THE_DUE_INSTANT);
        let terminal = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            terminal.get("status"),
            json!(STOPPED),
            "case {case:?}: the job must be {STOPPED} before the batch is re-submitted, got \
             {:?}",
            terminal.body
        );

        let deleted = batch_delete_in_region(&emu, region, std::slice::from_ref(&arn)).await;
        assert_eq!(
            deleted.status, 202,
            "case {case:?}: BatchDeleteEvaluationJob is modelled @http(code: 202), got {} {:?}",
            deleted.status, deleted.body
        );
        assert_eq!(
            accepted(&deleted),
            vec![(job_id_of(&arn), DELETING.to_string())],
            "case {case:?}: a terminal job is accepted and reported {DELETING} by its bare \
             job id, got {:?}",
            deleted.body
        );
        assert!(
            reports_no_errors(&deleted),
            "case {case:?}: an accepted batch reports no per-job error, got {:?}",
            deleted.body
        );
        let deleting = get_in_region(&emu, region, &arn).await;
        assert_eq!(
            deleting.get("status"),
            json!(DELETING),
            "case {case:?}: the accepted job is {DELETING} from that call onwards, got {:?}",
            deleting.body
        );
    }
}
