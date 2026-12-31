// SPDX-License-Identifier: CC0-1.0

//! The Amazon Rekognition Custom Labels DATASETS a project holds: the record `CreateDataset`
//! writes, the status the clock owes it, and the two modelled shapes a dataset is reported as.
//!
//! ## The rule this module implements
//!
//! A dataset belongs to ONE project and to one half of that project's data: "to create a
//! training dataset for a project, specify `TRAIN` for the value of `DatasetType`. To create
//! the test dataset for a project, specify `TEST`"
//! (`smithy_query(query="doc",shape="CreateDataset")`). So a project has at most one dataset of
//! each type, which is what makes the `DatasetType` the project's key for one, and a second
//! create of the same half is the `ResourceAlreadyExistsException` that operation models.
//!
//! The dataset's identity is the ARN this service mints, whose form its own member publishes:
//! `project/<ProjectName>/dataset/(train|test)/<version>` (`DatasetArn`'s pattern,
//! `smithy_query(query="operation",operation="CreateDataset")`). The trailing numeric segment is
//! the dataset's creation instant in milliseconds, for the same reason a project ARN's is
//! ([`super::project_arn`]): it is derived from the record this service just wrote and stays
//! that dataset's ARN for as long as the dataset lives.
//!
//! Creating one is ASYNCHRONOUS — "creating a dataset takes a while to complete. Use
//! `DescribeDataset` to check the current status. The dataset created successfully if the value
//! of `Status` is `CREATE_COMPLETE`" — so a created dataset is
//! [`DATASET_STATUS_CREATE_IN_PROGRESS`] and the clock moves it to
//! [`DATASET_STATUS_CREATE_COMPLETE`] one [`DATASET_CREATION_SPAN`] later. The instant is
//! STORED rather than waited for: nothing sleeps, and the status a reader reports is computed
//! from the clock whenever it is asked for.
//!
//! What a dataset HOLDS is [`DatasetContents`] — the entries themselves, in
//! [`super::dataset_entries`] — and what it REPORTS about itself is counted off them rather
//! than invented: the entries of a dataset created from a Ground Truth manifest are the JSON
//! Lines of the object this emulator's own Amazon S3 serves, read by
//! [`super::dataset_source`], and a dataset created with no source at all holds nothing, so
//! every one of its counts is zero.
//!
//! CHANGING what it holds is asynchronous the same way creating it is — "UpdateDatasetEntries
//! returns immediatly, but the dataset update might take a while to complete. Use
//! DescribeDataset to check the current status. The dataset updated successfully if the value
//! of Status is UPDATE_COMPLETE" (`smithy_query(query="doc",shape="UpdateDatasetEntries")`) —
//! so an updated dataset is [`DATASET_STATUS_UPDATE_IN_PROGRESS`] and the clock moves it to
//! [`DATASET_STATUS_UPDATE_COMPLETE`] one [`DATASET_UPDATE_SPAN`] later, off a stored instant
//! that nothing waits for.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ops::types::{DatasetDescription, DatasetMetadata};

/// What a dataset holds, which is the entries themselves: one record for every image the
/// dataset states something about. Re-exported here because it is what a [`Dataset`] carries,
/// while the rule that makes a set of entries a set lives with the entries.
pub use super::dataset_entries::DatasetContents;

/// The two halves of a project's data, from the modelled `DatasetType` enum
/// (`smithy_query(query="shape",shape="DatasetType")`): `[TRAIN, TEST]`.
pub const DATASET_TYPE_TRAIN: &str = "TRAIN";
pub const DATASET_TYPE_TEST: &str = "TEST";

/// Every `DatasetType` a create may ask for, which is what a project keys a dataset by.
pub const DATASET_TYPES: &[&str] = &[DATASET_TYPE_TRAIN, DATASET_TYPE_TEST];

/// The `DatasetStatus` a dataset being created is in, and the one its creation finishes in,
/// from the modelled `DatasetStatus` enum (`smithy_query(query="shape",shape="DatasetStatus")`).
pub const DATASET_STATUS_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
pub const DATASET_STATUS_CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The `DatasetStatus` a dataset being DELETED is in, from the same enum: "deleting a dataset
/// might take while. Use `DescribeDataset` to check the current status. The dataset is still
/// deleting if the value of `Status` is `DELETE_IN_PROGRESS`. If you try to access the dataset
/// after it is deleted, you get a `ResourceNotFoundException` exception"
/// (`smithy_query(query="doc",shape="DeleteDataset")`).
pub const DATASET_STATUS_DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";

/// The `DatasetStatus` a dataset whose entries are being CHANGED is in, and the one such a
/// change finishes in, from the same enum: "UpdateDatasetEntries returns immediatly, but the
/// dataset update might take a while to complete. Use DescribeDataset to check the current
/// status. The dataset updated successfully if the value of Status is UPDATE_COMPLETE"
/// (`smithy_query(query="doc",shape="UpdateDatasetEntries")`).
pub const DATASET_STATUS_UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";
pub const DATASET_STATUS_UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The `DatasetStatusMessageCode` of a dataset operation that went through, from the modelled
/// `DatasetStatusMessageCode` enum (`[SUCCESS, SERVICE_ERROR, CLIENT_ERROR]`).
pub const DATASET_STATUS_MESSAGE_CODE_SUCCESS: &str = "SUCCESS";

