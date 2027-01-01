// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon S3 location a sequence store falls back to is one this service may
//! write into, resolved where Amazon S3 holds the answer.
//!
//! `fallbackLocation` is "an S3 location that is used to store files that have failed a direct
//! upload" (`CreateSequenceStore$fallbackLocation`): the service itself puts objects there, as
//! its OWN service principal ([`OMICS_SERVICE_PRINCIPAL`]) rather than as the caller, so what
//! admits that write is a statement of the destination BUCKET's own policy naming that
//! principal. A configuration the service could never write into is refused before a store
//! carries it, instead of a store reporting a destination no upload could ever fall back to.
//!
//! The question is put to this emulator's own Amazon S3, the way every emulated service reaches
//! another: the AWS SDK over the emulator's in-process transport, through the operation callback
//! — the one construction of that hop ([`::service_common::s3_client`]) — which opens no socket,
//! resolves no name and reaches nothing outside this process. So the bucket a client staged with
//! `CreateBucket` and `PutBucketPolicy` is the bucket this reading resolves, and a
//! `DeleteBucketPolicy` is observable at the next call that names it.
//!
//! Only what Amazon S3 ANSWERED establishes anything, the rule every cross-service
//! pre-condition in this tree follows: the call is refused where the store SAID the destination
//! is not writable — it holds no such bucket, or the bucket's policy does not admit this
//! service's write — while a question that could not be put at all (an emulator assembled with
//! no Amazon S3 to ask, an answer that could not be read) leaves the permissions UNKNOWN and
//! refuses nothing, because a refusal has to be grounded in what the owning service said.
//!
//! A bucket this emulator's Amazon S3 holds is a bucket of the one account it serves, so
//! resolving the destination there is also what settles the ownership half of the rule.
//!
//! Nothing here holds this service's store guard: the question is awaited.

/// The service principal Amazon Web Services HealthOmics makes its own Amazon S3 calls as,
/// which is the principal a bucket policy names to open a bucket to this service.
pub const OMICS_SERVICE_PRINCIPAL: &str = "omics.amazonaws.com";

/// The Amazon S3 action this service takes on the fallback location: the object write a failed
/// direct upload falls back to.
pub const FALLBACK_LOCATION_WRITE_ACTION: &str = "s3:PutObject";

/// The input member a sequence store's fallback location arrives in, which is the member a
/// refusal of it NAMES ([`invalid_input_message`]).
pub const FALLBACK_LOCATION_MEMBER: &str = "fallbackLocation";

/// IAM's global condition key naming the ACCOUNT a service is acting for, which a grant written
/// to open a bucket to a service principal is scoped by.
const SOURCE_ACCOUNT_CONDITION_KEY: &str = "aws:SourceAccount";

/// The Amazon S3 error code `GetBucketPolicy` answers for a bucket the store HOLDS that carries
/// no policy at all — the store itself saying the policy is the thing that is missing.
const NO_SUCH_BUCKET_POLICY_CODE: &str = "NoSuchBucketPolicy";

/// The Amazon S3 error code every operation of that store answers for a bucket it does not hold
/// — the store saying the address resolves to no bucket of its own.
const NO_SUCH_BUCKET_CODE: &str = "NoSuchBucket";

/// What a call whose location this service may not write into is refused with.
///
/// Fixed text for the error class, apart from the MEMBER the offending value arrived in, which
/// the sentence names: the three things a caller has to put right — the location itself, the
/// account that owns the bucket, and the grant that lets this service write there — are the
/// sentence's own words and nothing of the request's values appears in it.
#[must_use]
pub fn invalid_input_message(member: &str) -> String {
    format!(
        "Invalid input for field {member}. Ensure the location is valid, the bucket is owned by \
         the same account as the store, and the service is allowed to write to that location."
    )
}

/// What Amazon S3 answered about the policy a bucket carries, in the three cases a decision has
/// to tell apart.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CarriedPolicy {
    /// Amazon S3 STATED the bucket's policy: the document it reported, which is the empty
    /// document for a bucket carrying none at all. What it says decides.
    Stated(String),
    /// Amazon S3 answered that it holds no bucket at that address, so no policy would make the
    /// location writable.
    BucketAbsent,
    /// Amazon S3 did not say — nothing is established, so nothing is refused.
    Unknown,
}

