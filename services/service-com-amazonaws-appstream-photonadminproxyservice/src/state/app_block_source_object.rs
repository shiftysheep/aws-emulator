// SPDX-License-Identifier: CC0-1.0

//! THE PROBE: asking Amazon S3 whether the objects an app block is created FROM are ones this
//! service may read.
//!
//! An `S3Location` on `CreateAppBlock` does not describe an object — it REFERENCES one: the
//! virtual hard disk the app block "stores the details about" and the setup script that says
//! how to mount it both live in a bucket of the caller's own, and WorkSpaces Applications has
//! to read them as its own service principal before the app block is of any use. The object
//! and the policy that decides whether this service may read it belong to Amazon S3, so both
//! questions are Amazon S3's to answer rather than this store's.
//!
//! Every object a create REFERENCES is resolved, in the order the request states them — the
//! source location first, then each script's — because the create promises that all of them
//! can be read. An object whose grant is absent is refused with
//! [`crate::state::INVALID_PARAMETER_VALUE_CODE`] (HTTP 400) and the sentence AWS words for
//! it, answered BEFORE this service's store is taken and before any record is written, so a
//! create this refuses leaves nothing readable.
//!
//! The hop into Amazon S3 and the reading of the document it answers are the ONE probe both of
//! this service's bucket questions are asked through ([`super::bucket_policy_probe`]); what
//! this module adds is the ACTION, the objects a create references and AWS's sentence for this
//! refusal.
//!
//! Nothing is refused where Amazon S3 could not be asked at all — an emulator assembled with
//! no object store beside this service, or any other failure to reach it: "the account holds
//! no such object" and "the owner of objects could not be asked" are two different answers,
//! and only the first refuses a create.

use crate::ops::types::{S3Location, ScriptDetails};

use super::{bucket_policy_answer, bucket_policy_grants, PolicyAnswer, WireRefusal};

/// The Amazon S3 action the probe asks about: reading the object, which is what the service
/// does to it before it accepts the app block.
const GET_OBJECT_ACTION: &str = "s3:GetObject";

/// The sentence this service refuses a source object it cannot read with.
///
/// Everything outside the quoted key and bucket is fixed text, and those two come from the
/// `S3Location` the request stated. One sentence for both halves of the condition — an object
/// the account does not own and one this service was granted no read of — because that is
/// what AWS states for either.
pub fn app_block_source_object_message(bucket: &str, key: &str) -> String {
    format!(
        "Your AWS account does not own the S3 object '{key}' in bucket '{bucket}', or the \
         WorkSpaces Applications service does not have {GET_OBJECT_ACTION} permission to \
         access this object. For more details, please refer \
         https://docs.aws.amazon.com/appstream2/latest/developerguide/store-s3-bucket.html"
    )
}

/// `arn:aws:s3:::<bucket>/<key>` — the resource an object-level Amazon S3 action is taken on,
/// which is what a bucket policy's `Resource` names.
fn object_arn(bucket: &str, key: &str) -> String {
    format!("arn:aws:s3:::{bucket}/{key}")
}

/// The object an `S3Location` REFERENCES, as `(bucket, key)`.
///
/// `None` for a location that names no object: `S3Key` is "not required" where a new
/// application package is to be built, and a location carrying none references nothing to
/// read.
pub fn referenced_object(location: &S3Location) -> Option<(&str, &str)> {
    let key = location.s3_key.as_deref().filter(|key| !key.is_empty())?;
    (!location.s3_bucket.is_empty()).then_some((location.s3_bucket.as_str(), key))
}

/// Why one of the objects an app block create references may not be read, or `None` when
/// every one of them can be — including a create that references none at all.
///
/// `locations` are the locations the request states, in the order it states them, so the
/// sentence names the first object the service could not read. Called by a write BEFORE it
/// takes this service's store, so no guard is held across the hop.
pub async fn app_block_source_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    locations: &[&S3Location],
) -> Option<WireRefusal> {
    for location in locations {
        let Some((bucket, key)) = referenced_object(location) else {
            continue;
        };
        let resource = object_arn(bucket, key);
        if bucket_policy_answer(ctx, region, bucket, GET_OBJECT_ACTION, &resource).await
            == PolicyAnswer::Withheld
        {
            return Some(WireRefusal::invalid_parameter_value(
                app_block_source_object_message(bucket, key),
            ));
        }
    }
    None
}