/// How long after the create a dataset's creation is complete.
///
/// `CreateDataset` is documented asynchronous — "creating a dataset takes a while to complete"
/// — so a dataset is reported `CREATE_IN_PROGRESS` first and `CREATE_COMPLETE` from this span
/// on. The span is this emulator's own choice of how long "a while" is; it is not zero,
/// because a caller acting straight after the create must still see the transient status the
/// documentation tells it to poll for.
pub const DATASET_CREATION_SPAN: Duration = Duration::from_secs(3);

/// How long after the delete a dataset is gone.
///
/// `DeleteDataset` is documented asynchronous the same way the create is — "deleting a dataset
/// might take while" — so a deleted dataset is reported
/// [`DATASET_STATUS_DELETE_IN_PROGRESS`] and from this span on no reader holds it at all. The
/// span is this emulator's own choice of how long "a while" is, and it matches the create's for
/// the same reason: a caller acting straight after the delete must still see the transient
/// status the documentation tells it to poll for.
pub const DATASET_DELETION_SPAN: Duration = DATASET_CREATION_SPAN;

/// How long after an `UpdateDatasetEntries` the dataset's update is complete.
///
/// The update is documented asynchronous the same way the create is — "the dataset update might
/// take a while to complete" — so an updated dataset is reported
/// [`DATASET_STATUS_UPDATE_IN_PROGRESS`] and [`DATASET_STATUS_UPDATE_COMPLETE`] from this span
/// on. The span is this emulator's own choice of how long "a while" is, and it matches the
/// create's for the same reason: a caller acting straight after the update must still see the
/// transient status the documentation tells it to poll for.
pub const DATASET_UPDATE_SPAN: Duration = DATASET_CREATION_SPAN;

/// How many datasets one project can hold: one per entry of [`DATASET_TYPES`], which is what
/// the create's own documentation says a project has.
pub const MAX_DATASETS_PER_PROJECT: usize = DATASET_TYPES.len();

/// One dataset recorded by `CreateDataset`: which half of its project's data it is, the ARN
/// this service minted for it, when it was created, when the clock finishes creating it, and
/// what it holds.
#[derive(Debug, Clone)]
pub struct Dataset {
    /// `CreateDataset.DatasetType` — the project's key for the dataset.
    pub dataset_type: String,
    /// The `DatasetArn` this service minted; what every operation ON a dataset names it by.
    pub arn: String,
    pub creation_timestamp: SystemTime,
    /// The instant of the last operation that CHANGED this dataset, which is what
    /// `LastUpdatedTimestamp` reports: its creation until an `UpdateDatasetEntries` changes
    /// what it holds.
    pub last_updated_timestamp: SystemTime,
    /// The instant from which this dataset's creation is complete
    /// ([`DATASET_CREATION_SPAN`]). Stored rather than waited for: the status every reader
    /// reports is computed from it against the clock.
    pub created_at: SystemTime,
    /// What the dataset holds, counted off the source it was created from.
    pub contents: DatasetContents,
    /// When the deletion `DeleteDataset` started is complete — the instant from which this
    /// dataset is one the account no longer has — and `None` while no call has asked for one.
    /// The instant is STORED rather than waited for, exactly as [`Self::created_at`] is.
    pub deleting_until: Option<SystemTime>,
    /// When the change `UpdateDatasetEntries` started is complete — the instant from which this
    /// dataset reports [`DATASET_STATUS_UPDATE_COMPLETE`] — and `None` while no call has asked
    /// for one. The instant is STORED rather than waited for, exactly as [`Self::created_at`]
    /// is.
    pub updating_until: Option<SystemTime>,
    /// The tags the create attached to the dataset, and the set the operations that report and
    /// change a resource's tags work on when the ARN they are given is this dataset's.
    pub tags: BTreeMap<String, String>,
}

impl Dataset {
    /// A dataset as `CreateDataset` records it: created now, complete one
    /// [`DATASET_CREATION_SPAN`] later, holding what its source declared and the tags the
    /// create asked for.
    pub fn new(
        dataset_type: String,
        arn: String,
        contents: DatasetContents,
        tags: BTreeMap<String, String>,
        creation_timestamp: SystemTime,
    ) -> Self {
        Self {
            dataset_type,
            arn,
            creation_timestamp,
            last_updated_timestamp: creation_timestamp,
            created_at: creation_timestamp + DATASET_CREATION_SPAN,
            contents,
            deleting_until: None,
            updating_until: None,
            tags,
        }
    }

    /// Record that `UpdateDatasetEntries` changed what this dataset holds at `now`, the change
    /// being complete one [`DATASET_UPDATE_SPAN`] later.
    ///
    /// Unlike a deletion ([`Self::start_deletion`]), each update is an operation of its own:
    /// a second one starts its own transition, so the dataset is reported as updating until the
    /// LAST of them is due, and `LastUpdatedTimestamp` is the instant of that last change.
    pub fn start_update(&mut self, now: SystemTime) {
        self.last_updated_timestamp = now;
        self.updating_until = Some(now + DATASET_UPDATE_SPAN);
    }

