// SPDX-License-Identifier: CC0-1.0

//! @op UpdateExperiment
//!
//! A PARTIAL update of the experiment [`crate::state`] holds: each member the request carries
//! replaces the stored one and each member it omits is left exactly as it was, so the
//! persisted record is read, patched and written back rather than rebuilt from the request.
//! `GetExperiment` and `ListExperiments` answer from the same store, so the patched record is
//! what every later read reports.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `UpdateExperiment`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Updates an experiment. Only the provided fields are changed; omitted fields are left
//! unchanged. A request must set at least one of name, description, experimentConfig, or
//! baselineRunId, and the target and type cannot be changed. Fails with a ConflictException
//! if experimentConfig is changed while a run is RUNNING or STOPPING. Changes to the name,
//! description, or baseline run are always allowed.
//!
//! ## Input
//!
//! * `experimentId` (ExperimentId, len 30..30, pattern ^exp-[0-9A-Z]{26}$) **required** — The
//!   ID of the experiment to update.
//! * `name` (ExperimentName, len 1..256, pattern ^[^\p{C}]*$) — A new name for the
//!   experiment. Omit to leave unchanged.
//! * `description` (Description, len 0..1024, sensitive) — A new description of the
//!   experiment. Omit to leave unchanged; an empty string clears it.
//! * `experimentConfig` (ExperimentConfig) — A new configuration for the experiment. Omit to
//!   leave unchanged. Replaces the configuration in full, and its member must match the
//!   experiment's type: a DATASET experiment takes only experimentConfig.dataset.
//! * `baselineRunId` (ExperimentRunIdOrEmpty, len 0..128, pattern ^[a-zA-Z0-9_.-]*$) — The ID
//!   of the run to make the experiment's baseline. Omit to leave unchanged; an empty string
//!   clears it. The run must be a COMPLETED target run of this experiment. A live control's
//!   run is rejected whether or not it has ended, but a run used as another run's historical
//!   control is a target run and is accepted. Otherwise fails with a ValidationException.
//!   Deleting the baseline run clears the baseline.
//!
//! ## Output
//!
//! * `experiment` (ExperimentDetails) **required** — The updated experiment.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The caller is not authorized to perform this
//!   action.
//! * `ConflictException` (HTTP 409) — The operation could not be completed because of a
//!   conflict with the current state of the resource.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource does not exist.
//! * `ThrottlingException` (HTTP 429) — The request was throttled due to exceeding the
//!   allowed request rate.
//! * `ValidationException` (HTTP 400) — A parameter is specified incorrectly.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#UpdateExperiment")]
#[derive(Debug)]
pub enum UpdateExperimentErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_experiment::UpdateExperimentError`).
pub type UpdateExperimentError = crate::scaffolded::Scaffolded<UpdateExperimentErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<UpdateExperimentErrorModeled> for UpdateExperimentError {
    fn from(modeled: UpdateExperimentErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateExperiment` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct UpdateExperiment<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateExperiment<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateExperiment<Eng>
{
    type Input = UpdateExperimentInput;
    type Output = UpdateExperimentOutput;
    type Error = UpdateExperimentError;

    const NAME: &'static str = "UpdateExperiment";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_EXPERIMENT_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_EXPERIMENT_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            UpdateExperimentError::from(UpdateExperimentErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the CloudWatchOmni store is unavailable".to_string(),
                    error_code: None,
                },
            ))
        })?;

        let mut store = state.lock();

        // An experiment is addressed by the id the backend minted for it, so an id the store
        // holds nothing under names no experiment to patch — the same miss every other
        // experiment operation reports for it. The record every rule below is judged against
        // is the one this patch writes, bound once under the lock the write is made through.
        let Some(stored) = store.experiments.get_mut(&input.experiment_id) else {
            drop(store);
            audit(ctx, &input.experiment_id, "refused_unknown_experiment");
            return Err(UpdateExperimentErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::experiment_not_found_message(&input.experiment_id),
                    resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                    resource_id: Some(input.experiment_id.clone()),
                    error_code: None,
                },
            )
            .into());
        };

        // "A request must set at least one of name, description, experimentConfig, or
        // baselineRunId": a request that carries none of them asks for no change at all, so
        // there is nothing for this operation to apply.
        if input.name.is_none()
            && input.description.is_none()
            && input.experiment_config.is_none()
            && input.baseline_run_id.is_none()
        {
            drop(store);
            audit(ctx, &input.experiment_id, "refused_no_member_to_update");
            return Err(UpdateExperimentErrorModeled::ValidationException(
                ValidationException {
                    message: crate::state::UPDATE_EXPERIMENT_MEMBER_REQUIRED.to_string(),
                    error_code: None,
                },
            )
            .into());
        }

        // WHERE the runs write their results is decided the same way a create decides it: the
        // results log group is one this service's execution role writes and CREATES records
        // in, so it has to sit in the log-group namespace this service owns, whichever
        // operation carries the configuration ([`crate::state::experiment_config_rejection`]).
        if let Some(requested) = input.experiment_config.as_ref() {
            if let Some(reason) = crate::state::experiment_config_rejection(requested) {
                drop(store);
                audit(
                    ctx,
                    &input.experiment_id,
                    "refused_results_log_group_outside_namespace",
                );
                return Err(UpdateExperimentErrorModeled::ValidationException(
                    ValidationException {
                        message: reason,
                        error_code: None,
                    },
                )
                .into());
            }
        }

        // The baseline is a COMPLETED TARGET run of THIS experiment ("The run must be a
        // COMPLETED target run of this experiment. A live control's run is rejected whether or
        // not it has ended"), read from the runs the record holds, so a baseline that misses
        // any part of that requirement is refused — with the part it missed — and nothing is
        // written.
        if let Some(requested) = input.baseline_run_id.as_deref() {
            if let Some(reason) = crate::state::baseline_run_rejection(stored, requested) {
                drop(store);
                audit(ctx, &input.experiment_id, "refused_baseline_run");
                return Err(UpdateExperimentErrorModeled::ValidationException(
                    ValidationException {
                        message: reason,
                        error_code: None,
                    },
                )
                .into());
            }
        }

        // "Fails with a ConflictException if experimentConfig is changed while a run is
        // RUNNING or STOPPING. Changes to the name, description, or baseline run are always
        // allowed" — the guard is on the CONFIGURATION a run in flight is testing under, so a
        // request carrying the configuration the experiment already holds changes nothing and
        // conflicts with nothing. The refused call changes nothing at all.
        let changes_configuration = input.experiment_config.as_ref().is_some_and(|requested| {
            !crate::state::same_experiment_config(requested, &stored.experiment_config)
        });
        if changes_configuration && stored.has_active_run() {
            drop(store);
            audit(ctx, &input.experiment_id, "refused_experiment_has_active_runs");
            return Err(UpdateExperimentErrorModeled::ConflictException(
                ConflictException {
                    message: crate::state::EXPERIMENT_HAS_ACTIVE_RUNS.to_string(),
                    conflict_type: None,
                    resource_id: Some(input.experiment_id.clone()),
                    resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                    error_code: None,
                },
            )
            .into());
        }

        // Every rule above has admitted the patch.
        //
        // Each updatable member: the requested value, or the stored one when the request
        // omits it. "The target and type cannot be changed" and they are not in this
        // operation's input at all, so they — like the experiment's id, ARN, runs and
        // `createdAt` — come through the patch untouched.
        let name = input.name.or_else(|| stored.name.clone());
        // `description`'s member doc: "Omit to leave unchanged; an empty string clears it",
        // so the empty string is a value that empties the member rather than one it holds.
        let description = match input.description {
            Some(requested) if requested.is_empty() => None,
            Some(requested) => Some(requested),
            None => stored.description.clone(),
        };
        let experiment_config = input
            .experiment_config
            .unwrap_or_else(|| stored.experiment_config.clone());
        // `baselineRunId`'s member doc: "Omit to leave unchanged; an empty string clears it".
        let baseline_run_id = match input.baseline_run_id {
            Some(requested) if requested.is_empty() => None,
            Some(requested) => Some(requested),
            None => stored.baseline_run_id.clone(),
        };

        // `ExperimentDetails$updatedAt` is "The time when the experiment was last updated", so
        // it moves when a member of the experiment moves: a request that asks for the values
        // the experiment already holds leaves the record, its timestamp included, where it
        // was.
        let changed = name != stored.name
            || description != stored.description
            || baseline_run_id != stored.baseline_run_id
            || !crate::state::same_experiment_config(&experiment_config, &stored.experiment_config);
        if changed {
            stored.updated_at = crate::state::now();
        }
        stored.name = name;
        stored.description = description;
        stored.experiment_config = experiment_config;
        stored.baseline_run_id = baseline_run_id;

        // Every member is reported off the RECORD, so this answer and the read that follows it
        // report one experiment.
        let output = UpdateExperimentOutput {
            experiment: crate::state::experiment_details(stored),
        };
        drop(store);

        audit(
            ctx,
            &input.experiment_id,
            if changed { "updated" } else { "unchanged" },
        );
        Ok(output)
    }
}

/// Record this state change, or the refusal of one, the way this service's other writes do:
/// which access key id the request presented, what it addressed, and the outcome.
///
/// No secret is logged — an access key id is the public half the request already carries in
/// its SigV4 credential scope — and neither is anything the request carried beyond the
/// experiment it addressed, because `description` is modelled sensitive.
fn audit(ctx: &smithy_server_runtime::OperationContext<'_>, experiment_id: &str, outcome: &str) {
    ::tracing::info!(
        operation = "UpdateExperiment",
        access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
        experiment_id = %experiment_id,
        outcome = %outcome,
        "cloudwatchomni state change"
    );
}
