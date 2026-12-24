// SPDX-License-Identifier: CC0-1.0

//! The flywheel records this service persists, and the one place each of their
//! clock-owed changes is materialised.
//!
//! A flywheel is the resource `CreateFlywheel` persists, keyed by the
//! `FlywheelArn` it mints — the name every other flywheel operation addresses it by
//! — and [`Flywheel::flywheel_properties`] is the ONE place it is projected into the
//! modelled `FlywheelProperties` shape the reporting operations return, exactly as
//! [`super::Endpoint::endpoint_properties`] is for an endpoint.
//! [`Flywheel::flywheel_summary`] is the matching projection into the shorter
//! `FlywheelSummary` shape a listing answers with, so both reports read the same
//! record rather than two copies of it.
//! [`Flywheel::settle`] is the ONE place its clock-owed `FlywheelStatus` change is
//! applied to a record, and
//! [`super::ComAmazonawsComprehendComprehend20171127State::settle_flywheels`] the ONE
//! place that sweep is applied to the store — including the removal a completed
//! deletion owes, which takes the flywheel's iteration history
//! ([`super::FlywheelIteration`]) and its datasets ([`super::Dataset`]) with it.
//!
//! The record set is bounded by [`MAX_FLYWHEEL_RECORDS`], enforced by the ONE
//! insertion path,
//! [`super::ComAmazonawsComprehendComprehend20171127State::insert_flywheel`], with
//! oldest-first eviction, and the idempotency index cannot outgrow it because an
//! entry is dropped together with the record it points at.

use std::time::{Duration, SystemTime};

use crate::ops::types::{DataSecurityConfig, FlywheelProperties, FlywheelSummary, TaskConfig};

use super::*;

/// How long a freshly created flywheel stays `CREATING` before the clock owes it
/// `ACTIVE`.
///
/// One [`LIFECYCLE_PHASE_SPAN`], so a caller that reads the flywheel straight back
/// still observes `CREATING` — the status Amazon Comprehend returns a new flywheel
/// in — rather than only its settled status.
pub const FLYWHEEL_CREATING_SPAN: Duration = LIFECYCLE_PHASE_SPAN;

/// How long a flywheel a caller has deleted stays `DELETING` before the clock owes
/// its removal from the store.
///
/// One [`LIFECYCLE_PHASE_SPAN`], so a caller that deletes a flywheel and reads it
/// back still observes `DELETING` — the status the asynchronous deletion puts it in —
/// before the flywheel stops resolving at all.
pub const FLYWHEEL_DELETING_SPAN: Duration = LIFECYCLE_PHASE_SPAN;

/// The most flywheel records this emulator retains.
///
/// The EMULATOR's bound, for the same reason as [`MAX_ENDPOINT_RECORDS`]: the oldest
/// record is evicted once the store passes it, so no sequence of requests can grow
/// this store without limit. AWS's own per-account flywheel quota is adjustable and
/// is not emulated as a refusal here, so creating a flywheel is never refused for
/// this bound; only the record set is trimmed. The bound also caps the lock-held
/// `settle` sweep a reporting operation performs.
pub const MAX_FLYWHEEL_RECORDS: usize = 1000;

/// The ARN a flywheel carries, stated once here.
///
/// The form the modelled `ComprehendFlywheelArn` pattern requires:
/// `arn:aws:comprehend:<region>:<account>:flywheel/<name>`, so the name the caller
/// chose is what the ARN — and therefore the flywheel's identity within an account
/// and Region — is built from.
pub fn flywheel_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn("comprehend", region, &format!("flywheel/{name}"))
}

/// The `ModelType` of the custom model `model_arn` names, or `None` when that ARN
/// names no Comprehend custom model.
///
/// The modelled `ComprehendModelArn` pattern admits exactly two resource types, and
/// the `ModelType` enum names exactly the two matching model types: a flywheel that
/// starts from an existing model has that model's own type, which is why a create
/// that names an `ActiveModelArn` needs no `ModelType` of its own.
pub fn model_type_of(model_arn: &str) -> Option<&'static str> {
    let resource = model_arn.split(':').nth(5)?;
    match resource.split('/').next()? {
        "document-classifier" => Some("DOCUMENT_CLASSIFIER"),
        "entity-recognizer" => Some("ENTITY_RECOGNIZER"),
        _ => None,
    }
}

/// The data lake location a flywheel reports for the S3 location its create named.
///
/// `DataLakeS3Uri` names the FOLDER Amazon Comprehend creates the data lake at — "you
/// can specify a new S3 bucket or a new folder of an existing S3 bucket. The flywheel
/// creates the data lake at this location" — and a folder in Amazon S3 is a key
/// prefix, so the location is reported as one: the requested URI with the single
/// trailing separator that makes it a prefix, whether or not the request wrote it.
/// Everything the data lake holds is then under the location the flywheel reports.
pub fn data_lake_location(requested: &str) -> String {
    if requested.ends_with('/') {
        requested.to_string()
    } else {
        format!("{requested}/")
    }
}

