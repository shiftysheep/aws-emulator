// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 bucket an accelerator's FLOW LOGS are published to: whether it is there to
//! publish to at all, and the permissions the log delivery needs on it — written where Amazon
//! S3 owns them, in that bucket's own policy.
//!
//! "The bucket must exist and have a bucket policy that grants Global Accelerator permission
//! to write to the bucket" (`UpdateAcceleratorAttributes$FlowLogsS3Bucket`). Both halves are
//! about a resource of ANOTHER service, so neither is a fact of this store:
//!
//! * the bucket is resolved where Amazon S3 holds it before the destination is stored
//!   ([`destination_is_unusable`]), and a destination the object store answers it holds nothing
//!   under — or holds for another owner — is refused at the API boundary
//!   ([`FLOW_LOGS_DESTINATION_UNUSABLE_MESSAGE`], whose one sentence names both) rather than
//!   recorded as a place records are published to;
//! * the destination the attributes name is then left CARRYING the delivery's permissions
//!   ([`delivery_granted`]), so a client that audits the bucket's policy after turning flow
//!   logs on reads the grant that admits the writes.
//!
//! The grant itself — the two statements, how they merge into the document the bucket's owner
//! wrote, and the hop that reads and writes that policy — is the one this tree holds for every
//! service pointed at a bucket of vended logs ([`::service_common::s3_log_delivery_grants`]).
//! That hop is the emulator's own IN-PROCESS transport
//! ([`::service_common::s3_client`], over [`::smithy_server_runtime::OperationContext::callback`]):
//! it opens no socket, resolves no name and reaches nothing outside this process, and it signs
//! with the emulator's own credentials rather than forwarding anything from the caller's request —
//! the request's context is passed only because that transport is reached through it.
//! What belongs to Global Accelerator is WHICH bucket and WHERE in it: the destination is held
//! by its NAME alone, an accelerator living in no one Region, so the object store is asked at
//! its global endpoint, and the records are keyed under the prefix the attributes name —
//! "if you specify slash (/) for the S3 bucket prefix, the log file bucket folder structure
//! will include a double slash (//)" (`UpdateAcceleratorAttributes$FlowLogsS3Prefix`), which is
//! the one separator that layout places below the prefix.
//!
//! Both are asked of the configuration the update would LEAVE BEHIND, as
//! [`super::validate_flow_logs`] is, so a call that only flips the flag on is judged against
//! the destination already stored.

use super::StoredAcceleratorAttributes;

/// The refusal for flow logs turned on toward a bucket the object store does not hold.
///
/// Entirely fixed text: the service states that the destination cannot receive the records
/// without naming the bucket, the prefix or the accelerator, so no part of the request reaches
/// it.
pub const FLOW_LOGS_DESTINATION_UNUSABLE_MESSAGE: &str =
    "Looks like your S3 bucket has some permissions issue or does not exist.";

/// Whether the destination `attributes` names cannot receive the records: Amazon S3 answers that
/// it holds no such bucket, or that the bucket is not this account's.
///
/// Both halves are what the refusal's own sentence names ("some permissions issue or does not
/// exist"), and both are answered by the object store rather than decided here — the reading
/// [`::service_common::s3_client::bucket_is_unusable_by`] states for every service that stores
/// such a destination, which asks with the expected bucket owner so a configuration cannot point
/// this service at a bucket of another owner.
///
/// `false` for a configuration that publishes nothing — flow logs off, or no destination named —
/// and for every answer that is neither of the two above: an emulator assembled with no Amazon S3
/// to ask establishes nothing about the bucket, so the caller is served rather than refused on a
/// resolution that never happened.
///
/// A name that is no well-formed Amazon S3 bucket name names no bucket Amazon S3 could hold, so
/// it is unusable without asking — the same reading the object store's own address handling makes
/// of one ([`::service_common::s3_bucket_name::is_well_formed`]), and what keeps a value out of
/// the request from reaching the hop as an address at all.
///
/// Call it with NO state guard held: it awaits.
pub async fn destination_is_unusable(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    attributes: &StoredAcceleratorAttributes,
) -> bool {
    let Some(bucket) = published_destination(attributes) else {
        return false;
    };
    if !::service_common::s3_bucket_name::is_well_formed(bucket) {
        return true;
    }
    ::service_common::s3_client::bucket_is_unusable_by(ctx, ::engine::emulator_account_id(), bucket)
        .await
}

/// Leave the destination `attributes` name carrying the permissions the flow-log delivery needs
/// on it.
///
/// `accelerator_arn` is the accelerator the records are of, which is read for the PARTITION the
/// granted ARNs are written in — the one the service's own ARNs carry. A configuration that
/// publishes nothing grants nothing, there being no destination to grant on; the amendment is
/// made only to a bucket Amazon S3 holds for THIS account, which that hop establishes with the
/// expected bucket owner on both of its calls; and the write is best effort on the terms
/// [`::service_common::s3_log_delivery_grants`] states.
///
/// Call it with NO state guard held: it awaits.
pub async fn delivery_granted(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    accelerator_arn: &str,
    attributes: &StoredAcceleratorAttributes,
) {
    let Some(bucket) = published_destination(attributes) else {
        return;
    };
    let partition = ::service_common::arn::parse(accelerator_arn)
        .map(|arn| arn.partition)
        .unwrap_or(DEFAULT_PARTITION);
    ::service_common::s3_log_delivery_grants::granted_wherever_it_lives(
        ctx,
        ::engine::emulator_account_id(),
        ::service_common::s3_log_delivery_grants::DeliveredLocation {
            partition,
            bucket,
            key_prefix: attributes.flow_logs_s3_prefix.as_deref().unwrap_or_default(),
        },
        // The grant AWS documents for this service's flow logs is bounded by the canned ACL the
        // delivered objects carry: an accelerator is in no Region, so there is no Region's
        // logging for its grant to name a source in.
        ::service_common::s3_log_delivery_grants::DeliveryScope::DeliveredObjectAcl,
    )
    .await;
}

/// The partition an accelerator ARN this emulator did not mint leaves unstated — the public
/// one, which is the partition every ARN this emulator mints carries (`engine::emulator_arn`).
const DEFAULT_PARTITION: &str = "aws";

/// The bucket a configuration PUBLISHES to, or `None` for one that publishes nothing.
///
/// Flow logs that are off name no destination at all, and a named destination that is empty
/// names no bucket — the configuration [`super::validate_flow_logs`] refuses, which therefore
/// never reaches the object store.
fn published_destination(attributes: &StoredAcceleratorAttributes) -> Option<&str> {
    if !attributes.flow_logs_enabled {
        return None;
    }
    attributes
        .flow_logs_s3_bucket
        .as_deref()
        .map(str::trim)
        .filter(|bucket| !bucket.is_empty())
}
