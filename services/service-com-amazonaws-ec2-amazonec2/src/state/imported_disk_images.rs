// SPDX-License-Identifier: CC0-1.0

//! How large the DISK IMAGE a VM Import task reads IS, and the EBS volume that disk needs.
//!
//! "The Amazon S3 bucket for the disk image" (`SnapshotDiskContainer$UserBucket`, and
//! `ImageDiskContainer$UserBucket` for a whole-machine import) is where an import READS the disk
//! from, so how large the disk is is a fact of the OBJECT rather than of the request: the size
//! an import task reports (`SnapshotDetail$DiskImageSize` / `SnapshotTaskDetail$DiskImageSize`)
//! is the length of that object in bytes, which is what a task AWS ran reports for a disk image
//! of a few hundred bytes. Both imports read it here, so a disk imported as a snapshot and the
//! same disk imported as a machine image cannot be reported two sizes.
//!
//! The object is read over the emulator's own in-process channel into its own Amazon S3: NOTHING
//! here opens a socket or leaves the host, the same transport [`super::vm_import_service_role`]
//! asks IAM over.
//!
//! READ ONLY: nothing here writes to Amazon S3, and nothing caches its answer.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use ::smithy_server_runtime::OperationContext;

use super::BYTES_PER_GIB;

/// The bytes one GiB holds as a floating-point count, which is the type an import task reports
/// a disk image's size in (`SnapshotTaskDetail$DiskImageSize`) and the unit "the size of the
/// uploaded disk image, in GiB" (`ClientData$UploadSize`) states its own in.
///
/// Derived from the crate's one count of that quantity ([`BYTES_PER_GIB`]) rather than written
/// again, so the two cannot disagree.
pub const BYTES_PER_GIBIBYTE: f64 = BYTES_PER_GIB as f64;

/// How large the disk image at `bucket`/`key` IS, in bytes — `None` when this emulator's own
/// Amazon S3, addressed in `region`, serves no object there.
///
/// The question is put with `HeadObject`, the operation Amazon S3 documents for exactly this
/// ("retrieves metadata from an object without returning the object itself"), over the tree's
/// ONE construction of the in-process client (`service_common::s3_client`) — the same hop every
/// other cross-service read of an object in this crate goes through, which opens no socket,
/// resolves no name and reaches nothing outside this process. The client is addressed to the
/// Region the request was signed for, so a bucket Amazon S3 holds in another Region is not read
/// here, exactly as it would not be through that Region's real endpoint.
///
/// A READ: it reads, and changes nothing in Amazon S3. Call it with NO state guard held — it
/// awaits.
pub async fn imported_disk_object_bytes(
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: &str,
    key: &str,
) -> Option<f64> {
    if bucket.is_empty() || key.is_empty() {
        return None;
    }
    let answered = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .head_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await;
    match answered {
        Ok(head) => head.content_length().map(|length| length as f64),
        Err(error) => {
            ::tracing::debug!(
                bucket = %bucket,
                key = %key,
                established = ?::service_common::s3_object_read::answered_refusal(&error),
                "a disk image was not served by this emulator's Amazon S3"
            );
            None
        }
    }
}

/// The size a disk image an import task names HAS, in bytes: the length of the object the
/// container names where this emulator's Amazon S3 serves one, and otherwise the uploader's own
/// note of it — "the size of the uploaded disk image, in GiB" (`ClientData$UploadSize`),
/// converted out of the unit that member states.
///
/// `None` for a container naming a disk this service can size neither way: an import from a URL
/// it cannot read, with a request that stated no upload size either, reports no size rather than
/// a size nothing measured.
pub async fn imported_disk_image_bytes(
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: Option<(&str, &str)>,
    stated_gibibytes: Option<f64>,
) -> Option<f64> {
    let stated = stated_gibibytes.map(|gibibytes| gibibytes * BYTES_PER_GIBIBYTE);
    match bucket {
        Some((s3_bucket, s3_key)) => imported_disk_object_bytes(ctx, region, s3_bucket, s3_key)
            .await
            .or(stated),
        None => stated,
    }
}
