// SPDX-License-Identifier: CC0-1.0

//! The NAMESPACE an `AWS::S3::Bucket` declares its bucket in, and what that namespace makes of
//! the name the declaration states.
//!
//! Amazon S3 allocates a bucket's name from one of two namespaces
//! (`smithy_query(query="shape", shape="BucketNamespace")` of the `s3` model): the shared GLOBAL
//! one, where the name a caller asks for is the bucket's name outright, and the caller's own
//! ACCOUNT REGIONAL one, where it is a PREFIX. A bucket of that second namespace "consist[s] of
//! a bucket name prefix that you create, and a suffix that contains your 12-digit Amazon Web
//! Services Account ID, the Amazon Web Services Region code, and ends with `-an` … bucket names
//! must follow the format `bucket-name-prefix-accountId-region-an`"
//! (`CreateBucketRequest$BucketNamespace`).
//!
//! So a declaration that asks for that namespace states a PREFIX wherever it states its
//! `BucketName`, and the bucket the stack reports — the name its `Ref` returns, the name a
//! client addresses and the name the create is made with — is that prefix with the suffix the
//! namespace adds. The prefix alone names no bucket in it at all, which is why the suffix is
//! part of the naming rules rather than something a template author writes out.
//!
//! The suffix is a function of the namespace, the account the call is signed for and the
//! Region, and of nothing else, so one rule answers it for every place a bucket's name is
//! computed.

use super::*;

/// The property an `AWS::S3::Bucket` declares its namespace under, and the value of it that
/// names the caller's own account regional namespace.
pub(crate) const BUCKET_NAMESPACE_PROPERTY: &str = "BucketNamespace";
const ACCOUNT_REGIONAL_NAMESPACE: &str = "account-regional";

/// The last segment of a name in that namespace, as the member documents the form.
const ACCOUNT_REGIONAL_NAME_SUFFIX: &str = "-an";

/// The suffix the namespace `declared` asks for adds to the bucket's name — the account the
/// call is signed for, the Region and the segment that namespace's names end with — or `None`
/// for a declaration of another type, and for a bucket of the shared GLOBAL namespace, whose
/// name carries no such suffix.
///
/// The namespace is the declaration's EVALUATED property, so one a parameter or a condition
/// decides is still the namespace the name is built for.
pub(crate) fn account_regional_name_suffix(
    declared: &DeclaredResource,
    naming: &Scope<'_>,
    budget: &mut Budget,
) -> Option<String> {
    if declared.resource_type != S3_BUCKET {
        return None;
    }
    let namespace = declared
        .properties
        .get(BUCKET_NAMESPACE_PROPERTY)
        .and_then(|value| text(value, naming, 0, budget))?;
    (namespace == ACCOUNT_REGIONAL_NAMESPACE).then(|| {
        format!(
            "-{}-{}{ACCOUNT_REGIONAL_NAME_SUFFIX}",
            ::emulator_server::emulator_account_id(),
            naming.stack.region
        )
    })
}

/// `name` as the bucket is really named in the namespace `declared` asks for: the prefix with
/// that namespace's suffix after it ([`account_regional_name_suffix`]).
///
/// A name that already ends with the suffix is left alone — a template may state the whole form
/// rather than the prefix, and appending the suffix twice would name a bucket nobody asked for.
pub(crate) fn namespaced_bucket_name(
    name: String,
    declared: &DeclaredResource,
    naming: &Scope<'_>,
    budget: &mut Budget,
) -> String {
    match account_regional_name_suffix(declared, naming, budget) {
        Some(suffix) if !name.ends_with(&suffix) => format!("{name}{suffix}"),
        _ => name,
    }
}
