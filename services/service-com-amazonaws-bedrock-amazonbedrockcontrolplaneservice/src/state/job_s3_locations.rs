// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon S3 locations a job-creating request names are locations Amazon Bedrock
//! could reach, and which account OWNS the bucket each of them names.
//!
//! A job whose configuration points at object storage is accepted on the understanding that
//! the service can READ the input it names and WRITE under the output prefix it names. Both
//! live in a bucket of the caller's own account, so whether that bucket is there at all is a
//! question the object store answers, and a submission naming one it does not hold describes
//! work that can never be carried out: Amazon Bedrock refuses it as input — the modelled
//! `ValidationException` (`@httpError(400)`) — rather than minting a job that would read
//! nothing.
//!
//! The question is put over the in-process callback every cross-service call of an emulated
//! service uses ([`super::model_invocation_run::s3_client`] — no socket, no outbound request,
//! no host resolution; the caller's URI reaches it only as a bucket name), and only the
//! object store's own ANSWER refuses anything: an emulator assembled with no Amazon S3 to
//! ask, and an answer that could not be read, leave the submission admitted, because a
//! refusal has to be grounded — the same rule the rest of this service's cross-service
//! decisions follow ([`super::model_source`], [`super::logging_destination`],
//! [`super::model_invocation_run`]).
//!
//! # What the refusal says
//!
//! The sentence Amazon Bedrock words is its own diagnosis of the call it could not make,
//! around the exception the Amazon S3 client raised for it: the LOCATION it could not reach,
//! then that service's own sentence for a bucket it does not hold, then the envelope the SDK
//! layer states around a failed call ([`inaccessible_s3_location_message`]). Every variable
//! part comes from the request being served or from the answer the object store actually gave
//! — never from one recorded run.

use ::service_common::relayed_refusal::{relay_envelope_answered, RelayedCall};

use crate::ops::types::{
    ModelInvocationJobInputDataConfig, ModelInvocationJobOutputDataConfig,
};

use super::model_invocation_run::{names_nothing, prefix_address, s3_client};

/// The service name the SDK layer reports Amazon S3 under in the envelope it states around a
/// failed call, which is neither that service's endpoint prefix nor the casing of its
/// `sdkId`.
const S3_SDK_SERVICE_NAME: &str = "S3";

/// Amazon S3's OWN sentence for a bucket it does not hold: the message its `NoSuchBucket`
/// answer carries (Amazon S3 API Reference, *Error Responses*: `NoSuchBucket` — "The
/// specified bucket does not exist").
///
/// Stated here because the call that establishes the absence is a `HeadBucket`, which answers
/// no body at all for a client to read a message out of — so the relaying service words the
/// called service's sentence for the class its answer put the call in, and nothing else of
/// that answer is invented: the status and both request ids below are read off the very
/// response that came back.
const NO_SUCH_BUCKET_SENTENCE: &str = "The specified bucket does not exist";

/// How an Amazon S3 location is written in a refusal: the bucket and the key prefix under it,
/// separated by `/` and closed by the separator a prefix is written with — so a location
/// names the PLACE a job reads from or writes under rather than one object in it.
///
/// `prefix` carries no separator of its own ([`prefix_address`]), so a URI naming the bucket
/// alone is the bucket and that one separator.
#[must_use]
pub fn s3_location(bucket: &str, prefix: &str) -> String {
    if prefix.is_empty() {
        return format!("{bucket}/");
    }
    format!("{bucket}/{prefix}/")
}

/// What Amazon Bedrock answers for an Amazon S3 location it could not reach: the location the
/// request named, then the exception the Amazon S3 client raised for the call it made about
/// it — that service's own sentence and the envelope the SDK layer states around a failed
/// call.
///
/// Every variable part is of THIS call: the location comes from the request being served, and
/// the status and request ids come from the answer the object store gave
/// ([`relay_envelope_answered`], the workspace's one rendering of that envelope). The fixed
/// text is the opening and the separator between them.
#[must_use]
pub fn inaccessible_s3_location_message(
    location: &str,
    reason: &str,
    call: RelayedCall<'_>,
    headers: &::aws_smithy_runtime_api::http::Headers,
) -> String {
    format!(
        "Cannot access S3 location: {location}. Error: {reason}{}",
        relay_envelope_answered(call, headers)
    )
}

