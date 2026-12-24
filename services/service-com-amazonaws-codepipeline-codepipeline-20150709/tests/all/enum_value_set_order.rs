// SPDX-License-Identifier: CC0-1.0

//! What CodePipeline states about a value outside an enumerated type, over the wire this
//! service actually speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rules these tables pin, each over a SET of inputs rather than over one operation:
//!
//! * a value outside an enumerated type is refused HTTP 400 `ValidationException` whose
//!   message states the member path and the whole value set, and the set is listed in the
//!   order this front door's own table of the values is walked — NOT in the order the model
//!   declares them (`crate::service::enum_value_sets` derives that order, and its unit tests
//!   pin it per type; the rows here are the operations a caller reaches it through);
//! * the failure types a job worker may report are the eleven the service admits
//!   (`ops::types::ADMITTED_FAILURE_TYPES`, declared from this crate's overlay model — see
//!   `smithy-model/LOCAL-ADDITIONS.md`), so a report carrying one of them passes validation
//!   and is answered on the JOB it names, and a report carrying one is recorded on the job
//!   it reports for.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codepipeline_codepipeline_20150709::ops::types::{
    ActionTypeId, ADMITTED_FAILURE_TYPES, FAILURE_TYPE_VALUES,
};
use service_com_amazonaws_codepipeline_codepipeline_20150709::state::{
    ComAmazonawsCodepipelineCodepipeline20150709State as CodePipelineState, ThirdPartyJobRecord,
    JOB_STATUS_FAILED, JOB_STATUS_IN_PROGRESS,
};

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The error code every operation of this service models for an input-constraint failure,
/// with `@httpError 400`.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The status that error carries.
const REFUSAL_STATUS: u16 = 400;

/// A `jobId` / `pipelineExecutionId` in the form both members model
/// (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`), varied by `seed` so
/// no two rows name the same resource.
fn uuid_like(seed: usize) -> String {
    format!("{:08x}-0000-4000-8000-{:012x}", seed, seed)
}

/// The order this front door lists `FailureType` in, written out as the independent
/// expectation rather than read from the crate.
const STATED_FAILURE_TYPES: &str = "SystemUnavailable, RevisionOutOfSync, ReplicationFailed, \
                                    InternalError, CancelInternalError, ConfigurationError, \
                                    RevisionUnavailable, CancelFailed, CancelIgnored, \
                                    PermissionError, JobFailed";

/// One emulator: the shared engine, the service mounted on it, and the router that
/// dispatches to it — exactly how `core/router` assembles the production emulator.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { engine, router }
    }

    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header("host", "codepipeline.us-east-1.amazonaws.com")
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body)
                .unwrap_or_else(|e| panic!("{operation}: response body is not JSON ({e})"))
        };
        (status, parsed)
    }

    /// The `(status, code, message)` of a refusal.
    async fn refusal(&self, operation: &str, body: &Value) -> (u16, String, String) {
        let (status, response) = self.call(operation, body).await;
        let code = response
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("{operation}: expected an error body, got {response}"))
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        let message = response
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        (status, code, message)
    }

    async fn ok(&self, operation: &str, body: &Value) {
        let (status, response) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
    }

    /// Queue a partner job a worker holds, as the action-execution plane does when an
    /// execution reaches a partner action: the store's one authoring seam, which is the
    /// SAME store the handler reads and writes.
    fn seed_third_party_job(&self, job_id: &str, client_token: &str) {
        let mut job = ThirdPartyJobRecord::new(job_id, uuid_like(999));
        job.client_token = client_token.to_string();
        job.status = JOB_STATUS_IN_PROGRESS.to_string();
        job.last_status_change = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        let action_type = ActionTypeId {
            category: "Build".to_string(),
            owner: "ThirdParty".to_string(),
            provider: "PartnerBuild".to_string(),
            version: "1".to_string(),
        };
        let queued = self
            .engine
            .state::<CodePipelineState>()
            .lock()
            .enqueue_third_party_job(&action_type, job);
        assert!(queued, "seeding job {job_id}: the store must queue it");
    }

    /// The stored partner job, as the next caller would read it.
    fn third_party_job(&self, job_id: &str) -> ThirdPartyJobRecord {
        self.engine
            .state::<CodePipelineState>()
            .lock()
            .third_party_jobs
            .values()
            .flatten()
            .find(|job| job.job_id == job_id)
            .cloned()
            .unwrap_or_else(|| panic!("job {job_id} must still be in the store"))
    }
}

