// SPDX-License-Identifier: CC0-1.0

//! Accepting an AutoML job into the one AutoML job store, for BOTH creates of this resource.
//!
//! AWS documents `CreateAutoMLJob` and `CreateAutoMLJobV2` as two versions of one API over
//! one resource — "`CreateAutoMLJobV2` can manage tabular problem types identical to those of
//! its previous version `CreateAutoMLJob`", and `DescribeAutoMLJobV2` "returns information
//! about an AutoML job created by calling `CreateAutoMLJobV2` or `CreateAutoMLJob`" — and
//! `AutoMLJobName` is unique per account across both. So a job either create accepts is ONE
//! record in
//! [`auto_ml_jobs_v2`](super::ComAmazonawsSagemakerSagemakerState::auto_ml_jobs_v2), and every
//! later operation of the family (`DescribeAutoMLJobV2`, `StopAutoMLJob`) resolves it
//! whichever create started it.
//!
//! This module holds the part the two creates share: the name-uniqueness and quota decisions,
//! the role the job runs as, the record itself and the job's own RUN
//! ([`super::run_auto_ml_job_v2`]). Each handler keeps what is ITS own — the version's request
//! shape and the error channel the refusals are lifted into.

use std::time::SystemTime;

use super::{AutoMLJobV2, AutoMLPhase, Tag};
use crate::ops::types::CreateAutoMLJobV2Input;

/// Why accepting an AutoML job was refused.
///
/// The FACT rather than one operation's error enum: both creates declare the same two
/// failures (`smithy_query` operation=CreateAutoMLJob,CreateAutoMLJobV2 — `ResourceInUse`,
/// `ResourceLimitExceeded`) and word them the same way, so the shared path states which one
/// happened and each handler lifts it into its own channel.
#[derive(Debug, Clone)]
pub enum AutoMLJobRefusal {
    /// The account already holds a job under this name: the modelled `ResourceInUse`.
    NameTaken(String),
    /// Another job does not fit: the modelled `ResourceLimitExceeded`.
    QuotaExceeded(String),
    /// The request cannot be run as asked, in a way neither create models an error for: a
    /// 400 `ValidationException`.
    Invalid(String),
}

/// The `Tags` key a request takes twice, if any.
///
/// `Tags`' doc on both creates ends "Tag keys must be unique per resource", a rule the model
/// cannot express (it carries only the list's `len 0..50`), so the boundary validator passes a
/// list that repeats a key and the acceptance path is where it is refused.
fn duplicate_tag_key(tags: &[Tag]) -> Option<&str> {
    let mut seen = ::std::collections::BTreeSet::new();
    tags.iter()
        .map(|tag| tag.key.as_str())
        .find(|key| !seen.insert(*key))
}

