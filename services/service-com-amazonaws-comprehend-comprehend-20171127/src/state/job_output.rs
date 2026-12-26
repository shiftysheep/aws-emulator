// SPDX-License-Identifier: CC0-1.0

//! What an asynchronous analysis job leaves in the location `OutputDataConfig` names,
//! and what a stop takes back out of it.
//!
//! An analysis job's output belongs to the PROCESSING the job carried out: the output
//! file a finished job reports is "the output of the operation" that ran
//! (`OutputDataConfig$S3Uri`), and a job that never finished processing has no such
//! output. A caller that marks a job for termination while it is still queued or still
//! running therefore leaves nothing of that run behind in its output location — a
//! `Stop*DetectionJob` writes "any documents already processed" there and nothing else,
//! and the batch this emulator runs for a job is processed as one unit over the job's
//! own processing span, so a job stopped before that span is over has none.
//!
//! [`discard_run_output`] is the ONE place that removal happens, so no family's
//! `Stop*DetectionJob` can disagree with another about it, and it addresses exactly the
//! job's OWN output directory — the `<account-id>-<ANALYSIS_TYPE>-<JobId>/` directory
//! under the submitted prefix that [`super::output_directory_key`] builds and nothing
//! else writes into — so an object the caller put under the same prefix is untouched.

use super::*;

/// The job's own output DIRECTORY, from the output location the record reports.
///
/// The record's `OutputDataConfig$S3Uri` is the job's own location, resolved by
/// [`super::job_output_s3_uri`] when the record is created: the
/// [`super::output_archive_key`] of the one archive for a family whose output is that
/// archive, and the [`super::output_directory_key`] itself for a family whose output is
/// one file per analysed input file ([`JobFamily::output_is_archive`]). So the directory
/// is that location with the archive's own file name taken off, for the families that
/// name it.
///
/// `None` for a location that is no Amazon S3 URI — a submission whose URI the modelled
/// `S3Uri` pattern would not have admitted reports the string it supplied, and no
/// directory resolves against it — and for one that resolves to a whole bucket, which is
/// never a job's own directory.
pub fn job_output_directory(reported_uri: &str, family: JobFamily) -> Option<S3Location> {
    let mut location = parse_s3_uri(reported_uri)?;
    if family.output_is_archive() {
        location.key = location.key.strip_suffix(OUTPUT_ARCHIVE_FILE)?.to_string();
    }
    (!location.key.is_empty()).then_some(location)
}

/// Take the output of `job_id`'s run back out of the job's own output directory.
///
/// Called by every family's `Stop*DetectionJob` once the stop has been accepted — the
/// job was still queued or still running, so its processing is cut short and the output
/// of that run is not the job's ([module docs](self)). Each object the directory holds
/// is removed through the object store's own delete, so what a later `ListObjectsV2`,
/// `GetObject` or `DeleteBucket` sees is what that store really holds.
///
/// Best-effort against the object store, and silent: the stop itself is already
/// recorded, and the model declares no error for a job whose output location cannot be
/// reached, so a store that is not answering costs the caller nothing. Call it with NO
/// state guard held — it awaits.
pub async fn discard_run_output(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    family: JobFamily,
    reported_output_uri: &str,
) {
    let Some(directory) = job_output_directory(reported_output_uri, family) else {
        return;
    };
    let client = s3_client(ctx, region);
    let Ok(objects) = objects_under(&client, &directory).await else {
        return;
    };
    for (key, _) in objects {
        let _ = client
            .delete_object()
            .bucket(&directory.bucket)
            .key(&key)
            .send()
            .await;
    }
}