/// One persisted flywheel.
///
/// Every member is a value `CreateFlywheel` was called with, or a value this service
/// minted or derived for it — never anything a later `Describe`/`List` request
/// supplied.
#[derive(Debug, Clone)]
pub struct Flywheel {
    /// Creation order within the service, the stable key a listing pages on.
    pub seq: u64,
    /// The flywheel's ARN, as [`flywheel_arn`] renders it.
    pub flywheel_arn: String,
    /// `FlywheelName`, the suffix of the ARN. Not a member of `FlywheelProperties`:
    /// the ARN carries it.
    pub flywheel_name: String,
    /// One of `crate::ops::types::FLYWHEEL_STATUS_VALUES`.
    pub status: String,
    pub message: Option<String>,
    /// The ARN of the model version the flywheel starts from, for a flywheel created
    /// with one. A flywheel created for a NEW model has no active model version
    /// until one of its iterations trains one.
    pub active_model_arn: Option<String>,
    pub data_access_role_arn: String,
    /// The S3 location of the flywheel's data lake, as the create named it.
    pub data_lake_s3_uri: String,
    pub task_config: Option<TaskConfig>,
    pub data_security_config: Option<DataSecurityConfig>,
    /// The model type the flywheel trains: the `ModelType` the create set, or the
    /// type of the active model it started from ([`model_type_of`]).
    pub model_type: Option<String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// When the clock owes `CREATING` -> `ACTIVE`.
    pub active_due_at: SystemTime,
    /// When the clock owes this record's removal, for a flywheel a caller has
    /// deleted.
    pub removal_due_at: Option<SystemTime>,
    /// The id of the most recent iteration `StartFlywheelIteration` ran, for a
    /// flywheel that has run one.
    pub latest_flywheel_iteration: Option<String>,
    pub tags: Vec<Tag>,
    /// The `ClientRequestToken` the flywheel was created under, if any. Held so the
    /// idempotency-index entry can be dropped with the record it points at.
    pub client_request_token: Option<String>,
}

impl Flywheel {
    /// A flywheel record as it stands the instant it was created: `CREATING`, with
    /// no iteration run yet, and the instant the clock owes it `ACTIVE`.
    pub fn creating(
        seq: u64,
        flywheel_arn: String,
        flywheel_name: String,
        data_access_role_arn: String,
        data_lake_s3_uri: String,
        created_at: SystemTime,
    ) -> Self {
        Self {
            seq,
            flywheel_arn,
            flywheel_name,
            status: "CREATING".to_string(),
            message: None,
            active_model_arn: None,
            data_access_role_arn,
            data_lake_s3_uri,
            task_config: None,
            data_security_config: None,
            model_type: None,
            creation_time: created_at,
            last_modified_time: created_at,
            active_due_at: created_at + FLYWHEEL_CREATING_SPAN,
            removal_due_at: None,
            latest_flywheel_iteration: None,
            tags: Vec::new(),
            client_request_token: None,
        }
    }

    /// Materialise the status change the clock already owed at `now`.
    ///
    /// Called by the reporting operations as well as the mutating ones, exactly as
    /// [`super::Endpoint::settle`] is: the transition was due at `now` whether or not
    /// anybody called, so applying it on read reports the status the flywheel
    /// already had rather than advancing it.
    pub fn settle(&mut self, now: SystemTime) {
        if self.status == "CREATING" && now >= self.active_due_at {
            self.status = "ACTIVE".to_string();
            self.last_modified_time = self.active_due_at;
        }
    }

    /// Record that a caller asked for this flywheel to be deleted: it goes `DELETING`
    /// now and the record is removed once the clock owes it, which
    /// [`ComAmazonawsComprehendComprehend20171127State::settle_flywheels`]
    /// materialises — the asynchronous deletion `DeleteFlywheel` performs.
    pub fn request_deletion(&mut self, now: SystemTime) {
        self.status = "DELETING".to_string();
        self.last_modified_time = now;
        self.removal_due_at = Some(now + FLYWHEEL_DELETING_SPAN);
    }

    /// Project this record into the modelled `FlywheelProperties` shape every
    /// flywheel-reporting operation answers with.
    pub fn flywheel_properties(&self) -> FlywheelProperties {
        FlywheelProperties {
            flywheel_arn: Some(self.flywheel_arn.clone()),
            active_model_arn: self.active_model_arn.clone(),
            data_access_role_arn: Some(self.data_access_role_arn.clone()),
            task_config: self.task_config.clone(),
            data_lake_s3_uri: Some(self.data_lake_s3_uri.clone()),
            data_security_config: self.data_security_config.clone(),
            status: Some(self.status.clone()),
            model_type: self.model_type.clone(),
            message: self.message.clone(),
            creation_time: Some(::aws_smithy_types::DateTime::from(self.creation_time)),
            last_modified_time: Some(::aws_smithy_types::DateTime::from(self.last_modified_time)),
            latest_flywheel_iteration: self.latest_flywheel_iteration.clone(),
        }
    }

