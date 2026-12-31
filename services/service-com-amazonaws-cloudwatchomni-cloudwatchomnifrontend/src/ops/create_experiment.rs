// SPDX-License-Identifier: CC0-1.0

//! @op CreateExperiment
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `CreateExperiment::new(engine)` and drives it through the centralized request walk:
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
//! # Modeled contract for `CreateExperiment`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Creates an experiment. An experiment defines the target its runs are tested against and
//! the configuration for its type; each run specifies the dataset it tests and the
//! evaluators it is scored with. The name, description, and configuration can be changed
//! later, but the target and type cannot. Use GetExperiment to retrieve the experiment,
//! ListExperiments to enumerate experiments, UpdateExperiment to modify it, and
//! DeleteExperiment to remove it.
//!
//! ## Input
//!
//! * `clientToken` (ClientToken, len 1..64, pattern ^[!-~]+$) — An idempotency token.
//! * `name` (ExperimentName, len 1..256) — The name of the experiment.
//! * `description` (Description, len 0..1024, sensitive) — The description of the
//!   experiment.
//! * `target` (ExperimentTarget) **required** — What the experiment tests.
//! * `experimentType` (ExperimentType, one of: DATASET) **required** — The type of the
//!   experiment.
//! * `experimentConfig` (ExperimentConfig) **required** — The configuration for the
//!   experiment's type.
//! * `tags` (TagMap, max 50 entries) — The tags to attach to the experiment.
//!
//! ## Output
//!
//! * `experiment` (ExperimentDetails) **required** — The created experiment.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The caller is not authorized to perform this
//!   action.
//! * `ConflictException` (HTTP 409) — The operation could not be completed because of a
//!   conflict with the current state of the resource.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ServiceQuotaExceededException` (HTTP 402) — The request would exceed a service quota.
//! * `ThrottlingException` (HTTP 429) — The request was throttled due to exceeding the
//!   allowed request rate.
//! * `ValidationException` (HTTP 400) — A parameter is specified incorrectly.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#CreateExperiment")]
#[derive(Debug)]
pub enum CreateExperimentErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_experiment::CreateExperimentError`).
pub type CreateExperimentError = crate::scaffolded::Scaffolded<CreateExperimentErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<CreateExperimentErrorModeled> for CreateExperimentError {
    fn from(modeled: CreateExperimentErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateExperiment` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct CreateExperiment<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateExperiment<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateExperiment<Eng>
{
    type Input = CreateExperimentInput;
    type Output = CreateExperimentOutput;
    type Error = CreateExperimentError;

    const NAME: &'static str = "CreateExperiment";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_EXPERIMENT_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_EXPERIMENT_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            CreateExperimentError::from(CreateExperimentErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the CloudWatchOmni store is unavailable".to_string(),
                    error_code: None,
                },
            ))
        })?;

        let region = crate::state::request_region(ctx);
        // The configuration for the experiment's type. `ExperimentConfig` declares exactly
        // one member — `dataset`, "Configuration for a DATASET experiment" — so the union a
        // request carried is that configuration.
        let ExperimentConfig::Dataset(dataset) = &input.experiment_config;
        let execution_role_arn = dataset.execution_role_arn.clone();
        let results_log_group = dataset.results_log_group.clone();

        // WHERE the runs write their results, before anything else is decided: the results
        // log group is one this service's execution role writes and CREATES records in, so it
        // has to sit in the log-group namespace this service owns — a group outside it is a
        // parameter specified incorrectly, whatever the role may do and whatever target or
        // name the request asked for ([`crate::state::experiment_config_rejection`]).
        if let Some(reason) = crate::state::experiment_config_rejection(&input.experiment_config) {
            audit(ctx, &results_log_group, "refused_results_log_group_outside_namespace");
            return Err(CreateExperimentErrorModeled::ValidationException(
                ValidationException {
                    message: reason,
                    error_code: None,
                },
            )
            .into());
        }

        // WHAT the runs are performed against, decided on the same footing: the target
        // definition carries the address the service reaches the target at, so a base URL that
        // names no reachable service is a parameter specified incorrectly, whatever
        // configuration or name the request asked for
        // ([`crate::state::target_definition_rejection`]). Read before anything is inserted,
        // because "the target and type cannot" be changed afterwards.
        if let Some(reason) = crate::state::target_definition_rejection(&input.target) {
            audit(ctx, &results_log_group, "refused_target_definition_invalid");
            return Err(CreateExperimentErrorModeled::ValidationException(
                ValidationException {
                    message: reason,
                    error_code: None,
                },
            )
            .into());
        }

        // "Retrying with the same token returns the original" — the `@idempotencyToken` a
        // create carries makes a retry answer the experiment that token already created
        // rather than minting a second one. A token whose experiment has since been deleted
        // names none to report, so it is forgotten and the request is handled as the create
        // it is. Read before anything is decided, because a retry asks nothing new of the
        // account.
        if let Some(token) = input.client_token.as_deref() {
            let mut store = state.lock();
            match store
                .create_experiment_tokens
                .get(token)
                .and_then(|experiment_id| store.experiments.get(experiment_id))
            {
                Some(held) => {
                    let output = CreateExperimentOutput {
                        experiment: crate::state::experiment_details(held),
                    };
                    drop(store);
                    audit(ctx, &results_log_group, "replayed_client_token");
                    return Ok(output);
                }
                None => {
                    store.create_experiment_tokens.remove(token);
                }
            }
        }

        // The experiment's runs are performed AS the execution role and write their records
        // to the results log group, so the service has to FIND that group under that role
        // before it holds an experiment configured to use it. A role whose permissions
        // withhold that lookup cannot perform it, and nothing is created for it.
        if crate::state::results_log_group_lookup_is_withheld(
            ctx,
            &region,
            &execution_role_arn,
            &results_log_group,
        )
        .await
        {
            audit(ctx, &results_log_group, "refused_results_log_group_lookup_denied");
            return Err(CreateExperimentErrorModeled::AccessDeniedException(
                AccessDeniedException {
                    message: crate::state::log_group_lookup_denied_message(
                        &execution_role_arn,
                        &results_log_group,
                    ),
                    error_code: None,
                },
            )
            .into());
        }

        let mut store = state.lock();

        // The token is read AGAIN under the lock the record is written through: the
        // authorization hop above is an await, so a concurrent retry carrying the SAME token
        // may have created the experiment in the meantime — and that retry has to answer THAT
        // experiment rather than mint a second one, which is what `@idempotent` promises.
        if let Some(held) = input
            .client_token
            .as_deref()
            .and_then(|token| store.create_experiment_tokens.get(token))
            .and_then(|experiment_id| store.experiments.get(experiment_id))
        {
            let output = CreateExperimentOutput {
                experiment: crate::state::experiment_details(held),
            };
            drop(store);
            audit(ctx, &results_log_group, "replayed_client_token");
            return Ok(output);
        }

        // The store is bounded by how many experiments the account holds
        // ([`crate::state::EXPERIMENT_QUOTA`]). Past it, a create is refused with the quota
        // failure this operation models rather than adding another record.
        if store.experiments.len() >= crate::state::EXPERIMENT_QUOTA {
            drop(store);
            audit(ctx, &results_log_group, "refused_quota_exceeded");
            return Err(CreateExperimentErrorModeled::ServiceQuotaExceededException(
                ServiceQuotaExceededException {
                    message: format!(
                        "this account already holds the maximum of {} experiments in this region",
                        crate::state::EXPERIMENT_QUOTA
                    ),
                },
            )
            .into());
        }

        let seq = store.next_seq();
        let experiment_id = crate::state::mint_experiment_id();
        let created_at = crate::state::now();
        let stored = crate::state::StoredExperiment {
            seq,
            experiment_arn: crate::state::experiment_arn(&region, &experiment_id),
            experiment_id: experiment_id.clone(),
            name: input.name.clone(),
            description: input.description.clone(),
            target: input.target.clone(),
            experiment_type: input.experiment_type.clone(),
            experiment_config: input.experiment_config.clone(),
            // No run has been reported for a fresh experiment and nothing has chosen a
            // baseline, so the record holds neither — and the members that report them
            // (`runCount`, `targetRunCount`, `latestRun`) are read off these runs.
            baseline_run_id: None,
            deleted_run_ids: ::std::collections::VecDeque::new(),
            runs: ::std::collections::HashMap::new(),
            created_at,
            // Nothing has changed the experiment since, so it was last updated when it was
            // created.
            updated_at: created_at,
            tags: input.tags.clone().unwrap_or_default(),
        };

        let output = CreateExperimentOutput {
            experiment: crate::state::experiment_details(&stored),
        };
        store.experiments.insert(experiment_id.clone(), stored);
        if let Some(token) = input.client_token {
            store.create_experiment_tokens.insert(token, experiment_id);
        }
        drop(store);

        audit(ctx, &results_log_group, "created");
        Ok(output)
    }
}

/// Record this state change, or the refusal of one, the way this service's other creates do:
/// which access key id the request presented, what it asked for, and the outcome.
///
/// No secret is logged — an access key id is the public half the request already carries in
/// its SigV4 credential scope.
fn audit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    results_log_group: &str,
    outcome: &str,
) {
    ::tracing::info!(
        operation = "CreateExperiment",
        access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
        results_log_group = %results_log_group,
        outcome = %outcome,
        "cloudwatchomni state change"
    );
}
