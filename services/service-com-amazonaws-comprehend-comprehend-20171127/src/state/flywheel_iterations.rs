// SPDX-License-Identifier: CC0-1.0

//! The flywheel ITERATION records this service persists, and the one place each of
//! their clock-owed changes is materialised.
//!
//! A flywheel iteration is what `StartFlywheelIteration` persists for one flywheel,
//! keyed by that flywheel's ARN together with the `FlywheelIterationId` the start
//! minted from the instant it ran, and
//! [`FlywheelIteration::flywheel_iteration_properties`] is the ONE place it is
//! projected into the modelled `FlywheelIterationProperties` shape
//! `DescribeFlywheelIteration` and `ListFlywheelIterationHistory` both answer with,
//! exactly as [`super::Flywheel::flywheel_properties`] is for the flywheel itself.
//! [`FlywheelIteration::settle`] is the ONE place an iteration's clock-owed
//! `FlywheelIterationStatus` change is applied to a record, and
//! [`super::ComAmazonawsComprehendComprehend20171127State::settle_flywheel_iterations`]
//! the ONE place that sweep is applied to the store.
//!
//! ## What an iteration's terminal status says
//!
//! An iteration's terminal status is never assumed: the record carries the outcome
//! the `StartFlywheelIteration` handler could actually reach — `COMPLETED` only when
//! this emulator really trained a new model version for the flywheel, `FAILED` with
//! the reason when it could not — and [`FlywheelIteration::settle`] reveals it once
//! the clock owes the transition, exactly as [`super::AnalysisJob::terminal_outcome`]
//! holds what an analysis-job run reported.
//!
//! ## Bounds
//!
//! The record set is bounded by [`MAX_FLYWHEEL_ITERATION_RECORDS`], enforced by the
//! ONE insertion path,
//! [`super::ComAmazonawsComprehendComprehend20171127State::insert_flywheel_iteration`],
//! with oldest-first eviction, and an iteration record leaves the store with the
//! flywheel it belongs to, so the iterations cannot outlive the flywheel whose
//! history they are. The bound also caps the lock-held `settle` sweep and the
//! selection `ListFlywheelIterationHistory` performs.

use std::time::{Duration, SystemTime};

use crate::ops::types::{FlywheelIterationProperties, FlywheelModelEvaluationMetrics};

use super::*;

/// How long an iteration stays `TRAINING` before the clock owes it its terminal
/// status.
///
/// One [`LIFECYCLE_PHASE_SPAN`], so a caller that starts an iteration and reads it
/// straight back still observes `TRAINING` — the status an iteration begins in —
/// rather than only the status it ended in.
pub const FLYWHEEL_ITERATION_TRAINING_SPAN: Duration = LIFECYCLE_PHASE_SPAN;

/// The most flywheel-iteration records this emulator retains.
///
/// The EMULATOR's bound, for the same reason as [`MAX_FLYWHEEL_RECORDS`]: the oldest
/// record is evicted once the store passes it, so no sequence of requests can grow
/// this store without limit. Starting an iteration is never refused for this bound;
/// only the record set is trimmed.
pub const MAX_FLYWHEEL_ITERATION_RECORDS: usize = 1000;

/// The `FlywheelIterationId` an iteration started at `started_at` carries.
///
/// The modelled `FlywheelIterationId` pattern is `^[0-9]{8}T[0-9]{6}Z$`: the instant
/// the iteration started, to the second, in the basic ISO-8601 form — which is why an
/// iteration's id is also its place in the flywheel's history. The rendering goes
/// through `aws_smithy_types`' own timestamp formatter (the one the wire codec uses),
/// so no calendar arithmetic is written here; the separators the basic form omits are
/// then dropped.
pub fn flywheel_iteration_id(started_at: SystemTime) -> String {
    let seconds = started_at
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let whole_second = ::aws_smithy_types::DateTime::from_secs(
        i64::try_from(seconds).unwrap_or(i64::MAX),
    );
    let rendered = whole_second
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default();
    // `2026-12-17T10:21:03Z` -> `20261217T102103Z`: the extended form's separators
    // are what the basic form leaves out, and the whole-second instant carries no
    // fraction for the pattern to reject.
    let compact: String = rendered
        .chars()
        .take_while(|character| *character != '.')
        .filter(|character| character.is_ascii_digit() || *character == 'T')
        .collect();
    format!("{compact}Z")
}