    /// Project this record into the modelled `FlywheelSummary` shape a flywheel
    /// LISTING answers with.
    ///
    /// The summary is the properties block without the members that describe the
    /// flywheel's configuration rather than its state — `DataAccessRoleArn`,
    /// `TaskConfig` and `DataSecurityConfig` are not members of `FlywheelSummary` —
    /// so every member it does declare is read from the same record
    /// [`Self::flywheel_properties`] reads.
    pub fn flywheel_summary(&self) -> FlywheelSummary {
        FlywheelSummary {
            flywheel_arn: Some(self.flywheel_arn.clone()),
            active_model_arn: self.active_model_arn.clone(),
            data_lake_s3_uri: Some(self.data_lake_s3_uri.clone()),
            status: Some(self.status.clone()),
            model_type: self.model_type.clone(),
            message: self.message.clone(),
            creation_time: Some(::aws_smithy_types::DateTime::from(self.creation_time)),
            last_modified_time: Some(::aws_smithy_types::DateTime::from(self.last_modified_time)),
            latest_flywheel_iteration: self.latest_flywheel_iteration.clone(),
        }
    }
}

impl ComAmazonawsComprehendComprehend20171127State {
    /// Materialise every flywheel change the clock already owed at `now`: each
    /// record's own status transition, and the removal of a record whose `DELETING`
    /// span has elapsed, together with the iteration history
    /// ([`super::FlywheelIteration`]) and the datasets ([`super::Dataset`]) that
    /// belonged to it.
    ///
    /// The ONE place a flywheel's clock-owed change is applied to the STORE, so every
    /// reporting and mutating operation calls it first. The sweep is bounded by
    /// [`MAX_FLYWHEEL_RECORDS`].
    pub fn settle_flywheels(&mut self, now: SystemTime) {
        for flywheel in self.flywheels.values_mut() {
            flywheel.settle(now);
        }
        let removed: Vec<String> = self
            .flywheels
            .iter()
            .filter(|(_, flywheel)| flywheel.removal_due_at.is_some_and(|due| now >= due))
            .map(|(arn, _)| arn.clone())
            .collect();
        for arn in removed {
            let dropped = self.flywheels.remove(&arn);
            self.forget_flywheel_token(&arn, dropped);
            self.forget_flywheel_iterations(&arn);
            self.forget_datasets(&arn);
        }
    }

    /// Mint the next flywheel creation sequence number.
    ///
    /// A flywheel's identity is its ARN (the name the caller chose), so nothing is
    /// hashed here: the counter exists only to give the records a stable creation
    /// order.
    pub fn mint_flywheel_seq(&mut self) -> u64 {
        self.flywheel_seq += 1;
        self.flywheel_seq
    }

    /// Drop the idempotency-index entry of a flywheel record that has just left the
    /// store — but only while it still points at that record, because a later
    /// creation may have taken the same token over.
    fn forget_flywheel_token(&mut self, arn: &str, record: Option<Flywheel>) {
        if let Some(token) = record.and_then(|flywheel| flywheel.client_request_token) {
            if self
                .flywheel_idempotency_tokens
                .get(&token)
                .is_some_and(|indexed| indexed == arn)
            {
                self.flywheel_idempotency_tokens.remove(&token);
            }
        }
    }

    /// Persist a flywheel record, index it under its `ClientRequestToken`, and evict
    /// the oldest once the store passes [`MAX_FLYWHEEL_RECORDS`].
    ///
    /// The ONE insertion path for [`Self::flywheels`], so the bound cannot be
    /// bypassed by a handler. It reclaims a displaced or evicted record's index entry
    /// exactly as [`Self::insert_endpoint`] does, so the index cannot outgrow the
    /// records it points at.
    pub fn insert_flywheel(&mut self, flywheel: Flywheel) {
        let arn = flywheel.flywheel_arn.clone();
        let token = flywheel.client_request_token.clone();
        let displaced = self.flywheels.insert(arn.clone(), flywheel);
        self.forget_flywheel_token(&arn, displaced);
        if let Some(token) = token {
            self.flywheel_idempotency_tokens.insert(token, arn);
        }
        while self.flywheels.len() > MAX_FLYWHEEL_RECORDS {
            let oldest = self
                .flywheels
                .iter()
                .min_by(|(left_arn, left), (right_arn, right)| {
                    (left.seq, left_arn.as_str()).cmp(&(right.seq, right_arn.as_str()))
                })
                .map(|(arn, _)| arn.clone());
            let Some(oldest) = oldest else { break };
            let evicted = self.flywheels.remove(&oldest);
            self.forget_flywheel_token(&oldest, evicted);
            self.forget_flywheel_iterations(&oldest);
            self.forget_datasets(&oldest);
        }
    }
}