    /// Record that the deletion of this dataset started at `now`, due to be complete one
    /// [`DATASET_DELETION_SPAN`] later.
    ///
    /// A dataset already being deleted keeps the instant the first call owed it: asking for a
    /// deletion that is already under way does not postpone it.
    pub fn start_deletion(&mut self, now: SystemTime) {
        self.deleting_until
            .get_or_insert(now + DATASET_DELETION_SPAN);
    }

    /// Whether a deletion of this dataset has been asked for.
    pub fn is_deleting(&self) -> bool {
        self.deleting_until.is_some()
    }

    /// Whether the clock has completed this dataset's deletion by `now`: from that instant the
    /// dataset is one the account no longer has, so no reader reports it and its ARN resolves
    /// to nothing.
    pub fn is_deleted_at(&self, now: SystemTime) -> bool {
        self.deleting_until.is_some_and(|until| now >= until)
    }

    /// This dataset's `DatasetStatus` at `now`: being deleted once a call has asked for its
    /// deletion, still being created until the clock owes its completion, and created from
    /// that instant on. A dataset the clock has finished deleting is reported by nothing, so
    /// no reader sees a status past that instant.
    pub fn status_at(&self, now: SystemTime) -> &'static str {
        if self.is_deleting() {
            DATASET_STATUS_DELETE_IN_PROGRESS
        } else if let Some(until) = self.updating_until {
            // "The status fields Status, StatusMessage, and StatusMessageCode reflect the LAST
            // operation on the dataset" (`smithy_query(query="shape",
            // shape="DatasetDescription")`), and a dataset that has been updated has had one
            // since it was created.
            if now >= until {
                DATASET_STATUS_UPDATE_COMPLETE
            } else {
                DATASET_STATUS_UPDATE_IN_PROGRESS
            }
        } else if now >= self.created_at {
            DATASET_STATUS_CREATE_COMPLETE
        } else {
            DATASET_STATUS_CREATE_IN_PROGRESS
        }
    }

    /// The `StatusMessageCode` the dataset's last operation reports: every operation this
    /// service performs on a dataset either goes through or answers its caller an error, so a
    /// recorded dataset is one whose last operation went through and the code is the success
    /// one.
    pub fn status_message_code(&self) -> &'static str {
        DATASET_STATUS_MESSAGE_CODE_SUCCESS
    }

    /// This dataset as the modelled `DatasetDescription` `DescribeDataset` answers with.
    ///
    /// `LastUpdatedTimestamp` is the instant of the last operation that changed the dataset,
    /// which is its creation until an `UpdateDatasetEntries` changes what it holds.
    pub fn described_at(&self, now: SystemTime) -> DatasetDescription {
        DatasetDescription {
            creation_timestamp: Some(::aws_smithy_types::DateTime::from(self.creation_timestamp)),
            last_updated_timestamp: Some(::aws_smithy_types::DateTime::from(
                self.last_updated_timestamp,
            )),
            status: Some(self.status_at(now).to_string()),
            status_message: None,
            status_message_code: Some(self.status_message_code().to_string()),
            dataset_stats: Some(self.contents.modeled()),
        }
    }

    /// This dataset as the modelled `DatasetMetadata` a `ProjectDescription` carries it as:
    /// the summary of the same record [`Self::described_at`] describes in full.
    pub fn summarised_at(&self, now: SystemTime) -> DatasetMetadata {
        DatasetMetadata {
            creation_timestamp: Some(::aws_smithy_types::DateTime::from(self.creation_timestamp)),
            dataset_type: Some(self.dataset_type.clone()),
            dataset_arn: Some(self.arn.clone()),
            status: Some(self.status_at(now).to_string()),
            status_message: None,
            status_message_code: Some(self.status_message_code().to_string()),
        }
    }
}

/// The ARN of the `dataset_type` dataset of the project named `project_name` in `region`,
/// created at `creation_timestamp`:
/// `arn:aws:rekognition:<region>:<account>:project/<ProjectName>/dataset/(train|test)/<version>`.
///
/// The form is the one `DatasetArn`'s own pattern requires —
/// `project\/[a-zA-Z0-9_.\-]{1,255}\/dataset\/(train|test)\/[0-9]+$`
/// (`smithy_query(query="operation",operation="CreateDataset")`) — so the type segment goes into
/// the path LOWER-CASED, and the trailing numeric segment is the dataset's creation instant in
/// milliseconds.
pub fn dataset_arn(
    region: &str,
    project_name: &str,
    dataset_type: &str,
    creation_timestamp: SystemTime,
) -> String {
    let version = creation_timestamp
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_millis())
        .unwrap_or_default();
    ::engine::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!(
            "project/{project_name}/dataset/{}/{version}",
            dataset_type.to_ascii_lowercase()
        ),
    )
}