/// Why the fallback location `fallback_location` is one this service may not write into, or
/// `None` when nothing refuses it.
///
/// A request that named NO location, and one that named the empty location the modelled pattern
/// admits, configure no destination at all, so there is nothing to resolve for them. Everything
/// else is resolved against this emulator's own Amazon S3, in `region`: a value naming no bucket
/// that store could hold is not a valid location, a bucket it answers it does not hold is not
/// one this service could write into, and a bucket whose policy does not ADMIT the write
/// ([`admits_write`]) is one nothing opens to this service — each refused with the one sentence
/// this class carries ([`invalid_input_message`]). A question Amazon S3 did not answer refuses
/// nothing.
///
/// Call it with NO state guard held — it awaits.
pub async fn fallback_location_rejection(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    fallback_location: Option<&str>,
) -> Option<String> {
    let location = fallback_location.map(str::trim).filter(|at| !at.is_empty())?;
    // The location is read as the `s3://` address it is, by the tree's one reading of one
    // (`::service_common::s3_uri`): a value that names no bucket Amazon S3 could hold names no
    // location this service could write into whatever is granted on it.
    let writable = match ::service_common::s3_uri::bucket_and_prefix(location) {
        None => false,
        Some((bucket, prefix)) => match carried_policy(ctx, region, &bucket).await {
            CarriedPolicy::Stated(document) => admits_write(&document, &bucket, &prefix),
            CarriedPolicy::BucketAbsent => false,
            // Nothing was established, so nothing is refused.
            CarriedPolicy::Unknown => true,
        },
    };
    (!writable).then(|| invalid_input_message(FALLBACK_LOCATION_MEMBER))
}