/// One persisted flywheel iteration.
///
/// Every member is a value `StartFlywheelIteration` minted or derived from the
/// flywheel it ran for — never anything a later `Describe`/`List` request supplied.
#[derive(Debug, Clone)]
pub struct FlywheelIteration {
    /// Start order within the service, the stable key a listing pages on.
    pub seq: u64,
    /// The ARN of the flywheel this iteration ran for.
    pub flywheel_arn: String,
    /// `FlywheelIterationId`, as [`flywheel_iteration_id`] renders it.
    pub flywheel_iteration_id: String,
    /// One of `crate::ops::types::FLYWHEEL_ITERATION_STATUS_VALUES`.
    pub status: String,
    pub message: Option<String>,
    pub creation_time: SystemTime,
    /// "The completion time of this flywheel iteration" — set once the iteration has
    /// reached a terminal status, and absent while it is still running.
    pub end_time: Option<SystemTime>,
    /// The model version this iteration evaluated: the flywheel's active model
    /// version at the instant the iteration started, for a flywheel that had one.
    pub evaluated_model_arn: Option<String>,
    /// The metrics of the evaluated model, as the model's own record carries them.
    pub evaluated_model_metrics: Option<FlywheelModelEvaluationMetrics>,
    /// The model version this iteration trained, for an iteration that trained one.
    pub trained_model_arn: Option<String>,
    /// The metrics of the trained model.
    pub trained_model_metrics: Option<FlywheelModelEvaluationMetrics>,
    /// When the clock owes `TRAINING` -> [`Self::terminal_status`].
    pub terminal_due_at: SystemTime,
    /// The status the iteration ends in, decided by what the start could actually
    /// perform, and revealed by [`Self::settle`] once `terminal_due_at` has passed.
    pub terminal_status: String,
    /// The description that terminal status carries.
    pub terminal_message: Option<String>,
    /// The `ClientRequestToken` the iteration was started under, if any. Held so the
    /// idempotency-index entry can be dropped with the record it points at.
    pub client_request_token: Option<String>,
}

impl FlywheelIteration {
    /// An iteration record as it stands the instant it was started: `TRAINING`, with
    /// no completion time yet, and the instant the clock owes it `terminal_status`.
    pub fn training(
        seq: u64,
        flywheel_arn: String,
        flywheel_iteration_id: String,
        started_at: SystemTime,
        terminal_status: String,
        terminal_message: Option<String>,
    ) -> Self {
        Self {
            seq,
            flywheel_arn,
            flywheel_iteration_id,
            status: "TRAINING".to_string(),
            message: None,
            creation_time: started_at,
            end_time: None,
            evaluated_model_arn: None,
            evaluated_model_metrics: None,
            trained_model_arn: None,
            trained_model_metrics: None,
            terminal_due_at: started_at + FLYWHEEL_ITERATION_TRAINING_SPAN,
            terminal_status,
            terminal_message,
            client_request_token: None,
        }
    }

    /// Whether this iteration has ended, for good or ill: the statuses no clock-owed
    /// change can ever leave.
    pub fn is_terminal(&self) -> bool {
        matches!(self.status.as_str(), "COMPLETED" | "FAILED" | "STOPPED")
    }

    /// Materialise the status change the clock already owed at `now`.
    ///
    /// Called by the reporting operations as well as the mutating ones, exactly as
    /// [`super::Flywheel::settle`] is: the transition was due at `now` whether or not
    /// anybody called, so applying it on read reports the status the iteration
    /// already had rather than advancing it.
    pub fn settle(&mut self, now: SystemTime) {
        if self.status == "TRAINING" && now >= self.terminal_due_at {
            self.status = self.terminal_status.clone();
            self.message = self.terminal_message.clone();
            self.end_time = Some(self.terminal_due_at);
        }
    }

    /// Project this record into the modelled `FlywheelIterationProperties` shape both
    /// iteration-reporting operations answer with.
    pub fn flywheel_iteration_properties(&self) -> FlywheelIterationProperties {
        FlywheelIterationProperties {
            flywheel_arn: Some(self.flywheel_arn.clone()),
            flywheel_iteration_id: Some(self.flywheel_iteration_id.clone()),
            creation_time: Some(::aws_smithy_types::DateTime::from(self.creation_time)),
            end_time: self.end_time.map(::aws_smithy_types::DateTime::from),
            status: Some(self.status.clone()),
            message: self.message.clone(),
            evaluated_model_arn: self.evaluated_model_arn.clone(),
            evaluated_model_metrics: self.evaluated_model_metrics.clone(),
            trained_model_arn: self.trained_model_arn.clone(),
            trained_model_metrics: self.trained_model_metrics.clone(),
            // "EvaluationManifestS3Prefix" names the location the iteration wrote its
            // evaluation manifest to. This emulator writes no manifest, so it reports
            // no location for one: an S3 prefix nothing wrote would name an object no
            // caller can fetch.
            evaluation_manifest_s3_prefix: None,
        }
    }
}

impl ComAmazonawsComprehendComprehend20171127State {
    /// Materialise every flywheel-iteration status change the clock already owed at
    /// `now`.
    ///
    /// The ONE place an iteration's clock-owed change is applied to the STORE, so
    /// every reporting and mutating operation calls it first. The sweep is bounded by
    /// [`MAX_FLYWHEEL_ITERATION_RECORDS`].
    pub fn settle_flywheel_iterations(&mut self, now: SystemTime) {
        for iteration in self.flywheel_iterations.values_mut() {
            iteration.settle(now);
        }
    }

