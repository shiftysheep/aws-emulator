// SPDX-License-Identifier: CC0-1.0

//! The dataset records this service persists, and the one place each of their
//! clock-owed changes is materialised.
//!
//! A dataset is what `CreateDataset` persists for one flywheel, keyed by the
//! `DatasetArn` the create mints from the flywheel's own ARN and the name the request
//! chose, and [`Dataset::dataset_properties`] is the ONE place it is projected into
//! the modelled `DatasetProperties` shape `DescribeDataset` and `ListDatasets` both
//! answer with, exactly as [`super::Flywheel::flywheel_properties`] is for the
//! flywheel itself. [`Dataset::settle`] is the ONE place a dataset's clock-owed
//! `DatasetStatus` change is applied to a record, and
//! [`super::ComAmazonawsComprehendComprehend20171127State::settle_datasets`] the ONE
//! place that sweep is applied to the store.
//!
//! ## What a dataset's terminal status says
//!
//! A dataset's terminal status is never assumed: the record carries the outcome the
//! `CreateDataset` handler's ingestion could actually reach — `COMPLETED` with the
//! documents it really read and copied into the flywheel's data lake, `FAILED` with
//! the reason when it could not — and [`Dataset::settle`] reveals it once the clock
//! owes the transition, exactly as [`super::FlywheelIteration`] holds what a
//! flywheel iteration's run reported. A dataset whose ingestion has not reported yet
//! stays `CREATING`, because it is still being created.
//!
//! ## Bounds
//!
//! The record set is bounded by [`MAX_DATASET_RECORDS`], enforced by the ONE
//! insertion path,
//! [`super::ComAmazonawsComprehendComprehend20171127State::insert_dataset`], with
//! oldest-first eviction, and a dataset record leaves the store with the flywheel it
//! belongs to, so the datasets cannot outlive the flywheel whose data they are. The
//! bound also caps the lock-held `settle` sweep and the selection `ListDatasets`
//! performs.
//!
//! One ingestion's own work is bounded by [`MAX_DATASET_SOURCES`] locations and
//! [`MAX_DATASET_OBJECTS`] objects across all of them, beside the per-location object
//! count and the shared byte budget `crate::state`'s input-reading path already
//! enforces, so no request can drive an unbounded number of round trips.

use std::time::{Duration, SystemTime};

use crate::ops::types::DatasetProperties;

use super::*;

/// How long a freshly created dataset stays `CREATING` before the clock owes it its
/// terminal status.
///
/// One [`LIFECYCLE_PHASE_SPAN`], so a caller that reads the dataset straight back
/// still observes `CREATING` — "While the system creates the dataset, the status is
/// `CREATING`", as `DatasetProperties$Status` puts it — rather than only the status
/// the ingestion ended in.
pub const DATASET_CREATING_SPAN: Duration = LIFECYCLE_PHASE_SPAN;

/// The most dataset records this emulator retains.
///
/// The EMULATOR's bound, for the same reason as [`MAX_FLYWHEEL_RECORDS`]: the oldest
/// record is evicted once the store passes it, so no sequence of requests can grow
/// this store without limit. AWS's own per-account dataset quota is adjustable and is
/// not emulated as a refusal here, so creating a dataset is never refused for this
/// bound; only the record set is trimmed.
pub const MAX_DATASET_RECORDS: usize = 1000;

/// The most Amazon S3 locations one dataset's ingestion reads from.
///
/// The EMULATOR's bound on the FAN-OUT of one request: a dataset is described by a
/// caller-chosen list of locations (`AugmentedManifests` declares no `@length`), and
/// each location costs a listing of its own before a single byte is read, so the
/// number of locations is capped here as [`MAX_INPUT_OBJECTS`] caps the objects within
/// one of them. An ingestion whose request names more reports the bound it hit rather
/// than performing the work.
pub const MAX_DATASET_SOURCES: usize = 32;

/// The most objects one dataset's ingestion reads and copies, across every location it
/// reads from.
///
/// The EMULATOR's bound on the WORK one request can drive: the per-location object
/// count and the shared byte budget bound each location and the bytes read, but an
/// empty object costs no bytes, so the total number of object fetches and data lake
/// writes is capped here too. One ingestion therefore costs at most
/// [`MAX_DATASET_SOURCES`] listings and this many fetch-and-store round trips,
/// whatever the request names.
pub const MAX_DATASET_OBJECTS: usize = MAX_INPUT_OBJECTS;

