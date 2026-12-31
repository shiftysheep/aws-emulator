// SPDX-License-Identifier: CC0-1.0

//! THE PROBE: asking Amazon S3 what the policy in force on one bucket grants this service.
//!
//! Several members of this service REFERENCE an Amazon S3 bucket or an object in one rather
//! than describing it — the bucket a stack's agent access configuration stores its artifacts
//! in ([`super::agent_artifact_bucket`]), the objects an app block is created from
//! ([`super::app_block_source_object`]) — and in each case the question is the same: does the
//! policy Amazon S3 holds for that bucket allow the WorkSpaces Applications service principal
//! the action this service is about to take? That question belongs to Amazon S3 and to the
//! tree's one evaluation of a policy document, so it is asked once, here, and each caller adds
//! only the action it needs, the resource it needs it on and the sentence AWS words its own
//! refusal with.
//!
//! The question is asked over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]) through the tree's one construction
//! of that client (`service_common::s3_client`), so this crate names no other service's crate
//! and nothing leaves the process; what the document says is read by the tree's ONE evaluation
//! of a resource-based document against `(action, resource, principal, context)`
//! (`service_common::iam_authorization`), so a grant written for this service is judged exactly
//! as the object store itself judges one.
//!
//! "The account holds no such bucket" and "the owner of buckets could not be asked" are two
//! different answers ([`PolicyAnswer`]), and only the first ever refuses a write: an emulator
//! assembled with no object store beside this service refuses nothing.

use ::service_common::iam_authorization::{resource_decision, Decision, Request};

/// The service principal WorkSpaces Applications acts as against an Amazon S3 bucket of the
/// caller's own — the identity a bucket policy has to grant for this service's reads and
/// writes to reach that bucket, and the one this service's own documentation of such a bucket
/// names.
pub const APPSTREAM_SERVICE_PRINCIPAL: &str = "appstream.amazonaws.com";

/// The condition key a grant to a SERVICE principal is written against — the account the
/// service is acting for, which is the confused-deputy guard such a grant carries and the one
/// the documented bucket policies for these features condition on.
pub const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// The error code Amazon S3 answers a read of the policy of a bucket that carries none with:
/// the bucket is there and no document is, so nothing grants anything.
const NO_SUCH_BUCKET_POLICY_CODE: &str = "NoSuchBucketPolicy";

/// The error code Amazon S3 answers for a name it holds no bucket under, which is the other
/// half of one refusal.
const NO_SUCH_BUCKET_CODE: &str = "NoSuchBucket";

/// What Amazon S3 established about this service taking one action on one resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyAnswer {
    /// The policy in force on the bucket allows this service the action.
    Granted,
    /// Amazon S3 answered that nothing allows it: the account holds no such bucket, the bucket
    /// carries no policy at all, or the policy it carries does not grant the action.
    Withheld,
    /// Amazon S3 established nothing — there is no object store to ask, or the read failed.
    Unanswered,
}

/// Whether the bucket policy `document` allows this service's principal to take `action` on
/// `resource`.
///
/// Asked as the principal the call is made by, carrying the account it is made for. A document
/// that grants some other action, names some other principal, covers some other resource or
/// conditions the grant on something this call does not carry states no grant of THIS action,
/// and is withheld.
pub fn bucket_policy_grants(document: &str, action: &str, resource: &str) -> bool {
    let principals = [APPSTREAM_SERVICE_PRINCIPAL.to_string()];
    let context = [(
        SOURCE_ACCOUNT_KEY.to_string(),
        ::emulator_server::emulator_account_id().to_string(),
    )];
    let request = Request::new(action, resource, &principals).with_context(&context);
    resource_decision(document, &request) == Decision::Allowed
}

/// Read the policy in force on `bucket` from Amazon S3 and decide `action` on `resource` from
/// it.
///
/// Called by a write BEFORE it takes this service's store, so no guard is held across the hop.
/// ONE hop per bucket: the document is read once and the grant decided from it here.
pub async fn bucket_policy_answer(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    action: &str,
    resource: &str,
) -> PolicyAnswer {
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    match client.get_bucket_policy().bucket(bucket).send().await {
        Ok(answer) => match answer.policy.as_deref() {
            Some(document) if bucket_policy_grants(document, action, resource) => {
                PolicyAnswer::Granted
            }
            // A bucket whose document says nothing about this action, and one Amazon S3
            // reports carrying no document at all, grant it alike: nothing.
            _ => PolicyAnswer::Withheld,
        },
        Err(error) => {
            use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
            match error.code() {
                Some(NO_SUCH_BUCKET_POLICY_CODE | NO_SUCH_BUCKET_CODE) => PolicyAnswer::Withheld,
                _ => {
                    // At `warn`: a write whose referenced bucket was never resolved against the
                    // owner of buckets is worth seeing, and this IS why. The caller's own
                    // values are rendered in their escaped `Debug` form, so a name carrying a
                    // newline cannot forge a log line.
                    ::tracing::warn!(
                        bucket = ?bucket,
                        resource = ?resource,
                        %action,
                        %region,
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                        "the Amazon S3 bucket a request references could not be resolved \
                         against its owner"
                    );
                    PolicyAnswer::Unanswered
                }
            }
        }
    }
}
