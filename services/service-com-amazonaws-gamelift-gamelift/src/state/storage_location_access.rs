// SPDX-License-Identifier: CC0-1.0

//! Whether this service can READ the object a caller-owned storage location names, acting as
//! the role that location names.
//!
//! Being able to ASSUME that role ([`crate::state::storage_location_trust`]) is only half of
//! what reading the files at a location of the caller's own takes: the read itself is made
//! UNDER the role, so it is authorized against the permissions in force on it — the role's own
//! identity-based documents and the bucket's own policy, which within one account IAM weighs
//! TOGETHER. A role that may be assumed but is allowed no read of the named object is
//! therefore a location this service can never fetch the files from, which is why an operation
//! handed such a location — `CreateBuild`, `CreateScript` and `UpdateScript` — refuses the
//! request where it is served rather than recording a resource whose files can never be
//! ingested.
//!
//! The decision itself is NOT written here: it is
//! [`::service_common::s3_object_authorization`], the tree's one reading of whether the
//! permissions in force allow an Amazon S3 call a service makes under a caller-supplied role,
//! which puts the role's half to IAM over the in-process hop and reads the bucket's own policy
//! off the object store. What this module holds is only what is this service's own: WHICH call
//! the pre-flight is about, WHICH member carries the role, and the SENTENCE the refusal is
//! worded with.
//!
//! Only what was ANSWERED refuses anything: the question is put to the role IAM HOLDS, so a
//! value naming no role of this account, a role this account's IAM holds nothing under — a role
//! provisioned out of band, which this emulator's IAM knows nothing about — an emulator with no
//! IAM to ask and an answer that could not be read all let the request go ahead, the same
//! deliberate non-refusal the trust reading takes. What a role IAM DOES hold may do is settled
//! by the documents in force on it: a policy set that allows the read nowhere withholds it,
//! because the permissions on a call made under a role are the role's own and an empty set
//! grants nothing.

use ::service_common::iam_authorization::Decision;

use crate::ops::types::S3Location;

/// What the service answers when the role a caller-owned storage location names is allowed no
/// read of the object that location names — the message of the modelled
/// `InvalidRequestException` ("one or more parameter values in the request are invalid").
///
/// Fixed text `"Provided resource is not accessible. Please ensure that the S3 object is hosted
/// in "` and `" region & the provided role has access to the file"`, with the Region the
/// request was served in as its one variable part: the sentence names both conditions a
/// location of the caller's own has to meet for the fetch to be made — "the S3 bucket and your
/// new build must be in the same Region" (`CreateBuild$StorageLocation`) and the role's access
/// to the file — because either of them failing leaves the service unable to read it, and the
/// Region it states is the one the request asked for the resource in.
pub fn object_not_readable_message(region: &str) -> String {
    format!(
        "Provided resource is not accessible. Please ensure that the S3 object is hosted in \
         {region} region & the provided role has access to the file"
    )
}

/// Whether the role `location` names is allowed no read of the object `location` names, i.e.
/// whether a request naming that location is refused with [`object_not_readable_message`].
///
/// `true` only when IAM answered that it HOLDS that role and the permissions in force on it do
/// not ALLOW the read — an explicit `Deny` from either document, and a policy set that allows
/// the read nowhere alike. Everything else — a location naming no role, bucket or key, a role
/// this account's IAM holds nothing under, an emulator with no IAM or object store to ask, and
/// an answer that could not be read — answers `false` (see the module docs).
pub async fn storage_location_object_is_unreadable(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &S3Location,
) -> bool {
    let (Some(role_arn), Some(bucket), Some(key)) = (
        location.role_arn.as_deref(),
        location.bucket.as_deref(),
        location.key.as_deref(),
    ) else {
        return false;
    };
    let callback = ctx.callback();
    // A role this emulator's IAM holds nothing under is a role it can answer nothing about, so
    // nothing is refused on it.
    if !::service_common::iam_role::role_is_held_through(callback, region, role_arn).await {
        return false;
    }
    // WHICH permission the fetch needs: the read of the object's bytes, version-scoped for a
    // location that PINS a version — "use this parameter to specify a specific version of the
    // file" — read by the object store's own one mapping of a read to its IAM action, so the
    // pre-flight asks for the permission the fetch itself would be authorized under.
    let action = ::service_com_amazonaws_s3_amazons3::service::request_authorization::get_object_action(
        location.object_version.as_deref(),
    );
    let resource = ::service_com_amazonaws_s3_amazons3::state::object_arn(bucket, key);
    let document =
        ::service_common::s3_object_authorization::bucket_policy_document(callback, region, bucket)
            .await;
    // Beside the role's own ARN, the spelling a bucket policy written to open the bucket to
    // this service names the reader by.
    let principals = [crate::state::SERVICE_PRINCIPAL.to_string()];
    let from_bucket = ::service_common::s3_object_authorization::bucket_policy_decision(
        document.as_deref(),
        role_arn,
        &principals,
        action,
        &resource,
    );
    let from_role = ::service_common::iam_role::role_action_decision_through(
        callback,
        region,
        role_arn,
        action,
        &resource,
        // The fetch carries no condition context of its own, so nothing is guessed for a key
        // the call does not state.
        &[],
    )
    .await;
    match ::service_common::s3_object_authorization::weighed_decision(from_role, from_bucket) {
        // An explicit deny from either document, and a request neither allows: the fetch the
        // build would be read with cannot be made.
        Some(Decision::Denied | Decision::NotStated) => true,
        // The read is allowed, or NOTHING was established about it at all — an answer this
        // emulator could not read, which is no grounds for a refusal.
        Some(Decision::Allowed) | None => false,
    }
}
