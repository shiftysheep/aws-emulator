// SPDX-License-Identifier: CC0-1.0

//! @op StopExperimentRun
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `StopExperimentRun::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`] and read and write it through the guard it
//! hands back.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `StopExperimentRun`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Stops a run. Applies to runs reported from the caller's code and to hosted runs. The run
//! ends as DID_NOT_FINISH with statusReason STOPPED; a hosted run is STOPPING until its batch
//! evaluation has stopped. Stopping a run that is STOPPING or has ended returns its current
//! state. Fails with a ConflictException (RUN_TERMINAL) while a CompleteExperimentRun call is
//! finishing the run; retry CompleteExperimentRun instead.
//!
//! ## Input
//!
//! * `experimentId` (ExperimentId, len 30..30, pattern ^exp-[0-9A-Z]{26}$) **required** — The
//!   ID of the experiment the run belongs to.
//! * `runId` (ExperimentRunId, len 1..128, pattern ^[a-zA-Z0-9_.-]+$) **required** — The ID of
//!   the run to stop.
//! * `detail` (DetailText, max 1024, sensitive) — Why the run is being stopped.
//!
//! ## Output
//!
//! * `run` (ExperimentRunDetails) **required** — The stopped run.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The caller is not authorized to perform this action.
//! * `ConflictException` (HTTP 409) — The operation could not be completed because of a
//!   conflict with the current state of the resource.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource does not exist.
//! * `ThrottlingException` (HTTP 429) — The request was throttled due to exceeding the allowed
//!   request rate.
//! * `ValidationException` (HTTP 400) — A parameter is specified incorrectly.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#StopExperimentRun")]
#[derive(Debug)]
pub enum StopExperimentRunErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::stop_experiment_run::StopExperimentRunError`).
pub type StopExperimentRunError = crate::scaffolded::Scaffolded<StopExperimentRunErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<StopExperimentRunErrorModeled> for StopExperimentRunError {
    fn from(modeled: StopExperimentRunErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `StopExperimentRun` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct StopExperimentRun<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> StopExperimentRun<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for StopExperimentRun<Eng>
{
    type Input = StopExperimentRunInput;
    type Output = StopExperimentRunOutput;
    type Error = StopExperimentRunError;

    const NAME: &'static str = "StopExperimentRun";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::STOP_EXPERIMENT_RUN_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::STOP_EXPERIMENT_RUN_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            StopExperimentRunError::from(StopExperimentRunErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the CloudWatchOmni store is unavailable".to_string(),
                    error_code: None,
                },
            ))
        })?;

        let at = crate::state::now();
        let mut store = state.lock();
        let Some(experiment) = store.experiments.get_mut(&input.experiment_id) else {
            drop(store);
            audit(ctx, &input, "refused_unknown_experiment");
            return Err(StopExperimentRunErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::experiment_not_found_message(&input.experiment_id),
                    resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                    resource_id: Some(input.experiment_id.clone()),
                    error_code: None,
                },
            )
            .into());
        };
        let Some(run) = experiment.runs.get_mut(&input.run_id) else {
            drop(store);
            audit(ctx, &input, "refused_unknown_run");
            return Err(StopExperimentRunErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::experiment_run_not_found_message(&input.run_id),
                    resource_type: Some(
                        crate::state::EXPERIMENT_RUN_RESOURCE_TYPE.to_string(),
                    ),
                    resource_id: Some(input.run_id.clone()),
                    error_code: None,
                },
            )
            .into());
        };

        // "Stopping a run that is STOPPING or has ended returns its current state": only a run
        // that is still open is moved, and a second stop reports what the first one left.
        let stopped = run.summary.status == crate::state::RUN_STATUS_RUNNING;
        if stopped {
            // "The run ends as DID_NOT_FINISH with statusReason STOPPED." A reported run is
            // driven by the producer's own code, so there is no batch evaluation to wait for
            // and the run ends with this call rather than passing through STOPPING.
            run.summary.status = crate::state::RUN_STATUS_DID_NOT_FINISH.to_string();
            run.summary.status_reason = Some(crate::state::VERDICT_REASON_STOPPED.to_string());
            run.summary.completed_at = Some(at);
            run.detail.status_detail = input.detail.clone();
            run.detail.updated_at = Some(at);
            // "Present only for runs with a rule, once the run has ended"
            // (`ExperimentRunDetails$verdict`): a run that did not finish has no gate to hold,
            // and the reason it did not is the one this call gave it.
            if run.detail.rule.is_some() {
                run.summary.verdict = Some(crate::state::VERDICT_DID_NOT_FINISH.to_string());
                run.summary.verdict_reason_code =
                    Some(crate::state::VERDICT_REASON_STOPPED.to_string());
                run.summary.verdict_reason = Some("the run was stopped before it ended".to_string());
            }
            let summary = crate::state::case_summary(run);
            run.summary.cases_total = summary.cases_total;
            run.summary.passed = summary.passed;
            run.summary.pass_rate = summary.pass_rate;
        }
        let projected = run.clone();
        let output = StopExperimentRunOutput {
            run: crate::state::experiment_run_details(experiment, &projected),
        };
        drop(store);

        audit(ctx, &input, if stopped { "stopped" } else { "already_ended" });
        Ok(output)
    }
}

/// Record this state change, or the refusal of one, the way this service's other state changes
/// do: which access key id the request presented, what it asked for, and the outcome. The
/// `detail` the request carried is `@sensitive`, so it is not logged.
fn audit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    input: &StopExperimentRunInput,
    outcome: &str,
) {
    ::tracing::info!(
        operation = "StopExperimentRun",
        access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
        experiment_id = %input.experiment_id,
        run_id = %input.run_id,
        outcome = %outcome,
        "cloudwatchomni state change"
    );
}