    /// Mint the next iteration start sequence number.
    ///
    /// An iteration's identity is its flywheel's ARN and its own id, so nothing is
    /// hashed here: the counter exists only to give the records a stable start order
    /// for `ListFlywheelIterationHistory` to page on.
    pub fn mint_flywheel_iteration_seq(&mut self) -> u64 {
        self.flywheel_iteration_seq += 1;
        self.flywheel_iteration_seq
    }

    /// The iteration `flywheel_iteration_id` of the flywheel `flywheel_arn` names, or
    /// `None` when this store holds no such iteration.
    pub fn flywheel_iteration(
        &self,
        flywheel_arn: &str,
        flywheel_iteration_id: &str,
    ) -> Option<&FlywheelIteration> {
        self.flywheel_iterations.get(&(
            flywheel_arn.to_string(),
            flywheel_iteration_id.to_string(),
        ))
    }

    /// The iteration of `flywheel_arn` that has not ended yet, if the flywheel is
    /// running one.
    ///
    /// A flywheel runs at most one iteration at a time, which is what
    /// `StartFlywheelIteration` checks before it starts another. Callers settle the
    /// clock-owed changes first, so an iteration the clock has already ended is not
    /// reported as running. Bounded by [`MAX_FLYWHEEL_ITERATION_RECORDS`].
    pub fn running_flywheel_iteration(&self, flywheel_arn: &str) -> Option<&FlywheelIteration> {
        self.flywheel_iterations
            .values()
            .find(|iteration| iteration.flywheel_arn == flywheel_arn && !iteration.is_terminal())
    }

    /// Every iteration of `flywheel_arn`, oldest start first — the order
    /// `ListFlywheelIterationHistory` serves its pages in. Bounded by
    /// [`MAX_FLYWHEEL_ITERATION_RECORDS`].
    pub fn flywheel_iteration_history(&self, flywheel_arn: &str) -> Vec<&FlywheelIteration> {
        let mut history: Vec<&FlywheelIteration> = self
            .flywheel_iterations
            .values()
            .filter(|iteration| iteration.flywheel_arn == flywheel_arn)
            .collect();
        history.sort_by_key(|iteration| iteration.seq);
        history
    }

    /// Drop the idempotency-index entry of an iteration record that has just left the
    /// store — but only while it still points at that record, because a later start
    /// may have taken the same token over.
    fn forget_flywheel_iteration_token(
        &mut self,
        key: &(String, String),
        record: Option<FlywheelIteration>,
    ) {
        if let Some(token) = record.and_then(|iteration| iteration.client_request_token) {
            if self
                .flywheel_iteration_idempotency_tokens
                .get(&token)
                .is_some_and(|indexed| indexed == key)
            {
                self.flywheel_iteration_idempotency_tokens.remove(&token);
            }
        }
    }

    /// Persist an iteration record, index it under its `ClientRequestToken`, and
    /// evict the oldest once the store passes [`MAX_FLYWHEEL_ITERATION_RECORDS`].
    ///
    /// The ONE insertion path for [`Self::flywheel_iterations`], so the bound cannot
    /// be bypassed by a handler. It reclaims a displaced or evicted record's index
    /// entry exactly as [`Self::insert_flywheel`] does, so the index cannot outgrow
    /// the records it points at.
    pub fn insert_flywheel_iteration(&mut self, iteration: FlywheelIteration) {
        let key = (
            iteration.flywheel_arn.clone(),
            iteration.flywheel_iteration_id.clone(),
        );
        let token = iteration.client_request_token.clone();
        let displaced = self.flywheel_iterations.insert(key.clone(), iteration);
        self.forget_flywheel_iteration_token(&key, displaced);
        if let Some(token) = token {
            self.flywheel_iteration_idempotency_tokens.insert(token, key);
        }
        while self.flywheel_iterations.len() > MAX_FLYWHEEL_ITERATION_RECORDS {
            let oldest = self
                .flywheel_iterations
                .iter()
                .min_by_key(|(key, iteration)| (iteration.seq, (*key).clone()))
                .map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { break };
            let evicted = self.flywheel_iterations.remove(&oldest);
            self.forget_flywheel_iteration_token(&oldest, evicted);
        }
    }

    /// Drop every iteration of `flywheel_arn`, for a flywheel that has left the
    /// store.
    ///
    /// A flywheel's iteration history belongs to the flywheel: once the flywheel is
    /// gone there is nothing left for the history to be the history OF, so the
    /// records go with it and the record set cannot outlive what it describes.
    pub fn forget_flywheel_iterations(&mut self, flywheel_arn: &str) {
        let dropped: Vec<(String, String)> = self
            .flywheel_iterations
            .keys()
            .filter(|(arn, _)| arn == flywheel_arn)
            .cloned()
            .collect();
        for key in dropped {
            let record = self.flywheel_iterations.remove(&key);
            self.forget_flywheel_iteration_token(&key, record);
        }
    }
}
