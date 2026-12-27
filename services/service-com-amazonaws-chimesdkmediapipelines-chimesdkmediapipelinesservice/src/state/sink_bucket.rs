// SPDX-License-Identifier: CC0-1.0

//! The S3 BUCKET a concatenation sink names, resolved where Amazon S3 holds it.
//!
//! A media concatenation pipeline writes the artifacts it concatenates into a bucket the
//! caller names (`S3BucketSinkConfiguration$Destination`), and the real service will not mint
//! a pipeline for a destination it cannot write to: the bucket has to carry a policy that
//! opens it to the pipeline, so the create resolves that policy BEFORE it stores anything.
//! This module is that one resolution, kept out of the handler so the store and the hop stay
//! separable.
//!
//! The question is put to this emulator's own Amazon S3, the way every emulated service
//! reaches another: the AWS SDK over the emulator's in-process transport, through the
//! operation callback — the ONE construction of that hop ([`::service_common::s3_client`]) —
//! which opens no socket, resolves no name and reaches nothing outside this process. So the
//! bucket a client staged with `CreateBucket` and `PutBucketPolicy` is the bucket this read
//! resolves, and a `DeleteBucketPolicy` is observable here at the next create.
//!
//! Only what the object store ANSWERED establishes anything, which is the rule every
//! cross-service pre-condition in this tree follows
//! (`services/common/src/s3_client.rs` states which resolution is which): the create is refused
//! only where the store SAID there is no policy to read at the address the sink named. A
//! destination that names no bucket of the object store at all, an emulator assembled with no
//! Amazon S3 to ask, and an answer that could not be read leave the question OPEN
//! ([`SinkBucketPolicy::Unestablished`]) rather than refused, because a refusal has to be
//! grounded in what the owning service said.
//!
//! The store, though, answers that in TWO distinct ways, and the service words a refusal for
//! each of them differently — the two conditions need opposite remedies, so a client that reads
//! the sentence has to be able to tell them apart. A bucket the store HOLDS that carries no
//! policy is a destination whose policy is missing ([`MISSING_BUCKET_POLICY_MESSAGE`]), which
//! putting a policy on that same bucket repairs; a destination the store does not resolve to a
//! bucket at all is one no policy would make usable ([`UNUSABLE_DESTINATION_MESSAGE`]), and
//! only another destination repairs it. Each sentence is fixed text carrying no bucket, address
//! or value of the request, and what the store WROTE about the address is its own account of it:
//! that is traced and never served.
//!
//! Nothing here holds a store guard: the question is awaited.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

/// What the object store answered about the policy on a concatenation sink's bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkBucketPolicy {
    /// The store served a policy document for the bucket, so a policy is in force on it.
    InForce,
    /// The store HOLDS the bucket the sink named and answered that it carries no policy, so
    /// nothing opens that bucket to the pipeline until one is put on it.
    PolicyAbsent,
    /// The store answered that it holds no bucket at the address the sink named, so the
    /// destination is not a bucket the pipeline could write to whatever policy were put.
    BucketUnusable,
    /// Nothing was established about the policy: the destination names no bucket of the
    /// object store, there is no object store mounted to ask, or the answer could not be
    /// read.
    Unestablished,
}

impl SinkBucketPolicy {
    /// The SENTENCE a create is refused with for this answer — `None` for an answer that
    /// refuses nothing (a policy is in force, or nothing was established).
    ///
    /// The one place the two refusals are told apart, so no caller of this module can word
    /// a missing policy as an unusable destination or the other way round.
    #[must_use]
    pub fn refusal(self) -> Option<&'static str> {
        match self {
            Self::PolicyAbsent => Some(MISSING_BUCKET_POLICY_MESSAGE),
            Self::BucketUnusable => Some(UNUSABLE_DESTINATION_MESSAGE),
            Self::InForce | Self::Unestablished => None,
        }
    }
}

/// The Amazon S3 error code `GetBucketPolicy` answers for a bucket the store HOLDS that
/// carries no policy at all — the store itself saying the policy is the thing that is
/// missing, not the bucket.
const NO_SUCH_BUCKET_POLICY_CODE: &str = "NoSuchBucketPolicy";

/// The Amazon S3 error code every operation of that store answers for a bucket it does not
/// hold — the store saying the ADDRESS resolves to no bucket of its own.
const NO_SUCH_BUCKET_CODE: &str = "NoSuchBucket";