/// The dataset purpose a create that names no `DatasetType` leaves the dataset with.
///
/// Comprehend states the default for the purpose of data handed to a model in
/// `AugmentedManifestsListItem$Split`: "The purpose of the data you've provided in
/// the augmented manifest. You can either train or test this data. If you don't
/// specify, the default is train." `DatasetType` names that same purpose for a whole
/// dataset — "You can specify that the data in a dataset is for training the model or
/// for testing the model" — so a dataset whose purpose the request left unsaid is
/// training data.
pub const DEFAULT_DATASET_TYPE: &str = "TRAIN";

/// The ARN a dataset of the flywheel `flywheel_arn` carries, stated once here.
///
/// The form the modelled `ComprehendDatasetArn` pattern requires: the flywheel's own
/// ARN followed by `/dataset/<name>`, so a dataset's identity is its name WITHIN its
/// flywheel — which is what makes the same name free on another flywheel and taken on
/// this one.
pub fn dataset_arn(flywheel_arn: &str, dataset_name: &str) -> String {
    format!("{flywheel_arn}/dataset/{dataset_name}")
}

/// Where in a flywheel's data lake the dataset `dataset_name` is stored.
///
/// `DataLakeS3Uri` names the folder the flywheel creates its data lake at
/// ([`data_lake_location`] renders that folder's own prefix), and a dataset is one of
/// the things the data lake holds, under its own name: the location is a key prefix,
/// so everything copied in for this dataset is under the one location the dataset
/// reports.
pub fn dataset_data_lake_location(data_lake_s3_uri: &str, dataset_name: &str) -> String {
    format!(
        "{}datasets/{dataset_name}/",
        data_lake_location(data_lake_s3_uri)
    )
}

/// What one dataset's ingestion reported: the status the dataset ends in and what it
/// took in.
///
/// The dataset's counterpart of [`ClassifierTrainingOutcome`], and there for the same
/// reason: a status is reported only for work this emulator really performed, so
/// `COMPLETED` is reachable only with the documents it actually read and the data
/// lake location it actually wrote them to.
#[derive(Debug, Clone)]
pub struct DatasetIngestion {
    /// One of `crate::ops::types::DATASET_STATUS_VALUES`.
    pub status: String,
    pub message: Option<String>,
    /// "The number of documents in the dataset", as the ingestion counted them;
    /// `None` for an ingestion that took no document in.
    pub number_of_documents: Option<i64>,
    /// The data lake location the ingestion wrote the dataset's documents to; `None`
    /// when it wrote none, because a location nothing was stored at is not where the
    /// dataset is stored.
    pub dataset_s3_uri: Option<String>,
}

impl DatasetIngestion {
    /// The outcome of an ingestion that read `number_of_documents` documents and
    /// copied them into the data lake at `dataset_s3_uri`.
    pub fn ingested(number_of_documents: i64, dataset_s3_uri: String) -> Self {
        Self {
            status: "COMPLETED".to_string(),
            message: None,
            number_of_documents: Some(number_of_documents),
            dataset_s3_uri: Some(dataset_s3_uri),
        }
    }

    /// The outcome of an ingestion that could not be carried out, carrying the reason
    /// it could not: the dataset FAILED, and reports no document count and no data
    /// lake location, because nothing was taken in.
    pub fn failed(reason: impl Into<String>) -> Self {
        Self {
            status: "FAILED".to_string(),
            message: Some(reason.into()),
            number_of_documents: None,
            dataset_s3_uri: None,
        }
    }
}