/// What Amazon S3 says the bucket `bucket` carries as its policy, as the reading the decision
/// above is taken from.
async fn carried_policy(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> CarriedPolicy {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    match ::service_common::s3_client::s3_client(ctx.callback(), region)
        .get_bucket_policy()
        .bucket(bucket)
        .send()
        .await
    {
        // A bucket whose policy Amazon S3 reports, or reports as empty: what it says decides.
        Ok(answered) => CarriedPolicy::Stated(answered.policy().unwrap_or_default().to_string()),
        Err(error) => match error.code() {
            // The store HOLDS the bucket and answered that it carries no policy: the empty
            // document says exactly that, and it grants this service nothing.
            Some(NO_SUCH_BUCKET_POLICY_CODE) => CarriedPolicy::Stated(String::new()),
            Some(NO_SUCH_BUCKET_CODE) => CarriedPolicy::BucketAbsent,
            answered => {
                ::tracing::warn!(
                    bucket = %bucket,
                    code = ?answered,
                    error = ?error,
                    "the policy on a fallback location's bucket was not answered for by this \
                     emulator's Amazon S3, so nothing is established about it"
                );
                CarriedPolicy::Unknown
            }
        },
    }
}

/// Whether `document` ALLOWS this service's own principal the object write at the location
/// `prefix` of `bucket`.
///
/// The tree's one evaluation of a policy document
/// (`::service_common::iam_authorization`), so this service decides a bucket policy exactly as
/// every other service does: anything that is not an allow — a document naming this principal in
/// no statement, a grant whose conditions this write does not satisfy, an explicit deny — admits
/// nothing. The grant is judged on the ARN of an object AT that location, which is what a policy
/// written for it covers, with the account this service is acting for carried as the request's
/// condition context, so a statement narrowed to one account is decided against this call's own.
fn admits_write(document: &str, bucket: &str, prefix: &str) -> bool {
    let principals = [OMICS_SERVICE_PRINCIPAL.to_string()];
    let resource = format!("arn:aws:s3:::{bucket}/{prefix}");
    let context = [(
        SOURCE_ACCOUNT_CONDITION_KEY.to_string(),
        super::owner_account_id(),
    )];
    let request = ::service_common::iam_authorization::Request::new(
        FALLBACK_LOCATION_WRITE_ACTION,
        &resource,
        &principals,
    )
    .with_context(&context);
    ::service_common::iam_authorization::resource_decision(document, &request)
        == ::service_common::iam_authorization::Decision::Allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bucket policy granting `principal` the write on `resource`, conditioned as AWS
    /// documents a grant to a service principal.
    fn grant(principal: &str, resource: &str, scoped_to: Option<&str>) -> String {
        let mut statement = ::serde_json::json!({
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": FALLBACK_LOCATION_WRITE_ACTION,
            "Resource": resource,
        });
        if let Some(account) = scoped_to {
            statement["Condition"] = ::serde_json::json!({
                "StringEquals": { SOURCE_ACCOUNT_CONDITION_KEY: account },
            });
        }
        ::serde_json::json!({ "Version": "2012-10-17", "Statement": [statement] }).to_string()
    }

    /// RULE: only a policy that ALLOWS this service's own principal the object write at the
    /// configured location admits it — a document stating nothing about that principal, one
    /// scoped to another account, action or location, and one that denies the write admit
    /// nothing.
    ///
    /// The rows differ along what the rule generalises over: which principal the statement
    /// names, which location it covers, which account it is scoped to, and its effect.
    #[test]
    fn only_a_grant_of_this_services_write_at_the_location_admits_it() {
        let account = ::engine::emulator_account_id().to_string();
        let bucket = "omics-emulator-fallback";
        // (case, the bucket's policy, the prefix configured, whether the write is admitted)
        let rows: &[(&str, String, &str, bool)] = &[
            ("a bucket carrying no policy at all", String::new(), "fallback/", false),
            ("a text that is no policy at all", "not a policy".to_string(), "", false),
            (
                "a grant of this service's write over the whole bucket",
                grant(OMICS_SERVICE_PRINCIPAL, &format!("arn:aws:s3:::{bucket}/*"), Some(&account)),
                "fallback/",
                true,
            ),
            (
                "the same grant where the store falls back to the bucket root",
                grant(OMICS_SERVICE_PRINCIPAL, &format!("arn:aws:s3:::{bucket}/*"), Some(&account)),
                "",
                true,
            ),
            (
                "a grant scoped to the configured location",
                grant(
                    OMICS_SERVICE_PRINCIPAL,
                    &format!("arn:aws:s3:::{bucket}/fallback/*"),
                    Some(&account),
                ),
                "fallback/",
                true,
            ),
            (
                "a grant carrying no account condition",
                grant(OMICS_SERVICE_PRINCIPAL, &format!("arn:aws:s3:::{bucket}/*"), None),
                "fallback/",
                true,
            ),
            (
                "a grant scoped to another account",
                grant(
                    OMICS_SERVICE_PRINCIPAL,
                    &format!("arn:aws:s3:::{bucket}/*"),
                    Some("210987654321"),
                ),
                "fallback/",
                false,
            ),
            (
                "a grant scoped to another location of the same bucket",
                grant(
                    OMICS_SERVICE_PRINCIPAL,
                    &format!("arn:aws:s3:::{bucket}/elsewhere/*"),
                    Some(&account),
                ),
                "fallback/",
                false,
            ),
            (
                "a grant naming another service principal",
                grant("ecs.amazonaws.com", &format!("arn:aws:s3:::{bucket}/*"), Some(&account)),
                "fallback/",
                false,
            ),
            (
                "a policy that denies this service's write",
                grant(OMICS_SERVICE_PRINCIPAL, &format!("arn:aws:s3:::{bucket}/*"), Some(&account))
                    .replace("Allow", "Deny"),
                "fallback/",
                false,
            ),
        ];
        for (case, document, prefix, expected) in rows {
            let admitted = admits_write(document, bucket, prefix);
            assert_eq!(
                admitted, *expected,
                "case {case:?}: expected admitted {expected}, got {admitted}"
            );
        }
    }

    /// RULE: a request naming no fallback location, or the empty location the modelled pattern
    /// admits, configures no destination, so nothing about it is resolved or refused; and the
    /// sentence a refused one carries names the member the value arrived in and nothing of the
    /// request.
    #[test]
    fn a_configuration_that_names_no_location_is_not_resolved_at_all() {
        let message = invalid_input_message(FALLBACK_LOCATION_MEMBER);
        assert_eq!(
            message,
            "Invalid input for field fallbackLocation. Ensure the location is valid, the bucket \
             is owned by the same account as the store, and the service is allowed to write to \
             that location.",
            "the refusal must be worded as the service words this class, got {message:?}"
        );
        for (case, configured) in [
            ("no fallback location at all", None),
            ("the empty location", Some("")),
            ("a location of blanks alone", Some("   ")),
        ] {
            let resolved = configured.map(str::trim).filter(|at| !at.is_empty());
            assert!(
                resolved.is_none(),
                "case {case:?}: expected no location to resolve, got {resolved:?}"
            );
        }
    }
}