/// The sentence a create refused for a sink bucket that carries NO POLICY carries: fixed text
/// naming no bucket, no address and nothing of what the object store answered.
///
/// This is the recoverable condition — the bucket is there and putting a policy on it lets the
/// identical request through — so it is worded as the policy being absent rather than the
/// bucket being wrong. `pub` because the suites that drive the create over the wire state the
/// same sentence rather than a second copy of it.
pub const MISSING_BUCKET_POLICY_MESSAGE: &str = "The bucket policy does not exist";

/// The sentence a create refused for a destination that resolves to NO BUCKET of the object
/// store carries: fixed text, naming nothing of the request either.
///
/// Reserved for exactly that condition: no policy would make such a destination writable, so
/// the remedy is another destination. `pub` for the same reason as
/// [`MISSING_BUCKET_POLICY_MESSAGE`].
pub const UNUSABLE_DESTINATION_MESSAGE: &str = "The specified bucket is not valid";

/// What this emulator's Amazon S3 says about the policy on the bucket the sink destination
/// `destination` names, read in `region`.
///
/// `destination` is the member as the caller submitted it — the model constrains it to the
/// ARN form (`^arn[\/\:\-\_\.a-zA-Z0-9]+$`), so the bucket is the first segment of that
/// ARN's resource field and a prefix written after it names the same bucket.
///
/// Call it with NO state guard held — it awaits.
pub async fn sink_bucket_policy(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &str,
) -> SinkBucketPolicy {
    let Some(bucket) = bucket_named_by(destination) else {
        // A value that names no bucket of the object store is a value this emulator has
        // nothing to ask about.
        return SinkBucketPolicy::Unestablished;
    };
    match ::service_common::s3_client::s3_client(ctx.callback(), region)
        .get_bucket_policy()
        .bucket(bucket)
        .send()
        .await
    {
        Ok(answered) => match answered.policy() {
            Some(document) if !document.trim().is_empty() => SinkBucketPolicy::InForce,
            // The store served the read and handed over no document: there is nothing in
            // force on the bucket, which is the state a caller who never attached one left
            // it in.
            _ => SinkBucketPolicy::PolicyAbsent,
        },
        Err(error) => answered_refusal(&error),
    }
}

/// What the object store's refusal `error` establishes about the bucket's policy.
///
/// The store answers no-policy in two ways and they are kept apart: it holds the bucket and
/// there is no policy on it ([`NO_SUCH_BUCKET_POLICY_CODE`]), or it holds no such bucket at all
/// ([`NO_SUCH_BUCKET_CODE`]). The words the store wrote either answer with are its own account
/// of that address and are not served on. Any OTHER answer the store gave about that bucket — a
/// read it refused among them — establishes nothing about whether a policy is in force, and
/// neither does a failure carrying no error code at all: there was no object store to ask, or
/// the call could not be dispatched. Both are traced, because an emulator in which no sink
/// bucket can be resolved is worth noticing.
fn answered_refusal<E: ProvideErrorMetadata + ::std::fmt::Debug>(error: &E) -> SinkBucketPolicy {
    match error.code() {
        Some(NO_SUCH_BUCKET_POLICY_CODE) => SinkBucketPolicy::PolicyAbsent,
        Some(NO_SUCH_BUCKET_CODE) => SinkBucketPolicy::BucketUnusable,
        answered => {
            ::tracing::warn!(
                code = ?answered,
                error = ?error,
                "the policy on a sink bucket was not answered for by this emulator's Amazon S3, \
                 so nothing is established about it"
            );
            SinkBucketPolicy::Unestablished
        }
    }
}

/// The BUCKET the destination ARN `destination` names: the first segment of its resource
/// field (`arn:aws:s3:::bucket/prefix` and `arn:aws:s3:::bucket` both name `bucket`).
///
/// `None` for a value that is not a well-formed ARN of the object store's own namespace,
/// which names no bucket this emulator can resolve.
fn bucket_named_by(destination: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse(destination)?;
    if arn.vendor != S3_VENDOR {
        return None;
    }
    arn.resource
        .split('/')
        .next()
        .filter(|bucket| !bucket.is_empty())
}

/// The ARN vendor (service namespace) field of a bucket the object store holds.
const S3_VENDOR: &str = "s3";

#[cfg(test)]
mod tests {
    use super::*;