/// One persisted dataset.
///
/// Every member is a value `CreateDataset` was called with, or a value this service
/// minted or its ingestion derived — never anything a later `Describe`/`List` request
/// supplied.
#[derive(Debug, Clone)]
pub struct Dataset {
    /// Creation order within the service, the stable key a listing pages on.
    pub seq: u64,
    /// The dataset's ARN, as [`dataset_arn`] renders it.
    pub dataset_arn: String,
    /// The ARN of the flywheel this dataset belongs to.
    pub flywheel_arn: String,
    pub dataset_name: String,
    /// One of `crate::ops::types::DATASET_TYPE_VALUES`.
    pub dataset_type: String,
    pub description: Option<String>,
    /// One of `crate::ops::types::DATASET_STATUS_VALUES`.
    pub status: String,
    pub message: Option<String>,
    /// Where the dataset is stored in the flywheel's data lake, once its ingestion
    /// has stored it there.
    pub dataset_s3_uri: Option<String>,
    pub number_of_documents: Option<i64>,
    pub creation_time: SystemTime,
    /// "Time when the data from the dataset becomes available in the data lake" — set
    /// once the dataset has reached a terminal status, and absent while it is still
    /// being created.
    pub end_time: Option<SystemTime>,
    /// When the clock owes `CREATING` -> the status the ingestion reported.
    pub terminal_due_at: SystemTime,
    /// What this dataset's ingestion reported, until the clock reveals it. `None`
    /// while the ingestion is still running, and `None` again once [`Self::settle`]
    /// has taken the outcome onto the record.
    pub ingestion_outcome: Option<DatasetIngestion>,
    pub tags: Vec<Tag>,
    /// The `ClientRequestToken` the dataset was created under, if any. Held so the
    /// idempotency-index entry can be dropped with the record it points at.
    pub client_request_token: Option<String>,
}

impl Dataset {
    /// A dataset record as it stands the instant it was created: `CREATING`, with
    /// nothing ingested yet, and the instant the clock owes it the status its
    /// ingestion will report.
    pub fn creating(
        seq: u64,
        dataset_arn: String,
        flywheel_arn: String,
        dataset_name: String,
        dataset_type: String,
        created_at: SystemTime,
    ) -> Self {
        Self {
            seq,
            dataset_arn,
            flywheel_arn,
            dataset_name,
            dataset_type,
            description: None,
            status: "CREATING".to_string(),
            message: None,
            dataset_s3_uri: None,
            number_of_documents: None,
            creation_time: created_at,
            end_time: None,
            terminal_due_at: created_at + DATASET_CREATING_SPAN,
            ingestion_outcome: None,
            tags: Vec::new(),
            client_request_token: None,
        }
    }

    /// Whether this dataset has finished being created, for good or ill: the statuses
    /// no clock-owed change can ever leave.
    pub fn is_terminal(&self) -> bool {
        matches!(self.status.as_str(), "COMPLETED" | "FAILED")
    }

    /// Record what this dataset's ingestion reported, as of the instant `now` it
    /// reported it.
    ///
    /// The dataset's counterpart of
    /// [`DocumentClassifier::record_training_outcome`], and owed for the same reason:
    /// an ingestion that took longer than [`DATASET_CREATING_SPAN`] was `CREATING`
    /// the whole time it ran, so the instant the remaining transition is owed at is
    /// carried forward from the report rather than left in the past. That is what
    /// keeps `CREATING` OBSERVABLE to a caller polling after the creation returns.
    pub fn record_ingestion_outcome(&mut self, outcome: DatasetIngestion, now: SystemTime) {
        self.ingestion_outcome = Some(outcome);
        let earliest_terminal = now + DATASET_CREATING_SPAN;
        if self.terminal_due_at < earliest_terminal {
            self.terminal_due_at = earliest_terminal;
        }
    }

    /// Materialise the status change the clock already owed at `now`.
    ///
    /// Called by the reporting operations as well as the mutating ones, exactly as
    /// [`super::Flywheel::settle`] is: the transition was due at `now` whether or not
    /// anybody called, so applying it on read reports the status the dataset already
    /// had rather than advancing it. A dataset whose ingestion has not reported yet
    /// stays `CREATING`: no status is ever reported for work nothing performed.
    pub fn settle(&mut self, now: SystemTime) {
        if self.status == "CREATING" && now >= self.terminal_due_at {
            if let Some(outcome) = self.ingestion_outcome.take() {
                self.status = outcome.status;
                self.message = outcome.message;
                self.number_of_documents = outcome.number_of_documents;
                self.dataset_s3_uri = outcome.dataset_s3_uri;
                self.end_time = Some(self.terminal_due_at);
            }
        }
    }

    /// Project this record into the modelled `DatasetProperties` shape both
    /// dataset-reporting operations answer with.
    pub fn dataset_properties(&self) -> DatasetProperties {
        DatasetProperties {
            dataset_arn: Some(self.dataset_arn.clone()),
            dataset_name: Some(self.dataset_name.clone()),
            dataset_type: Some(self.dataset_type.clone()),
            dataset_s3_uri: self.dataset_s3_uri.clone(),
            description: self.description.clone(),
            status: Some(self.status.clone()),
            message: self.message.clone(),
            number_of_documents: self.number_of_documents,
            creation_time: Some(::aws_smithy_types::DateTime::from(self.creation_time)),
            end_time: self.end_time.map(::aws_smithy_types::DateTime::from),
        }
    }
}

