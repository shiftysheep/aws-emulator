// SPDX-License-Identifier: CC0-1.0

//! WHERE the entries of a dataset `CreateDataset` records come from, and why a source cannot
//! be read.
//!
//! ## The rule this module implements
//!
//! A `DatasetSource` names one of two sources, and never both: "to use an Amazon Sagemaker
//! format manifest file, specify the S3 bucket location in the `GroundTruthManifest` field. To
//! create a copy of an existing dataset, specify the Amazon Resource Name (ARN) of an existing
//! dataset in `DatasetArn`. You need to specify a value for `DatasetArn` or
//! `GroundTruthManifest`, but not both. if you supply both values, or if you don't specify any
//! values, an InvalidParameterException exception occurs"
//! (`smithy_query(query="shape",shape="DatasetSource")`). A create that states NO source at all
//! is a different thing from a source that states neither member: the member is optional on the
//! request, and such a create makes an EMPTY dataset.
//!
//! What a source contributes is [`DatasetContents`](super::datasets::DatasetContents), and it is
//! COUNTED off the source rather than assumed:
//!
//! * a MANIFEST is an object of this emulator's own Amazon S3, reached the way every other
//!   object this service reads is ([`super::image_source::s3_client`]), and it is JSON LINES —
//!   "a single update or addition is an entry (JSON Line) that provides information about a
//!   single image" (`smithy_query(query="shape",shape="DatasetChanges")`) — so each line is
//!   read as one entry of the dataset, by the one reading of an entry this service has
//!   ([`super::dataset_entries`]), and the dataset holds the entries that were really there
//!   ([`manifest_contents`]);
//! * a DATASET ARN is another dataset of this account, and a copy of one holds what it holds,
//!   so the contents are that dataset's.
//!
//! An address the object store does not serve is the modelled `InvalidS3ObjectException`, and
//! a `DatasetSource` that states both of its members or neither is
//! `InvalidParameterException`: both are [`UnreadableDatasetSource`] variants, each with
//! exactly one modelled answer, so the handler picks rather than classifies. (A DATASET ARN
//! naming nothing is the handler's own lookup to refuse, that source being another dataset of
//! this store rather than an object of the store this module reads.)

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

use crate::ops::types::DatasetSource;

use super::datasets::DatasetContents;

/// How much of a manifest object this service reads into the process.
///
/// A manifest is read in full to be counted, so how large one may be is bounded — this
/// emulator holds its object store in memory and a manifest no larger than this is one it can
/// count without growing the process without limit. It is this emulator's own ceiling, not an
/// AWS-published one.
pub const MAX_MANIFEST_BYTES: usize = 16 * 1024 * 1024;

/// Why the source a `CreateDataset` named cannot be read. Each variant has exactly one
/// modelled answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnreadableDatasetSource {
    /// The `DatasetSource` states both of its members, or neither: the one case its own
    /// documentation names. Answered with `InvalidParameterException`.
    InvalidSource,
    /// The manifest names an object this emulator's Amazon S3 does not serve, names one
    /// incompletely, or holds more than [`MAX_MANIFEST_BYTES`]. Answered with
    /// `InvalidS3ObjectException`.
    UnreadableObject,
}

/// What ONE manifest object holds, as the lines of it that were read.
///
/// Separate from [`locate_manifest`] so the counting is pure: the S3 read is what can fail,
/// and the reading of what arrived is a function of the bytes alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The object's bucket, as the request named it.
    pub bucket: String,
    /// The object's key, as the request named it.
    pub name: String,
    /// The manifest's own bytes, as the object store served them.
    pub body: Vec<u8>,
}

/// The manifest object `source` names, once this emulator's Amazon S3 has served it.
///
/// `None` is a source that names no manifest at all, which is the DATASET-ARN source or no
/// source: those have nothing to read out of the object store.
pub async fn locate_manifest(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    source: &DatasetSource,
) -> Result<Option<Manifest>, UnreadableDatasetSource> {
    let manifest = match (source.ground_truth_manifest.as_ref(), source.dataset_arn.as_deref()) {
        // Both members, or neither: the one case the shape's own documentation refuses.
        (Some(_), Some(_)) | (None, None) => {
            return Err(UnreadableDatasetSource::InvalidSource)
        }
        (None, Some(_)) => return Ok(None),
        (Some(manifest), None) => manifest,
    };
    let Some(object) = manifest.s3_object.as_ref() else {
        return Err(UnreadableDatasetSource::UnreadableObject);
    };
    // An S3 object is identified by its bucket and its key: without both there is no object to
    // read, and nothing was read, so this is the same refusal as an address the store does not
    // serve — exactly as the image and the video paths beside this one classify it.
    let (Some(bucket), Some(name)) = (
        object.bucket.as_deref().filter(|value| !value.is_empty()),
        object.name.as_deref().filter(|value| !value.is_empty()),
    ) else {
        return Err(UnreadableDatasetSource::UnreadableObject);
    };
    let region = super::request_region(ctx.parts());
    let read = super::image_source::s3_client(ctx, &region)
        .get_object()
        .bucket(bucket)
        .key(name)
        .set_version_id(object.version.clone())
        .send()
        .await;
    let read = match read {
        Ok(read) => read,
        Err(error) => {
            if !super::image_source::store_denies_object(error.code()) {
                // Not the store reporting an object it does not serve but this emulator
                // failing to ask its own object store — worth a warning, because a deployment
                // with no Amazon S3 mounted to ask is one where no manifest is ever readable.
                // The caller's own values are rendered in their escaped `Debug` form, so a
                // bucket or key carrying a newline cannot forge a log line.
                ::tracing::warn!(
                    bucket = ?bucket,
                    key = ?name,
                    code = ?error.code(),
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "a dataset manifest could not be read from the emulator's Amazon S3"
                );
            }
            return Err(UnreadableDatasetSource::UnreadableObject);
        }
    };
    // The ceiling, against what the store SAYS the object holds, before any of it is read into
    // this process.
    if read
        .content_length()
        .and_then(|length| usize::try_from(length).ok())
        .is_some_and(|declared| declared > MAX_MANIFEST_BYTES)
    {
        return Err(UnreadableDatasetSource::UnreadableObject);
    }
    let body = match read.body.collect().await {
        Ok(body) => body.into_bytes(),
        // The store answered, but the body did not arrive: nothing of the manifest is here.
        Err(error) => {
            ::tracing::warn!(
                bucket = ?bucket,
                key = ?name,
                error = %error,
                "a dataset manifest's bytes did not arrive from the emulator's Amazon S3"
            );
            return Err(UnreadableDatasetSource::UnreadableObject);
        }
    };
    if body.len() > MAX_MANIFEST_BYTES {
        return Err(UnreadableDatasetSource::UnreadableObject);
    }
    Ok(Some(Manifest {
        bucket: bucket.to_string(),
        name: name.to_string(),
        body: body.to_vec(),
    }))
}

/// What the entries of `manifest` leave the dataset holding: one entry per non-blank JSON
/// Line, read the one way this service reads an entry
/// ([`DatasetContents::of_lines`](super::dataset_entries::DatasetContents::of_lines)), so a
/// manifest and the `Changes` of an update say the same thing about the same line.
///
/// Nothing here reads the IMAGE an entry names: an entry is a statement about an image, and
/// what this keeps is the statements.
pub fn manifest_contents(manifest: &Manifest) -> DatasetContents {
    DatasetContents::of_lines(&String::from_utf8_lossy(&manifest.body))
}