    /// A failure carrying the error metadata the object store's answer would carry, so the
    /// reading below is driven by a CODE rather than by a real round trip.
    #[derive(Debug)]
    struct Answered(::aws_smithy_types::error::ErrorMetadata);

    impl Answered {
        /// An answer naming `code` and worded with `message`.
        fn new(code: &str, message: &str) -> Self {
            Self(
                ::aws_smithy_types::error::ErrorMetadata::builder()
                    .code(code)
                    .message(message)
                    .build(),
            )
        }

        /// A failure naming no code at all — nothing answered.
        fn unanswered() -> Self {
            Self(::aws_smithy_types::error::ErrorMetadata::builder().build())
        }
    }

    impl ProvideErrorMetadata for Answered {
        fn meta(&self) -> &::aws_smithy_types::error::ErrorMetadata {
            &self.0
        }
    }

    /// RULE: a refusal of the policy read is read as the store's own account of the address
    /// the sink named — a bucket it holds that carries no policy, or no such bucket at all,
    /// which are two different conditions — whatever words it used; every other answer, and a
    /// failure naming no code at all, establishes nothing.
    #[test]
    fn only_the_stores_own_no_policy_answer_says_there_is_none() {
        let rows: &[(&str, Answered, SinkBucketPolicy)] = &[
            (
                "the bucket carries no policy",
                Answered::new("NoSuchBucketPolicy", "The bucket policy does not exist"),
                SinkBucketPolicy::PolicyAbsent,
            ),
            (
                "the store holds no such bucket",
                Answered::new("NoSuchBucket", "The specified bucket does not exist"),
                SinkBucketPolicy::BucketUnusable,
            ),
            (
                "the store answered no-policy without wording it",
                Answered::new("NoSuchBucketPolicy", "   "),
                SinkBucketPolicy::PolicyAbsent,
            ),
            (
                "the store refused the read",
                Answered::new("AccessDenied", "Access Denied"),
                SinkBucketPolicy::Unestablished,
            ),
            (
                "the store answered something nothing here anticipated",
                Answered::new("PermanentRedirect", "The bucket is in another region"),
                SinkBucketPolicy::Unestablished,
            ),
            (
                "a failure naming no code at all",
                Answered::unanswered(),
                SinkBucketPolicy::Unestablished,
            ),
        ];
        for (case, error, expected) in rows {
            let actual = answered_refusal(error);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a destination whose bucket the store holds but which carries no policy is refused
    /// for the MISSING POLICY, and only a destination the store resolves to no bucket at all is
    /// refused as an unusable bucket; an answer establishing a policy is in force, and one
    /// establishing nothing, refuse nothing.
    #[test]
    fn each_answer_is_worded_with_its_own_refusal() {
        let rows: &[(&str, SinkBucketPolicy, Option<&str>)] = &[
            (
                "a bucket the store holds that carries no policy",
                SinkBucketPolicy::PolicyAbsent,
                Some("The bucket policy does not exist"),
            ),
            (
                "an address the store resolves to no bucket",
                SinkBucketPolicy::BucketUnusable,
                Some("The specified bucket is not valid"),
            ),
            (
                "a bucket carrying a policy",
                SinkBucketPolicy::InForce,
                None,
            ),
            (
                "an answer establishing nothing",
                SinkBucketPolicy::Unestablished,
                None,
            ),
        ];
        for (case, answered, expected) in rows {
            let actual = answered.refusal();
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the bucket is the first segment of the destination ARN's resource field, and a
    /// value that is not a well-formed ARN of the object store's namespace names none.
    #[test]
    fn the_destination_arn_names_its_bucket() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a bucket",
                "arn:aws:s3:::concat-artifacts",
                Some("concat-artifacts"),
            ),
            (
                "a prefix under a bucket",
                "arn:aws:s3:::concat-artifacts/meetings/2026",
                Some("concat-artifacts"),
            ),
            (
                "another partition's bucket",
                "arn:aws-us-gov:s3:::concat-artifacts",
                Some("concat-artifacts"),
            ),
            (
                "another vendor's resource",
                "arn:aws:kinesis:::stream/one",
                None,
            ),
            ("an ARN with no resource at all", "arn:aws:s3:::", None),
            ("a value that is no ARN", "s3://concat-artifacts", None),
        ];
        for (case, destination, expected) in rows {
            let actual = bucket_named_by(destination);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