impl ComAmazonawsComprehendComprehend20171127State {
    /// Materialise every dataset status change the clock already owed at `now`.
    ///
    /// The ONE place a dataset's clock-owed change is applied to the STORE, so every
    /// reporting and mutating operation calls it first. The sweep is bounded by
    /// [`MAX_DATASET_RECORDS`].
    pub fn settle_datasets(&mut self, now: SystemTime) {
        for dataset in self.datasets.values_mut() {
            dataset.settle(now);
        }
    }

    /// Mint the next dataset creation sequence number.
    ///
    /// A dataset's identity is its ARN (its flywheel's ARN and the name the caller
    /// chose), so nothing is hashed here: the counter exists only to give the records
    /// a stable creation order for `ListDatasets` to page on.
    pub fn mint_dataset_seq(&mut self) -> u64 {
        self.dataset_seq += 1;
        self.dataset_seq
    }

    /// Every dataset of `flywheel_arn`, oldest creation first. Bounded by
    /// [`MAX_DATASET_RECORDS`].
    pub fn datasets_of(&self, flywheel_arn: &str) -> Vec<&Dataset> {
        let mut datasets: Vec<&Dataset> = self
            .datasets
            .values()
            .filter(|dataset| dataset.flywheel_arn == flywheel_arn)
            .collect();
        datasets.sort_by_key(|dataset| dataset.seq);
        datasets
    }

    /// Drop the idempotency-index entry of a dataset record that has just left the
    /// store — but only while it still points at that record, because a later
    /// creation may have taken the same token over.
    fn forget_dataset_token(&mut self, arn: &str, record: Option<Dataset>) {
        if let Some(token) = record.and_then(|dataset| dataset.client_request_token) {
            if self
                .dataset_idempotency_tokens
                .get(&token)
                .is_some_and(|indexed| indexed == arn)
            {
                self.dataset_idempotency_tokens.remove(&token);
            }
        }
    }

    /// Persist a dataset record, index it under its `ClientRequestToken`, and evict
    /// the oldest once the store passes [`MAX_DATASET_RECORDS`].
    ///
    /// The ONE insertion path for [`Self::datasets`], so the bound cannot be bypassed
    /// by a handler. It reclaims a displaced or evicted record's index entry exactly
    /// as [`Self::insert_flywheel`] does, so the index cannot outgrow the records it
    /// points at.
    pub fn insert_dataset(&mut self, dataset: Dataset) {
        let arn = dataset.dataset_arn.clone();
        let token = dataset.client_request_token.clone();
        let displaced = self.datasets.insert(arn.clone(), dataset);
        self.forget_dataset_token(&arn, displaced);
        if let Some(token) = token {
            self.dataset_idempotency_tokens.insert(token, arn);
        }
        while self.datasets.len() > MAX_DATASET_RECORDS {
            let oldest = self
                .datasets
                .iter()
                .min_by(|(left_arn, left), (right_arn, right)| {
                    (left.seq, left_arn.as_str()).cmp(&(right.seq, right_arn.as_str()))
                })
                .map(|(arn, _)| arn.clone());
            let Some(oldest) = oldest else { break };
            let evicted = self.datasets.remove(&oldest);
            self.forget_dataset_token(&oldest, evicted);
        }
    }

    /// Drop every dataset of `flywheel_arn`, for a flywheel that has left the store.
    ///
    /// A flywheel's datasets belong to the flywheel: once the flywheel is gone there
    /// is nothing left for the datasets to be the data OF, so the records go with it
    /// and the record set cannot outlive what it describes — exactly as
    /// [`Self::forget_flywheel_iterations`] takes the iteration history with it.
    pub fn forget_datasets(&mut self, flywheel_arn: &str) {
        let dropped: Vec<String> = self
            .datasets
            .iter()
            .filter(|(_, dataset)| dataset.flywheel_arn == flywheel_arn)
            .map(|(arn, _)| arn.clone())
            .collect();
        for arn in dropped {
            let record = self.datasets.remove(&arn);
            self.forget_dataset_token(&arn, record);
        }
    }
}