/// Accept `request` as an AutoML job, run its work and answer the ARN the create reports.
///
/// `operation` is the create that asked, which is what the state-change record names.
/// Everything a reader of this resource later replays is stored here, so a job accepted
/// through either version reads back the same way.
pub async fn accept_auto_ml_job<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &::std::sync::Arc<Eng>,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<super::ComAmazonawsSagemakerSagemakerState>,
    operation: &str,
    request: &CreateAutoMLJobV2Input,
) -> Result<String, AutoMLJobRefusal> {
    if let Some(duplicate) = request.tags.as_deref().and_then(duplicate_tag_key) {
        return Err(AutoMLJobRefusal::Invalid(format!(
            "Tag keys must be unique per resource: Tags takes the key {duplicate} twice"
        )));
    }

    let region = super::request_region(ctx);
    // The job RUNS AS the role the request names, so the role is settled before anything is
    // stored and before the store is locked: only what the emulator's OWN IAM ANSWERED is
    // refused (see `crate::state::admission`).
    if super::execution_role_is_unassumable(ctx, &region, &request.role_arn).await {
        return Err(AutoMLJobRefusal::Invalid(super::could_not_assume_role(
            &request.role_arn,
        )));
    }
    let arn = super::resource_arn(&region, "automl-job", &request.auto_ml_job_name);
    let key = super::entity_key(&request.auto_ml_job_name);

    let now = SystemTime::now();
    {
        let mut store = state.lock();
        // `AutoMLJobName`'s doc: "The name must be unique to your account and is case
        // insensitive" — so a name differing only in case names the SAME job, and a second
        // create under it is `ResourceInUse` rather than a second job. That name space spans
        // both versions of the create, which is why they share this one store.
        //
        // Identity is resolved BEFORE the store bound: a create that collides with a job
        // already held asks for no new capacity, so the name is what refuses it however full
        // the store is.
        if store.auto_ml_jobs_v2.contains_key(&key) {
            // Recorded wire behaviour: the fixed text, with the `AutoMLJobName` the request
            // presented as its only variable part.
            return Err(AutoMLJobRefusal::NameTaken(format!(
                "An AutoML job with the name {} already exists. Choose a different name.",
                request.auto_ml_job_name
            )));
        }
        // The store is bounded, so a caller varying `AutoMLJobName` cannot grow it without
        // end. `ResourceLimitExceeded` is the limit failure both creates model.
        if !store.auto_ml_jobs_v2_below_quota() {
            return Err(AutoMLJobRefusal::QuotaExceeded(format!(
                "The account-level service limit for AutoML jobs is {}, with current \
                 utilization of {} and a request delta of 1.",
                super::AUTO_ML_JOB_QUOTA,
                store.auto_ml_jobs_v2.len()
            )));
        }

        store.auto_ml_jobs_v2.insert(
            key.clone(),
            AutoMLJobV2 {
                name: request.auto_ml_job_name.clone(),
                arn: arn.clone(),
                input_data_config: request.auto_ml_job_input_data_config.clone(),
                output_data_config: request.output_data_config.clone(),
                // The configuration the job RUNS under: the request's, with the one member
                // the service resolves a value for resolved, so every later read replays what
                // the job runs under rather than re-deriving it.
                problem_type_config: super::resolved_problem_type_config(
                    request.auto_ml_problem_type_config.clone(),
                ),
                role_arn: request.role_arn.clone(),
                objective: request.auto_ml_job_objective.clone(),
                model_deploy_config: request.model_deploy_config.clone(),
                data_split_config: request.data_split_config.clone(),
                security_config: request.security_config.clone(),
                compute_config: request.auto_ml_compute_config.clone(),
                tags: request.tags.clone().unwrap_or_default(),
                status: super::AUTO_ML_STATUS_IN_PROGRESS.to_string(),
                secondary_status: super::AUTO_ML_SECONDARY_STATUS_STARTING.to_string(),
                failure_reason: None,
                creation_time: now,
                last_modified_time: now,
                end_time: None,
                terminal_at: now + super::AUTO_ML_JOB_TERMINAL_AFTER,
                // Nothing has asked a job that has just been accepted to stop.
                stopped_at: None,
                // Filled in by the run below, once it has reported.
                run: None,
                // What the run builds for the job's output location is held on the record once
                // it reports ([`AutoMLJobV2::record_run`]); a job that has only just been
                // accepted has produced nothing yet.
                pending_output: Vec::new(),
                // The job is accepted in `Starting` and enters the stages of its work as its
                // run reports them ([`AutoMLJobV2::record_run`]).
                phases: vec![AutoMLPhase {
                    status: super::AUTO_ML_SECONDARY_STATUS_STARTING.to_string(),
                    starts_at: now,
                }],
                entered: 1,
            },
        );
    }

    // From here on the job exists, so whatever its run does — including this handler never
    // getting to report it — is recorded against the record by the recorder's `Drop`. The
    // outcome is RECORDED, not revealed: the terminal status is owed by the clock, which
    // `AutoMLJobV2::settle_status` materialises once the run has reported one and the span is
    // over.
    let mut recorder = RunOutcomeRecorder {
        store: state.clone(),
        job_key: key.clone(),
        reported: false,
    };
    let outcome =
        super::run_auto_ml_job_v2(&**engine, ctx, &region, &request.auto_ml_job_name, request)
            .await;
    recorder.report(outcome);
    drop(recorder);

    // The appearance of what the run BUILT under the job's output location, armed for the
    // instant the stage of the work that writes it falls due
    // ([`super::publish_auto_ml_output_when_due`]). A client that submits a job and then
    // watches that location never calls this service again, so the instant is armed here
    // rather than left to a read that may never come; it claims the same held objects a read
    // claims, so whichever gets there first writes them once.
    let due_at = state
        .lock()
        .auto_ml_jobs_v2
        .get(&key)
        .and_then(AutoMLJobV2::output_due_at);
    if let Some(due_at) = due_at {
        super::publish_auto_ml_output_when_due(
            ::std::sync::Arc::clone(engine),
            ctx.callback().clone(),
            region.clone(),
            key,
            due_at,
        );
    }

    super::record_state_change(operation, &arn, ctx);
    Ok(arn)
}

/// Records what the job's RUN reported onto the stored job, whatever happens to the request
/// that started it.
///
/// The run belongs to the JOB, not to the create: once the record exists, the outcome has to
/// reach it even if the handler is dropped mid-run (a cancelled request, a panic), because a
/// job whose run never reported has no terminal status for the clock to materialise at all
/// ([`AutoMLJobV2::settle_status`]) and would stay `InProgress` for the life of the process. A
/// run nothing reported for is the server's own failure
/// ([`super::AUTO_ML_INTERNAL_FAILURE_REASON`]), written through this guard's `Drop` rather
/// than by a line the unwinding path could skip.
struct RunOutcomeRecorder {
    store: ::engine::ServiceState<super::ComAmazonawsSagemakerSagemakerState>,
    job_key: String,
    reported: bool,
}

impl RunOutcomeRecorder {
    /// Write `outcome` onto the stored job, and remember that it has been written.
    fn report(&mut self, outcome: super::AutoMLRunOutcome) {
        self.reported = true;
        self.record(outcome);
    }

    /// Write one outcome onto the stored job, at the instant it is reported, so the clock owes
    /// the job's terminal status no earlier than the end of its own work.
    fn record(&self, outcome: super::AutoMLRunOutcome) {
        if let Some(job) = self.store.lock().auto_ml_jobs_v2.get_mut(&self.job_key) {
            job.record_run(outcome, SystemTime::now());
        }
    }
}

impl ::std::ops::Drop for RunOutcomeRecorder {
    fn drop(&mut self) {
        if self.reported {
            return;
        }
        self.record(super::AutoMLRunOutcome::failed_in(
            Vec::new(),
            super::AUTO_ML_INTERNAL_FAILURE_REASON,
        ));
    }
}
