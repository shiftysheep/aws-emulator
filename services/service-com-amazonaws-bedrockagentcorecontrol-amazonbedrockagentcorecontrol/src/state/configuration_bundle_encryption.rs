// SPDX-License-Identifier: CC0-1.0

//! What a configuration bundle is ENCRYPTED under: the key a commit may name, and what
//! naming a different one does to the versions the bundle already holds.
//!
//! `kmsKeyArn` is the "optional KMS key" a bundle's content is wrapped under, and a
//! commit may carry one (`CreateConfigurationBundle`, `UpdateConfigurationBundle`,
//! `smithy_query(query="shape",shape="UpdateConfigurationBundleRequest")`). Two rules
//! follow from what the member IS, and both live here so the create, the commit and every
//! read of a version cannot disagree:
//!
//! * the key has to EXIST. The member's `@length` and `@pattern` say what an ARN looks
//!   like, not whether this account and Region hold a key it names, so the question is
//!   KMS's to answer ([`service_common::kms_key`], the tree's one reading of a
//!   caller-supplied key identifier) and a commit naming a key KMS resolves nothing for is
//!   refused with nothing committed — a bundle pointed at a key that is not there could
//!   never be unwrapped.
//! * ROTATING it moves the bundle's whole content. A bundle is one encrypted resource
//!   rather than a pile of independently wrapped commits, so a commit that names a
//!   different key RE-WRAPS the versions written before it
//!   ([`ConfigurationBundleRecord::rewrap_versions`]): a version read back after a rotation
//!   reports the key the bundle is now under, which is what makes a rotation performed for
//!   a compliance reason actually move the content off the old key.

use super::*;

/// The member a commit names its encryption key in, as a refusal of the value it carried
/// names it.
pub const KMS_KEY_ARN_MEMBER: &str = "kmsKeyArn";

/// The modelled validation error for a `kmsKeyArn` this account and Region hold no key
/// for: that the key was not found, and which key it was.
///
/// The text around the key is fixed; the key is the caller's own value, taken from the
/// request. The member that failed is reported in the `fieldList` the shape declares for
/// exactly that, and `reason` says a field failed validation: the request is what has to
/// change.
pub fn configuration_bundle_key_not_found(kms_key_arn: &str) -> ValidationException {
    super::key_validation(
        KMS_KEY_ARN_MEMBER,
        &super::key_not_found_message(kms_key_arn),
    )
}

/// Whether KMS answered that this account and Region hold no key the commit's
/// `kms_key_arn` names; `false` for a commit that names none, and for everything that is
/// not KMS stating the key is not there (see [`service_common::kms_key::key_is_absent`]).
pub async fn configuration_bundle_key_is_absent(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_arn: Option<&str>,
) -> bool {
    let Some(kms_key_arn) = kms_key_arn else {
        return false;
    };
    ::service_common::kms_key::key_is_absent(ctx, region, kms_key_arn).await
}

impl ConfigurationBundleRecord {
    /// Re-wrap every version this bundle holds under `kms_key_arn`.
    ///
    /// A bundle is encrypted as ONE resource, so a commit that rotates the key moves the
    /// bundle's whole history onto it: a version committed before the rotation reports the
    /// key the bundle is under now, not the one it was under when it was written.
    pub fn rewrap_versions(&mut self, kms_key_arn: &str) {
        for version in &mut self.versions {
            version.kms_key_arn = Some(kms_key_arn.to_string());
        }
    }
}
