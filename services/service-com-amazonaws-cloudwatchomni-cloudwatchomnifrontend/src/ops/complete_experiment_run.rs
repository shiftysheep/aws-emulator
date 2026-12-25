// SPDX-License-Identifier: CC0-1.0

//! @op CompleteExperimentRun
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `CompleteExperimentRun::new(engine)` and drives it through the centralized request walk:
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
//! # Modeled contract for `CompleteExperimentRun`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Completes a run that is reported from the caller's code. Call this after reporting the
//! run's cases with PutExperimentRunResults. The run's status becomes COMPLETED, and the
//! service computes its summary and, when it has a rule, its verdict. Cases that were never
//! reported count as not run. The run record is written to the run's log stream in the
//! experiment's results log group. After the run ends, PutExperimentRunResults calls for it
//! fail with a ConflictException (RUN_TERMINAL).
//!
//! ## Input
//!
//! * `experimentId` (ExperimentId, len 30..30, pattern ^exp-[0-9A-Z]{26}$) **required** — The
//!   ID of the experiment the run belongs to.
//! * `runId` (ExperimentRunId, len 1..128, pattern ^[a-zA-Z0-9_.-]+$) **required** — The ID of
//!   the run to complete.
//!
//! ## Output
//!
//! * `run` (ExperimentRunDetails) **required** — The completed run.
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
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#CompleteExperimentRun")]
#[derive(Debug)]
pub enum CompleteExperimentRunErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::complete_experiment_run::CompleteExperimentRunError`).
pub type CompleteExperimentRunError =
    crate::scaffolded::Scaffolded<CompleteExperimentRunErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<CompleteExperimentRunErrorModeled> for CompleteExperimentRunError {
    fn from(modeled: CompleteExperimentRunErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CompleteExperimentRun` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct CompleteExperimentRun<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CompleteExperimentRun<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CompleteExperimentRun<Eng>
{
    type Input = CompleteExperimentRunInput;
    type Output = CompleteExperimentRunOutput;
    type Error = CompleteExperimentRunError;

    const NAME: &'static str = "CompleteExperimentRun";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::COMPLETE_EXPERIMENT_RUN_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::COMPLETE_EXPERIMENT_RUN_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            CompleteExperimentRunError::from(
                CompleteExperimentRunErrorModeled::InternalServerException(
                    InternalServerException {
                        message: "the CloudWatchOmni store is unavailable".to_string(),
                        error_code: None,
                    },
                ),
            )
        })?;

        let region = crate::state::request_region(ctx);
        let at = crate::state::now();

        // The run this call will end, read under the lock and judged outside it: the whole
        // reading happens below with no state guard held, so no other request waits on it.
        let (experiment_record, run, control) = {
            let store = state.lock();
            let Some(experiment) = store.experiments.get(&input.experiment_id) else {
                drop(store);
                audit(ctx, &input, "refused_unknown_experiment");
                return Err(CompleteExperimentRunErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: crate::state::experiment_not_found_message(&input.experiment_id),
                        resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                        resource_id: Some(input.experiment_id.clone()),
                        error_code: None,
                    },
                )
                .into());
            };
            let Some(run) = experiment.runs.get(&input.run_id) else {
                drop(store);
                audit(ctx, &input, "refused_unknown_run");
                return Err(run_not_found(&input.run_id));
            };

            // `@idempotent`: a run this call already completed is answered with the state it
            // reached, and nothing is written a second time. A run that ended WITHOUT finishing
            // — one that was stopped — cannot be completed at all.
            if !run.is_active() {
                let completed = run.summary.status == crate::state::RUN_STATUS_COMPLETED;
                let output = completed.then(|| CompleteExperimentRunOutput {
                    run: crate::state::experiment_run_details(experiment, run),
                });
                drop(store);
                match output {
                    Some(output) => {
                        audit(ctx, &input, "already_completed");
                        return Ok(output);
                    }
                    None => {
                        audit(ctx, &input, "refused_run_terminal");
                        return Err(CompleteExperimentRunErrorModeled::ConflictException(
                            ConflictException {
                                message: crate::state::RUN_TERMINAL.to_string(),
                                conflict_type: None,
                                resource_id: Some(input.run_id.clone()),
                                resource_type: Some(
                                    crate::state::EXPERIMENT_RUN_RESOURCE_TYPE.to_string(),
                                ),
                                error_code: None,
                            },
                        )
                        .into());
                    }
                }
            }

            // The run, its control and the experiment's own record are taken as VALUES here:
            // what the completed run reports is read off them below with no state guard held,
            // so no other request waits on this one's reading and the reading cannot be made
            // long by how much the run holds.
            let control = run
                .summary
                .control_run_id
                .as_ref()
                .and_then(|control_run_id| experiment.runs.get(control_run_id))
                .cloned();
            (experiment.without_runs(), run.clone(), control)
        };

        // The run as it will be once it has ended: the status it reaches, the instant it
        // reached it, and — because "Cases that were never reported count as not run" — the
        // case summary and the metrics read off the run AT that status.
        let mut ended = run;
        ended.summary.status = crate::state::RUN_STATUS_COMPLETED.to_string();
        ended.summary.completed_at = Some(at);
        ended.detail.updated_at = Some(at);
        if let Some(outcome) = crate::state::run_verdict(&ended, control.as_ref()) {
            ended.summary.verdict = Some(outcome.verdict);
            ended.summary.verdict_reason_code = Some(outcome.verdict_reason_code);
            ended.summary.verdict_reason = Some(outcome.verdict_reason);
            ended.detail.checks = outcome.checks;
        }
        // "The control's pass rate under this run's caseCriteria, set when the run ends"
        // (`ExperimentRunSummary$controlPassRate`).
        ended.summary.control_pass_rate = control
            .as_ref()
            .map(crate::state::case_summary)
            .and_then(|summary| summary.pass_rate);
        let summary = crate::state::case_summary(&ended);
        let metrics = crate::state::evaluator_metrics(&ended);
        ended.summary.cases_total = summary.cases_total;
        ended.summary.passed = summary.passed;
        ended.summary.pass_rate = summary.pass_rate;

        // "The run record is written to the run's log stream in the experiment's results log
        // group" — one record for the run, and one per case of it.
        let log_group = experiment_record.dataset().results_log_group.clone();
        let log_stream = crate::state::run_log_stream(&input.experiment_id, &input.run_id);
        let mut records = vec![crate::state::run_record(
            &experiment_record,
            &ended,
            &summary,
            &metrics,
        )];
        records.extend(
            ended
                .detail
                .cases
                .iter()
                .map(|case| crate::state::case_record(&experiment_record, &ended, case)),
        );
        let case_records = i32::try_from(ended.detail.cases.len()).unwrap_or(i32::MAX);

        // The write goes into the log group the experiment's configuration names — a group of
        // the ACCOUNT's, which the service writes into and does not create — with no state
        // guard held, because it awaits CloudWatch Logs' own ingest path.
        let written = ::service_common::cloudwatch_logs::delivered_into_held_group(
            ctx,
            &region,
            &log_group,
            &log_stream,
            &records,
        )
        .await;

        let mut store = state.lock();
        // The experiment or the run may have been released while the records were being
        // written; a run that is no longer there is no longer this call's to complete.
        let Some(experiment) = store.experiments.get_mut(&input.experiment_id) else {
            drop(store);
            audit(ctx, &input, "refused_unknown_experiment");
            return Err(CompleteExperimentRunErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::experiment_not_found_message(&input.experiment_id),
                    resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                    resource_id: Some(input.experiment_id.clone()),
                    error_code: None,
                },
            )
            .into());
        };
        let Some(held) = experiment.runs.get_mut(&input.run_id) else {
            drop(store);
            audit(ctx, &input, "refused_unknown_run");
            return Err(run_not_found(&input.run_id));
        };
        // The run ENDS here: what this call decided is applied to the run the store holds
        // rather than replacing it, so a case reported into the run while its records were
        // being written is still one of its cases, and the counts are re-read off the cases it
        // now holds.
        held.summary.completed_at = ended.summary.completed_at;
        held.summary.verdict = ended.summary.verdict.clone();
        held.summary.verdict_reason_code = ended.summary.verdict_reason_code.clone();
        held.summary.verdict_reason = ended.summary.verdict_reason.clone();
        held.summary.control_pass_rate = ended.summary.control_pass_rate;
        held.detail.checks = ended.detail.checks.clone();
        held.detail.updated_at = ended.detail.updated_at;
        if written {
            held.summary.status = crate::state::RUN_STATUS_COMPLETED.to_string();
            // "The number of case records written, across every attempt and revision."
            held.detail.case_records_written = held
                .detail
                .case_records_written
                .saturating_add(case_records);
        } else {
            // The run record IS the result of the run: a run whose results could not be
            // written did not finish, and the reason the model declares for exactly that is
            // what it carries.
            held.summary.status = crate::state::RUN_STATUS_DID_NOT_FINISH.to_string();
            held.summary.status_reason = Some(RESULTS_WRITE_FAILED.to_string());
            if held.detail.rule.is_some() {
                held.summary.verdict = Some(crate::state::VERDICT_DID_NOT_FINISH.to_string());
                held.summary.verdict_reason_code = Some(RESULTS_WRITE_FAILED.to_string());
                held.summary.verdict_reason = Some(format!(
                    "the run's results could not be written to log group {log_group}"
                ));
            }
        }
        let counted = crate::state::case_summary(held);
        held.summary.cases_total = counted.cases_total;
        held.summary.passed = counted.passed;
        held.summary.pass_rate = counted.pass_rate;
        let projected = held.clone();
        let output = CompleteExperimentRunOutput {
            run: crate::state::experiment_run_details(experiment, &projected),
        };
        drop(store);

        audit(
            ctx,
            &input,
            if written {
                "completed"
            } else {
                "completed_without_results"
            },
        );
        Ok(output)
    }
}

/// `ExperimentRunStatusReason`'s and `VerdictReasonCode`'s value for a run whose results could
/// not be written to the experiment's results log group.
const RESULTS_WRITE_FAILED: &str = "RESULTS_WRITE_FAILED";

/// The refusal a run the experiment holds nothing under earns, worded as every miss on a run
/// of this service is.
fn run_not_found(run_id: &str) -> CompleteExperimentRunError {
    CompleteExperimentRunErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message: crate::state::experiment_run_not_found_message(run_id),
        resource_type: Some(crate::state::EXPERIMENT_RUN_RESOURCE_TYPE.to_string()),
        resource_id: Some(run_id.to_string()),
        error_code: None,
    })
    .into()
}

/// Record this state change, or the refusal of one, the way this service's other state changes
/// do: which access key id the request presented, what it asked for, and the outcome.
fn audit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    input: &CompleteExperimentRunInput,
    outcome: &str,
) {
    ::tracing::info!(
        operation = "CompleteExperimentRun",
        access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
        experiment_id = %input.experiment_id,
        run_id = %input.run_id,
        outcome = %outcome,
        "cloudwatchomni state change"
    );
}
