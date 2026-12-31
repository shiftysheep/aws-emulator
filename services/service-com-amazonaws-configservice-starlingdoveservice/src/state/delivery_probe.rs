// SPDX-License-Identifier: CC0-1.0

//! The writability probe Config performs before it takes a delivery channel: the object it
//! WRITES into the channel's Amazon S3 bucket to establish that it can deliver there.
//!
//! `PutDeliveryChannel` "creates or updates a delivery channel to deliver configuration
//! information", and the channel it takes has to be one Config can really deliver through —
//! which Config establishes by writing one object under the channel's `s3BucketName` and
//! `s3KeyPrefix` as the delivery principal, the `ConfigWritabilityCheckFile` the AWS Config
//! Developer Guide names ([`super::delivery_writability_check_key`] is the key it goes to,
//! shared with the reading of whether that write is PERMITTED so the two cannot disagree
//! about it). A write the destination refuses is the channel's refusal
//! (`InsufficientDeliveryPolicyException`); a write it takes leaves the object in the
//! bucket, where a client looking at the destination sees it.
//!
//! The write is made the way every other cross-service call of this crate is made, over the
//! in-process callback ([`smithy_server_runtime::OperationContext::callback`]), so this
//! crate names no other service crate; and what its ANSWER establishes is the workspace's
//! one reading of an object store's refusal
//! (`service_common::s3_object_read::OBJECT_DENIED_CODES`): a refusal has to be grounded in
//! what Amazon S3 itself said, so an emulator with no Amazon S3 to ask — and any answer
//! that is not the store withholding the write — refuses no channel.

use super::{delivery_writability_check_key, s3_client};

/// What the probe object carries: NOTHING. The probe establishes that the delivery
/// principal may write the key, so its content says nothing a reader needs and the object
/// AWS leaves behind carries none.
const PROBE_BODY: &[u8] = &[];

/// What the writability probe established about a delivery channel's bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WritabilityProbe {
    /// The bucket took the probe object, which now lives under this key.
    Written(String),
    /// Amazon S3 ANSWERED that the write is not permitted — the delivery the account does
    /// not allow.
    Denied,
    /// Nothing established that the write is withheld: there is no Amazon S3 to ask, or the
    /// store answered something else about the object.
    Unanswered,
}

/// Write the writability probe for a delivery channel pointed at `bucket` under
/// `key_prefix`.
///
/// Call it with NO state guard held: it awaits an S3 call made over the in-process
/// callback.
pub async fn write_delivery_writability_probe(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    bucket: &str,
    key_prefix: Option<&str>,
) -> WritabilityProbe {
    let key = delivery_writability_check_key(key_prefix, ::emulator_server::emulator_account_id());
    let written = s3_client(callback, region)
        .put_object()
        .bucket(bucket)
        .key(&key)
        .body(::aws_sdk_s3::primitives::ByteStream::from_static(PROBE_BODY))
        .send()
        .await;
    match written {
        Ok(_) => WritabilityProbe::Written(key),
        Err(error) => {
            use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
            let denied = error
                .code()
                .is_some_and(|code| ::service_common::s3_object_read::OBJECT_DENIED_CODES.contains(&code));
            ::tracing::warn!(
                %bucket,
                %key,
                %denied,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "Config could not write the writability probe into a delivery channel's bucket"
            );
            if denied {
                WritabilityProbe::Denied
            } else {
                WritabilityProbe::Unanswered
            }
        }
    }
}