/// The account that owns the bucket the Amazon S3 URI `uri` names, or `None` for a URI that names
/// no bucket at all.
///
/// `s3BucketOwner` is "the ID of the Amazon Web Services account that owns the S3 bucket containing
/// the input data", an `AccountId` of `^[0-9]{12}$`
/// (`smithy_query(query="shape",shape="ModelInvocationJobS3InputDataConfig")`) — a fact about the
/// BUCKET rather than about the request, which is why a request that states none is still recorded
/// with one. The locations a job reads from and writes under live in a bucket of the caller's own
/// account (this module's own rule above), and this emulator serves ONE account, so the owner of
/// every bucket a URI can name here is that account
/// (`engine::emulator_account_id`, the account every resource of this store belongs to).
#[must_use]
pub fn s3_bucket_owner(uri: &str) -> Option<String> {
    prefix_address(uri).map(|_| ::engine::emulator_account_id().to_string())
}

/// `inputDataConfig` as a submitted job RECORDS it: the configuration the request carried, with
/// `s3BucketOwner` resolved to the account that owns the bucket its URI names where the request
/// stated none ([`s3_bucket_owner`]).
///
/// A request that states the owner itself is recorded as it was sent: the member is the caller's
/// own statement of which account's bucket the job is bound to, so what a later read reports is
/// what the submission bound the job to either way.
#[must_use]
pub fn recorded_input_data_config(
    config: ModelInvocationJobInputDataConfig,
) -> ModelInvocationJobInputDataConfig {
    match config {
        ModelInvocationJobInputDataConfig::s3InputDataConfig(mut s3) => {
            if s3.s3_bucket_owner.is_none() {
                s3.s3_bucket_owner = s3_bucket_owner(&s3.s3_uri);
            }
            ModelInvocationJobInputDataConfig::s3InputDataConfig(s3)
        }
    }
}

/// `outputDataConfig` as a submitted job RECORDS it, on the same terms as
/// [`recorded_input_data_config`]: `ModelInvocationJobS3OutputDataConfig$s3BucketOwner` is "the ID
/// of the Amazon Web Services account that owns the S3 bucket containing the output data"
/// (`smithy_query(query="shape",shape="ModelInvocationJobS3OutputDataConfig")`).
#[must_use]
pub fn recorded_output_data_config(
    config: ModelInvocationJobOutputDataConfig,
) -> ModelInvocationJobOutputDataConfig {
    match config {
        ModelInvocationJobOutputDataConfig::s3OutputDataConfig(mut s3) => {
            if s3.s3_bucket_owner.is_none() {
                s3.s3_bucket_owner = s3_bucket_owner(&s3.s3_uri);
            }
            ModelInvocationJobOutputDataConfig::s3OutputDataConfig(s3)
        }
    }
}