/// The locations one `CreateAppBlock` references: the source of the virtual hard disk, then
/// each script's own, in the order the request states them.
pub fn app_block_source_locations<'a>(
    source: &'a S3Location,
    setup_script: Option<&'a ScriptDetails>,
    post_setup_script: Option<&'a ScriptDetails>,
) -> Vec<&'a S3Location> {
    let mut locations = vec![source];
    for script in [setup_script, post_setup_script].into_iter().flatten() {
        locations.push(&script.script_s3_location);
    }
    locations
}

/// Whether the bucket policy `document` allows this service's principal to read the object
/// `key` of `bucket`.
///
/// The decision is the shared reading of a resource-based document
/// ([`super::bucket_policy_grants`]), asked for the object action on the OBJECT — which is the
/// resource `s3:GetObject` is taken on. A document that grants some other action, names some
/// other principal, covers some other prefix or conditions the grant on something this call
/// does not carry states no grant of THIS read, and is withheld.
pub fn bucket_policy_grants_object_read(document: &str, bucket: &str, key: &str) -> bool {
    bucket_policy_grants(document, GET_OBJECT_ACTION, &object_arn(bucket, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bucket and the object every row below is written over.
    const BUCKET: &str = "app-block-packages";
    const KEY: &str = "pkg/disk.vhdx";

    /// One statement, as a bucket policy document holding it alone.
    fn policy(statement: ::serde_json::Value) -> String {
        ::serde_json::json!({ "Version": "2012-10-17", "Statement": [statement] }).to_string()
    }

    /// The grant AWS's own documentation of such a bucket writes: the object read, to this
    /// service's principal, over the objects of the bucket.
    fn documented_grant() -> ::serde_json::Value {
        ::serde_json::json!({
            "Effect": "Allow",
            "Principal": { "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL },
            "Action": GET_OBJECT_ACTION,
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
        })
    }

    /// RULE: only a document that ALLOWS this service's principal `s3:GetObject` on the
    /// object itself, under conditions this call satisfies, grants the read.
    ///
    /// The rows differ along what the rule generalises over: the effect, the principal kind
    /// and value, how the action is spelled, which resource the statement covers (the exact
    /// object, the whole bucket's objects, ANOTHER prefix, the bucket itself, everything) and
    /// which condition it carries.
    #[test]
    fn only_a_grant_of_the_object_read_to_this_service_is_a_grant() {
        let rows: Vec<(&str, String, bool)> = vec![
            ("the grant AWS documents", policy(documented_grant()), true),
            (
                "the read granted over exactly that object",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL },
                    "Action": GET_OBJECT_ACTION,
                    "Resource": object_arn(BUCKET, KEY),
                })),
                true,
            ),
            (
                "the read granted over the prefix the object lives under",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL },
                    "Action": [GET_OBJECT_ACTION, "s3:ListBucket"],
                    "Resource": format!("arn:aws:s3:::{BUCKET}/pkg/*"),
                })),
                true,
            ),
            (
                "every Amazon S3 action granted by wildcard",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL },
                    "Action": "s3:*",
                    "Resource": "*",
                })),
                true,
            ),
            (
                "the read denied beside the documented grant",
                ::serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        documented_grant(),
                        {
                            "Effect": "Deny",
                            "Principal": {
                                "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL,
                            },
                            "Action": GET_OBJECT_ACTION,
                            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                        },
                    ],
                })
                .to_string(),
                false,
            ),
            (
                "the read granted over ANOTHER prefix of the same bucket",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL },
                    "Action": GET_OBJECT_ACTION,
                    "Resource": format!("arn:aws:s3:::{BUCKET}/other/*"),
                })),
                false,
            ),
            (
                "the listing granted over the bucket rather than the objects",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL },
                    "Action": "s3:ListBucket",
                    "Resource": format!("arn:aws:s3:::{BUCKET}"),
                })),
                false,
            ),
            (
                "the read granted over another bucket's objects",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL },
                    "Action": GET_OBJECT_ACTION,
                    "Resource": "arn:aws:s3:::other-packages/*",
                })),
                false,
            ),
            (
                "the read granted to another service",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": "config.amazonaws.com" },
                    "Action": GET_OBJECT_ACTION,
                    "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                })),
                false,
            ),
            (
                "the grant conditioned on another account",
                policy(::serde_json::json!({
                    "Effect": "Allow",
                    "Principal": { "Service": super::super::APPSTREAM_SERVICE_PRINCIPAL },
                    "Action": GET_OBJECT_ACTION,
                    "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                    "Condition": {
                        "StringEquals": { super::super::SOURCE_ACCOUNT_KEY: "123456789012" },
                    },
                })),
                false,
            ),
            (
                "a document holding no statement at all",
                ::serde_json::json!({ "Version": "2012-10-17", "Statement": [] }).to_string(),
                false,
            ),
            ("a body that is no policy document", "not a policy".to_string(), false),
        ];

        for (case, document, expected) in rows {
            let actual = bucket_policy_grants_object_read(&document, BUCKET, KEY);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the read to be granted = {expected}, got {actual} \
                 for {document}"
            );
        }
    }

    /// RULE: the objects resolved are the ones the request REFERENCES — a location naming no
    /// key references nothing — and they are resolved in the order the request states them.
    #[test]
    fn the_objects_resolved_are_the_ones_the_request_references() {
        // (case, the location, the object it references)
        type ObjectRow = (&'static str, S3Location, Option<(&'static str, &'static str)>);
        let rows: [ObjectRow; 5] = [
            (
                "a bucket and a key",
                S3Location {
                    s3_bucket: BUCKET.to_string(),
                    s3_key: Some(KEY.to_string()),
                },
                Some((BUCKET, KEY)),
            ),
            (
                "a key at the root of the bucket",
                S3Location {
                    s3_bucket: BUCKET.to_string(),
                    s3_key: Some("disk.vhdx".to_string()),
                },
                Some((BUCKET, "disk.vhdx")),
            ),
            (
                "a location naming no key, for a package yet to be built",
                S3Location {
                    s3_bucket: BUCKET.to_string(),
                    s3_key: None,
                },
                None,
            ),
            (
                "a location whose key is empty",
                S3Location {
                    s3_bucket: BUCKET.to_string(),
                    s3_key: Some(String::new()),
                },
                None,
            ),
            (
                "a location naming no bucket",
                S3Location {
                    s3_bucket: String::new(),
                    s3_key: Some(KEY.to_string()),
                },
                None,
            ),
        ];
        for (case, location, expected) in rows {
            let actual = referenced_object(&location);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the referenced object {expected:?}, got {actual:?}"
            );
        }

        // The source comes first, then each script's own location, so the sentence names the
        // first object the service could not read.
        let script = |key: &str| ScriptDetails {
            script_s3_location: S3Location {
                s3_bucket: BUCKET.to_string(),
                s3_key: Some(key.to_string()),
            },
            executable_path: "C:\\setup.ps1".to_string(),
            executable_parameters: None,
            timeout_in_seconds: 60,
        };
        let source = S3Location {
            s3_bucket: BUCKET.to_string(),
            s3_key: Some(KEY.to_string()),
        };
        let setup = script("pkg/setup.ps1");
        let post = script("pkg/post.ps1");
        let keys: Vec<Option<&str>> =
            app_block_source_locations(&source, Some(&setup), Some(&post))
                .iter()
                .map(|location| location.s3_key.as_deref())
                .collect();
        assert_eq!(
            keys,
            vec![Some(KEY), Some("pkg/setup.ps1"), Some("pkg/post.ps1")],
            "expected the source first and each script after it, got {keys:?}"
        );
        let only_source: Vec<Option<&str>> = app_block_source_locations(&source, None, None)
            .iter()
            .map(|location| location.s3_key.as_deref())
            .collect();
        assert_eq!(
            only_source,
            vec![Some(KEY)],
            "expected a create with no script to reference its source alone, got \
             {only_source:?}"
        );
    }
}