/// The whole message a one-member constraint failure carries.
fn one_violation(path: &str, requirement: &str) -> String {
    format!("1 validation error detected: Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// RULE: a value outside an enumerated type is refused `ValidationException` (HTTP 400)
/// stating the member path and the type's whole value set, listed in the order this front
/// door lists one.
///
/// The rows differ along what the rule generalises over: the operation, the depth the
/// member sits at (top level, and nested two structures deep inside a filter), the width of
/// the set (two values and eleven) and the type itself — including one type no recorded
/// refusal of this service cites, because the order belongs to the TYPE and not to an
/// operation.
#[tokio::test]
async fn a_value_outside_an_enum_is_refused_stating_the_whole_set_in_this_front_doors_order() {
    // (case, operation, request, the member path, the set as this front door lists it)
    let rows: &[(&str, &str, Value, &str, &str)] = &[
        (
            "the failure type a job worker reports",
            "PutJobFailureResult",
            json!({
                "jobId": uuid_like(1),
                "failureDetails": {"type": "NotAFailureType", "message": "the work failed"},
            }),
            "failureDetails.type",
            STATED_FAILURE_TYPES,
        ),
        (
            "the failure type a PARTNER's job worker reports",
            "PutThirdPartyJobFailureResult",
            json!({
                "jobId": uuid_like(2),
                "clientToken": "worker-token",
                "failureDetails": {"type": "Cancelled", "message": "the work failed"},
            }),
            "failureDetails.type",
            STATED_FAILURE_TYPES,
        ),
        (
            "a rule-execution filter's start time range, nested two structures deep",
            "ListRuleExecutions",
            json!({
                "pipelineName": "Pipe",
                "filter": {
                    "latestInPipelineExecution": {
                        "pipelineExecutionId": uuid_like(3),
                        "startTimeRange": "Earliest",
                    },
                },
            }),
            "filter.latestInPipelineExecution.startTimeRange",
            "All, Latest",
        ),
        (
            "the condition type a stage override names",
            "OverrideStageCondition",
            json!({
                "pipelineName": "Pipe",
                "stageName": "Build",
                "pipelineExecutionId": uuid_like(4),
                "conditionType": "AFTER_ENTRY",
            }),
            "conditionType",
            "ON_SUCCESS, BEFORE_ENTRY",
        ),
        (
            "the transition type a disable names",
            "DisableStageTransition",
            json!({
                "pipelineName": "Pipe",
                "stageName": "Build",
                "transitionType": "Sideways",
                "reason": "maintenance",
            }),
            "transitionType",
            "Outbound, Inbound",
        ),
        (
            "the transition type an enable names",
            "EnableStageTransition",
            json!({
                "pipelineName": "Pipe",
                "stageName": "Build",
                "transitionType": "inbound",
            }),
            "transitionType",
            "Outbound, Inbound",
        ),
        (
            "the retry mode a stage retry names - a type no recorded refusal cites",
            "RetryStageExecution",
            json!({
                "pipelineName": "Pipe",
                "stageName": "Build",
                "pipelineExecutionId": uuid_like(5),
                "retryMode": "EVERY_ACTION",
            }),
            "retryMode",
            "FAILED_ACTIONS, ALL_ACTIONS",
        ),
    ];

    let emulator = Emulator::new();
    for (case, operation, body, path, value_set) in rows {
        let (status, code, message) = emulator.refusal(operation, body).await;
        assert_eq!(
            (status, code.as_str()),
            (REFUSAL_STATUS, VALIDATION_EXCEPTION),
            "case {case:?}: expected {REFUSAL_STATUS} {VALIDATION_EXCEPTION}, got {status} \
             {code:?} ({message})"
        );
        let expected = one_violation(
            path,
            &format!("Member must satisfy enum value set: [{value_set}]"),
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE: the failure types a worker may report are the eleven the service admits, so a
/// report carrying one of them passes validation and is answered on the JOB it names —
/// `JobNotFoundException` for an id no job is filed under — rather than as a malformed
/// request.
///
/// One row per admitted value, so the five the published snapshot does not declare are
/// covered beside the six it does; each row names its own job id, so no row can pass off
/// another's answer as its own.
#[tokio::test]
async fn every_admitted_failure_type_passes_validation_and_is_answered_on_the_job() {
    let emulator = Emulator::new();
    assert_eq!(
        ADMITTED_FAILURE_TYPES.len(),
        11,
        "case \"the admitted FailureType catalogue\": expected eleven values, got \
         {ADMITTED_FAILURE_TYPES:?}"
    );
    for (index, failure_type) in ADMITTED_FAILURE_TYPES.iter().enumerate() {
        let job_id = uuid_like(100 + index);
        let (status, code, message) = emulator
            .refusal(
                "PutJobFailureResult",
                &json!({
                    "jobId": job_id,
                    "failureDetails": {
                        "type": failure_type,
                        "message": format!("reported as {failure_type}"),
                    },
                }),
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (REFUSAL_STATUS, "JobNotFoundException"),
            "case {failure_type:?}: expected the call to reach the job lookup, got {status} \
             {code:?} ({message})"
        );
        assert_eq!(
            message,
            format!("Job with id '{job_id}' does not exist"),
            "case {failure_type:?}: unexpected wording for a job no store holds"
        );
    }
}

/// RULE: a report carrying an admitted failure type is RECORDED on the job it reports for —
/// the type the worker chose reaches the store, whether or not the published snapshot
/// declares it.
///
/// The rows differ along which half of the admitted set the value comes from: the modelled
/// ones and each of the five the overlay adds.
#[tokio::test]
async fn an_admitted_failure_type_is_recorded_on_the_job_it_reports_for() {
    let modelled: Vec<&str> = FAILURE_TYPE_VALUES.to_vec();
    let locally_admitted: Vec<&str> = ADMITTED_FAILURE_TYPES
        .iter()
        .copied()
        .filter(|value| !modelled.contains(value))
        .collect();
    assert_eq!(
        locally_admitted.len(),
        5,
        "case \"the types the snapshot does not declare\": expected five, got \
         {locally_admitted:?}"
    );

    for (index, failure_type) in modelled.iter().chain(locally_admitted.iter()).enumerate() {
        let emulator = Emulator::new();
        let job_id = uuid_like(200 + index);
        let client_token = format!("worker-token-{index}");
        emulator.seed_third_party_job(&job_id, &client_token);

        emulator
            .ok(
                "PutThirdPartyJobFailureResult",
                &json!({
                    "jobId": job_id,
                    "clientToken": client_token,
                    "failureDetails": {
                        "type": failure_type,
                        "message": format!("reported as {failure_type}"),
                        "externalExecutionId": format!("partner-run-{index}"),
                    },
                }),
            )
            .await;

        let job = emulator.third_party_job(&job_id);
        assert_eq!(
            job.status, JOB_STATUS_FAILED,
            "case {failure_type:?}: expected the job at {JOB_STATUS_FAILED}, got {job:?}"
        );
        let recorded = job
            .failure_details
            .as_ref()
            .unwrap_or_else(|| panic!("case {failure_type:?}: the failure must be recorded"));
        assert_eq!(
            (
                recorded.r#type.as_str(),
                recorded.message.as_str(),
                recorded.external_execution_id.as_deref(),
            ),
            (
                *failure_type,
                format!("reported as {failure_type}").as_str(),
                Some(format!("partner-run-{index}").as_str()),
            ),
            "case {failure_type:?}: expected the reported failure recorded as sent, got \
             {recorded:?}"
        );
    }
}

/// RULE: the admitted set is the overlay model's, so the catalogue the crate publishes and
/// the file it is generated from cannot drift apart.
#[test]
fn the_admitted_failure_types_are_the_overlay_models_own() {
    let overlay = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/local-additions.json"
    ))
    .expect("the overlay model must be readable");
    let parsed: Value = serde_json::from_str(&overlay).expect("the overlay model must be JSON");
    let mut declared: Vec<String> = parsed["shapes"]["com.amazonaws.codepipeline#FailureType"]
        ["members"]
        .as_object()
        .expect("the overlay must declare the FailureType members")
        .values()
        .map(|member| {
            member["traits"]["smithy.api#enumValue"]
                .as_str()
                .expect("every member declares its wire value")
                .to_string()
        })
        .collect();
    declared.sort_unstable();
    let mut admitted: Vec<String> = ADMITTED_FAILURE_TYPES
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    admitted.sort_unstable();
    assert_eq!(
        admitted, declared,
        "case \"the overlay against the catalogue\": expected {declared:?}, got {admitted:?}"
    );
}