/// Why the Amazon S3 location `uri` names is not one this service could reach, or `None` when it
/// is — which is the ordinary case, and the answer whenever nothing could be established.
///
/// The one question asked is whether the object store HOLDS the bucket: the object under an
/// input prefix may be staged after the job is accepted and the output objects do not exist
/// yet at all, so the bucket is what has to be there. A URI of the S3 scheme that names no
/// bucket cannot be asked about and is left to the member's own `@pattern`, which refuses it
/// ahead of the handler.
///
/// Call it with NO store of this service held: it awaits.
pub async fn inaccessible_s3_location(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    uri: &str,
) -> Option<String> {
    let (bucket, prefix) = prefix_address(uri)?;
    let error = s3_client(ctx.callback(), region)
        .head_bucket()
        .bucket(&bucket)
        .send()
        .await
        .err()?;
    if !names_nothing(&error) {
        // Not the object store reporting an absent bucket, so it establishes nothing about
        // this location — and it is worth a warning, because an emulator with no object store
        // mounted to ask is one where this pre-condition cannot be decided. The caller's own
        // value is rendered in its escaped `Debug` form, so a bucket name carrying a newline
        // cannot forge a log line.
        ::tracing::warn!(
            bucket = ?bucket,
            detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the job's Amazon S3 location could not be resolved in this emulator's Amazon S3"
        );
        return None;
    }
    // The status and the identifiers of the call that was actually made, read off its own
    // answer rather than chosen here.
    let answer = error.raw_response()?;
    Some(inaccessible_s3_location_message(
        &s3_location(&bucket, &prefix),
        NO_SUCH_BUCKET_SENTENCE,
        RelayedCall::once(S3_SDK_SERVICE_NAME, answer.status().as_u16()),
        answer.headers(),
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        recorded_input_data_config, recorded_output_data_config, s3_bucket_owner, s3_location,
    };
    use crate::ops::types::{
        ModelInvocationJobInputDataConfig, ModelInvocationJobOutputDataConfig,
        ModelInvocationJobS3InputDataConfig, ModelInvocationJobS3OutputDataConfig,
    };

    /// RULE: an S3 location is the bucket and the key prefix under it, closed by the
    /// separator a prefix is written with.
    ///
    /// The rows span what an `S3Uri`/`S3UriFolder` member can name: a prefix, a nested
    /// prefix and the bucket alone.
    #[test]
    fn a_location_is_the_bucket_and_the_prefix_under_it() {
        // (case, bucket, prefix, the location it is written as)
        let rows = [
            ("a prefix", "apo-bucket", "apo-input", "apo-bucket/apo-input/"),
            (
                "a nested prefix",
                "apo-bucket",
                "jobs/apo-input",
                "apo-bucket/jobs/apo-input/",
            ),
            ("the bucket alone", "apo-bucket", "", "apo-bucket/"),
        ];
        for (case, bucket, prefix, expected) in rows {
            let actual = s3_location(bucket, prefix);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a job's stored S3 configuration states the account that OWNS the bucket its URI
    /// names — the one account this emulator serves where the request states none, the account
    /// the request stated where it states one, and NO owner for a URI that names no bucket at
    /// all, which is a value the member's own `@pattern` refuses ahead of the handler.
    ///
    /// The rows span what an `S3Uri` can carry: an object key, a prefix, the bucket alone, an
    /// owner the request stated itself (another account's, which is what the member exists for),
    /// and a URI naming no bucket.
    #[test]
    fn a_recorded_configuration_states_the_account_that_owns_its_bucket() {
        let own = ::engine::emulator_account_id().to_string();
        // (case, the URI the request carried, the owner it carried, the owner recorded)
        let rows: [(&str, &str, Option<&str>, Option<String>); 5] = [
            (
                "an object key and no owner",
                "s3://batch-owner-in/in/records.jsonl",
                None,
                Some(own.clone()),
            ),
            (
                "a prefix and no owner",
                "s3://batch-owner-out/results/",
                None,
                Some(own.clone()),
            ),
            (
                "the bucket alone",
                "s3://batch-owner-out",
                None,
                Some(own.clone()),
            ),
            (
                "an owner the request stated",
                "s3://batch-owner-in/in/records.jsonl",
                Some("210987654321"),
                Some("210987654321".to_string()),
            ),
            ("a URI naming no bucket", "s3://", None, None),
        ];
        for (case, uri, stated, expected) in rows {
            let recorded = recorded_input_data_config(
                ModelInvocationJobInputDataConfig::s3InputDataConfig(
                    ModelInvocationJobS3InputDataConfig {
                        s3_input_format: None,
                        s3_uri: uri.to_string(),
                        s3_bucket_owner: stated.map(ToString::to_string),
                    },
                ),
            );
            let ModelInvocationJobInputDataConfig::s3InputDataConfig(input) = recorded;
            assert_eq!(
                input.s3_bucket_owner, expected,
                "case {case:?} (input): expected {expected:?}, got {:?}",
                input.s3_bucket_owner
            );
            assert_eq!(
                input.s3_uri, uri,
                "case {case:?} (input): the URI the request carried must be recorded as sent"
            );

            let recorded = recorded_output_data_config(
                ModelInvocationJobOutputDataConfig::s3OutputDataConfig(
                    ModelInvocationJobS3OutputDataConfig {
                        s3_uri: uri.to_string(),
                        s3_encryption_key_id: None,
                        s3_bucket_owner: stated.map(ToString::to_string),
                    },
                ),
            );
            let ModelInvocationJobOutputDataConfig::s3OutputDataConfig(output) = recorded;
            assert_eq!(
                output.s3_bucket_owner, expected,
                "case {case:?} (output): expected {expected:?}, got {:?}",
                output.s3_bucket_owner
            );

            // The two configurations resolve one owner, because the question they both ask is
            // about the BUCKET the URI names.
            if stated.is_none() {
                assert_eq!(
                    s3_bucket_owner(uri),
                    expected,
                    "case {case:?}: the owner of the bucket {uri:?} names must be {expected:?}"
                );
            }
        }
    }
}
